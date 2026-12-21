//! Universal Bridge — one VST3 / CLAP plugin for every standalone app that speaks the
//! `ubridge-ipc` protocol. The plugin has no DSP of its own: each block it sends the host's MIDI,
//! transport and input audio to the app and plays back what the app rendered, synchronously.

use nice_plug::prelude::*;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::Duration;
use ubridge_ipc::client::{Connection, Outcome};
use ubridge_ipc::layout::{transport_flags, MAX_EVENTS, MAX_FRAMES, MAX_INPUTS, MAX_PARAMS};
use ubridge_ipc::{MidiEvent, SessionInfo, TransportInfo};

/// A connection whose request stays unanswered this long is dropped and retried.
const STALL_LIMIT: Duration = Duration::from_secs(3);
const RECONNECT_EVERY: Duration = Duration::from_millis(500);
const OFFLINE_TIMEOUT: Duration = Duration::from_secs(10);

/// Value a parameter has until the user moves it; only moved parameters reach the app on attach.
const PARAM_DEFAULT: f32 = 0.0;

#[derive(Params)]
struct MacroParam {
    #[id = "macro"]
    value: FloatParam,
}

#[derive(Params)]
struct BridgeParams {
    /// App id this instance is bound to; empty = attach to the first free app, then remember it.
    #[persist = "target-app"]
    target_app: RwLock<String>,
    /// MIDI channel the macros apply to: 0 = all channels, 1..16 = that channel only.
    #[id = "macro-ch"]
    macro_channel: IntParam,
    /// Automatable "A".."P" (0..1), forwarded to the app (Z-16: macros MIDI A–P).
    #[nested(array, group = "Macros")]
    macros: [MacroParam; MAX_PARAMS],
}

impl Default for BridgeParams {
    fn default() -> Self {
        Self {
            target_app: RwLock::new(String::new()),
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
                    PARAM_DEFAULT,
                    FloatRange::Linear { min: 0.0, max: 1.0 },
                )
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            }),
        }
    }
}

struct Shared {
    conn: Mutex<Option<Connection>>,
    /// Bumped each time a new connection is installed.
    conn_gen: AtomicU32,
    stop: AtomicBool,
}

pub struct UniversalBridge {
    params: Arc<BridgeParams>,
    shared: Arc<Shared>,
    manager: Option<JoinHandle<()>>,
    events: Vec<MidiEvent>,
    sample_rate: f32,
    offline: bool,
    num_inputs: usize,
    /// Parameter values the app has received, for the change mask.
    sent_params: [f32; MAX_PARAMS],
    seen_gen: u32,
}

impl Default for UniversalBridge {
    fn default() -> Self {
        Self {
            params: Arc::new(BridgeParams::default()),
            shared: Arc::new(Shared {
                conn: Mutex::new(None),
                conn_gen: AtomicU32::new(0),
                stop: AtomicBool::new(false),
            }),
            manager: None,
            events: Vec::with_capacity(MAX_EVENTS),
            sample_rate: 48000.0,
            offline: false,
            num_inputs: 0,
            sent_params: [PARAM_DEFAULT; MAX_PARAMS],
            seen_gen: 0,
        }
    }
}

const STEREO: NonZeroU32 = new_nonzero_u32(2);

impl UniversalBridge {
    fn stop_manager(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(t) = self.manager.take() {
            let _ = t.join();
        }
        *self.shared.conn.lock().unwrap() = None; // detach
        self.shared.stop.store(false, Ordering::Release);
    }

    /// Background thread: (re)connects to the app; the audio thread only borrows the connection.
    fn start_manager(&mut self, session: SessionInfo) {
        let shared = Arc::clone(&self.shared);
        let params = Arc::clone(&self.params);
        let handle = std::thread::Builder::new()
            .name("universal-bridge-link".into())
            .spawn(move || {
                while !shared.stop.load(Ordering::Acquire) {
                    let broken = match &*shared.conn.lock().unwrap() {
                        Some(c) => !c.is_alive() || c.stalled_for().is_some_and(|d| d > STALL_LIMIT),
                        None => true,
                    };
                    if broken {
                        *shared.conn.lock().unwrap() = None;
                        let target = params.target_app.read().unwrap().clone();
                        let want = (!target.is_empty()).then_some(target.as_str());
                        if let Ok(c) = Connection::connect(want, &session) {
                            if target.is_empty() {
                                *params.target_app.write().unwrap() = c.app().app_id.clone();
                            }
                            nice_log!("Universal Bridge: attached to {}", c.app().display_name);
                            *shared.conn.lock().unwrap() = Some(c);
                            shared.conn_gen.fetch_add(1, Ordering::AcqRel);
                        }
                    }
                    let mut slept = Duration::ZERO;
                    while slept < RECONNECT_EVERY && !shared.stop.load(Ordering::Acquire) {
                        std::thread::sleep(Duration::from_millis(20));
                        slept += Duration::from_millis(20);
                    }
                }
            })
            .ok();
        self.manager = handle;
    }
}

impl Drop for UniversalBridge {
    fn drop(&mut self) {
        self.stop_manager();
    }
}

fn midi_len(status: u8) -> u8 {
    match status & 0xF0 {
        0xC0 | 0xD0 => 2,
        _ => 3,
    }
}

fn transport_at(t: &Transport, offset: usize, sr: f32, offline: bool) -> TransportInfo {
    use transport_flags as f;
    let secs = offset as f64 / sr as f64;
    let mut out = TransportInfo::default();
    if t.playing {
        out.flags |= f::PLAYING;
    }
    if t.recording {
        out.flags |= f::RECORDING;
    }
    if offline {
        out.flags |= f::OFFLINE;
    }
    if let Some(tempo) = t.tempo {
        out.flags |= f::HAS_TEMPO;
        out.tempo = tempo;
    }
    let beats_per_sec = t.tempo.unwrap_or(120.0) / 60.0;
    let advance = if t.playing { secs } else { 0.0 };
    if let Some(b) = t.pos_beats() {
        out.flags |= f::HAS_BEATS;
        out.pos_beats = b + advance * beats_per_sec;
    }
    if let Some(s) = t.pos_samples() {
        out.flags |= f::HAS_SAMPLES;
        out.pos_samples = s + if t.playing { offset as i64 } else { 0 };
    }
    if let Some(s) = t.pos_seconds() {
        out.flags |= f::HAS_SECONDS;
        out.pos_seconds = s + advance;
    }
    if let (Some(n), Some(d)) = (t.time_sig_numerator, t.time_sig_denominator) {
        out.flags |= f::HAS_TIME_SIG;
        out.time_sig_num = n.max(1) as u32;
        out.time_sig_den = d.max(1) as u32;
    }
    if let Some(b) = t.bar_start_pos_beats() {
        out.flags |= f::HAS_BAR;
        out.bar_start_beats = b;
    }
    if let Some((a, b)) = t.loop_range_beats() {
        out.flags |= f::HAS_LOOP;
        out.loop_start_beats = a;
        out.loop_end_beats = b;
    }
    out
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

impl Plugin for UniversalBridge {
    const NAME: &'static str = "Universal Bridge";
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
        AudioIOLayout {
            main_input_channels: Some(STEREO),
            main_output_channels: Some(STEREO),
            names: PortNames {
                layout: Some("Stereo In/Out"),
                ..PortNames::const_default()
            },
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type Editor = ();
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn activate(
        &mut self,
        layout: &AudioIOLayout,
        cfg: &BufferConfig,
        _ctx: &mut impl ActivateContext<Self>,
    ) -> bool {
        let outputs = layout.main_output_channels.map_or(0, NonZeroU32::get)
            + layout.aux_output_ports.iter().map(|p| p.get()).sum::<u32>();
        self.num_inputs = (layout.main_input_channels.map_or(0, NonZeroU32::get) as usize).min(MAX_INPUTS);
        self.sample_rate = cfg.sample_rate;
        self.offline = cfg.process_mode == ProcessMode::Offline;
        let session = SessionInfo {
            sample_rate: cfg.sample_rate as f64,
            max_frames: cfg.max_buffer_size.min(MAX_FRAMES as u32),
            num_inputs: self.num_inputs as u32,
            num_outputs: outputs,
            offline: self.offline,
        };
        // new session parameters: detach and attach again
        self.stop_manager();
        self.start_manager(session);
        true
    }

    fn deactivate(&mut self) {
        self.stop_manager();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let frames = buffer.samples();
        self.events.clear();
        while let Some(ev) = context.next_event() {
            if let Some(nice_plug::midi::MidiResult::Basic(b)) = ev.as_midi() {
                if self.events.len() < MAX_EVENTS {
                    self.events.push(MidiEvent { frame: ev.timing(), len: midi_len(b[0]), data: b });
                }
            }
        }

        let Ok(mut guard) = self.shared.conn.try_lock() else {
            for_each_output(buffer, aux, |_, ch| ch.fill(0.0));
            return ProcessStatus::KeepAlive;
        };
        let Some(conn) = guard.as_mut() else {
            for_each_output(buffer, aux, |_, ch| ch.fill(0.0));
            return ProcessStatus::KeepAlive;
        };

        let gen = self.shared.conn_gen.load(Ordering::Acquire);
        if gen != self.seen_gen {
            // new app session: send the parameters the user has moved
            self.seen_gen = gen;
            self.sent_params = [PARAM_DEFAULT; MAX_PARAMS];
        }
        let params: [f32; MAX_PARAMS] = std::array::from_fn(|i| self.params.macros[i].value.value());
        let mut changed = 0u32;
        for i in 0..MAX_PARAMS {
            if params[i] != self.sent_params[i] {
                changed |= 1 << i;
            }
        }

        let macro_channel = self.params.macro_channel.value().clamp(0, 16) as u32;
        let sr = self.sample_rate;
        let transport = context.transport();
        let n_in = self.num_inputs.min(buffer.channels());
        let n_out = buffer.channels() + aux.outputs.iter().map(|b| b.channels()).sum::<usize>();
        let mut start = 0;
        while start < frames {
            let len = (frames - start).min(MAX_FRAMES);
            let end = start + len;
            let timeout = if self.offline {
                OFFLINE_TIMEOUT
            } else {
                Duration::from_secs_f64(len as f64 / sr as f64).max(Duration::from_millis(2))
            };
            let tinfo = transport_at(transport, start, sr, self.offline);
            let events = &self.events;
            let inputs = buffer.as_slice_immutable();
            let outcome = conn.process(
                |r| {
                    r.frames = len as u32;
                    r.num_inputs = n_in as u32;
                    r.num_outputs = n_out as u32;
                    r.sample_rate = sr as f64;
                    r.transport = tinfo;
                    r.params = params;
                    r.params_changed = if start == 0 { changed } else { 0 };
                    r.param_channel = macro_channel;
                    for c in 0..n_in {
                        r.inputs[c][..len].copy_from_slice(&inputs[c][start..end]);
                    }
                    let mut n = 0;
                    for e in events.iter().filter(|e| (e.frame as usize) >= start && (e.frame as usize) < end) {
                        r.events[n] = MidiEvent { frame: e.frame - start as u32, ..*e };
                        n += 1;
                    }
                    r.num_events = n as u32;
                },
                timeout,
            );
            if start == 0 && !matches!(outcome, Outcome::Stalled) {
                self.sent_params = params; // the app has (or will process) this request
            }
            match outcome {
                Outcome::Done(resp) => {
                    let got = resp.num_outputs as usize;
                    for_each_output(buffer, aux, |c, ch| {
                        if c < got {
                            ch[start..end].copy_from_slice(&resp.outputs[c][..len]);
                        } else {
                            ch[start..end].fill(0.0);
                        }
                    });
                }
                Outcome::NotReady | Outcome::Timeout | Outcome::Stalled => {
                    for_each_output(buffer, aux, |_, ch| ch[start..end].fill(0.0));
                }
            }
            start = end;
        }
        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for UniversalBridge {
    const CLAP_ID: &'static str = "com.sycore.universal-bridge";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Plays a standalone app inside the DAW: MIDI and transport in, audio out, zero added latency");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Stereo];
}

impl Vst3Plugin for UniversalBridge {
    const VST3_CLASS_ID: [u8; 16] = *b"SYCOREUniBridge1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}

nice_export_clap!(UniversalBridge);
nice_export_vst3!(UniversalBridge);
