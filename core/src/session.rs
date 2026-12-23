//! Whole-state operations on the engine that any host needs: putting presets, Multi-Setups, the
//! keyboard split and the drum machine on it, and reading the 16 parts back as JSON.

use crate::audio_engine::{AudioCommand, EngineCore, ALL_PARTS};
use crate::bank_manager::{BankManager, MultiSetup};
use crate::drum_machine::{DrumConfig, FillMode};
use crate::keyboard_split::{KeyboardSplit, NO_CC, SPLIT_LATCH_MAX};
use crate::lock_unpoisoned;
use crate::modulation_matrix::NUM_MACROS;
use crate::voice_engine::{ChannelProgram, NUM_CHANNELS};
use crossbeam_channel::Receiver;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

/// Puts a program on a channel and returns it as applied. A program without any active
/// sequencer step keeps the sequence the channel already has (a generated sequence stays
/// available while presets are changed).
pub fn apply_channel_program(audio: &EngineCore, channel: usize, mut program: ChannelProgram) -> ChannelProgram {
    if channel >= NUM_CHANNELS {
        return program;
    }
    {
        let mut chs = lock_unpoisoned(&audio.shadow_channels);
        program.seq_inherited = !program.sequence.steps.iter().any(|s| s.active);
        if program.seq_inherited {
            program.sequence = chs[channel].program.sequence.clone();
        }
        chs[channel].mix.aux_a_send = program.fx.master_fx1_send.clamp(0.0, 1.0);
        chs[channel].mix.aux_b_send = program.fx.master_fx2_send.clamp(0.0, 1.0);
        chs[channel].program = program.clone();
    }
    lock_unpoisoned(&audio.filter_origin)[channel] = program.filter;
    audio.send(AudioCommand::SetChannelProgram {
        channel,
        program: Arc::new(program.clone()),
    });
    program
}

/// A preset loaded from a bank / file / Program Change sets the channel's SEQ button as it
/// was saved: armed only if the preset was saved armed, otherwise disarmed.
pub fn apply_loaded_preset(audio: &EngineCore, channel: usize, program: ChannelProgram) -> ChannelProgram {
    let program = apply_channel_program(audio, channel, program);
    if channel < NUM_CHANNELS {
        let mix = {
            let mut chs = lock_unpoisoned(&audio.shadow_channels);
            chs[channel].mix.seq_enabled = program.seq_armed;
            chs[channel].mix
        };
        audio.send(AudioCommand::SetChannelMix { channel, mix });
    }
    program
}

/// Applies a loaded Multi-Setup (BPM, bus matrix, macros, 16 channels) to the engine.
pub fn apply_multi_setup(audio: &EngineCore, setup: MultiSetup) {
    audio.send(AudioCommand::SetBpm(setup.bpm));
    *lock_unpoisoned(&audio.shadow_bus_cfg) = setup.bus_config.clone();
    audio.send(AudioCommand::SetBusConfig(setup.bus_config));

    for (i, m) in setup.macros.iter().take(NUM_MACROS).enumerate() {
        audio.telemetry.macro_ccs[i].store(m.cc.min(127), Ordering::Relaxed);
        audio.send(AudioCommand::SetMacroValue {
            index: i,
            value: m.value,
            channels: ALL_PARTS,
        });
    }

    for (ch_idx, entry) in setup.channels.into_iter().take(NUM_CHANNELS).enumerate() {
        let _ = apply_channel_program(audio, ch_idx, entry.program);
        lock_unpoisoned(&audio.shadow_channels)[ch_idx].mix = entry.mix;
        audio.send(AudioCommand::SetChannelMix {
            channel: ch_idx,
            mix: entry.mix,
        });
    }
}

/// The 16 parts, buses, macros and tempo as a Multi-Setup file.
pub fn current_session_json(audio: &EngineCore) -> Result<String, String> {
    let chs = lock_unpoisoned(&audio.shadow_channels).clone();
    let bus_cfg = lock_unpoisoned(&audio.shadow_bus_cfg).clone();
    let bpm = (audio.telemetry.bpm_hundredths.load(Ordering::Relaxed) as f32) / 100.0;
    let mut macro_ccs = [0u8; NUM_MACROS];
    let mut macro_vals = [0.0f32; NUM_MACROS];
    for i in 0..NUM_MACROS {
        macro_ccs[i] = audio.telemetry.macro_ccs[i].load(Ordering::Relaxed);
        macro_vals[i] = (audio.telemetry.macro_values[i].load(Ordering::Relaxed) as f32) / 10000.0;
    }
    BankManager::multi_setup_json(
        "Last Session".to_string(),
        bpm,
        &chs,
        &bus_cfg,
        &macro_ccs,
        &macro_vals,
    )
}

pub fn sanitize_split(mut cfg: KeyboardSplit) -> KeyboardSplit {
    cfg.midi_in = cfg.midi_in.clamp(1, 16);
    for s in cfg.splits.iter_mut() {
        s.lo = s.lo.min(127);
        s.hi = s.hi.min(127);
        s.latch_hold = s.latch_hold.clamp(1, SPLIT_LATCH_MAX as u8);
        if s.latch_cc > 127 {
            s.latch_cc = NO_CC;
        }
    }
    cfg
}

/// Sends a KEYBOARD SPLIT configuration to the MIDI thread (atomics) and the engine.
pub fn apply_keyboard_split(audio: &EngineCore, cfg: &KeyboardSplit) {
    let t = &audio.telemetry;
    t.split_in_ch.store(cfg.active_channel().map_or(0, |c| c as u8 + 1), Ordering::Relaxed);
    t.split_union.store(cfg.union_parts(), Ordering::Relaxed);
    for (i, s) in cfg.splits.iter().enumerate() {
        t.split_ccs[i].store(s.latch_cc, Ordering::Relaxed);
    }
    audio.send(AudioCommand::SetKeyboardSplit(*cfg));
}

/// Sends a DRUM MACHINE configuration to the MIDI thread (atomics) and the engine.
pub fn apply_drum(audio: &EngineCore, cfg: &DrumConfig) {
    audio.telemetry.dm_fill_now.store(cfg.fill_mode == FillMode::Now, Ordering::Relaxed);
    audio.telemetry.dm_sync_retrig.store(cfg.sync_retrig, Ordering::Relaxed);
    audio.send(AudioCommand::SetDrumPlay(Box::new(cfg.to_play())));
}

/// Serves the MIDI Program Changes `(channel, bank select, program)` queued by the parser, until
/// every sender is dropped. Run it on its own thread.
pub fn run_program_changes(audio: &EngineCore, bank: &Mutex<BankManager>, pc_rx: Receiver<(usize, u16, u8)>) {
    while let Ok((channel, bank_sel, pc)) = pc_rx.recv() {
        // PC unticked in the MIXER: this channel ignores Program Change
        if !lock_unpoisoned(&audio.shadow_channels)[channel].mix.pc_enabled {
            audio.telemetry.push_midi_log(
                (channel + 1) as u8,
                "PC OFF",
                format!("C{:X} {:02X}", channel, pc),
                "Program Change ignored (PC off for this channel in the MIXER)".to_string(),
            );
            continue;
        }
        match lock_unpoisoned(bank)
            .load_preset_by_pc(bank_sel as usize, pc as usize)
        {
            Ok((resolved_idx, prog)) => {
                let pname = prog.name.clone();
                let pcat = prog.category.clone();
                let _ = apply_loaded_preset(audio, channel, prog);
                audio.telemetry.ch_preset_idx[channel]
                    .store(resolved_idx as u32, Ordering::Relaxed);
                audio
                    .telemetry
                    .pc_revision
                    .fetch_add(1, Ordering::Relaxed);
                audio.telemetry.push_midi_log(
                    (channel + 1) as u8,
                    "PC OK",
                    format!("C{:X} {:02X}", channel, pc),
                    format!(
                        "Loaded #{:03} \"{}\" [{}]",
                        resolved_idx + 1,
                        pname,
                        pcat
                    ),
                );
            }
            Err(err) => {
                audio.telemetry.push_midi_log(
                    (channel + 1) as u8,
                    "PC ERR",
                    format!("C{:X} {:02X}", channel, pc),
                    err,
                );
            }
        }
    }
}
