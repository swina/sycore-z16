use crate::session::Control;
use crate::audio_engine::{AudioCommand, SharedTelemetry};
use crate::drum_machine::DL_SEQ_STEP;
use crate::keyboard_split::MAX_SPLITS;
use crate::modulation_matrix::NUM_MACROS;
use crate::sequencer::{SeqTrigger, SeqTriggerKind};
use crossbeam_channel::Sender;
/// Pushes a MIDI Monitor entry only when the monitor is on; the arguments
/// (format! calls included) are not evaluated otherwise.
macro_rules! mlog {
    ($on:expr, $t:expr, $($arg:expr),+ $(,)?) => {
        if $on {
            $t.push_midi_log($($arg),+);
        }
    };
}

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

fn format_midi_hex(msg: &[u8]) -> String {
    msg.iter()
        .take(8)
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(" ")
}

fn midi_note_label(note: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let oct = (note as i32 / 12) - 1;
    format!("{}{}", NAMES[(note % 12) as usize], oct)
}

/// In a step recording, not a note: the pedal, or the control learned for it, was pressed. With no key
/// down it is a rest; with keys down their step is one longer.
pub const SEQ_REC_STEP: u8 = 255;

/// Notes that a step recording can hold at once.
const REC_HELD: usize = 32;

/// Turns raw MIDI 1.0 messages into engine commands (notes, CCs, macros, learn, sequencer
/// triggers, clock, program change). Shared by the hardware MIDI input and the DAW bridge.
pub struct MidiParser {
    cmd_tx: Sender<AudioCommand>,
    pc_tx: Sender<Control>,
    telemetry: Arc<SharedTelemetry>,
    /// MIDI Clock 24-PPQN BPM estimator
    last_clock: Option<Instant>,
    smoothed_bpm: f32,
    clock_ticks: u32,
    bank_msb: [u8; 16],
    bank_lsb: [u8; 16],
    /// last CC trigger level per part (a sequencer toggles on the rising edge, >= 64)
    seq_cc_hi: [bool; 16],
    /// last level of each KEYBOARD SPLIT LATCH CC (LATCH toggles on the rising edge, >= 64)
    split_cc_hi: [bool; MAX_SPLITS],
    /// last level of each CC per MIDI channel (bit = CC, >= 64), for the learned drum / SEQ ARM CCs
    learn_cc_hi: [u128; 16],
    /// Which input this is (`DmLearn::port`), 0 = a DAW
    port: u32,
    role: PortRole,
    /// Notes held per MIDI channel, to release them if the input goes away
    held: [u128; 16],
    /// Notes held that went to a step recording: MIDI channel, note, part
    rec_held: Vec<(usize, u8, usize)>,
    /// The pedal is down in a step recording
    rec_pedal: bool,
    hands: Hands,
}

/// The MIDI channel of who plays the keyboard, by convention
const KEYS: usize = 0;

/// Where what is held on the keys has begun: the part they play may change meanwhile.
struct Hands {
    /// Parts of each note
    notes: [u16; 128],
    /// Parts where bend, modulation, pressure and pedal are not at rest
    moved: [u16; 4],
}

const BEND: usize = 0;
const WHEEL: usize = 1;
const PRESSURE: usize = 2;
const PEDAL: usize = 3;

impl Hands {
    /// The parts that get this value: back at rest, also those where it was moved.
    fn moves(&mut self, what: usize, channel: usize, parts: u16, at_rest: bool) -> u16 {
        if channel != KEYS {
            return parts;
        }
        if at_rest {
            return parts | std::mem::take(&mut self.moved[what]);
        }
        self.moved[what] |= parts;
        parts
    }

    fn note_on(&mut self, channel: usize, note: u8, parts: u16) {
        if channel == KEYS {
            self.notes[note as usize & 127] |= parts;
        }
    }

    fn note_off(&mut self, channel: usize, note: u8, parts: u16) -> u16 {
        let begun = if channel == KEYS { std::mem::take(&mut self.notes[note as usize & 127]) } else { 0 };
        if begun != 0 { begun } else { parts }
    }
}

/// The parts that the keys play: the one shown with those layered on it, if so it is wanted.
fn shown_parts(t: &SharedTelemetry) -> Option<u16> {
    let rack = &t.rack;
    if !rack.keys.load(Ordering::Relaxed) || rack.performance.load(Ordering::Relaxed) {
        return None;
    }
    let shown = 1u16 << rack.part();
    Some(t.midi_in_parts.iter().map(|m| m.load(Ordering::Relaxed)).find(|m| m & shown != 0).unwrap_or(shown))
}

/// What an input is used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortRole {
    /// Notes, pitch bend, pedals, Program Change... false: only learned controls and macros
    pub plays: bool,
    /// MIDI Clock is followed
    pub clock: bool,
    /// Start / Continue / Stop too, of the input that gives the clock
    pub transport: bool,
}

impl MidiParser {
    pub fn new(
        cmd_tx: Sender<AudioCommand>,
        pc_tx: Sender<Control>,
        telemetry: Arc<SharedTelemetry>,
    ) -> Self {
        Self {
            cmd_tx,
            pc_tx,
            telemetry,
            last_clock: None,
            smoothed_bpm: 120.0,
            clock_ticks: 0,
            bank_msb: [0; 16],
            bank_lsb: [0; 16],
            seq_cc_hi: [false; 16],
            split_cc_hi: [false; MAX_SPLITS],
            learn_cc_hi: [0; 16],
            port: 0,
            role: PortRole { plays: true, clock: true, transport: true },
            held: [0; 16],
            rec_held: Vec::with_capacity(REC_HELD),
            rec_pedal: false,
            hands: Hands { notes: [0; 128], moved: [0; 4] },
        }
    }

    pub fn set_port(&mut self, port: u32, role: PortRole) {
        (self.port, self.role) = (port, role);
    }

    /// Note offs for what is held (the input is about to close).
    pub fn release_held(&mut self) {
        for ch in 0..16u8 {
            let mut notes = std::mem::take(&mut self.held[ch as usize]);
            while notes != 0 {
                let n = notes.trailing_zeros() as u8;
                notes &= notes - 1;
                self.handle(&[0x80 | ch, n, 0]);
            }
        }
    }

    /// A DAW drives the engine through the Universal Bridge: hardware MIDI IN is ignored.
    pub fn hardware_muted(&self) -> bool {
        self.telemetry.midi_in_muted.load(Ordering::Relaxed)
    }

    /// A learned control, or one is being learned: MIDI Learn comes before the profile of a keyboard. Not
    /// the MIDI A-P, whose controllers are there without asking.
    pub fn learned(&self, msg: &[u8]) -> bool {
        let t = &self.telemetry;
        let &[status, number, _] = msg else { return false };
        let (note, channel) = (matches!(status & 0xF0, 0x80 | 0x90), status & 0x0F);
        if !note && status & 0xF0 != 0xB0 {
            return false;
        }
        let armed = [&t.dm_learn_armed, &t.seq_learn_armed, &t.split_learn_armed, &t.learn_armed_macro].iter().any(|a| a.load(Ordering::Relaxed) >= 0);
        if armed || t.seq_density_learn.load(Ordering::Relaxed) {
            return true;
        }
        let kind = if note { SeqTriggerKind::Note } else { SeqTriggerKind::Cc };
        seq_trigger_mask(t, kind, number, channel as usize) != 0
            || (!note && (t.seq_density_cc.load(Ordering::Relaxed) == number || t.split_ccs.iter().any(|c| c.load(Ordering::Relaxed) == number)))
            || learned_action(t, !note as u8, number, channel, self.port).is_some()
    }

    pub fn handle(&mut self, msg: &[u8]) {
        let Self { cmd_tx, pc_tx, telemetry, last_clock, smoothed_bpm, clock_ticks, bank_msb, bank_lsb, seq_cc_hi, split_cc_hi, learn_cc_hi, port, role, held, rec_held, rec_pedal, hands } = self;
        if msg.is_empty() {
            return;
        }
        let status = msg[0];
        if !role.clock && matches!(status, 0xF8 | 0xFA..=0xFC) {
            return; // another input gives the clock
        }

        // Real-time MIDI Clock (`0xF8`) for LFO tempo sync (kept out of log spam)
        if status == 0xF8 {
            let _ = cmd_tx.try_send(AudioCommand::ClockTick);
            let now = Instant::now();
            if let Some(prev) = *last_clock {
                let dt = now.duration_since(prev).as_secs_f32();
                if dt > 0.004 && dt < 0.15 {
                    let inst_bpm = (60.0 / (dt * 24.0)).clamp(30.0, 300.0);
                    *smoothed_bpm = *smoothed_bpm * 0.90 + inst_bpm * 0.10;
                    *clock_ticks = clock_ticks.wrapping_add(1);
                    if *clock_ticks % 6 == 0 {
                        let _ = cmd_tx.try_send(AudioCommand::SetBpm(*smoothed_bpm));
                    }
                }
            }
            *last_clock = Some(now);
            return;
        }

        // Ignore Active Sensing (0xFE) heartbeat spam
        if status == 0xFE {
            return;
        }

        // Monitor off: no hex/label formatting and no log queueing on the MIDI thread
        let mon = telemetry.midi_monitor_on.load(Ordering::Relaxed);
        let raw_hex = if mon { format_midi_hex(msg) } else { String::new() };

        if status >= 0xF0 {
            // MIDI transport drives the sequencers in Transport mode
            match status {
                0xFA..=0xFC if !role.transport => {} // only the tempo is followed
                0xFA => {
                    // Start: count the clock from the downbeat, then start
                    let _ = cmd_tx.try_send(AudioCommand::ClockReset);
                    let _ = cmd_tx.try_send(AudioCommand::SeqTransport { play: true });
                }
                0xFB => {
                    let _ = cmd_tx.try_send(AudioCommand::SeqTransport { play: true });
                }
                0xFC => {
                    let _ = cmd_tx.try_send(AudioCommand::SeqTransport { play: false });
                }
                _ => {}
            }
            let label = match status {
                0xF0 => format!("SysEx ({} bytes)", msg.len()),
                0xFA => "Transport Start".to_string(),
                0xFB => "Transport Continue".to_string(),
                0xFC => "Transport Stop".to_string(),
                0xF2 => "Song Position Pointer".to_string(),
                0xF3 => "Song Select".to_string(),
                _ => format!("System 0x{:02X} ({} bytes)", status, msg.len()),
            };
            let label = if matches!(status, 0xFA..=0xFC) && !role.transport { format!("{label} (not followed)") } else { label };
            mlog!(mon, telemetry,0, "SYS", raw_hex, label);
            return;
        }

        let msg_type = status & 0xF0;
        let channel = (status & 0x0F) as usize;
        let ch_num = (channel + 1) as u8;
        // KEYBOARD SPLIT: the keyboard's channel plays through the splits (notes by range, the
        // other messages to every split's parts); other channels as usual
        let on_split = telemetry.split_in_ch.load(Ordering::Relaxed) as usize == channel + 1;
        // MIDI IN routing: every part listening to this MIDI channel plays (layers)
        let parts = if on_split {
            telemetry.split_union.load(Ordering::Relaxed)
        } else {
            // a DAW (port 0) says by itself which part plays
            let shown = if channel == KEYS && *port != 0 { shown_parts(telemetry) } else { None };
            shown.unwrap_or_else(|| telemetry.midi_in_parts[channel].load(Ordering::Relaxed))
        };
        each_part(parts, |p| telemetry.ch_activity[p].store(10000, Ordering::Relaxed));

        if role.plays && msg.len() >= 3 && matches!(msg_type, 0x80 | 0x90) {
            let (note, vel) = (msg[1] & 0x7F, if msg_type == 0x90 { msg[2] & 0x7F } else { 0 });
            // a pad for the rests, also on the channel that is recorded
            let step = telemetry.dm_learn_armed.load(Ordering::Relaxed) == DL_SEQ_STEP as i32 || learned_action(telemetry, 0, note, channel as u8, *port) == Some(DL_SEQ_STEP);
            if !step && seq_record(telemetry, cmd_tx, rec_held, channel, note, vel) {
                mlog!(mon, telemetry, ch_num, "SEQ REC", raw_hex, format!("{} (#{:03}) Vel {} -> step recording", midi_note_label(note), note, vel));
                return;
            }
        }

        // DRUM MACHINE / SEQ ARM MIDI Learn and learned controls (consume the message)
        if drum_learn_handle(&telemetry, &cmd_tx, &pc_tx, msg_type, channel, parts, &mut learn_cc_hi[channel], msg, mon, &raw_hex, *port) {
            return;
        }

        // the sustain pedal of a step recording; let go, it goes on: it may have been down from before
        if role.plays && msg_type == 0xB0 && msg.len() >= 3 && msg[1] == 64 {
            let down = msg[2] >= 64;
            let was = std::mem::replace(rec_pedal, down);
            let rec = telemetry.seq_rec.load(Ordering::Relaxed);
            let from = (rec >> 8) as usize;
            if down && rec != 0 && (from == 16 || from == channel) {
                if !was {
                    let _ = telemetry.seq_rec_notes.0.try_send((SEQ_REC_STEP, 1));
                    mlog!(mon, telemetry, ch_num, "SEQ REC", raw_hex, "Pedal -> rest, or longer note".to_string());
                }
                return;
            }
        }

        // the notes held on this input
        if msg.len() >= 3 && matches!(msg_type, 0x80 | 0x90) {
            let bit = 1u128 << (msg[1] & 0x7F);
            if msg_type == 0x90 && msg[2] > 0 { held[channel] |= bit } else { held[channel] &= !bit }
        }
        if !role.plays && !matches!(msg_type, 0x80 | 0x90 | 0xB0) {
            return;
        }

        match msg_type {
            0x90 if msg.len() >= 3 => {
                let note = msg[1] & 0x7F;
                let vel = msg[2] & 0x7F;
                if seq_try_learn(&telemetry, SeqTriggerKind::Note, note, channel) {
                    return;
                }
                let mask = seq_trigger_mask(&telemetry, SeqTriggerKind::Note, note, channel);
                if mask != 0 {
                    // the trigger note starts / stops the sequencers; it doesn't play
                    if vel > 0 {
                        seq_toggle_mask(&cmd_tx, mask);
                        mlog!(mon, telemetry, ch_num, "SEQ", raw_hex, format!("{} (#{:03}) -> sequencer start/stop", midi_note_label(note), note));
                    }
                    return;
                }
                if !role.plays {
                    return;
                }
                if on_split {
                    let _ = cmd_tx.try_send(if vel > 0 {
                        AudioCommand::SplitNoteOn { note, velocity: vel }
                    } else {
                        AudioCommand::SplitNoteOff { note }
                    });
                    mlog!(mon, telemetry, ch_num, if vel > 0 { "NOTE ON" } else { "NOTE OFF" }, raw_hex,
                        format!("{} (#{:03}) Vel {} -> KEYBOARD SPLIT", midi_note_label(note), note, vel));
                    return;
                }
                if vel > 0 {
                    hands.note_on(channel, note, parts);
                    each_part(parts, |p| {
                        let _ = cmd_tx.try_send(AudioCommand::NoteOn {
                            channel: p,
                            note,
                            velocity: vel,
                        });
                    });
                    mlog!(mon, telemetry,
                        ch_num,
                        "NOTE ON",
                        raw_hex,
                        format!("{} (#{:03}) Vel {}", midi_note_label(note), note, vel),
                    );
                } else {
                    each_part(hands.note_off(channel, note, parts), |p| {
                        let _ = cmd_tx.try_send(AudioCommand::NoteOff { channel: p, note });
                    });
                    mlog!(mon, telemetry,
                        ch_num,
                        "NOTE OFF",
                        raw_hex,
                        format!("{} (#{:03}) Vel 0", midi_note_label(note), note),
                    );
                }
            }
            0x80 if msg.len() >= 3 => {
                let note = msg[1] & 0x7F;
                if seq_trigger_mask(&telemetry, SeqTriggerKind::Note, note, channel) != 0 || !role.plays {
                    return;
                }
                if on_split {
                    let _ = cmd_tx.try_send(AudioCommand::SplitNoteOff { note });
                    mlog!(mon, telemetry, ch_num, "NOTE OFF", raw_hex,
                        format!("{} (#{:03}) -> KEYBOARD SPLIT", midi_note_label(note), note));
                    return;
                }
                each_part(hands.note_off(channel, note, parts), |p| {
                        let _ = cmd_tx.try_send(AudioCommand::NoteOff { channel: p, note });
                    });
                mlog!(mon, telemetry,
                    ch_num,
                    "NOTE OFF",
                    raw_hex,
                    format!("{} (#{:03})", midi_note_label(note), note),
                );
            }
            0xA0 if msg.len() >= 3 => {
                let note = msg[1] & 0x7F;
                let val = msg[2] & 0x7F;
                mlog!(mon, telemetry,
                    ch_num,
                    "POLY AT",
                    raw_hex,
                    format!("{} Pressure {}", midi_note_label(note), val),
                );
            }
            0xE0 if msg.len() >= 3 => {
                let lsb = (msg[1] & 0x7F) as i32;
                let msb = (msg[2] & 0x7F) as i32;
                let raw14 = (msb << 7) | lsb;
                let norm = ((raw14 - 8192) as f32) / 8192.0;
                each_part(hands.moves(BEND, channel, parts, raw14 == 8192), |p| {
                    let _ = cmd_tx.try_send(AudioCommand::PitchBend { channel: p, value: norm });
                });
                mlog!(mon, telemetry,
                    ch_num,
                    "PB",
                    raw_hex,
                    format!("Pitch Bend {:+} ({:+.0}%)", raw14 - 8192, norm * 100.0),
                );
            }
            0xD0 if msg.len() >= 2 => {
                let val = msg[1] & 0x7F;
                let pressure = (val as f32) / 127.0;
                each_part(hands.moves(PRESSURE, channel, parts, val == 0), |p| {
                    let _ = cmd_tx.try_send(AudioCommand::Aftertouch { channel: p, value: pressure });
                });
                mlog!(mon, telemetry,
                    ch_num,
                    "AT",
                    raw_hex,
                    format!("Channel Pressure {}", val),
                );
            }
            0xC0 if msg.len() >= 2 => {
                // Per-channel Program Change -> dispatched asynchronously to BankManager worker
                let pc = msg[1] & 0x7F;
                let msb = bank_msb[channel] as u16;
                let lsb = bank_lsb[channel] as u16;
                let bank_sel = if msb > 0 && lsb == 0 {
                    msb
                } else if msb == 0 {
                    lsb
                } else {
                    (msb << 7) | lsb
                };
                mlog!(mon, telemetry,
                    ch_num,
                    "PC",
                    raw_hex,
                    format!(
                        "Program Change {:03} (MSB {} / LSB {} -> Bank {})",
                        pc, msb, lsb, bank_sel
                    ),
                );
                // each listening part (layer parts can untick PC in the MIXER)
                each_part(parts, |p| {
                    let _ = pc_tx.try_send(Control::ProgramChange { channel: p, bank_sel, pc });
                });
            }
            0xB0 if msg.len() >= 3 => {
                let cc = msg[1] & 0x7F;
                let val_u7 = msg[2] & 0x7F;
                let norm = (val_u7 as f32) / 127.0;

                // Track MIDI Bank Select MSB (CC#0) & LSB (CC#32)
                if cc == 0 {
                    bank_msb[channel] = val_u7;
                    mlog!(mon, telemetry,
                        ch_num,
                        "BANK",
                        raw_hex.clone(),
                        format!("Bank Select MSB (CC#00) = {}", val_u7),
                    );
                } else if cc == 32 {
                    bank_lsb[channel] = val_u7;
                    mlog!(mon, telemetry,
                        ch_num,
                        "BANK",
                        raw_hex.clone(),
                        format!("Bank Select LSB (CC#32) = {}", val_u7),
                    );
                }

                // KEYBOARD SPLIT LATCH: MIDI Learn of a split's CC, then the CC toggles its LATCH
                let armed = telemetry.split_learn_armed.swap(-1, Ordering::Relaxed);
                if (0..MAX_SPLITS as i32).contains(&armed) && cc != 0 && cc != 32 && cc < 120 {
                    telemetry.split_ccs[armed as usize].store(cc, Ordering::Relaxed);
                    split_cc_hi[armed as usize] = val_u7 >= 64;
                    telemetry.push_midi_log(ch_num, "LEARN", String::new(), format!("SPLIT {} LATCH learned -> CC#{:02}", armed + 1, cc));
                    return;
                } else if armed >= 0 {
                    telemetry.split_learn_armed.store(armed, Ordering::Relaxed); // not learnable: stay armed
                }
                let mut split_hit = false;
                for i in 0..MAX_SPLITS {
                    if telemetry.split_ccs[i].load(Ordering::Relaxed) == cc {
                        split_hit = true;
                        let hi = val_u7 >= 64;
                        if hi && !split_cc_hi[i] {
                            let _ = cmd_tx.try_send(AudioCommand::SplitLatch { split: i, on: None });
                            mlog!(mon, telemetry, ch_num, "SPLIT", raw_hex.clone(), format!("CC#{:02} = {} -> SPLIT {} LATCH toggle", cc, val_u7, i + 1));
                        }
                        split_cc_hi[i] = hi;
                    }
                }
                if split_hit {
                    return;
                }

                // SEQ DENSITY: MIDI Learn of its CC, then the CC sets it (0..127 -> 0..100 %)
                if telemetry.seq_density_learn.swap(false, Ordering::Relaxed) {
                    telemetry.seq_density_cc.store(cc, Ordering::Relaxed);
                    telemetry.push_midi_log(ch_num, "LEARN", String::new(), format!("SEQ DENSITY learned -> CC#{:02}", cc));
                    return;
                }
                if telemetry.seq_density_cc.load(Ordering::Relaxed) == cc {
                    telemetry.seq_density.store((val_u7 as u32 * 1000) / 127, Ordering::Relaxed);
                    mlog!(mon, telemetry, ch_num, "SEQ", raw_hex, format!("CC#{:02} = {} -> SEQ DENSITY {}%", cc, val_u7, (val_u7 as u32 * 100) / 127));
                    return;
                }

                // Sequencer trigger: MIDI Learn first, then a learned CC starts / stops
                if seq_try_learn(&telemetry, SeqTriggerKind::Cc, cc, channel) {
                    return;
                }
                let mask = seq_trigger_mask(&telemetry, SeqTriggerKind::Cc, cc, channel);
                if mask != 0 {
                    let hi = val_u7 >= 64;
                    let mut rising = 0u16;
                    for c in 0..16 {
                        if mask & (1 << c) != 0 {
                            if hi && !seq_cc_hi[c] {
                                rising |= 1 << c;
                            }
                            seq_cc_hi[c] = hi;
                        }
                    }
                    if rising != 0 {
                        seq_toggle_mask(&cmd_tx, rising);
                    }
                    mlog!(mon, telemetry, ch_num, "SEQ", raw_hex, format!("CC#{:02} = {} -> sequencer{}", cc, val_u7, if rising != 0 { " start/stop" } else { "" }));
                    return;
                }

                // Check instant MIDI Learn for MIDI A..P macros first!
                let armed = telemetry.learn_armed_macro.load(Ordering::Relaxed);
                if (0..NUM_MACROS as i32).contains(&armed) && cc != 64 && cc < 120 {
                    let idx = armed as usize;
                    let letter = (b'A' + (idx as u8)) as char;
                    telemetry.macro_ccs[idx].store(cc, Ordering::Relaxed);
                    telemetry.learn_armed_macro.store(-1, Ordering::Relaxed);
                    let _ = cmd_tx.try_send(AudioCommand::SetMacroValue {
                        index: idx,
                        value: norm,
                        channels: parts,
                    });
                    telemetry.push_midi_log(
                        ch_num,
                        "LEARN",
                        format_midi_hex(msg),
                        format!("MIDI {} learned -> CC#{:02} (val {})", letter, cc, val_u7),
                    );
                    return;
                }

                // Standard channel CCs
                let mut cc_note = String::new();
                match cc {
                    _ if !role.plays => {}
                    1 => {
                        each_part(hands.moves(WHEEL, channel, parts, val_u7 == 0), |p| {
                            let _ = cmd_tx.try_send(AudioCommand::ModWheel { channel: p, value: norm });
                        });
                        cc_note = "ModWheel".to_string();
                    }
                    5 => {
                        each_part(parts, |p| {
                            let _ = cmd_tx.try_send(AudioCommand::PortamentoTime { channel: p, value: norm });
                        });
                        cc_note = format!("Portamento Time {:.0} ms", crate::voice_engine::slide_ms_from_pos(norm));
                    }
                    7 => {
                        each_part(parts, |p| {
                            let _ = cmd_tx.try_send(AudioCommand::ChannelVolume { channel: p, value: norm });
                        });
                        cc_note = format!("Volume {:.0}%", norm * 100.0);
                    }
                    65 => {
                        each_part(parts, |p| {
                            let _ = cmd_tx.try_send(AudioCommand::PortamentoSwitch { channel: p, on: val_u7 >= 64 });
                        });
                        cc_note = if val_u7 >= 64 { "Portamento ON" } else { "Portamento OFF" }.to_string();
                    }
                    64 => {
                        each_part(hands.moves(PEDAL, channel, parts, val_u7 < 64), |p| {
                            let _ = cmd_tx.try_send(AudioCommand::Sustain { channel: p, held: val_u7 >= 64 });
                        });
                        cc_note = if val_u7 >= 64 { "Sustain ON" } else { "Sustain OFF" }.to_string();
                    }
                    120 | 123 => {
                        each_part(parts, |p| {
                            let _ = cmd_tx.try_send(AudioCommand::AllNotesOff { channel: p });
                        });
                        cc_note = "All Notes/Sound Off".to_string();
                    }
                    _ => {}
                }

                // Route to any matching MIDI A..P macro controls
                let mut matched_macros = Vec::new();
                for m in 0..NUM_MACROS {
                    if telemetry.macro_ccs[m].load(Ordering::Relaxed) == cc {
                        let _ = cmd_tx.try_send(AudioCommand::SetMacroValue {
                            index: m,
                            value: norm,
                            channels: parts,
                        });
                        matched_macros.push(format!("MIDI {}", (b'A' + (m as u8)) as char));
                    }
                }

                if cc != 0 && cc != 32 {
                    let extra = if !matched_macros.is_empty() {
                        format!(" -> {}", matched_macros.join(", "))
                    } else if !cc_note.is_empty() {
                        format!(" ({})", cc_note)
                    } else {
                        String::new()
                    };
                    mlog!(mon, telemetry,
                        ch_num,
                        "CC",
                        raw_hex,
                        format!("CC#{:02} = {}{}", cc, val_u7, extra),
                    );
                }
            }
            _ => {
                mlog!(mon, telemetry,
                    ch_num,
                    "RAW",
                    raw_hex,
                    format!("Status 0x{:02X} ({} bytes)", status, msg.len()),
                );
            }
        }
    }
}

/// Calls `f` for every part set in `mask`.
#[inline]
fn each_part(mask: u16, mut f: impl FnMut(usize)) {
    let mut m = mask;
    while m != 0 {
        let p = m.trailing_zeros() as usize;
        f(p);
        m &= m - 1;
    }
}

/// Sequencer MIDI Learn: while a part is armed, the first CC / note received becomes its trigger.
/// Step recording: the note sounds on the part recorded, whatever its MIDI IN, and goes to the page.
/// False: not a note of the recording.
fn seq_record(telemetry: &SharedTelemetry, cmd_tx: &Sender<AudioCommand>, held: &mut Vec<(usize, u8, usize)>, midi_ch: usize, note: u8, vel: u8) -> bool {
    // the end of a note that was recorded, also when the recording is over
    let mut ours = false;
    if let Some(i) = held.iter().position(|h| (h.0, h.1) == (midi_ch, note)) {
        let (.., part) = held.swap_remove(i);
        let _ = cmd_tx.try_send(AudioCommand::AuditionOff { channel: part, note });
        let _ = telemetry.seq_rec_notes.0.try_send((note, 0));
        ours = true;
    }
    if vel == 0 {
        return ours;
    }
    let rec = telemetry.seq_rec.load(Ordering::Relaxed);
    let ch = (rec >> 8) as usize;
    if rec == 0 || (ch != 16 && ch != midi_ch) || held.len() >= REC_HELD {
        return false;
    }
    if telemetry.seq_rec_notes.0.try_send((note, vel)).is_err() {
        // nobody reads them: the window was closed while recording
        telemetry.seq_rec.store(0, Ordering::Relaxed);
        return false;
    }
    let part = (rec & 0xFF) as usize - 1;
    held.push((midi_ch, note, part));
    let _ = cmd_tx.try_send(AudioCommand::AuditionOn { channel: part, note, velocity: vel });
    true
}

fn seq_try_learn(telemetry: &SharedTelemetry, kind: SeqTriggerKind, number: u8, midi_ch: usize) -> bool {
    let armed = telemetry.seq_learn_armed.load(Ordering::Relaxed);
    if !(0..16).contains(&armed) {
        return false;
    }
    let t = SeqTrigger { kind, number, channel: midi_ch.min(15) as u8 };
    telemetry.seq_trigger[armed as usize].store(SeqTrigger::encode(Some(t)), Ordering::Relaxed);
    telemetry.seq_learn_armed.store(-1, Ordering::Relaxed);
    let what = match kind {
        SeqTriggerKind::Cc => format!("CC#{:02}", number),
        SeqTriggerKind::Note => format!("note {} (#{:03})", midi_note_label(number), number),
    };
    telemetry.push_midi_log(
        (midi_ch + 1) as u8,
        "LEARN",
        String::new(),
        format!("Sequencer CH {:02} trigger learned -> {} on MIDI CH {}", armed + 1, what, midi_ch + 1),
    );
    true
}

/// Parts (bit mask) whose sequencer trigger is this message.
fn seq_trigger_mask(telemetry: &SharedTelemetry, kind: SeqTriggerKind, number: u8, midi_ch: usize) -> u16 {
    let mut mask = 0u16;
    for c in 0..16 {
        if let Some(t) = SeqTrigger::decode(telemetry.seq_trigger[c].load(Ordering::Relaxed)) {
            if t.matches(kind, number, midi_ch) {
                mask |= 1 << c;
            }
        }
    }
    mask
}

fn seq_toggle_mask(cmd_tx: &Sender<AudioCommand>, mask: u16) {
    for c in 0..16 {
        if mask & (1 << c) != 0 {
            let _ = cmd_tx.try_send(AudioCommand::SeqToggle { channel: c });
        }
    }
}

/// DRUM MACHINE MIDI Learn: an armed action takes the next note / CC; a learned note / CC
/// then drives it (press = note on / CC rising to >= 64, release = note off / CC < 64).
/// SEQ ARM works the same way on `parts` (CC only, any MIDI channel). True = consumed.
#[allow(clippy::too_many_arguments)]
fn drum_learn_handle(
    telemetry: &SharedTelemetry,
    cmd_tx: &Sender<AudioCommand>,
    ctl_tx: &Sender<Control>,
    msg_type: u8,
    channel: usize,
    parts: u16,
    cc_hi: &mut u128,
    msg: &[u8],
    mon: bool,
    raw_hex: &str,
    port: u32,
) -> bool {
    use crate::drum_machine::{learned_ctl, DmLearn, DL_ANY_CH, DL_FILL, DL_PATTERN_A, DL_PERF, DL_PLAY, DL_REPEAT, DL_SEQ_ARM, DL_SHIFT, DL_STAGE};
    if msg.len() < 3 {
        return false;
    }
    let (kind, number, press, release) = match msg_type {
        0x90 if msg[2] > 0 => (0u8, msg[1] & 0x7F, true, false),
        0x90 | 0x80 => (0u8, msg[1] & 0x7F, false, true),
        0xB0 => {
            // a knob or fader sends many values: only the crossing of 64 is a press
            let bit = 1u128 << (msg[1] & 0x7F);
            let (was, hi) = (*cc_hi & bit != 0, msg[2] >= 64);
            *cc_hi = if hi { *cc_hi | bit } else { *cc_hi & !bit };
            (1u8, msg[1] & 0x7F, hi && !was, !hi)
        }
        _ => return false,
    };
    let armed = telemetry.dm_learn_armed.load(Ordering::Relaxed);
    let moved = press || kind == 1; // any CC value is learned
    let learnable = kind == 1 || (armed != DL_SEQ_ARM as i32 && u8::try_from(armed).ok().and_then(learned_ctl).is_none());
    if armed >= 0 && moved && learnable && !(kind == 1 && (number == 0 || number == 32 || number >= 120)) {
        telemetry.dm_learn_armed.store(-1, Ordering::Relaxed);
        if let Ok(mut map) = telemetry.dm_learn.lock() {
            let ch = if armed == DL_SEQ_ARM as i32 { DL_ANY_CH } else { channel as u8 };
            DmLearn { kind, number, channel: ch, action: armed as u8, port }.assign(&mut map);
            telemetry.dm_learn_any.store(true, Ordering::Relaxed);
        }
        let src = if kind == 0 { format!("{} (#{:03})", midi_note_label(number), number) } else { format!("CC#{:02}", number) };
        telemetry.push_midi_log((channel + 1) as u8, "LEARN", String::new(), format!("{} learned -> {}", drum_action_name(armed as u8), src));
        return true;
    }
    let Some(action) = learned_action(telemetry, kind, number, channel as u8, port) else { return false };
    // a learned control is used here and goes no further: the monitor shows it from here, whatever it moves
    if mon && (kind == 1 || press) {
        let what = if action == DL_SEQ_ARM { "SEQ" } else if action >= DL_PERF { "PERF" } else { "DRUM" };
        let value = if kind == 1 { format!("CC#{:02} = {} ", number, msg[2] & 0x7F) } else { String::new() };
        telemetry.push_midi_log((channel + 1) as u8, what, raw_hex.to_string(), format!("{value}-> {}", drum_action_name(action)));
    }
    if action == DL_SEQ_STEP {
        if press {
            let _ = telemetry.seq_rec_notes.0.try_send((SEQ_REC_STEP, 1));
        }
    } else if let Some(ctl) = learned_ctl(action) {
        // only the first value rings: the control thread takes the latest there is
        if kind == 1 && telemetry.perf_ctl[ctl as usize].swap((msg[2] & 0x7F) + 1, Ordering::AcqRel) == 0 && ctl_tx.try_send(Control::PerformValue(ctl)).is_err() {
            telemetry.perf_ctl[ctl as usize].store(0, Ordering::Release);
        }
    } else if matches!(action, crate::drum_machine::DL_SOLO | crate::drum_machine::DL_TAKE) {
        if press {
            let _ = ctl_tx.try_send(Control::Perform(if action == crate::drum_machine::DL_TAKE { crate::performance::PA_TAKE } else { crate::performance::PA_SOLO }));
        }
    } else if action >= DL_STAGE {
        if press {
            let _ = ctl_tx.try_send(Control::Perform(crate::performance::PA_STAGE + (action - DL_STAGE)));
        }
    } else if action == DL_SHIFT {
        if press || release {
            telemetry.perf_shift.store(press, Ordering::Relaxed);
        }
    } else if press && action >= DL_PERF {
        let _ = ctl_tx.try_send(Control::Perform(action - DL_PERF));
    } else if press {
        let cmd = match action {
            DL_PLAY => AudioCommand::DrumToggle,
            DL_SEQ_ARM => AudioCommand::SeqArmToggle { channels: parts },
            DL_FILL => AudioCommand::DrumFill { now: telemetry.dm_fill_now.load(Ordering::Relaxed) },
            DL_REPEAT => AudioCommand::DrumRepeatHold(true),
            a => AudioCommand::DrumSelect {
                pattern: a.saturating_sub(DL_PATTERN_A).min(7),
                quantized: telemetry.dm_sync_retrig.load(Ordering::Relaxed),
            },
        };
        let _ = cmd_tx.try_send(cmd);
    } else if release && action == DL_REPEAT {
        let _ = cmd_tx.try_send(AudioCommand::DrumRepeatHold(false));
    }
    true
}

/// The action learned on this message; that of the step recording only while there is one.
fn learned_action(t: &SharedTelemetry, kind: u8, number: u8, channel: u8, port: u32) -> Option<u8> {
    if !t.dm_learn_any.load(Ordering::Relaxed) {
        return None;
    }
    let action = crate::lock_unpoisoned(&t.dm_learn).iter().find(|l| l.matches(kind, number, channel, port)).map(|l| l.action)?;
    (action != DL_SEQ_STEP || t.seq_rec.load(Ordering::Relaxed) != 0).then_some(action)
}

fn drum_action_name(a: u8) -> String {
    use crate::drum_machine::{DL_FILL, DL_PATTERN_A, DL_PERF, DL_PLAY, DL_REPEAT, DL_SEQ_ARM};
    if let Some(ctl) = crate::drum_machine::learned_ctl(a) {
        return crate::perf_controls::control_name(ctl);
    }
    match a {
        crate::drum_machine::DL_TAKE => crate::performance::action_name(crate::performance::PA_TAKE),
        crate::drum_machine::DL_SOLO => crate::performance::action_name(crate::performance::PA_SOLO),
        DL_SEQ_STEP => "SEQ REC REST".into(),
        crate::drum_machine::DL_SHIFT => "PERFORM SHIFT".into(),
        a if a >= crate::drum_machine::DL_STAGE => crate::performance::action_name(crate::performance::PA_STAGE + (a - crate::drum_machine::DL_STAGE)),
        a if a >= DL_PERF => crate::performance::action_name(a - DL_PERF),
        DL_PLAY => "DRUM PLAY/STOP".to_string(),
        DL_FILL => "DRUM FILL".to_string(),
        DL_REPEAT => "DRUM REPEAT (hold)".to_string(),
        DL_SEQ_ARM => "SEQ ARM".to_string(),
        a => format!("DRUM PATTERN {}", (b'A' + a.saturating_sub(DL_PATTERN_A).min(7)) as char),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drum_machine::{DmLearn, DL_ANY_CH, DL_PLAY, DL_SEQ_ARM};
    use crossbeam_channel::{unbounded, Receiver};

    #[test]
    fn a_learned_pad_presses_the_performance_page() {
        let (tx, _rx) = unbounded();
        let (ctl_tx, ctl) = unbounded();
        let tel = Arc::new(SharedTelemetry::new(true));
        let mut p = MidiParser::new(tx, ctl_tx, Arc::clone(&tel));
        tel.dm_learn_armed.store((crate::drum_machine::DL_PERF + crate::performance::PA_PAD) as i32, Ordering::Relaxed);
        p.handle(&[0x99, 36, 100]);
        p.handle(&[0x89, 36, 0]);
        assert!(ctl.try_recv().is_err(), "learning is not a press");
        p.handle(&[0x99, 36, 100]);
        p.handle(&[0x89, 36, 0]);
        assert_eq!(ctl.try_iter().collect::<Vec<_>>(), [Control::Perform(crate::performance::PA_PAD)]);
    }

    #[test]
    fn it_says_which_messages_were_learned() {
        let (mut p, _rx, tel) = parser();
        assert!(!p.learned(&[0xB0, 21, 5]) && !p.learned(&[0x90, 40, 5]));
        tel.dm_learn_armed.store(DL_PLAY as i32, Ordering::Relaxed);
        assert!(p.learned(&[0x99, 40, 5]) && !p.learned(&[0xF8]));
        p.handle(&[0x99, 40, 5]);
        assert!(p.learned(&[0x99, 40, 5]) && p.learned(&[0x89, 40, 0]) && !p.learned(&[0x90, 40, 5]) && !p.learned(&[0xB9, 40, 5]));
    }

    #[test]
    fn shift_is_on_while_its_note_is_held() {
        let (mut p, _rx, tel) = parser();
        DmLearn { kind: 0, number: 40, channel: 9, action: crate::drum_machine::DL_SHIFT, port: 0 }.assign(&mut tel.dm_learn.lock().unwrap());
        tel.dm_learn_any.store(true, Ordering::Relaxed);
        let shift = || tel.perf_shift.load(Ordering::Relaxed);
        p.handle(&[0x99, 40, 100]);
        assert!(shift());
        p.handle(&[0x89, 40, 0]);
        assert!(!shift());
    }

    #[test]
    fn a_learned_encoder_takes_the_latest_value_of_its_cc() {
        let (tx, _rx) = unbounded();
        let (ctl_tx, ctl) = unbounded();
        let tel = Arc::new(SharedTelemetry::new(true));
        let mut p = MidiParser::new(tx, ctl_tx, Arc::clone(&tel));
        tel.dm_learn_armed.store((crate::drum_machine::DL_CTL + 5) as i32, Ordering::Relaxed);
        p.handle(&[0x90, 60, 100]); // a note can't move an encoder: still learning
        p.handle(&[0xB0, 21, 3]);
        assert_eq!(tel.dm_learn_armed.load(Ordering::Relaxed), -1);
        for v in [0, 50, 90] {
            p.handle(&[0xB0, 21, v]);
        }
        assert_eq!(ctl.try_iter().collect::<Vec<_>>(), [Control::PerformValue(5)]);
        assert_eq!(tel.perf_ctl[5].load(Ordering::Relaxed), 91);
    }

    #[test]
    fn a_learned_pan_comes_after_what_was_learned_before() {
        use crate::drum_machine::{DL_ACTIONS, DL_CTL, DL_PAN, DL_SHIFT, DL_SOLO, DL_STAGE};
        // these numbers are in the saved files
        assert_eq!([DL_CTL, DL_SHIFT, DL_STAGE, DL_PAN, DL_SOLO, DL_SEQ_STEP, crate::drum_machine::DL_TAKE, DL_ACTIONS], [34, 67, 68, 77, 85, 86, 87, 88]);
        let (tx, _rx) = unbounded();
        let (ctl_tx, ctl) = unbounded();
        let tel = Arc::new(SharedTelemetry::new(true));
        let mut p = MidiParser::new(tx, ctl_tx, Arc::clone(&tel));
        tel.dm_learn_armed.store((DL_PAN + 2) as i32, Ordering::Relaxed);
        p.handle(&[0x90, 60, 100]); // not a note
        p.handle(&[0xB0, 22, 3]);
        p.handle(&[0xB0, 22, 90]);
        let pan = crate::perf_controls::CTL_PAN + 2;
        assert_eq!(ctl.try_iter().collect::<Vec<_>>(), [Control::PerformValue(pan)]);
        assert_eq!((tel.perf_ctl[pan as usize].load(Ordering::Relaxed), drum_action_name(DL_PAN + 2)), (91, "PERFORM PAN 3".into()));
        tel.dm_learn_armed.store(DL_SOLO as i32, Ordering::Relaxed);
        p.handle(&[0x90, 50, 100]);
        p.handle(&[0x80, 50, 0]);
        p.handle(&[0x90, 50, 100]);
        assert_eq!(ctl.try_iter().collect::<Vec<_>>(), [Control::Perform(crate::performance::PA_SOLO)]);
    }

    #[test]
    fn the_monitor_shows_a_learned_control_of_a_control_only_input() {
        use crate::drum_machine::DL_CTL;
        let (mut p, _rx, tel) = parser();
        p.set_port(7, PortRole { plays: false, clock: false, transport: false });
        tel.dm_learn.lock().unwrap().push(DmLearn { kind: 1, number: 17, channel: 0, action: DL_CTL + 1, port: 7 });
        tel.dm_learn_any.store(true, Ordering::Relaxed);
        p.handle(&[0xB0, 17, 30]);
        assert!(tel.midi_log.lock().unwrap().is_empty(), "monitor off: nothing is written");
        tel.midi_monitor_on.store(true, Ordering::Relaxed);
        p.handle(&[0xB0, 17, 31]); // learned
        p.handle(&[0xB0, 90, 5]); // not learned
        let log: Vec<String> = tel.midi_log.lock().unwrap().iter().map(|e| e.detail.clone()).collect();
        assert_eq!(log, ["CC#17 = 31 -> PERFORM PAD 1 ENCODER 2", "CC#90 = 5"]);
    }

    #[test]
    fn an_input_can_give_the_tempo_and_not_start_or_stop() {
        let (mut p, rx, tel) = parser();
        tel.midi_monitor_on.store(true, Ordering::Relaxed);
        p.set_port(7, PortRole { plays: true, clock: true, transport: false });
        for status in [0xFA, 0xFB, 0xFC] {
            p.handle(&[status]);
        }
        assert!(rx.try_recv().is_err(), "nothing starts, stops or loses its place");
        assert_eq!(tel.midi_log.lock().unwrap().iter().filter(|e| e.detail.ends_with("(not followed)")).count(), 3);
        p.handle(&[0xF8]);
        assert!(matches!(rx.try_recv(), Ok(AudioCommand::ClockTick)));
        p.handle(&[0x90, 60, 100]);
        assert!(rx.try_iter().any(|c| matches!(c, AudioCommand::NoteOn { .. })));

        p.set_port(7, PortRole { plays: true, clock: true, transport: true });
        p.handle(&[0xFA]);
        assert!(rx.try_iter().any(|c| matches!(c, AudioCommand::SeqTransport { play: true })));
        p.handle(&[0xFC]);
        assert!(rx.try_iter().any(|c| matches!(c, AudioCommand::SeqTransport { play: false })));
    }

    #[test]
    fn two_inputs_with_the_same_cc_move_two_things() {
        let (tx, rx) = unbounded();
        let (ctl_tx, ctl) = unbounded();
        let tel = Arc::new(SharedTelemetry::new(true));
        tel.midi_in_parts[0].store(1, Ordering::Relaxed);
        let input = |port, plays, clock| {
            let mut p = MidiParser::new(tx.clone(), ctl_tx.clone(), Arc::clone(&tel));
            p.set_port(port, PortRole { plays, clock, transport: clock });
            p
        };
        let (mut keys, mut knobs, mut daw) = (input(7, true, true), input(9, false, false), input(0, true, true));
        let base = crate::drum_machine::DL_CTL;
        for (p, ctl) in [(&mut keys, 0), (&mut knobs, 1)] {
            tel.dm_learn_armed.store((base + ctl) as i32, Ordering::Relaxed);
            p.handle(&[0xB0, 21, 5]);
        }
        assert_eq!(tel.dm_learn.lock().unwrap().iter().map(|l| (l.port, l.action - base)).collect::<Vec<_>>(), [(7, 0), (9, 1)]);
        keys.handle(&[0xB0, 21, 60]);
        knobs.handle(&[0xB0, 21, 60]);
        assert_eq!(ctl.try_iter().collect::<Vec<_>>(), [Control::PerformValue(0), Control::PerformValue(1)]);
        tel.perf_ctl.iter().for_each(|c| c.store(0, Ordering::Relaxed));
        daw.handle(&[0xB0, 21, 60]); // a DAW doesn't say which: the first
        assert_eq!(ctl.try_iter().count(), 1);

        // the second only controls: no notes, wheel, pedal, clock; the macros yes
        rx.try_iter().count();
        for m in [&[0x90u8, 60, 100][..], &[0x80, 60, 0], &[0xE0, 0, 90], &[0xB0, 1, 90], &[0xB0, 64, 127], &[0xC0, 3], &[0xF8], &[0xFA]] {
            knobs.handle(m);
        }
        assert!(rx.try_recv().is_err());
        knobs.handle(&[0xB0, tel.macro_ccs[2].load(Ordering::Relaxed), 64]);
        assert!(matches!(rx.try_recv(), Ok(AudioCommand::SetMacroValue { index: 2, .. })));

        // the first goes away with a key down
        keys.handle(&[0x90, 60, 100]);
        keys.handle(&[0x90, 64, 100]);
        keys.handle(&[0x80, 64, 0]);
        rx.try_iter().count();
        keys.release_held();
        assert!(matches!(rx.try_recv(), Ok(AudioCommand::NoteOff { channel: 0, note: 60 })));
        assert!(rx.try_recv().is_err());
    }

    fn parser() -> (MidiParser, Receiver<AudioCommand>, Arc<SharedTelemetry>) {
        let (tx, rx) = unbounded();
        let (pc_tx, _) = unbounded();
        let tel = Arc::new(SharedTelemetry::new(true));
        (MidiParser::new(tx, pc_tx, Arc::clone(&tel)), rx, tel)
    }

    #[test]
    fn the_keys_play_the_part_shown_and_let_go_where_they_began() {
        let (mut p, rx, tel) = parser();
        let play = PortRole { plays: true, clock: true, transport: true };
        p.set_port(7, play);
        let got = || rx.try_iter().map(|c| match c {
            AudioCommand::NoteOn { channel, note, .. } => format!("+{channel}:{note}"),
            AudioCommand::NoteOff { channel, note } => format!("-{channel}:{note}"),
            AudioCommand::Sustain { channel, held } => format!("pedal{channel}:{held}"),
            AudioCommand::PitchBend { channel, value } => format!("bend{channel}:{value:.0}"),
            _ => "?".into(),
        }).collect::<Vec<_>>().join(" ");
        tel.rack.part.store(4, Ordering::Relaxed);
        p.handle(&[0x90, 60, 100]);
        assert_eq!(got(), "+0:60", "not asked for: the part of the channel");
        tel.rack.keys.store(true, Ordering::Relaxed);
        p.handle(&[0x80, 60, 0]);
        p.handle(&[0x90, 62, 100]);
        p.handle(&[0xB0, 64, 127]);
        p.handle(&[0xE0, 0, 127]);
        assert_eq!(got(), "-0:60 +4:62 pedal4:true bend4:1");
        // another part, which has one layered on it, with key, pedal and wheel still held
        tel.midi_in_parts[8].store(1 << 8 | 1 << 9, Ordering::Relaxed);
        tel.rack.part.store(9, Ordering::Relaxed);
        p.handle(&[0x90, 64, 100]);
        p.handle(&[0x90, 62, 0]);
        p.handle(&[0xE0, 0, 64]);
        p.handle(&[0xB0, 64, 0]);
        assert_eq!(got(), "+8:64 +9:64 -4:62 bend4:0 bend8:0 bend9:0 pedal4:false pedal8:false pedal9:false");
        // the other channels, a PERFORMANCE and a DAW are as always
        p.handle(&[0x92, 40, 1]);
        tel.rack.performance.store(true, Ordering::Relaxed);
        p.handle(&[0x90, 65, 1]);
        tel.rack.performance.store(false, Ordering::Relaxed);
        p.set_port(0, play);
        p.handle(&[0x90, 66, 1]);
        assert_eq!(got(), "+2:40 +0:65 +0:66");
    }

    #[test]
    fn the_pedal_or_a_pad_makes_a_rest_in_a_step_recording() {
        let (mut p, rx, tel) = parser();
        let step = (SEQ_REC_STEP, 1);
        p.handle(&[0xB0, 64, 127]); // before: a pedal as always
        assert!(matches!(rx.try_recv(), Ok(AudioCommand::Sustain { held: true, .. })));
        tel.set_seq_record(Some(4), 0);
        p.handle(&[0xB0, 64, 0]);
        assert!(matches!(rx.try_recv(), Ok(AudioCommand::Sustain { held: false, .. })), "let go: it doesn't stay down");
        [90, 127, 0, 127].iter().for_each(|v| p.handle(&[0xB0, 64, *v]));
        p.handle(&[0xB1, 64, 0]);
        p.handle(&[0xB1, 64, 127]); // of another channel
        assert_eq!(tel.snapshot().seq_rec_notes, [step, step]);
        // a pad on the same channel is learned, and isn't written as a note
        tel.dm_learn_armed.store(DL_SEQ_STEP as i32, Ordering::Relaxed);
        [100, 0, 100, 0].iter().for_each(|v| p.handle(&[0x90, 36, *v]));
        p.handle(&[0x90, 60, 100]);
        assert_eq!(tel.snapshot().seq_rec_notes, [step, (60, 100)]);
        assert!(p.learned(&[0x90, 36, 1]));
        // when the recording is over it plays
        tel.set_seq_record(None, 0);
        rx.try_iter().count();
        assert!(!p.learned(&[0x90, 36, 1]));
        p.handle(&[0x90, 36, 100]);
        assert!(matches!(rx.try_recv(), Ok(AudioCommand::NoteOn { note: 36, .. })));
    }

    #[test]
    fn step_recording_takes_the_notes_of_its_channel() {
        let (mut p, rx, tel) = parser();
        p.handle(&[0x90, 50, 90]); // held from before: its end is not of the recording
        tel.set_seq_record(Some(4), 0);
        p.handle(&[0x90, 60, 100]);
        p.handle(&[0x91, 62, 100]); // another channel plays as usual
        p.handle(&[0x80, 50, 0]);
        p.handle(&[0x90, 64, 80]);
        tel.set_seq_record(None, 0);
        p.handle(&[0x90, 60, 0]); // released when the recording is over: it doesn't hang
        p.handle(&[0x90, 65, 70]);
        let got: Vec<String> = rx.try_iter().map(|c| match c {
            AudioCommand::NoteOn { channel, note, .. } => format!("+{channel}:{note}"),
            AudioCommand::NoteOff { channel, note } => format!("-{channel}:{note}"),
            AudioCommand::AuditionOn { channel, note, .. } => format!("rec+{channel}:{note}"),
            AudioCommand::AuditionOff { channel, note } => format!("rec-{channel}:{note}"),
            _ => "?".into(),
        }).collect();
        assert_eq!(got, ["+0:50", "rec+4:60", "+1:62", "-0:50", "rec+4:64", "rec-4:60", "+0:65"]);
        // any channel; the page reads the notes; when nobody does, the keyboard plays again
        tel.set_seq_record(Some(0), 16);
        p.handle(&[0x9F, 40, 1]);
        assert_eq!(tel.snapshot().seq_rec_notes, [(40, 1)]);
        for i in 0..100 {
            p.handle(&[0x90, 30, 100]);
            p.handle(&[0x80, 30, 0]);
            if i == 99 { assert_eq!(tel.seq_rec.load(Ordering::Relaxed), 0); }
        }
    }

    #[test]
    fn seq_arm_cc_learns_and_toggles_the_channels_parts() {
        let (mut p, rx, tel) = parser();
        tel.midi_in_parts[2].store(0b1100, Ordering::Relaxed);
        tel.dm_learn_armed.store(DL_SEQ_ARM as i32, Ordering::Relaxed);
        p.handle(&[0x90, 60, 100]); // a note is not learned: it plays
        assert!(matches!(rx.try_recv(), Ok(AudioCommand::NoteOn { .. })));
        p.handle(&[0xB0, 80, 127]); // learned on channel 1, does nothing yet
        assert_eq!(tel.dm_learn_armed.load(Ordering::Relaxed), -1);
        assert_eq!(*tel.dm_learn.lock().unwrap(), vec![DmLearn { kind: 1, number: 80, channel: DL_ANY_CH, action: DL_SEQ_ARM, port: 0 }]);
        assert!(rx.try_recv().is_err());
        // works from any channel, on the parts listening to it, once per press
        for v in [70, 100, 127, 0] {
            p.handle(&[0xB2, 80, v]);
        }
        assert!(matches!(rx.try_recv(), Ok(AudioCommand::SeqArmToggle { channels: 0b1100 })));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn drum_play_cc_toggles_once_per_press() {
        let (mut p, rx, tel) = parser();
        DmLearn { kind: 1, number: 81, channel: DL_ANY_CH, action: DL_PLAY, port: 0 }.assign(&mut tel.dm_learn.lock().unwrap());
        tel.dm_learn_any.store(true, Ordering::Relaxed);
        for v in [10, 64, 90, 127, 20, 127] {
            p.handle(&[0xB4, 81, v]);
        }
        let n = rx.try_iter().filter(|c| matches!(c, AudioCommand::DrumToggle)).count();
        assert_eq!(n, 2);
    }

    #[test]
    fn a_control_drives_one_action() {
        let mut map = Vec::new();
        DmLearn { kind: 1, number: 80, channel: 3, action: DL_PLAY, port: 0 }.assign(&mut map);
        DmLearn { kind: 1, number: 80, channel: DL_ANY_CH, action: DL_SEQ_ARM, port: 0 }.assign(&mut map);
        assert_eq!(map.len(), 1);
        assert_eq!(map[0].action, DL_SEQ_ARM);
    }
}
