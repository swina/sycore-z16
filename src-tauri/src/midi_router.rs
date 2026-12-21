use crate::audio_engine::{AudioCommand, SharedTelemetry};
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

use midir::{MidiInputPort, Ignore, MidiInput, MidiInputConnection};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidiDeviceList {
    pub inputs: Vec<String>,
    pub active_input: Option<String>,
}

struct MidiConnHolder {
    _conn: Option<MidiInputConnection<()>>,
    active_name: Option<String>,
}

pub struct MidiRouter {
    conn: Mutex<MidiConnHolder>,
    cmd_tx: Sender<AudioCommand>,
    pc_tx: Sender<(usize, u16, u8)>,
    telemetry: Arc<SharedTelemetry>,
}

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

impl MidiRouter {
    pub fn new(
        cmd_tx: Sender<AudioCommand>,
        pc_tx: Sender<(usize, u16, u8)>,
        telemetry: Arc<SharedTelemetry>,
    ) -> Self {
        Self {
            conn: Mutex::new(MidiConnHolder {
                _conn: None,
                active_name: None,
            }),
            cmd_tx,
            pc_tx,
            telemetry,
        }
    }

    pub fn list_inputs(&self) -> MidiDeviceList {
        let mut inputs = Vec::new();
        if let Ok(mut midi_in) = MidiInput::new("SYCORE-Z16-Scan") {
            midi_in.ignore(Ignore::None);
            for p in midi_in.ports() {
                if let Ok(name) = midi_in.port_name(&p) {
                    inputs.push(name);
                }
            }
        }
        let active_input = self.conn.lock().unwrap().active_name.clone();
        MidiDeviceList {
            inputs,
            active_input,
        }
    }

    pub fn disconnect(&self) {
        let mut h = self.conn.lock().unwrap();
        h._conn = None;
        h.active_name = None;
    }

    pub fn connect_input(&self, port_name: &str) -> Result<String, String> {
        self.disconnect();
        if port_name.is_empty() || port_name.eq_ignore_ascii_case("None") {
            return Ok("Disconnected".to_string());
        }

        let mut midi_in =
            MidiInput::new("SYCORE-Z16-IN").map_err(|e| format!("MIDI init error: {}", e))?;
        midi_in.ignore(Ignore::None);

        // Match by name: exact first, then tolerant (case, spaces, and the "2- "
        // prefix Windows adds when several identical devices are connected).
        let ports: Vec<(MidiInputPort, String)> = midi_in
            .ports()
            .into_iter()
            .filter_map(|p| midi_in.port_name(&p).ok().map(|n| (p, n)))
            .collect();
        let wanted = normalize_port_name(port_name);
        let (target_port, matched_name) = ports
            .iter()
            .find(|(_, n)| n == port_name)
            .or_else(|| ports.iter().find(|(_, n)| normalize_port_name(n) == wanted))
            .cloned()
            .ok_or_else(|| format!("MIDI IN port '{}' not found", port_name))?;
        let port_name = matched_name.as_str();

        let cmd_tx = self.cmd_tx.clone();
        let pc_tx = self.pc_tx.clone();
        let telemetry = Arc::clone(&self.telemetry);

        // Lock-free MIDI Clock 24-PPQN BPM estimator & Bank Select state local to MIDI callback thread
        let mut last_clock: Option<Instant> = None;
        let mut smoothed_bpm = 120.0f32;
        let mut clock_ticks = 0u32;
        let mut bank_msb = [0u8; 16];
        let mut bank_lsb = [0u8; 16];
        // last CC trigger level per part (a sequencer toggles on the rising edge, >= 64)
        let mut seq_cc_hi = [false; 16];

        telemetry.push_midi_log(
            0,
            "SYS",
            "--".to_string(),
            format!("Connected MIDI IN: {}", port_name),
        );

        let conn = midi_in
            .connect(
                &target_port,
                "sycore-z16-multitimbral-in",
                move |_stamp, msg, _| {
                    if msg.is_empty() {
                        return;
                    }
                    let status = msg[0];

                    // Real-time MIDI Clock (`0xF8`) for LFO tempo sync (kept out of log spam)
                    if status == 0xF8 {
                        let _ = cmd_tx.try_send(AudioCommand::ClockTick);
                        let now = Instant::now();
                        if let Some(prev) = last_clock {
                            let dt = now.duration_since(prev).as_secs_f32();
                            if dt > 0.004 && dt < 0.15 {
                                let inst_bpm = (60.0 / (dt * 24.0)).clamp(30.0, 300.0);
                                smoothed_bpm = smoothed_bpm * 0.90 + inst_bpm * 0.10;
                                clock_ticks = clock_ticks.wrapping_add(1);
                                if clock_ticks % 6 == 0 {
                                    let _ = cmd_tx.try_send(AudioCommand::SetBpm(smoothed_bpm));
                                }
                            }
                        }
                        last_clock = Some(now);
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
                        mlog!(mon, telemetry,0, "SYS", raw_hex, label);
                        return;
                    }

                    let msg_type = status & 0xF0;
                    let channel = (status & 0x0F) as usize;
                    let ch_num = (channel + 1) as u8;
                    // MIDI IN routing: every part listening to this MIDI channel plays (layers)
                    let parts = telemetry.midi_in_parts[channel].load(Ordering::Relaxed);
                    each_part(parts, |p| telemetry.ch_activity[p].store(10000, Ordering::Relaxed));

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
                            if vel > 0 {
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
                                each_part(parts, |p| {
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
                            if seq_trigger_mask(&telemetry, SeqTriggerKind::Note, note, channel) != 0 {
                                return;
                            }
                            each_part(parts, |p| {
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
                            each_part(parts, |p| {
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
                            each_part(parts, |p| {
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
                                let _ = pc_tx.try_send((p, bank_sel, pc));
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
                                1 => {
                                    each_part(parts, |p| {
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
                                    each_part(parts, |p| {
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
                },
                (),
            )
            .map_err(|e| format!("Failed to open MIDI IN '{}': {}", port_name, e))?;

        let mut h = self.conn.lock().unwrap();
        h._conn = Some(conn);
        h.active_name = Some(port_name.to_string());
        Ok(port_name.to_string())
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

/// Lowercases, trims, and drops a leading "N- " duplicate-device prefix (Windows).
fn normalize_port_name(name: &str) -> String {
    let t = name.trim();
    let t = match t.split_once("- ") {
        Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => rest,
        _ => t,
    };
    t.trim().to_lowercase()
}

/// Sequencer MIDI Learn: while a part is armed, the first CC / note received becomes its trigger.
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
