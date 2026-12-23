//! SY.CORE Z-16 as a VST3 / CLAP instrument: the engine of `z16-core` runs inside the DAW.
//!
//! The first time it is inserted it starts from the standalone app's last session; from then on the
//! DAW project holds the whole state (16 parts, buses, split, drum machine). The GUI is the
//! standalone app's web page in a webview (`editor.rs`).

mod editor;

use nice_plug::prelude::*;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use z16_core::audio_engine::{AudioCommand, RenderConfig, ALL_PARTS};
use z16_core::host::{HostBlock, HostClock, HostInstance, HostRenderer, HostState};
use z16_core::midi_parser::MidiParser;
use z16_core::modulation_matrix::NUM_MACROS;
use z16_core::session::default_app_dir;

const MAX_EVENTS: usize = 4096;
const STEREO: NonZeroU32 = new_nonzero_u32(2);

fn app_dir() -> PathBuf {
    default_app_dir().unwrap_or_else(|| std::env::temp_dir().join("sycore-z16"))
}

/// The engine, created only when it is needed: hosts create plugins just to scan them.
#[derive(Default)]
struct Engine {
    inst: OnceLock<HostInstance>,
    /// Bumped each time the host restores a state
    restored: AtomicU32,
}

impl Engine {
    /// The engine; new in the project, it starts from what the standalone app was playing last.
    fn start(&self) -> &HostInstance {
        self.inst.get_or_init(|| {
            let dir = app_dir();
            let inst = HostInstance::new(&dir);
            inst.load_app_session(&dir);
            inst
        })
    }
}

/// Saved in the DAW project; `None` when the engine was never started.
impl<'a> nice_plug::params::persist::PersistentField<'a, Option<HostState>> for Engine {
    fn set(&self, state: Option<HostState>) {
        if let Some(s) = state {
            self.inst.get_or_init(|| HostInstance::new(&app_dir())).set_state(s);
            self.restored.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Option<HostState>) -> R,
    {
        f(&self.inst.get().map(HostInstance::state))
    }
}

#[derive(Params)]
struct MacroParam {
    #[id = "macro"]
    value: FloatParam,
}

#[derive(Params)]
struct Z16Params {
    #[persist = "z16"]
    engine: Engine,
    /// MIDI channel the macros apply to: 0 = all parts, 1..16 = the parts listening to it.
    #[id = "macro-ch"]
    macro_channel: IntParam,
    /// The macros MIDI A–P. The parts keep their own values until one of these is moved.
    #[nested(array, group = "Macros")]
    macros: [MacroParam; NUM_MACROS],
}

impl Default for Z16Params {
    fn default() -> Self {
        Self {
            engine: Engine::default(),
            macro_channel: IntParam::new("Macro CH", 0, IntRange::Linear { min: 0, max: 16 })
                .with_value_to_string(Arc::new(|v| if v == 0 { "All".to_string() } else { format!("CH {v}") }))
                .with_string_to_value(Arc::new(|s| {
                    let s = s.trim();
                    if s.eq_ignore_ascii_case("all") {
                        return Some(0);
                    }
                    s.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<i32>().ok().filter(|v| (0..=16).contains(v))
                })),
            macros: std::array::from_fn(|i| MacroParam {
                value: FloatParam::new(
                    format!("Macro {}", (b'A' + i as u8) as char),
                    0.0,
                    FloatRange::Linear { min: 0.0, max: 1.0 },
                )
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            }),
        }
    }
}

/// What the audio thread needs, from activate to deactivate.
struct Running {
    renderer: HostRenderer,
    parser: MidiParser,
    clock: HostClock,
}

pub struct Z16 {
    // before `params`: the renderer goes before the engine it reads from
    running: Option<Running>,
    params: Arc<Z16Params>,
    events: Vec<(usize, u8, [u8; 3])>,
    sample_rate: f32,
    max_frames: usize,
    /// Macro values the engine has, and the restored state they belong to
    sent_macros: [f32; NUM_MACROS],
    seen_restore: u32,
}

impl Default for Z16 {
    fn default() -> Self {
        Self {
            running: None,
            params: Arc::new(Z16Params::default()),
            events: Vec::with_capacity(MAX_EVENTS),
            sample_rate: 48000.0,
            max_frames: 0,
            sent_macros: [0.0; NUM_MACROS],
            seen_restore: 0,
        }
    }
}

impl Z16 {
    /// Sends the macros moved in the host.
    fn send_macros(&mut self, inst: &HostInstance) {
        let now: [f32; NUM_MACROS] = std::array::from_fn(|i| self.params.macros[i].value.value());
        let restored = self.params.engine.restored.load(Ordering::Acquire);
        if restored != self.seen_restore {
            // the restored parts already have their macro values
            self.seen_restore = restored;
            self.sent_macros = now;
            return;
        }
        let channels = match self.params.macro_channel.value().clamp(0, 16) {
            0 => ALL_PARTS,
            ch => inst.core.telemetry.midi_in_parts[ch as usize - 1].load(Ordering::Relaxed),
        };
        for i in 0..NUM_MACROS {
            if now[i] != self.sent_macros[i] {
                inst.core.send(AudioCommand::SetMacroValue { index: i, value: now[i], channels });
            }
        }
        self.sent_macros = now;
    }
}

fn midi_len(status: u8) -> u8 {
    match status & 0xF0 {
        0xC0 | 0xD0 => 2,
        _ => 3,
    }
}

/// Visits every output channel of the layout in order: main port, then the aux ports.
fn for_each_output(buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, mut f: impl FnMut(usize, &mut [f32])) {
    let mut idx = 0;
    for ch in buffer.as_slice().iter_mut() {
        f(idx, ch);
        idx += 1;
    }
    for port in aux.outputs.iter_mut() {
        for ch in port.as_slice().iter_mut() {
            f(idx, ch);
            idx += 1;
        }
    }
}

impl Plugin for Z16 {
    const NAME: &'static str = "SY.CORE Z-16";
    const VENDOR: &'static str = "SY.CORE Audio Instruments";
    const URL: &'static str = "https://github.com/swina/sycore-z16";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_output_channels: Some(STEREO),
            aux_output_ports: &[STEREO; 7],
            names: PortNames {
                layout: Some("Multi-Out 16"),
                main_output: Some("Out 1-2"),
                aux_outputs: &["Out 3-4", "Out 5-6", "Out 7-8", "Out 9-10", "Out 11-12", "Out 13-14", "Out 15-16"],
                ..PortNames::const_default()
            },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_output_channels: Some(STEREO),
            names: PortNames {
                layout: Some("Stereo"),
                main_output: Some("Out 1-2"),
                ..PortNames::const_default()
            },
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type Editor = editor::WebEditor;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        Some(editor::WebEditor::new(Arc::clone(&self.params)))
    }

    fn activate(&mut self, layout: &AudioIOLayout, cfg: &BufferConfig, _ctx: &mut impl ActivateContext<Self>) -> bool {
        let channels = layout.main_output_channels.map_or(0, NonZeroU32::get)
            + layout.aux_output_ports.iter().map(|p| p.get()).sum::<u32>();
        self.running = None; // one renderer at a time
        let inst = self.params.engine.start();
        self.sample_rate = cfg.sample_rate;
        self.max_frames = cfg.max_buffer_size.max(1) as usize;
        let render = RenderConfig {
            sample_rate: cfg.sample_rate,
            channels: (channels as usize).clamp(1, 16),
            // the host already spreads its tracks over the cores
            dsp_threads: 1,
            thread_init: None,
        };
        self.running = Some(Running {
            renderer: HostRenderer::new(&inst.core, render, self.max_frames),
            parser: inst.parser(),
            clock: HostClock::default(),
        });
        true
    }

    fn deactivate(&mut self) {
        self.running = None;
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        self.events.clear();
        while let Some(ev) = context.next_event() {
            if let Some(nice_plug::midi::MidiResult::Basic(b)) = ev.as_midi() {
                if self.events.len() < MAX_EVENTS {
                    self.events.push((ev.timing() as usize, midi_len(b[0]), b));
                }
            }
        }

        let params = Arc::clone(&self.params);
        let (Some(inst), Some(mut run)) = (params.engine.inst.get(), self.running.take()) else {
            for_each_output(buffer, aux, |_, ch| ch.fill(0.0));
            return ProcessStatus::KeepAlive;
        };
        self.send_macros(inst);

        let t = context.transport();
        let block = HostBlock {
            frames: buffer.samples().min(self.max_frames),
            sample_rate: self.sample_rate as f64,
            playing: t.playing,
            tempo: t.tempo,
            pos_beats: t.pos_beats(),
        };
        let stride = run.renderer.channels();
        let events = &self.events;
        run.clock.process(
            &inst.core,
            &mut run.parser,
            &mut run.renderer,
            &block,
            events.len(),
            |i| (events[i].0, &events[i].2[..events[i].1 as usize]),
            |range, data| {
                for_each_output(buffer, aux, |c, ch| {
                    if c < stride {
                        for (o, frame) in ch[range.clone()].iter_mut().zip(data.chunks_exact(stride)) {
                            *o = frame[c];
                        }
                    }
                });
            },
        );
        self.running = Some(run);
        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for Z16 {
    const CLAP_ID: &'static str = "com.sycore.z16";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("16-part multitimbral synthesizer & sampler with morphing filters, sequencers and drum machine");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Sampler, ClapFeature::Stereo];
}

impl Vst3Plugin for Z16 {
    // never change it: DAW projects find the plugin by this id
    const VST3_CLASS_ID: [u8; 16] = *b"SYCOREZ16Synth01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth, Vst3SubCategory::Sampler];
}

nice_export_clap!(Z16);
nice_export_vst3!(Z16);
