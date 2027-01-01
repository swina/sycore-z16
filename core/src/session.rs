//! Whole-state operations on the engine that any host needs: putting presets, Multi-Setups, the
//! keyboard split and the drum machine on it, and reading the 16 parts back as JSON.

use crate::audio_engine::{AudioCommand, BusMatrixConfig, EngineCore, ALL_PARTS};
use crate::bank_manager::{normalize_display_path, BankInfo, BankManager, MultiSetup, PresetSummary};
use crate::drum_machine::{DmLearn, DrumConfig, FillMode};
use crate::keyboard_split::{KeyboardSplit, NO_CC, SPLIT_LATCH_MAX};
use crate::lock_unpoisoned;
use crate::shared_file::SharedLists;
use crate::modulation_matrix::NUM_MACROS;
use crate::performance::PerfConfig;
use crate::voice_engine::{waveform, ChannelMix, ChannelProgram, ChannelRuntime, Waveform, NUM_CHANNELS};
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

/// The user's patterns of the Drum Machine.
pub fn shared_drum_patterns(app_dir: &Path) -> SharedLists {
    SharedLists::new(app_dir.join("drum_patterns.json"), serde_json::json!([]))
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
/// In a PERFORMANCE that is on, a part with sequences on its pads keeps the one it has: the preset
/// is only its sound.
pub fn apply_loaded_preset(audio: &EngineCore, channel: usize, mut program: ChannelProgram) -> ChannelProgram {
    if plays_from_pads(audio, channel) {
        program.sequence = Default::default(); // none of its own: the channel's stays
        program.seq_armed = lock_unpoisoned(&audio.shadow_channels)[channel].mix.seq_enabled;
    }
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

fn plays_from_pads(audio: &EngineCore, channel: usize) -> bool {
    let cfg = lock_unpoisoned(&audio.shadow_perf);
    cfg.enabled && channel < NUM_CHANNELS && cfg.pads.iter().flatten().any(|p| p.part as usize == channel && p.seqs.iter().any(Option::is_some))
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
        (0..NUM_CHANNELS).for_each(|c| audio.telemetry.set_part_macro(c, i, m.value));
    }
    for (c, own) in setup.part_macros.iter().enumerate().take(NUM_CHANNELS) {
        for (i, &v) in own.iter().enumerate() {
            if setup.macros.get(i).is_none_or(|m| (m.value - v).abs() > 1e-4) {
                set_part_macro(audio, c, i, v);
            }
        }
    }

    // files saved before the PERFORMANCE page leave it as it is, a project goes back to none
    if let Some(p) = setup.performance.or(exact.then(Default::default)) {
        *lock_unpoisoned(&audio.perf_presets) = setup.perf_presets;
        lock_unpoisoned(&audio.pad_sounds).clear();
        lock_unpoisoned(&audio.perf_undo).clear();
        *lock_unpoisoned(&audio.perf_wait) = None;
        audio.telemetry.perf_stage_next.store(255, Ordering::Relaxed);
        audio.telemetry.perf_stage.store(255, Ordering::Relaxed);
        *lock_unpoisoned(&audio.perf_base) = None;
        audio.send(AudioCommand::PerfStage(None));
        audio.set_performance(p, true);
        crate::takes::restore(audio, setup.takes);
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
    let performance = audio.performance();
    MultiSetup { perf_presets: used_presets(audio, &performance), takes: crate::takes::used(audio, &performance), performance: Some(performance), part_macros: own_macros(audio), ..setup }
}

/// MIDI A..P of the parts, or nothing if they are the general ones on all of them.
pub fn own_macros(audio: &EngineCore) -> Vec<[f32; NUM_MACROS]> {
    let t = &audio.telemetry;
    let general: [f32; NUM_MACROS] = std::array::from_fn(|i| t.macro_values[i].load(Ordering::Relaxed) as f32 / 10000.0);
    let parts: Vec<_> = (0..NUM_CHANNELS).map(|c| t.macros_of(c)).collect();
    let same = parts.iter().flat_map(|p| p.iter().zip(&general)).all(|(a, b)| (a - b).abs() < 2e-4);
    if same { Vec::new() } else { parts }
}

/// Moves MIDI A..P (`index`) of one part only.
pub(crate) fn set_part_macro(audio: &EngineCore, part: usize, index: usize, value: f32) {
    audio.telemetry.set_part_macro(part, index, value);
    audio.send(AudioCommand::SetPartMacro { part, index, value });
}

/// The sound of a part, as it is now, on another one too, with its MIDI A..P. The sequence, the volume and the rest of
/// the other part stay.
pub fn copy_sound(audio: &EngineCore, from: usize, to: usize) -> Result<(), String> {
    if from >= NUM_CHANNELS || to >= NUM_CHANNELS || from == to {
        return Err("Invalid part".to_string());
    }
    let program = {
        let chs = lock_unpoisoned(&audio.shadow_channels);
        let own = &chs[to];
        ChannelProgram { sequence: own.program.sequence.clone(), seq_armed: own.mix.seq_enabled, seq_inherited: own.program.seq_inherited, ..chs[from].program.clone() }
    };
    let origin = lock_unpoisoned(&audio.filter_origin)[from];
    put_channel_program(audio, to, &program);
    lock_unpoisoned(&audio.filter_origin)[to] = origin;
    for (i, v) in audio.telemetry.macros_of(from).into_iter().enumerate() {
        set_part_macro(audio, to, i, v);
    }
    let idx = &audio.telemetry.ch_preset_idx;
    idx[to].store(idx[from].load(Ordering::Relaxed), Ordering::Relaxed);
    Ok(())
}

/// Pads `a` and `b` of the PERFORMANCE (0-7) change places, and so do their parts: the number of a part stays that
/// of its place, and with it its MIDI channel. Sounds, mixer, sequences, stages and takes go along. The DRUMS and a
/// part that isn't on the pad of its number keep theirs. The parts that changed over, if any, are for who has
/// the drums and the split. Only with the transport stopped.
pub fn perf_move_pad(audio: &EngineCore, a: usize, b: usize) -> Result<Option<(u8, u8)>, String> {
    use crate::performance::{PERF_DRUMS, PERF_PADS};
    if a == b || a >= PERF_PADS || b >= PERF_PADS {
        return Err("Invalid pad".to_string());
    }
    let t = &audio.telemetry;
    if t.perf_playing.load(Ordering::Relaxed) {
        return Err("Stop the performance first".to_string());
    }
    let mut setup = current_setup(audio, "");
    let Some(cfg) = setup.performance.as_mut() else { return Err("No performance".to_string()) };
    let part = |i: usize| cfg.pads[i].as_ref().map(|p| p.part);
    let used = |n: usize| cfg.pads.iter().flatten().any(|p| p.part as usize == n);
    // a free pad stands for the part with its number, if that is on no other pad
    let over = match (part(a), part(b)) {
        (None, None) => return Err("The pads are free".to_string()),
        (Some(x), Some(y)) if x != PERF_DRUMS && y != PERF_DRUMS => Some((x, y)),
        (Some(x), None) if x as usize == a && !used(b) => Some((x, b as u8)),
        (None, Some(y)) if y as usize == b && !used(a) => Some((a as u8, y)),
        _ => None,
    };
    let now = |p: u8| match over {
        Some((x, y)) if p == x => y,
        Some((x, y)) if p == y => x,
        _ => p,
    };
    let unsaved: Vec<u8> = cfg.pads.iter().flatten().filter(|p| p.has_presets() && pad_unsaved(audio, p.part)).map(|p| now(p.part)).collect();
    cfg.pads.swap(a, b);
    cfg.pads.iter_mut().flatten().for_each(|p| p.part = now(p.part));
    for s in cfg.stages.iter_mut().flatten() {
        s.pads.resize(PERF_PADS, None);
        s.values.resize(PERF_PADS, Vec::new());
        s.pads.swap(a, b);
        s.values.swap(a, b);
        s.pads.iter_mut().flatten().for_each(|p| p.part = now(p.part));
    }
    cfg.selected = match cfg.selected as usize {
        s if s == a => b as u8,
        s if s == b => a as u8,
        s => s as u8,
    };
    let preset_parts: Vec<u8> = cfg.pads.iter().flatten().filter(|p| p.has_presets()).map(|p| p.part).collect();
    setup.takes.iter_mut().flatten().for_each(|s| s.take.part = now(s.take.part));
    let mut origins = *lock_unpoisoned(&audio.filter_origin);
    if let Some((x, y)) = over {
        let (x, y) = (x as usize, y as usize);
        setup.channels.swap(x, y);
        origins.swap(x, y);
        if !setup.part_macros.is_empty() {
            setup.part_macros.swap(x, y);
        }
        let idx = &t.ch_preset_idx;
        let was = idx[x].swap(idx[y].load(Ordering::Relaxed), Ordering::Relaxed);
        idx[y].store(was, Ordering::Relaxed);
    }
    let stage = t.perf_stage.load(Ordering::Relaxed);
    restore_multi_setup(audio, setup);
    *lock_unpoisoned(&audio.filter_origin) = origins;
    lock_unpoisoned(&audio.perf_before).iter_mut().for_each(|b| *b = None);
    preset_parts.iter().for_each(|&p| pad_sound_is(audio, p, unsaved.contains(&p)));
    if stage != 255 {
        t.perf_stage.store(stage, Ordering::Relaxed);
        audio.send(AudioCommand::PerfStage(Some(stage)));
        crate::perf_controls::set_base(audio);
    }
    t.perf_ctl_rev.fetch_add(1, Ordering::Relaxed);
    t.perf_rev.fetch_add(1, Ordering::Relaxed);
    Ok(over)
}

pub fn renamed(setup: MultiSetup, name: &str) -> MultiSetup {
    MultiSetup { name: name.to_string(), ..setup }
}

/// The sounds of the presets that are on the pads.
pub fn used_presets(audio: &EngineCore, cfg: &PerfConfig) -> Vec<crate::bank_manager::PerfPresetSound> {
    let used: Vec<u32> = cfg.pads.iter().flatten().flat_map(|p| p.presets.iter().flatten()).map(|p| p.id).collect();
    lock_unpoisoned(&audio.perf_presets).iter().filter(|p| used.contains(&p.id)).cloned().collect()
}

/// Result of [`performance_sounds_to_bank`].
#[derive(Debug, Clone, Serialize)]
pub struct SoundsSaved {
    pub added: Vec<String>,
    /// The bank has a preset with this name
    pub there: Vec<String>,
}

/// Saves the sounds of the performance as presets of the active bank: those of the parts on the pads,
/// as they are now, and the presets of the played part. Not the drum kit. Only the sounds: with a
/// sequence in it, a preset would put it on the part where it is loaded.
pub fn performance_sounds_to_bank(audio: &EngineCore, bank: &Mutex<BankManager>) -> Result<SoundsSaved, String> {
    let cfg = audio.performance();
    let presets = used_presets(audio, &cfg);
    let mut sounds: Vec<ChannelProgram> = Vec::new();
    {
        let chs = lock_unpoisoned(&audio.shadow_channels);
        for pad in cfg.pads.iter().flatten().filter(|p| p.part != crate::performance::PERF_DRUMS) {
            let ids: Vec<u32> = pad.presets.iter().flatten().map(|p| p.id).collect();
            sounds.push(chs[pad.part as usize].program.clone());
            sounds.extend(presets.iter().filter(|p| ids.contains(&p.id)).map(|p| p.program.clone()));
        }
    }
    let mut names: Vec<String> = Vec::new();
    sounds.retain_mut(|p| {
        let name = p.name.to_lowercase();
        let new = !names.contains(&name);
        names.push(name);
        (p.sequence, p.seq_armed, p.seq_inherited) = (Default::default(), false, false);
        new
    });
    if sounds.is_empty() {
        return Err("No part on the pads".into());
    }
    let (added, there) = lock_unpoisoned(bank).add_new_presets(sounds)?;
    Ok(SoundsSaved { added, there })
}

/// Puts a preset of the active bank on pad 9-16 of a part (`None`: the sound it has now).
pub fn perf_assign_preset(audio: &EngineCore, bank: &Mutex<BankManager>, pad: usize, slot: usize, preset: Option<usize>) -> Result<(), String> {
    use crate::performance::{PerfPreset, PERF_DRUMS, PERF_SLOTS};
    let cfg = audio.performance();
    let part = cfg.pads.get(pad).and_then(|p| p.as_ref()).map(|p| p.part).filter(|p| *p != PERF_DRUMS && slot < PERF_SLOTS).ok_or("No part on this pad")?;
    let program = match preset {
        Some(i) => lock_unpoisoned(bank).load_preset_by_index(i)?,
        None => {
            let ch = &mut lock_unpoisoned(&audio.shadow_channels)[part as usize];
            ch.program.seq_armed = ch.mix.seq_enabled; // as SAVE does
            ch.program.clone()
        }
    };
    let mut sounds = lock_unpoisoned(&audio.perf_presets);
    let id = sounds.iter().map(|p| p.id).max().unwrap_or(0) + 1;
    let shown = PerfPreset { id, name: program.name.clone(), category: program.category.clone() };
    sounds.push(crate::bank_manager::PerfPresetSound { id, program });
    drop(sounds);
    audio.edit_performance(|c| {
        if let Some(p) = &mut c.pads[pad] {
            p.presets.resize(PERF_SLOTS, None);
            p.presets[slot] = Some(shown);
            if preset.is_none() {
                p.slot = Some(slot as u8);
            } else if p.slot == Some(slot as u8) {
                p.slot = None; // another sound: not the one the part has
            }
        }
    });
    if preset.is_none() {
        pad_sound_is(audio, part, false);
    }
    audio.telemetry.perf_rev.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

/// The preset pad that a part has on takes the sound as it is now: it was saved, or a stage was stored with
/// it. Without this the pad, that has a copy of its own, would bring the old sound back. `name`: of the
/// preset the part had, before a new one was given in saving; another preset loaded meanwhile is not the pad's.
pub fn keep_on_pad(audio: &EngineCore, part: usize, name: &str) {
    let cfg = audio.performance();
    let found = cfg.pads.iter().enumerate().find_map(|(i, p)| {
        let p = p.as_ref().filter(|p| p.part as usize == part)?;
        let slot = p.slot?;
        let preset = p.presets.get(slot as usize)?.as_ref()?;
        crate::perf_view::has_preset(p, slot, &preset.name, name).then_some((i, slot as usize, preset.id))
    });
    let Some((pad, slot, id)) = found else { return };
    let now = {
        let ch = &lock_unpoisoned(&audio.shadow_channels)[part];
        ChannelProgram { seq_armed: ch.mix.seq_enabled, ..ch.program.clone() }
    };
    // UNDO of EDIT may go back to the sound of before: then it stays, and this is another one
    let undone = lock_unpoisoned(&audio.perf_undo).iter().any(|u| u.preset.as_ref().is_some_and(|p| p.id == id));
    let mut sounds = lock_unpoisoned(&audio.perf_presets);
    let id = if undone { sounds.iter().map(|s| s.id).max().unwrap_or(0) + 1 } else { id };
    match sounds.iter_mut().find(|s| s.id == id) {
        Some(s) => s.program = now.clone(),
        None => sounds.push(crate::bank_manager::PerfPresetSound { id, program: now.clone() }),
    }
    drop(sounds);
    audio.edit_performance(|c| {
        if let Some(Some(p)) = c.pads[pad].as_mut().and_then(|p| p.presets.get_mut(slot)) {
            (p.id, p.name, p.category) = (id, now.name, now.category);
        }
    });
    pad_sound_is(audio, part as u8, false);
    audio.telemetry.perf_rev.fetch_add(1, Ordering::Relaxed);
}

/// The sound of a part when its preset pad put it on, or when it was last saved or stored.
pub struct PadSoundNow {
    part: u8,
    program: ChannelProgram,
    /// Changed before a stage moved its encoders: `program` has them, and not the change
    changed: bool,
}

/// From now this is the sound of the pad. `changed`: it has a change that the pad hasn't.
fn pad_sound_is(audio: &EngineCore, part: u8, changed: bool) {
    let channels = lock_unpoisoned(&audio.shadow_channels);
    let program = channels[part as usize].program.clone();
    let mut all = lock_unpoisoned(&audio.pad_sounds);
    all.retain(|s| s.part != part);
    all.push(PadSoundNow { part, program, changed });
}

fn pad_unsaved(audio: &EngineCore, part: u8) -> bool {
    let channels = lock_unpoisoned(&audio.shadow_channels);
    let all = lock_unpoisoned(&audio.pad_sounds);
    all.iter().find(|s| s.part == part).is_some_and(|s| s.changed || !s.program.sounds_as(&channels[part as usize].program))
}

/// Which parts have a change that touching their pad again would lose.
fn watch_pads(audio: &EngineCore) {
    // never both locks in this order
    let on_pads: Vec<(u8, String)> = lock_unpoisoned(&audio.shadow_perf).pads.iter().flatten().filter_map(|p| Some((p.part, p.presets.get(p.slot? as usize)?.as_ref()?.name.clone()))).collect();
    let played: Vec<u8> = {
        let chs = lock_unpoisoned(&audio.shadow_channels);
        on_pads.into_iter().filter(|(part, name)| chs.get(*part as usize).is_some_and(|c| c.program.name == *name)).map(|(part, _)| part).collect()
    };
    {
        // from a file: as it is. Both locks, or a pad pressed meanwhile would be written over
        let channels = lock_unpoisoned(&audio.shadow_channels);
        let mut all = lock_unpoisoned(&audio.pad_sounds);
        for &part in &played {
            if !all.iter().any(|s| s.part == part) {
                all.push(PadSoundNow { part, program: channels[part as usize].program.clone(), changed: false });
            }
        }
    }
    let now = played.iter().filter(|p| pad_unsaved(audio, **p)).fold(0u32, |m, p| m | 1 << p);
    audio.telemetry.pads_unsaved.store(now, Ordering::Relaxed);
}

/// What EDIT puts on a preset pad.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub enum PadSound {
    /// A preset of the active bank
    Bank(usize),
    /// The sound the part has now
    Own,
    Free,
}

/// A preset pad and its part before an edit.
#[derive(Debug, Clone)]
pub struct PadSoundUndo {
    pad: usize,
    part: u8,
    slot: usize,
    preset: Option<crate::performance::PerfPreset>,
    chosen: Option<u8>,
    program: ChannelProgram,
    armed: bool,
}

const PAD_UNDOS: usize = 50;

/// EDIT: changes a preset pad, and the part takes the new sound. [`perf_undo_pad`] goes back.
pub fn perf_edit_pad(audio: &EngineCore, bank: &Mutex<BankManager>, pad: usize, slot: usize, sound: PadSound) -> Result<(), String> {
    use crate::performance::{PERF_DRUMS, PERF_SLOTS};
    let cfg = audio.performance();
    let was = cfg.pads.get(pad).and_then(|p| p.as_ref()).filter(|p| p.part != PERF_DRUMS && slot < PERF_SLOTS).ok_or("No part on this pad")?;
    let (program, armed) = {
        let ch = &lock_unpoisoned(&audio.shadow_channels)[was.part as usize];
        (ch.program.clone(), ch.mix.seq_enabled)
    };
    let undo = PadSoundUndo {
        pad,
        part: was.part,
        slot,
        preset: was.presets.get(slot).cloned().flatten(),
        chosen: was.slot,
        program,
        armed,
    };
    match sound {
        PadSound::Bank(i) => {
            perf_assign_preset(audio, bank, pad, slot, Some(i))?;
            perf_show_preset(audio, pad, slot);
            audio.telemetry.ch_preset_idx[was.part as usize].store(i as u32, Ordering::Relaxed);
        }
        PadSound::Own => perf_assign_preset(audio, bank, pad, slot, None)?,
        PadSound::Free => set_pad_preset(audio, pad, slot, None, was.slot.filter(|s| *s as usize != slot)),
    }
    let mut undos = lock_unpoisoned(&audio.perf_undo);
    if undos.len() == PAD_UNDOS {
        undos.remove(0);
    }
    undos.push(undo);
    Ok(())
}

/// EDIT: the part takes the sound of a preset pad. Unlike a press, it never switches the part.
pub fn perf_show_preset(audio: &EngineCore, pad: usize, slot: usize) {
    if let Some(p) = audio.performance().pads.get(pad).and_then(|p| p.as_ref()) {
        put_pad_preset(audio, pad, p, slot as u8);
    }
}

/// Takes back the last [`perf_edit_pad`]: the pad, and the sound the part had. The pad and slot, if there was one.
pub fn perf_undo_pad(audio: &EngineCore) -> Option<(usize, usize)> {
    let cfg = audio.performance();
    loop {
        let u = lock_unpoisoned(&audio.perf_undo).pop()?;
        if cfg.pads[u.pad].as_ref().is_none_or(|p| p.part != u.part) {
            continue; // the pad has another part since
        }
        set_pad_preset(audio, u.pad, u.slot, u.preset, u.chosen);
        put_part_sound(audio, u.part as usize, u.program, true, u.armed);
        return Some((u.pad, u.slot));
    }
}

fn set_pad_preset(audio: &EngineCore, pad: usize, slot: usize, preset: Option<crate::performance::PerfPreset>, chosen: Option<u8>) {
    audio.edit_performance(|c| {
        if let Some(p) = &mut c.pads[pad] {
            p.presets.resize(crate::performance::PERF_SLOTS, None);
            p.presets[slot] = preset;
            p.slot = chosen;
        }
    });
    audio.telemetry.perf_rev.fetch_add(1, Ordering::Relaxed);
}

/// Gives a part the preset of its pad 9-16. SEQ is armed only if the preset is, and then with its own
/// sequence; otherwise the part's sequence stays, disarmed.
fn put_pad_preset(audio: &EngineCore, i: usize, pad: &crate::performance::PerfPad, slot: u8) {
    let Some(Some(p)) = pad.presets.get(slot as usize) else { return };
    let Some(program) = lock_unpoisoned(&audio.perf_presets).iter().find(|s| s.id == p.id).map(|s| s.program.clone()) else { return };
    let armed = program.seq_armed;
    let own = armed && program.sequence.steps.iter().any(|s| s.active);
    put_part_sound(audio, pad.part as usize, program, own, armed);
    choose_slot(audio, i, Some(slot));
    pad_sound_is(audio, pad.part, false);
}

/// `own`: with the sequence of the program, not the one the part has.
fn put_part_sound(audio: &EngineCore, part: usize, mut program: ChannelProgram, own: bool, armed: bool) {
    if !own {
        let ch = &lock_unpoisoned(&audio.shadow_channels)[part];
        program.sequence = ch.program.sequence.clone();
        program.seq_inherited = ch.program.seq_inherited;
    }
    put_channel_program(audio, part, &program);
    let mix = {
        let ch = &mut lock_unpoisoned(&audio.shadow_channels)[part];
        ch.mix.seq_enabled = armed;
        ch.mix
    };
    audio.send(AudioCommand::SetChannelMix { channel: part, mix });
    audio.telemetry.perf_seq_rev.fetch_add(1, Ordering::Relaxed);
    audio.telemetry.perf_ctl_rev.fetch_add(1, Ordering::Relaxed);
}

/// What of a stage the engine doesn't do on the change by itself.
#[derive(Debug, Clone)]
pub struct StageWait {
    stage: crate::performance::PerfStage,
    /// 16th it was asked on, and the one of the change
    from: u32,
    until: u32,
}

/// Hears the takes, and completes a stage when its change has come. Called again and again by the control thread.
pub fn perf_tick(audio: &EngineCore) {
    takes_tick(audio);
    // a few times a second is enough for a light
    if audio.telemetry.pad_watch.fetch_add(1, Ordering::Relaxed) % 16 == 0 {
        watch_pads(audio);
    }
    let mut wait = lock_unpoisoned(&audio.perf_wait);
    let Some(w) = &*wait else { return };
    let t = &audio.telemetry;
    let pos = t.perf_pos.load(Ordering::Relaxed);
    if t.perf_playing.load(Ordering::Relaxed) {
        let parts = w.stage.pads.iter().flatten().fold(0u32, |m, p| m | 1 << p.part);
        let moving = (t.perf_pending.load(Ordering::Relaxed) | t.perf_seq_pending.load(Ordering::Relaxed)) & parts != 0;
        if moving || (w.from..w.until).contains(&pos) {
            return;
        }
    }
    let Some(w) = wait.take() else { return };
    drop(wait);
    stage_sounds(audio, &w.stage);
    t.perf_stage_next.store(255, Ordering::Relaxed);
}

/// What the audio thread records for the stages, and the presets that the takes ask for.
fn takes_tick(audio: &EngineCore) {
    if audio.take_news.1.is_empty() {
        return;
    }
    let cfg = audio.performance();
    let pad_of = |part: u8| cfg.pads.iter().enumerate().find_map(|(i, p)| p.as_ref().filter(|p| p.part == part && p.has_presets()).map(|p| (i, p)));
    crate::takes::listen(
        audio,
        |part| pad_of(part)?.1.slot,
        |part, slot| {
            if let Some((i, pad)) = pad_of(part).filter(|(_, pad)| !plays_preset(audio, pad, slot)) {
                put_pad_preset(audio, i, pad, slot);
                audio.telemetry.perf_rev.fetch_add(1, Ordering::Relaxed);
            }
        },
    );
}

/// The presets of the played part, then encoders and volumes.
fn stage_sounds(audio: &EngineCore, stage: &crate::performance::PerfStage) {
    let cfg = audio.performance();
    for (i, pad) in cfg.pads.iter().enumerate() {
        let (Some(pad), Some(Some(want))) = (pad, stage.pads.get(i)) else { continue };
        if pad.part != want.part {
            continue;
        }
        if let (true, Some(slot)) = (pad.has_presets() && want.on, want.slot) {
            if !plays_preset(audio, pad, slot) {
                put_pad_preset(audio, i, pad, slot);
            }
        }
        if let Some(values) = stage.values.get(i) {
            let changed = pad.has_presets() && pad_unsaved(audio, pad.part);
            crate::perf_controls::recall(audio, &cfg, i, values);
            if pad.has_presets() {
                pad_sound_is(audio, pad.part, changed);
            }
        }
    }
    crate::perf_controls::set_base(audio);
    audio.telemetry.perf_ctl_rev.fetch_add(1, Ordering::Relaxed);
    audio.telemetry.perf_rev.fetch_add(1, Ordering::Relaxed);
}

fn plays_preset(audio: &EngineCore, pad: &crate::performance::PerfPad, slot: u8) -> bool {
    let chs = lock_unpoisoned(&audio.shadow_channels);
    pad.presets.get(slot as usize).and_then(|p| p.as_ref()).is_some_and(|p| crate::perf_view::has_preset(pad, slot, &p.name, &chs[pad.part as usize].program.name))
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

/// What a MIDI message asks that can't be done on the MIDI or audio thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    ProgramChange { channel: usize, bank_sel: u16, pc: u8 },
    /// A control of the PERFORMANCE page (`performance::PA_*`)
    Perform(u8),
    /// One of its encoders or sliders moved (`perf_controls`); the value is in `SharedTelemetry::perf_ctl`
    PerformValue(u8),
}

pub fn handle_control(audio: &EngineCore, bank: &Mutex<BankManager>, c: Control) {
    match c {
        Control::ProgramChange { channel, bank_sel, pc } => load_program_change(audio, bank, channel, bank_sel, pc),
        Control::Perform(action) => perf_press(audio, action),
        Control::PerformValue(ctl) => crate::perf_controls::set_from_midi(audio, ctl),
    }
}

/// Serves what the parser queued, until every sender is dropped. Run it on its own thread.
pub fn run_controls(audio: &EngineCore, bank: &Mutex<BankManager>, rx: Receiver<Control>) {
    loop {
        match rx.recv_timeout(std::time::Duration::from_millis(10)) {
            Ok(c) => handle_control(audio, bank, c),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
        }
        perf_tick(audio);
    }
}

/// What the first of two quick presses did, for the second to undo it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pressed {
    Other,
    SwitchedOff,
    /// Put a sequence in loop; the part was on already?
    Looped { was_on: bool },
    /// Touched a take, for the so many-th time in a row
    Take(u8),
}

/// Two presses of a pad within this time: the sequence plays a single time.
const DOUBLE_PRESS: std::time::Duration = std::time::Duration::from_millis(350);

/// A control of the PERFORMANCE page pressed, on the screen or from MIDI.
pub fn perf_press(audio: &EngineCore, action: u8) {
    use crate::performance::*;
    let t = &audio.telemetry;
    let now = std::time::Instant::now();
    let last = lock_unpoisoned(&audio.perf_last).replace((action, now, Pressed::Other));
    // the press before was the first of two
    let first = last.filter(|(a, at, _)| *a == action && now - *at < DOUBLE_PRESS);
    if first.is_some() {
        *lock_unpoisoned(&audio.perf_last) = None; // a third press starts again
    }
    let cfg = audio.performance();
    let pad = action.wrapping_sub(PA_PAD) as usize;
    match action {
        PA_PLAY => {
            use crate::performance::PerfStop;
            let tr = cfg.transport;
            return audio.send(if !t.perf_playing.load(Ordering::Relaxed) {
                AudioCommand::PerfStart { fade: if tr.fade_in_on { tr.fade_in } else { 0.0 } }
            } else if t.perf_stopping.load(Ordering::Relaxed) || tr.stop == PerfStop::Now {
                AudioCommand::SeqTransport { play: false } // STOP again: without waiting
            } else {
                AudioCommand::PerfStop { fade: (tr.stop == PerfStop::FadeOut).then_some(tr.fade_out), bars: tr.stop_bars }
            });
        }
        PA_EDIT => {
            t.perf_edit.fetch_add(1, Ordering::Relaxed);
            return;
        }
        PA_ENABLE => match audio.perf_switch.get() {
            Some(switch) => switch(!cfg.enabled),
            None => audio.set_performance(PerfConfig { enabled: !cfg.enabled, ..cfg }, false),
        },
        PA_SOLO => {
            if !cfg.enabled {
                return;
            }
            t.perf_solo.fetch_xor(true, Ordering::Relaxed);
            audio.solo_selected();
        }
        PA_TAKE => {
            let keys = t.midi_in_parts[0].load(Ordering::Relaxed) as u32;
            let part = cfg.pads.iter().flatten().find(|p| p.is_played(keys)).map(|p| p.part);
            let on = matches!(t.take_state.load(Ordering::Relaxed), crate::takes::REC_ARMED | crate::takes::REC_ON);
            // with no stage on there is nothing to record it for: the page says so
            let ready = cfg.enabled && t.perf_stage.load(Ordering::Relaxed) != 255;
            return audio.send(AudioCommand::RecTake(part.filter(|_| ready && !on)));
        }
        PA_CHANGE => audio.set_performance(PerfConfig { quant: cfg.quant.next(), ..cfg }, false),
        PA_STORE => {
            t.perf_store.fetch_xor(true, Ordering::Relaxed);
        }
        a if (PA_STAGE..PA_STORE).contains(&a) => {
            let n = (a - PA_STAGE) as usize;
            if t.perf_store.swap(false, Ordering::Relaxed) {
                // the sound too, not only what the encoders move
                for pad in cfg.pads.iter().flatten().filter(|p| p.has_presets()) {
                    let name = lock_unpoisoned(&audio.shadow_channels)[pad.part as usize].program.name.clone();
                    keep_on_pad(audio, pad.part as usize, &name);
                }
                let stage = stage_now(audio, &cfg);
                audio.edit_performance(|c| {
                    let name = c.stages[n].take().map(|old| old.name).unwrap_or_default();
                    c.stages[n] = Some(crate::performance::PerfStage { name, ..stage });
                });
                crate::perf_controls::set_base(audio);
                t.perf_ctl_rev.fetch_add(1, Ordering::Relaxed);
                t.perf_stage.store(n as u8, Ordering::Relaxed);
                audio.send(AudioCommand::PerfStage(Some(n as u8)));
            } else if let (true, Some(stage)) = (cfg.enabled, &cfg.stages[n]) {
                t.perf_stage.store(n as u8, Ordering::Relaxed);
                audio.send(AudioCommand::PerfStage(Some(n as u8)));
                perf_stage(audio, &cfg, stage, n as u8);
            }
        }
        PA_PREV | PA_NEXT => audio.edit_performance(|c| c.step_selected(action == PA_PREV)),
        _ if pad >= PERF_PADS && pad < PERF_PADS + PERF_SLOTS && t.perf_shift.load(Ordering::Relaxed) => {
            // SHIFT: the page writes a new sequence on the pad (the generators are there)
            let n = t.perf_gen.load(Ordering::Relaxed) / 8 + 1;
            t.perf_gen.store(n.wrapping_mul(8) + (pad - PERF_PADS) as u32, Ordering::Relaxed);
            return;
        }
        _ if pad < PERF_PADS => {
            let Some(p) = &cfg.pads[pad] else { return };
            audio.edit_performance(|c| c.selected = pad as u8);
            // of a part without presets, whose pads 9-16 have nothing: the take is switched here
            if !p.has_presets() && (cfg.selected as usize == pad || first.is_some()) && touch_take(audio, &cfg, p, action, first.map(|(_, _, did)| did)) == Some(true) {
                t.perf_rev.fetch_add(1, Ordering::Relaxed);
                return;
            }
            // it only selects: a part enters and leaves with its sequences or presets, on the lower
            // pads. One that has none is switched by touching it again
            if !p.has_sequences() && !p.has_presets() && cfg.selected as usize == pad && cfg.enabled && !t.perf_shift.load(Ordering::Relaxed) {
                audio.send(AudioCommand::PerfToggle { pad: p.part as usize });
            }
        }
        _ if pad < PERF_PADS + PERF_SLOTS => perf_slot(audio, &cfg, (pad - PERF_PADS) as u8, first.map(|(_, _, did)| did)),
        _ => return,
    }
    t.perf_rev.fetch_add(1, Ordering::Relaxed);
}

/// A drum configuration read from a file: stopped, on the pattern that was selected (the general PLAY
/// starts from it).
pub fn cue_drums(audio: &EngineCore, cfg: &DrumConfig) {
    audio.telemetry.dm_pattern.store(cfg.active, Ordering::Relaxed); // the renderer may not be running yet
    audio.send(AudioCommand::DrumTransport { play: false, selected: cfg.active });
}

/// The name a performance is saved with, and what the list will say of it (`None`: as it was).
pub fn name_performance(audio: &EngineCore, name: &str, info: Option<crate::performance::PerfInfo>) {
    audio.edit_performance(|p| {
        p.name = name.to_string();
        if let Some(info) = info {
            p.info = info;
        }
        *p = std::mem::take(p).sanitize();
    });
}

/// A performance about to go on: the parts played from preset pads have SEQ as their preset has it: files
/// written when a pad left it as the preset before had it. Those with sequences on the pads are not touched.
pub fn arm_as_presets(setup: &mut MultiSetup) {
    let Some(p) = &setup.performance else { return };
    for pad in p.pads.iter().flatten().filter(|p| p.has_presets() && !p.has_sequences()) {
        if let Some(ch) = setup.channels.get_mut(pad.part as usize) {
            ch.mix.seq_enabled = ch.program.seq_armed;
        }
    }
}

/// The pads as stage 1 has them, with its sequences on the parts and its drum pattern: PLAY begins from
/// there. `None` without a stage 1: nothing is armed. Written in the file about to go on, not pressed: what
/// the engine says of the pads is still of the performance before.
fn begin_on_stage_1(multi: &mut MultiSetup, drum: &mut DrumConfig) -> Option<crate::performance::PerfStage> {
    let p = multi.performance.as_mut()?;
    p.disarm();
    let stage = p.stages.first()?.clone().filter(|_| p.enabled)?;
    for (pad, want) in p.pads.iter_mut().zip(&stage.pads) {
        let (Some(pad), Some(want)) = (pad, want) else { continue };
        if pad.part != want.part {
            continue;
        }
        pad.on = want.on;
        let Some(slot) = want.slot.filter(|_| want.on) else { continue };
        if pad.part == crate::performance::PERF_DRUMS {
            drum.active = slot;
        } else if let (Some(Some(q)), Some(ch)) = (pad.seqs.get(slot as usize), multi.channels.get_mut(pad.part as usize)) {
            let own = &ch.program.sequence;
            ch.program.sequence = crate::sequencer::SeqPattern { trigger: own.trigger, trigger_mode: own.trigger_mode, key_mode: own.key_mode, ..q.sequence.clone() };
            ch.program.sequence.normalize();
            ch.program.seq_inherited = false;
            ch.mix.seq_enabled = true;
            pad.slot = Some(slot);
        }
    }
    Some(stage)
}

/// Puts a saved performance on, stopped, on its stage 1. The caller has the drums to put on after this, and
/// then to cue: their pattern is the one of the stage.
pub fn load_performance_multi(audio: &EngineCore, name: &str, mut multi: MultiSetup, drum: &mut DrumConfig) {
    audio.send(AudioCommand::SeqTransport { play: false });
    if let Some(p) = &mut multi.performance {
        p.name = name.to_string();
    }
    let stage = begin_on_stage_1(&mut multi, drum);
    arm_as_presets(&mut multi);
    restore_multi_setup(audio, multi);
    lock_unpoisoned(&audio.perf_before).iter_mut().for_each(|b| *b = None);
    if let Some(stage) = stage {
        audio.telemetry.perf_stage.store(0, Ordering::Relaxed);
        audio.send(AudioCommand::PerfStage(Some(0)));
        stage_sounds(audio, &stage);
    }
    audio.telemetry.perf_rev.fetch_add(1, Ordering::Relaxed);
}

/// Lets a drum pattern be heard with the sounds of the Drum Machine, in loop, without touching it;
/// not while it plays. `None`: stops.
pub fn audition_drums(audio: &EngineCore, drum: &DrumConfig, pattern: Option<crate::drum_library::Packed>) {
    let play = pattern.map(|p| {
        let mut d = drum.to_play();
        let p = p.pattern();
        (d.patterns[0], d.lengths[0]) = (p.steps, p.lengths);
        (d.chain_on, d.autofill_on, d.repeat) = (false, false, 0);
        d.tracks.iter_mut().for_each(|t| t.audible = true);
        Box::new(d)
    });
    audio.send(AudioCommand::DrumAudition(play));
}

/// Lets a sequence be heard with the part's sound (`None`: stops).
pub fn audition_sequence(audio: &EngineCore, part: usize, seq: Option<crate::sequencer::SeqPattern>) {
    let seq = seq.filter(|_| part < NUM_CHANNELS).map(|mut q| {
        q.normalize();
        q.trigger = None;
        q.trigger_mode = crate::sequencer::SeqTriggerMode::Manual;
        q.key_mode = crate::sequencer::SeqKeyMode::Stay;
        Box::new(q)
    });
    audio.send(AudioCommand::SeqAudition { part, seq });
}

/// Selects a pad without switching it.
pub fn perf_select(audio: &EngineCore, pad: u8) {
    audio.edit_performance(|c| c.selected = pad.min(crate::performance::PERF_PADS as u8 - 1));
}

/// A sequence of the selected pad (a pattern, for the Drum Machine) pressed: in loop, or off. `second`:
/// the second of two quick presses, with what the first did: a single time, then all as it was.
/// The pad that the played part has on, touched: its take on this stage off, two quick touches on once, three in
/// loop. `first`: what the touch before did, if it was a moment ago. `None`: no take; `Some(false)`: it was off
/// already, and the touch is for the part.
fn touch_take(audio: &EngineCore, cfg: &crate::performance::PerfConfig, pad: &crate::performance::PerfPad, action: u8, first: Option<Pressed>) -> Option<bool> {
    let t = &audio.telemetry;
    if !cfg.enabled || t.perf_shift.load(Ordering::Relaxed) || t.take_state.load(Ordering::Relaxed) >= crate::takes::REC_ON {
        return None;
    }
    let times = match first {
        None | Some(Pressed::Take(3)) => 1,
        Some(Pressed::Take(n)) => n + 1,
        Some(_) => 2, // the first one put the preset on, or selected the pad
    };
    let part_on = crate::perf_view::pad_now(t, pad).on;
    let was_on = crate::takes::press(audio, t.perf_stage.load(Ordering::Relaxed) as usize, pad.part, times)?;
    *lock_unpoisoned(&audio.perf_last) = Some((action, std::time::Instant::now(), Pressed::Take(times)));
    if times > 1 && !part_on {
        audio.send(AudioCommand::PerfToggle { pad: pad.part as usize }); // the first touch had switched it off
    }
    Some(times > 1 || (was_on && part_on))
}

fn perf_slot(audio: &EngineCore, cfg: &crate::performance::PerfConfig, slot: u8, second: Option<Pressed>) {
    use crate::performance::PERF_DRUMS;
    let Some(pad) = &cfg.pads[cfg.selected as usize] else { return };
    let t = &audio.telemetry;
    let part = pad.part as usize;
    let bit = 1u32 << part;
    // on after the next change
    let will_be_on = !cfg.enabled || (t.perf_on.load(Ordering::Relaxed) ^ t.perf_pending.load(Ordering::Relaxed)) & bit != 0;
    let single = t.perf_once[part].load(Ordering::Relaxed) == slot;
    let switch = || {
        if cfg.enabled {
            audio.send(AudioCommand::PerfToggle { pad: part });
        }
    };
    let did = |what: Pressed| {
        if let Some(l) = &mut *lock_unpoisoned(&audio.perf_last) {
            l.2 = what;
        }
    };

    if pad.has_presets() {
        if plays_preset(audio, pad, slot) {
            match touch_take(audio, cfg, pad, crate::performance::PA_PAD + crate::performance::PERF_PADS as u8 + slot, second) {
                Some(true) => return,
                Some(false) => return switch(),
                None => {}
            }
        }
        if second.is_some() {
            return; // two quick touches count as one: there is no single time here
        }
        if pad.presets.get(slot as usize).is_none_or(|p| p.is_none()) {
            return;
        }
        let current = plays_preset(audio, pad, slot);
        if !current {
            put_pad_preset(audio, cfg.selected as usize, pad, slot);
            audio.send(AudioCommand::TakePreset { part: pad.part, slot });
        }
        if current || !will_be_on {
            switch();
        }
        return;
    }

    if pad.part == PERF_DRUMS {
        let next = t.perf_drum_next.load(Ordering::Relaxed);
        let current = t.dm_pattern.load(Ordering::Relaxed) == slot && next == 255 && !single;
        let launch = |once| audio.send(AudioCommand::PerfDrumPattern { pattern: slot, once });
        match second {
            Some(Pressed::SwitchedOff) => switch(), // it was in loop: stays
            Some(did) => {
                if let Pressed::Looped { was_on } = did {
                    audio.send(AudioCommand::PerfCancel { pad: part });
                    if !was_on {
                        switch();
                    }
                }
                launch(true);
            }
            None if next == slot || single => audio.send(AudioCommand::PerfCancel { pad: part }),
            None if current && will_be_on => {
                did(Pressed::SwitchedOff);
                switch();
            }
            None => {
                did(Pressed::Looped { was_on: will_be_on });
                launch(false);
            }
        }
        return;
    }

    let Some(chosen) = pad.seqs[slot as usize].as_ref() else { return };
    let choose = |s: Option<u8>| choose_slot(audio, cfg.selected as usize, s);
    let waiting = t.perf_seq_pending.load(Ordering::Relaxed) & bit != 0;
    let mut before = lock_unpoisoned(&audio.perf_before);
    let mut chs = lock_unpoisoned(&audio.shadow_channels);
    let ch = &mut chs[part];
    let in_loop = pad.slot == Some(slot) && crate::perf_view::same_steps(&chosen.sequence, &ch.program.sequence);
    t.perf_seq_rev.fetch_add(1, Ordering::Relaxed);
    match second {
        Some(Pressed::SwitchedOff) => return switch(), // it was in loop: stays
        Some(Pressed::Looped { was_on }) => {
            if let Some((old_slot, old)) = before[part].take() {
                ch.program.sequence = old.clone();
                choose(old_slot);
                audio.send(if waiting { AudioCommand::PerfCancel { pad: part } } else { AudioCommand::PerfSeq { part, seq: Box::new(old), once: None } });
            }
            if !was_on {
                switch();
            }
        }
        Some(Pressed::Other | Pressed::Take(_)) => {}
        None if single => return audio.send(AudioCommand::PerfCancel { pad: part }),
        None if waiting && pad.slot == Some(slot) => {
            // in loop from the next change, pressed again: called off
            audio.send(AudioCommand::PerfCancel { pad: part });
            if let Some((old_slot, old)) = before[part].take() {
                ch.program.sequence = old;
                choose(old_slot);
            }
            return;
        }
        None if in_loop && will_be_on => {
            did(Pressed::SwitchedOff);
            return switch();
        }
        None => did(Pressed::Looped { was_on: will_be_on }),
    }
    launch(audio, cfg.selected as usize, pad, slot, second.is_some(), &mut before[part], ch);
}

fn choose_slot(audio: &EngineCore, pad: usize, slot: Option<u8>) {
    audio.edit_performance(|c| {
        if let Some(p) = &mut c.pads[pad] {
            p.slot = slot;
        }
    });
}

/// Sends the sequence `slot` of a pad to its part, in loop or a single time, from the next change.
fn launch(audio: &EngineCore, i: usize, pad: &crate::performance::PerfPad, slot: u8, once: bool, before: &mut Option<(Option<u8>, crate::sequencer::SeqPattern)>, ch: &mut ChannelRuntime) {
    let Some(chosen) = pad.seqs[slot as usize].as_ref() else { return };
    let t = &audio.telemetry;
    let part = pad.part as usize;
    let waiting = t.perf_seq_pending.load(Ordering::Relaxed) & (1 << part) != 0;
    let mut seq = chosen.sequence.clone();
    seq.normalize();
    // the part's own trigger and key mode stay, as when a sequence is loaded from the session
    seq.trigger = ch.program.sequence.trigger;
    seq.trigger_mode = ch.program.sequence.trigger_mode;
    seq.key_mode = ch.program.sequence.key_mode;
    if !once {
        if !waiting || before.is_none() || t.perf_once[part].load(Ordering::Relaxed) != 255 {
            *before = Some((pad.slot, ch.program.sequence.clone()));
        }
        ch.program.sequence = seq.clone();
        ch.program.seq_inherited = false;
        choose_slot(audio, i, Some(slot));
    }
    if !ch.mix.seq_enabled {
        ch.mix.seq_enabled = true;
        audio.send(AudioCommand::SetChannelMix { channel: part, mix: ch.mix });
    }
    audio.send(AudioCommand::PerfSeq { part, seq: Box::new(seq), once: once.then_some(slot) });
}

/// The pads as they are, or will be at the next change.
fn stage_now(audio: &EngineCore, cfg: &PerfConfig) -> crate::performance::PerfStage {
    let pads = cfg.pads.iter().map(|p| p.as_ref().map(|p| crate::perf_view::pad_now(&audio.telemetry, p))).collect();
    crate::performance::PerfStage { name: String::new(), pads, values: crate::perf_controls::snapshot(audio) }
}

/// Brings the pads to a stage, all at the next change. What is already so goes on undisturbed.
fn perf_stage(audio: &EngineCore, cfg: &PerfConfig, stage: &crate::performance::PerfStage, n: u8) {
    use crate::performance::PERF_DRUMS;
    let t = &audio.telemetry;
    let pos = t.perf_pos.load(Ordering::Relaxed);
    let q = cfg.quant.sixteenths() as u32;
    if t.perf_playing.load(Ordering::Relaxed) && q > 0 {
        *lock_unpoisoned(&audio.perf_wait) = Some(StageWait { stage: stage.clone(), from: pos, until: (pos / q + 1) * q });
        t.perf_stage_next.store(n, Ordering::Relaxed);
    } else {
        stage_sounds(audio, stage);
    }
    for (i, pad) in cfg.pads.iter().enumerate() {
        let (Some(pad), Some(Some(want))) = (pad, stage.pads.get(i)) else { continue };
        if pad.part != want.part {
            continue;
        }
        let part = pad.part as usize;
        let now = crate::perf_view::pad_now(t, pad);
        let single = t.perf_once[part].load(Ordering::Relaxed) != 255;
        if let (true, Some(slot)) = (want.on, want.slot) {
            if pad.part == PERF_DRUMS {
                if now.slot != want.slot || single {
                    audio.send(AudioCommand::PerfDrumPattern { pattern: slot, once: false }); // brings them in too
                    continue;
                }
            } else if let Some(q) = &pad.seqs[slot as usize] {
                let mut before = lock_unpoisoned(&audio.perf_before);
                let mut chs = lock_unpoisoned(&audio.shadow_channels);
                let ch = &mut chs[part];
                if single || now.slot != want.slot || !crate::perf_view::same_steps(&q.sequence, &ch.program.sequence) {
                    launch(audio, i, pad, slot, false, &mut before[part], ch);
                    t.perf_seq_rev.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            }
        }
        if now.on != want.on {
            audio.send(AudioCommand::PerfToggle { pad: part });
        }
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
