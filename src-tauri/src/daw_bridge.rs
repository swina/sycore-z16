//! Universal Bridge app side: the Universal Bridge VST3/CLAP plugin in a DAW drives this engine.
//!
//! While a plugin is attached the own audio device is closed and every block is rendered on the
//! DAW's clock: host MIDI goes through the same [`MidiParser`] as the hardware input (sample
//! accurate: the block is split at every event), the host tempo sets the BPM and the transport
//! sends MIDI Clock / Start / Stop to the sequencers.

use crate::audio_engine::{AudioCommand, AudioEngine, ALL_PARTS};
use crate::midi_router::MidiParser;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use ubridge_ipc::{Block, BridgeHandler, SessionInfo};
use z16_core::host::{HostBlock, HostClock, HostRenderer};

pub const APP_ID: &str = "sycore-z16";
pub const DISPLAY_NAME: &str = "SY.CORE Z-16";
/// 8 stereo buses, as on a multi-channel audio device.
pub const NUM_OUTPUTS: u32 = 16;

pub struct Z16Bridge {
    engine: Arc<AudioEngine>,
    parser: MidiParser,
    renderer: Option<HostRenderer>,
    clock: HostClock,
    /// Last 7-bit value of each plugin macro logged in the MIDI Monitor (255 = none yet).
    logged_params: [u8; z16_core::modulation_matrix::NUM_MACROS],
}

impl Z16Bridge {
    pub fn new(engine: Arc<AudioEngine>, parser: MidiParser) -> Self {
        Self { engine, parser, renderer: None, clock: HostClock::default(), logged_params: [255; z16_core::modulation_matrix::NUM_MACROS] }
    }

    fn send(&self, cmd: AudioCommand) {
        self.engine.send(cmd);
    }
}

impl BridgeHandler for Z16Bridge {
    fn attach(&mut self, s: &SessionInfo) -> bool {
        let channels = (s.num_outputs as usize).clamp(1, NUM_OUTPUTS as usize);
        self.renderer = Some(self.engine.bridge_attach(s.sample_rate as u32, channels, s.max_frames as usize));
        self.clock = HostClock::default();
        self.engine.telemetry.push_midi_log(
            0,
            "SYS",
            "--".to_string(),
            format!("Universal Bridge: DAW attached ({} CH @ {} Hz), hardware MIDI IN paused", channels, s.sample_rate),
        );
        true
    }

    fn detach(&mut self) {
        self.clock.stop(&self.engine);
        self.renderer = None; // the bridge engine goes before the device engine comes back
        self.engine.bridge_detach();
        self.engine
            .telemetry
            .push_midi_log(0, "SYS", "--".to_string(), "Universal Bridge: DAW detached, hardware MIDI IN active".to_string());
    }

    fn process(&mut self, b: &mut Block<'_>) {
        let Some(mut renderer) = self.renderer.take() else { return };
        let t = *b.transport;

        // plugin parameters A..P = macros MIDI A..P, on the parts of the plugin's "Macro CH"
        // (All = every part, like the knobs in the UI; CH n = the parts MIDI channel n reaches)
        let parts = match b.param_channel {
            0 => ALL_PARTS,
            ch => self.engine.telemetry.midi_in_parts[(ch as usize - 1).min(15)].load(Ordering::Relaxed),
        };
        let mut changed = b.params_changed;
        while changed != 0 {
            let i = changed.trailing_zeros() as usize;
            changed &= changed - 1;
            if i < z16_core::modulation_matrix::NUM_MACROS {
                let v = b.params[i].clamp(0.0, 1.0);
                self.send(AudioCommand::SetMacroValue { index: i, value: v, channels: parts });
                let v7 = (v * 127.0).round() as u8;
                let tel = &self.engine.telemetry;
                if tel.midi_monitor_on.load(Ordering::Relaxed) && self.logged_params[i] != v7 {
                    self.logged_params[i] = v7;
                    let target = if b.param_channel == 0 { "all CH".to_string() } else { format!("CH {}", b.param_channel) };
                    tel.push_midi_log(
                        b.param_channel as u8,
                        "DAW",
                        "--".to_string(),
                        format!("Plugin Macro {} = {} -> MIDI {} ({})", (b'A' + i as u8) as char, v7, (b'A' + i as u8) as char, target),
                    );
                }
            }
        }

        let block = HostBlock {
            frames: b.frames,
            sample_rate: b.sample_rate,
            playing: t.playing(),
            tempo: t.tempo(),
            pos_beats: t.pos_beats(),
        };
        let events = b.events;
        let stride = renderer.channels();
        let ch_out = stride.min(b.num_outputs());
        self.clock.process(
            &self.engine,
            &mut self.parser,
            &mut renderer,
            &block,
            events.len(),
            |i| (events[i].frame as usize, events[i].bytes()),
            |range, data| {
                for c in 0..ch_out {
                    for (i, o) in b.output(c)[range.clone()].iter_mut().enumerate() {
                        *o = data[i * stride + c];
                    }
                }
            },
        );
        self.renderer = Some(renderer);
    }
}
