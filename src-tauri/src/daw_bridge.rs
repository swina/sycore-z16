//! Universal Bridge app side: the Universal Bridge VST3/CLAP plugin in a DAW drives this engine.
//!
//! While a plugin is attached the own audio device is closed and every block is rendered on the
//! DAW's clock: host MIDI goes through the same [`MidiParser`] as the hardware input (sample
//! accurate: the block is split at every event), the host tempo sets the BPM and the transport
//! sends MIDI Clock / Start / Stop to the sequencers.

use crate::audio_engine::{AudioCommand, AudioEngine, BridgeRenderer, ALL_PARTS};
use crate::midi_router::MidiParser;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use ubridge_ipc::{Block, BridgeHandler, SessionInfo};

pub const APP_ID: &str = "sycore-z16";
pub const DISPLAY_NAME: &str = "SY.CORE Z-16";
/// 8 stereo buses, as on a multi-channel audio device.
pub const NUM_OUTPUTS: u32 = 16;

pub struct Z16Bridge {
    engine: Arc<AudioEngine>,
    parser: MidiParser,
    renderer: Option<BridgeRenderer>,
    last_tempo: f64,
    playing: bool,
    /// Index of the last MIDI Clock pulse sent (24 per quarter note).
    last_tick: i64,
    /// Last 7-bit value of each plugin macro logged in the MIDI Monitor (255 = none yet).
    logged_params: [u8; z16_core::modulation_matrix::NUM_MACROS],
}

impl Z16Bridge {
    pub fn new(engine: Arc<AudioEngine>, parser: MidiParser) -> Self {
        Self { engine, parser, renderer: None, last_tempo: 0.0, playing: false, last_tick: i64::MIN, logged_params: [255; z16_core::modulation_matrix::NUM_MACROS] }
    }

    fn send(&self, cmd: AudioCommand) {
        self.engine.send(cmd);
    }
}

/// Frame of the next MIDI Clock pulse after `last_tick`, if it falls inside the block.
fn next_tick(pos_beats: f64, tempo: f64, sr: f64, last_tick: i64, frames: usize) -> Option<(i64, usize)> {
    let k = ((pos_beats * 24.0).ceil() as i64).max(last_tick.saturating_add(1));
    let beats_ahead = k as f64 / 24.0 - pos_beats;
    let frame = (beats_ahead * 60.0 / tempo * sr).round().max(0.0) as usize;
    (frame < frames).then_some((k, frame))
}

impl BridgeHandler for Z16Bridge {
    fn attach(&mut self, s: &SessionInfo) -> bool {
        let channels = (s.num_outputs as usize).clamp(1, NUM_OUTPUTS as usize);
        self.renderer = Some(self.engine.bridge_attach(s.sample_rate as u32, channels, s.max_frames as usize));
        self.last_tempo = 0.0;
        self.playing = false;
        self.last_tick = i64::MIN;
        self.engine.telemetry.push_midi_log(
            0,
            "SYS",
            "--".to_string(),
            format!("Universal Bridge: DAW attached ({} CH @ {} Hz), hardware MIDI IN paused", channels, s.sample_rate),
        );
        true
    }

    fn detach(&mut self) {
        if self.playing {
            self.send(AudioCommand::SeqTransport { play: false });
            self.playing = false;
        }
        self.renderer = None; // the bridge engine goes before the device engine comes back
        self.engine.bridge_detach();
        self.engine
            .telemetry
            .push_midi_log(0, "SYS", "--".to_string(), "Universal Bridge: DAW detached, hardware MIDI IN active".to_string());
    }

    fn process(&mut self, b: &mut Block<'_>) {
        let Some(mut renderer) = self.renderer.take() else { return };
        let t = *b.transport;
        let sr = b.sample_rate;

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

        if let Some(tempo) = t.tempo() {
            if (tempo - self.last_tempo).abs() > 0.005 {
                self.last_tempo = tempo;
                self.send(AudioCommand::SetBpm(tempo as f32));
            }
        }
        let playing = t.playing();
        if playing && !self.playing {
            self.send(AudioCommand::ClockReset);
            self.send(AudioCommand::SeqTransport { play: true });
            self.last_tick = i64::MIN;
        } else if !playing && self.playing {
            self.send(AudioCommand::SeqTransport { play: false });
        }
        self.playing = playing;

        // MIDI Clock from the host position: only while playing with a known tempo and position
        let clock = match (playing, t.tempo(), t.pos_beats()) {
            (true, Some(tempo), Some(pos)) if tempo > 1.0 => Some((tempo, pos)),
            _ => None,
        };
        if let Some((_, pos)) = clock {
            // loop / locate backwards: pulses start again from the new position
            if ((pos * 24.0).floor() as i64).saturating_add(1) < self.last_tick {
                self.last_tick = i64::MIN;
            }
        }

        let frames = b.frames;
        let ch_out = renderer.channels().min(b.num_outputs());
        let mut cursor = 0usize;
        let mut ev = 0usize;
        loop {
            let next_ev = b.events.get(ev).map_or(frames, |e| (e.frame as usize).min(frames));
            let tick = clock.and_then(|(tempo, pos)| next_tick(pos, tempo, sr, self.last_tick, frames));
            let next = next_ev.min(tick.map_or(frames, |(_, f)| f)).max(cursor);
            if next > cursor {
                let len = next - cursor;
                let stride = renderer.channels();
                let data = renderer.render(len);
                for c in 0..ch_out {
                    let out = &mut b.output(c)[cursor..next];
                    for (i, o) in out.iter_mut().enumerate() {
                        *o = data[i * stride + c];
                    }
                }
                cursor = next;
            }
            if cursor >= frames {
                break;
            }
            while ev < b.events.len() && (b.events[ev].frame as usize) <= cursor {
                self.parser.handle(b.events[ev].bytes());
                ev += 1;
            }
            if let Some((k, f)) = tick {
                if f <= cursor {
                    self.last_tick = k;
                    self.send(AudioCommand::ClockTick);
                }
            }
        }
        // events stamped past the end (bad host data) still count
        for e in &b.events[ev..] {
            self.parser.handle(e.bytes());
        }
        self.renderer = Some(renderer);
    }
}

#[cfg(test)]
mod tests {
    use super::next_tick;

    #[test]
    fn clock_pulses_land_on_24ths_of_a_beat() {
        // 120 BPM @ 48 kHz: one pulse every 1000 frames
        let (k, f) = next_tick(0.0, 120.0, 48000.0, i64::MIN, 512).unwrap();
        assert_eq!((k, f), (0, 0));
        assert!(next_tick(0.0, 120.0, 48000.0, 0, 512).is_none());
        let (k, f) = next_tick(0.0, 120.0, 48000.0, 0, 2048).unwrap();
        assert_eq!((k, f), (1, 1000));
        // mid-pulse position: the next pulse is the next 24th
        let (k, f) = next_tick(1.0 / 48.0, 120.0, 48000.0, 0, 2048).unwrap();
        assert_eq!((k, f), (1, 500));
    }
}
