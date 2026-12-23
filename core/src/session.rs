//! Whole-state operations on the engine that any host needs: putting presets, Multi-Setups, the
//! keyboard split and the drum machine on it, and reading the 16 parts back as JSON.

use crate::audio_engine::{AudioCommand, BusMatrixConfig, EngineCore, ALL_PARTS};
use crate::bank_manager::{normalize_display_path, BankInfo, BankManager, MultiSetup, PresetSummary};
use crate::drum_machine::{DmLearn, DrumConfig, FillMode};
use crate::keyboard_split::{KeyboardSplit, NO_CC, SPLIT_LATCH_MAX};
use crate::lock_unpoisoned;
use crate::shared_file::SharedLists;
use crate::modulation_matrix::NUM_MACROS;
use crate::voice_engine::{waveform, ChannelMix, ChannelProgram, Waveform, NUM_CHANNELS};
use crossbeam_channel::Receiver;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Tauri identifier of the standalone app: the name of its folder in the user's app data.
pub const APP_IDENTIFIER: &str = "com.sycore.z16";
pub const LAST_SESSION_FILE: &str = "last_session.x3multi.json";
pub const KEYBOARD_SPLIT_FILE: &str = "keyboard_split.json";
pub const DRUM_FILE: &str = "drum_machine.json";
pub const DRUM_LEARN_FILE: &str = "drum_learn.json";

/// The standalone app's folder (settings, session, and the banks unless moved elsewhere), the same
/// that Tauri's `app_data_dir` gives the app.
pub fn default_app_dir() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(target_os = "windows") {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share")))
    };
    base.map(|b| b.join(APP_IDENTIFIER))
}

/// User templates (PRESET FX settings with their controllers, Modulation Matrix):
/// `{ "fx": [ {name, created, fx, cords} ], "matrix": [ {name, created, slots} ] }`.
pub fn shared_templates(app_dir: &Path) -> SharedLists {
    SharedLists::new(app_dir.join("templates.json"), serde_json::json!({ "fx": [], "matrix": [] }))
}

/// Sequence session: stored and generated sequences that can be recalled.
pub fn shared_seq_session(app_dir: &Path) -> SharedLists {
    SharedLists::new(app_dir.join("seq_session.json"), serde_json::json!([]))
}

/// `storage_config.json`: where the user moved the banks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageConfig {
    pub data_dir: Option<String>,
}

/// The banks folder: the one chosen in the app, or the app's own.
pub fn load_configured_data_dir(default_dir: &Path) -> PathBuf {
    let cfg_path = default_dir.join("storage_config.json");
    if let Ok(text) = std::fs::read_to_string(&cfg_path) {
        if let Ok(cfg) = serde_json::from_str::<StorageConfig>(&text) {
            if let Some(custom) = cfg.data_dir {
                let trimmed = custom.trim();
                if !trimmed.is_empty() {
                    let p = normalize_display_path(PathBuf::from(trimmed));
                    if std::fs::create_dir_all(&p).is_ok() {
                        return p;
                    }
                }
            }
        }
    }
    normalize_display_path(default_dir.to_path_buf())
}


#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelSnapshot {
    pub index: usize,
    pub program: ChannelProgram,
    pub mix: ChannelMix,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullRackState {
    pub channels: Vec<ChannelSnapshot>,
    pub bus_config: BusMatrixConfig,
    pub banks: Vec<BankInfo>,
    pub active_bank_id: String,
    pub presets: Vec<PresetSummary>,
    pub categories: Vec<String>,
    pub data_dir: String,
    pub is_custom_data_dir: bool,
    pub macro_ccs: [u8; NUM_MACROS],
    pub macro_values: [f32; NUM_MACROS],
    pub bpm: f32,
}

/// The state the UI shows, with the banks.
pub fn snapshot_rack_parts(
    audio: &EngineCore,
    bank: &Mutex<BankManager>,
    default_data_dir: &Path,
) -> FullRackState {
    let channels: Vec<ChannelSnapshot> = {
        let chs = lock_unpoisoned(&audio.shadow_channels);
        chs.iter()
            .enumerate()
            .map(|(index, c)| ChannelSnapshot {
                index,
                program: c.program.clone(),
                mix: c.mix,
            })
            .collect()
    };
    let bus_config = lock_unpoisoned(&audio.shadow_bus_cfg).clone();
    let (banks, active_bank_id, presets, categories, data_dir, is_custom_data_dir) = {
        let bm = lock_unpoisoned(bank);
        let is_custom = match (
            std::fs::canonicalize(&bm.base_dir),
            std::fs::canonicalize(default_data_dir),
        ) {
            (Ok(a), Ok(b)) => a != b,
            _ => bm.base_dir != default_data_dir,
        };
        (
            bm.list_banks(),
            bm.active_bank_id.clone(),
            bm.list_presets(),
            bm.list_categories(),
            bm.base_dir.to_string_lossy().to_string(),
            is_custom,
        )
    };
    let mut macro_ccs = [0u8; NUM_MACROS];
    let mut macro_values = [0.0f32; NUM_MACROS];
    for i in 0..NUM_MACROS {
        macro_ccs[i] = audio.telemetry.macro_ccs[i].load(Ordering::Relaxed);
        macro_values[i] =
            (audio.telemetry.macro_values[i].load(Ordering::Relaxed) as f32) / 10000.0;
    }
    let bpm = (audio.telemetry.bpm_hundredths.load(Ordering::Relaxed) as f32) / 100.0;
    FullRackState {
        channels,
        bus_config,
        banks,
        active_bank_id,
        presets,
        categories,
        data_dir,
        is_custom_data_dir,
        macro_ccs,
        macro_values,
        bpm,
    }
}

/// Puts a program on a channel and returns it as applied. A program without any active
/// sequencer step keeps the sequence the channel already has (a generated sequence stays
/// available while presets are changed).
pub fn apply_channel_program(audio: &EngineCore, channel: usize, mut program: ChannelProgram) -> ChannelProgram {
    if channel >= NUM_CHANNELS {
        return program;
    }
    program.seq_inherited = !program.sequence.steps.iter().any(|s| s.active);
    if program.seq_inherited {
        program.sequence = lock_unpoisoned(&audio.shadow_channels)[channel].program.sequence.clone();
    }
    put_channel_program(audio, channel, &program);
    program
}

/// Waveform of a zone's sample in `bins` columns; `None` without the zone or its sample.
pub fn zone_waveform(audio: &EngineCore, channel: usize, zone: usize, bins: usize) -> Option<Waveform> {
    let sample = lock_unpoisoned(&audio.shadow_channels).get(channel)?.program.zones.get(zone)?.sample.clone()?;
    Some(waveform(&sample, bins))
}

/// Renames a bank preset and, among `channels`, the parts that hold it: their next SAVE then
/// overwrites the renamed preset instead of adding the old name again.
pub fn rename_bank_preset(
    audio: &EngineCore,
    bank: &Mutex<BankManager>,
    bank_id: &str,
    preset_index: usize,
    new_name: &str,
    channels: &[usize],
) -> Result<(), String> {
    let old = lock_unpoisoned(bank).rename_preset(bank_id, preset_index, new_name)?;
    let mut chs = lock_unpoisoned(&audio.shadow_channels);
    for &c in channels {
        if let Some(ch) = chs.get_mut(c).filter(|ch| ch.program.name == old) {
            ch.program.name = new_name.trim().to_string();
        }
    }
    Ok(())
}

/// Puts a program on a channel exactly as it is.
fn put_channel_program(audio: &EngineCore, channel: usize, program: &ChannelProgram) {
    {
        let mut chs = lock_unpoisoned(&audio.shadow_channels);
        chs[channel].mix.aux_a_send = program.fx.master_fx1_send.clamp(0.0, 1.0);
        chs[channel].mix.aux_b_send = program.fx.master_fx2_send.clamp(0.0, 1.0);
        chs[channel].program = program.clone();
    }
    lock_unpoisoned(&audio.filter_origin)[channel] = program.filter;
    audio.send(AudioCommand::SetChannelProgram {
        channel,
        program: Arc::new(program.clone()),
    });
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
/// Parts without a sequence keep the channel's, as when a preset is loaded.
pub fn apply_multi_setup(audio: &EngineCore, setup: MultiSetup) {
    apply_setup(audio, setup, false);
}

/// Restores a setup exactly as saved: nothing of what was on the parts stays.
pub fn restore_multi_setup(audio: &EngineCore, setup: MultiSetup) {
    apply_setup(audio, setup, true);
}

fn apply_setup(audio: &EngineCore, setup: MultiSetup, exact: bool) {
    audio.send(AudioCommand::SetBpm(setup.bpm));
    // published by the renderer too, but it may not be running yet when the state is read back
    audio.telemetry.bpm_hundredths.store((setup.bpm.clamp(30.0, 300.0) * 100.0).round() as u32, Ordering::Relaxed);
    *lock_unpoisoned(&audio.shadow_bus_cfg) = setup.bus_config.clone();
    audio.send(AudioCommand::SetBusConfig(setup.bus_config));

    for (i, m) in setup.macros.iter().take(NUM_MACROS).enumerate() {
        audio.telemetry.macro_ccs[i].store(m.cc.min(127), Ordering::Relaxed);
        audio.telemetry.macro_values[i].store((m.value.clamp(0.0, 1.0) * 10000.0) as u32, Ordering::Relaxed);
        audio.send(AudioCommand::SetMacroValue {
            index: i,
            value: m.value,
            channels: ALL_PARTS,
        });
    }

    // files saved before the PERFORMANCE page leave it as it is, a project goes back to none
    if let Some(p) = setup.performance.or(exact.then(Default::default)) {
        audio.set_performance(p, true);
    }

    for (ch_idx, entry) in setup.channels.into_iter().take(NUM_CHANNELS).enumerate() {
        if exact {
            put_channel_program(audio, ch_idx, &entry.program);
        } else {
            let _ = apply_channel_program(audio, ch_idx, entry.program);
        }
        lock_unpoisoned(&audio.shadow_channels)[ch_idx].mix = entry.mix;
        audio.send(AudioCommand::SetChannelMix {
            channel: ch_idx,
            mix: entry.mix,
        });
    }
}

/// The 16 parts, buses, macros and tempo.
pub fn current_setup(audio: &EngineCore, name: &str) -> MultiSetup {
    let chs = lock_unpoisoned(&audio.shadow_channels).clone();
    let bus_cfg = lock_unpoisoned(&audio.shadow_bus_cfg).clone();
    let bpm = (audio.telemetry.bpm_hundredths.load(Ordering::Relaxed) as f32) / 100.0;
    let mut macro_ccs = [0u8; NUM_MACROS];
    let mut macro_vals = [0.0f32; NUM_MACROS];
    for i in 0..NUM_MACROS {
        macro_ccs[i] = audio.telemetry.macro_ccs[i].load(Ordering::Relaxed);
        macro_vals[i] = (audio.telemetry.macro_values[i].load(Ordering::Relaxed) as f32) / 10000.0;
    }
    let setup = BankManager::build_multi_setup(
        name.to_string(),
        bpm,
        &chs,
        &bus_cfg,
        &macro_ccs,
        &macro_vals,
    );
    MultiSetup { performance: Some(audio.performance()), ..setup }
}

/// [`current_setup`] as the standalone app's session file.
pub fn current_session_json(audio: &EngineCore) -> Result<String, String> {
    serde_json::to_string_pretty(&current_setup(audio, "Last Session"))
        .map_err(|e| format!("Failed to serialize Multi-Setup: {}", e))
}

/// `cfg` with the live LATCH states and learned CCs.
pub fn live_split(audio: &EngineCore, mut cfg: KeyboardSplit) -> KeyboardSplit {
    let t = &audio.telemetry;
    for (i, s) in cfg.splits.iter_mut().enumerate() {
        s.latch = t.split_latch_on[i].load(Ordering::Relaxed);
        s.latch_cc = t.split_ccs[i].load(Ordering::Relaxed);
    }
    cfg
}

/// SEQ armed / disarmed by a MIDI CC in the engine: keeps the control-plane parts in step.
/// `seen` holds the last value of `SharedTelemetry::seq_arm` applied.
pub fn sync_seq_arm(audio: &EngineCore, seen: &AtomicU32) {
    let now = audio.telemetry.seq_arm.load(Ordering::Relaxed);
    if seen.swap(now, Ordering::Relaxed) != now {
        for (c, ch) in lock_unpoisoned(&audio.shadow_channels).iter_mut().enumerate() {
            ch.mix.seq_enabled = now & (1 << c) != 0;
        }
    }
}

/// The learned drum / SEQ ARM controls, read by the MIDI thread.
pub fn apply_drum_learn(audio: &EngineCore, map: Vec<DmLearn>) {
    audio.telemetry.dm_learn_any.store(!map.is_empty(), Ordering::Relaxed);
    *lock_unpoisoned(&audio.telemetry.dm_learn) = map;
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
        load_program_change(audio, bank, channel, bank_sel, pc);
    }
}

/// Loads the preset of a MIDI Program Change on a part (reads the disk).
pub fn load_program_change(audio: &EngineCore, bank: &Mutex<BankManager>, channel: usize, bank_sel: u16, pc: u8) {
    // PC unticked in the MIXER: this channel ignores Program Change
    if !lock_unpoisoned(&audio.shadow_channels)[channel].mix.pc_enabled {
        audio.telemetry.push_midi_log(
            (channel + 1) as u8,
            "PC OFF",
            format!("C{:X} {:02X}", channel, pc),
            "Program Change ignored (PC off for this channel in the MIXER)".to_string(),
        );
        return;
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
