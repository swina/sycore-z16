mod analyzer;
mod audio_engine;
mod bank_manager;
mod daw_bridge;
mod drum_kit;
mod drum_machine;
mod e4b_importer;
mod keyboard_split;
use keyboard_split::KeyboardSplit;
use drum_machine::DrumConfig;
mod midi_router;
mod modulation_matrix;
mod sequencer;
mod sf2_importer;
mod zip_reader;
mod zip_writer;
mod voice_engine;
mod zplane_filter;

use audio_engine::{
    AudioCommand, AudioCpuConfig, AudioEngine, AudioHardwareInfo, BusMatrixConfig, TelemetryFrame,
};
use bank_manager::{BankInfo, BankManager, PresetSummary};
use crossbeam_channel::bounded;
use e4b_importer::{parse_e4b_bank, E4bBankSummary, ParsedE4bBank};
use midi_router::{MidiDeviceList, MidiRouter};
use modulation_matrix::{EnvParams, LfoParams, ModMatrixSlot, NUM_MACROS};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use voice_engine::{
    import_sfz_file, import_wav_folder, load_wav_file, ChannelMix, ChannelProgram, KeyZone,
    PresetFxConfig, SynthConfig, NUM_CHANNELS,
};
use zplane_filter::ZPlaneParams;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StorageConfig {
    data_dir: Option<String>,
}

/// Audio device + MIDI input selections, restored at startup.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct DeviceConfig {
    #[serde(default)]
    audio_driver: Option<String>,
    #[serde(default)]
    audio_device: Option<String>,
    #[serde(default)]
    sample_rate: Option<u32>,
    #[serde(default)]
    buffer_size: Option<u32>,
    #[serde(default)]
    midi_in: Option<String>,
    /// SEQ DENSITY 0.0..=1.0 and its MIDI CC
    #[serde(default)]
    seq_density: Option<f32>,
    #[serde(default)]
    seq_density_cc: Option<u8>,
    /// SEQ CLOCK: "Auto" (follow MIDI clock) or "Internal"
    #[serde(default)]
    seq_clock: Option<String>,
}

fn load_device_config(default_dir: &Path) -> DeviceConfig {
    std::fs::read_to_string(default_dir.join("device_config.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn update_device_config(default_dir: &Path, f: impl FnOnce(&mut DeviceConfig)) {
    let mut cfg = load_device_config(default_dir);
    f(&mut cfg);
    if std::fs::create_dir_all(default_dir).is_ok() {
        if let Ok(json) = serde_json::to_string_pretty(&cfg) {
            let _ = std::fs::write(default_dir.join("device_config.json"), json);
        }
    }
}

fn lock_unpoisoned<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn load_configured_data_dir(default_dir: &Path) -> PathBuf {
    let cfg_path = default_dir.join("storage_config.json");
    if let Ok(text) = std::fs::read_to_string(&cfg_path) {
        if let Ok(cfg) = serde_json::from_str::<StorageConfig>(&text) {
            if let Some(custom) = cfg.data_dir {
                let trimmed = custom.trim();
                if !trimmed.is_empty() {
                    let p = bank_manager::normalize_display_path(PathBuf::from(trimmed));
                    if std::fs::create_dir_all(&p).is_ok() {
                        return p;
                    }
                }
            }
        }
    }
    bank_manager::normalize_display_path(default_dir.to_path_buf())
}

fn save_configured_data_dir(default_dir: &Path, custom_dir: Option<&Path>) -> Result<(), String> {
    std::fs::create_dir_all(default_dir)
        .map_err(|e| format!("Failed to prepare config directory: {}", e))?;
    let cfg_path = default_dir.join("storage_config.json");
    let cfg = StorageConfig {
        data_dir: custom_dir.map(|p| p.to_string_lossy().to_string()),
    };
    let json = serde_json::to_string_pretty(&cfg)
        .map_err(|e| format!("Failed to serialize storage config: {}", e))?;
    std::fs::write(&cfg_path, json)
        .map_err(|e| format!("Failed to save storage config: {}", e))?;
    Ok(())
}

fn load_audio_cpu_config(default_dir: &Path) -> AudioCpuConfig {
    let cfg_path = default_dir.join("audio_config.json");
    if let Ok(text) = std::fs::read_to_string(&cfg_path) {
        if let Ok(cfg) = serde_json::from_str::<AudioCpuConfig>(&text) {
            return cfg;
        }
    }
    AudioCpuConfig::default()
}

fn save_audio_cpu_config(default_dir: &Path, cfg: &AudioCpuConfig) -> Result<(), String> {
    std::fs::create_dir_all(default_dir)
        .map_err(|e| format!("Failed to prepare config directory: {}", e))?;
    let cfg_path = default_dir.join("audio_config.json");
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Failed to serialize audio config: {}", e))?;
    std::fs::write(&cfg_path, json)
        .map_err(|e| format!("Failed to save audio config: {}", e))?;
    Ok(())
}

pub struct AppState {
    pub audio: Arc<AudioEngine>,
    pub midi: Arc<MidiRouter>,
    pub bank: Arc<Mutex<BankManager>>,
    pub default_data_dir: PathBuf,
    pub loaded_e4b: Mutex<Option<ParsedE4bBank>>,
    /// Universal Bridge registration (a DAW plugin can drive the engine); `None` if it failed.
    pub _bridge: Option<ubridge_ipc::BridgeServer>,
    /// KEYBOARD SPLIT configuration (kept in `keyboard_split.json`)
    pub keyboard_split: Mutex<KeyboardSplit>,
    /// DRUM MACHINE state (autosaved in `drum_machine.json`)
    pub drum: Mutex<DrumConfig>,
}

// ==================== DRUM MACHINE ====================

const DRUM_FILE: &str = "drum_machine.json";
const DRUM_LEARN_FILE: &str = "drum_learn.json";
const DRUM_PRESETS_DIR: &str = "drum_presets";

/// Sends the Drum Machine to the engine (and the MIDI thread's settings).
fn apply_drum(audio: &AudioEngine, cfg: &DrumConfig) {
    audio.telemetry.dm_fill_now.store(cfg.fill_mode == drum_machine::FillMode::Now, Ordering::Relaxed);
    audio.telemetry.dm_sync_retrig.store(cfg.sync_retrig, Ordering::Relaxed);
    audio.send(AudioCommand::SetDrumPlay(Box::new(cfg.to_play())));
}

fn store_drum(state: &AppState, cfg: DrumConfig) -> Result<DrumConfig, String> {
    let cfg = cfg.sanitize();
    apply_drum(&state.audio, &cfg);
    *lock_unpoisoned(&state.drum) = cfg.clone();
    let json = serde_json::to_string(&cfg).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&state.default_data_dir).map_err(|e| e.to_string())?;
    std::fs::write(state.default_data_dir.join(DRUM_FILE), json).map_err(|e| format!("Failed to save the drum machine: {}", e))?;
    Ok(cfg)
}

fn drum_preset_path(state: &AppState, name: &str) -> Result<PathBuf, String> {
    let clean: String = name.trim().chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
    if clean.is_empty() {
        return Err("Name the preset".to_string());
    }
    Ok(state.default_data_dir.join(DRUM_PRESETS_DIR).join(format!("{}.json", clean)))
}

#[tauri::command]
fn drum_get(state: State<'_, AppState>) -> DrumConfig {
    lock_unpoisoned(&state.drum).clone()
}

#[tauri::command]
fn drum_set(state: State<'_, AppState>, config: DrumConfig) -> Result<DrumConfig, String> {
    store_drum(&state, config)
}

/// PLAY (from `selected`; while an ending is armed: calls it off) / STOP now.
#[tauri::command]
fn drum_transport(state: State<'_, AppState>, play: bool, selected: u8) {
    state.audio.send(AudioCommand::DrumTransport { play, selected });
}

#[tauri::command]
fn drum_stop_at_end(state: State<'_, AppState>, with_fill: bool, now: bool) {
    state.audio.send(AudioCommand::DrumStopAtEnd { with_fill, now });
}

#[tauri::command]
fn drum_fill(state: State<'_, AppState>, now: bool) {
    state.audio.send(AudioCommand::DrumFill { now });
}

#[tauri::command]
fn drum_select(state: State<'_, AppState>, pattern: u8, quantized: bool) {
    state.audio.send(AudioCommand::DrumSelect { pattern, quantized });
}

/// A new one-bar fill of archetype `kind` (0..5; anything else = random).
#[tauri::command]
fn drum_gen_fill(kind: Option<u8>) -> drum_machine::DmSteps {
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(1) | 1;
    drum_machine::gen_fill(kind.map_or(usize::MAX, |k| k as usize), &mut drum_machine::Rng(seed))
}

#[tauri::command]
fn drum_presets_list(state: State<'_, AppState>) -> Vec<String> {
    let dir = state.default_data_dir.join(DRUM_PRESETS_DIR);
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension().and_then(|x| x.to_str()) == Some("json"))
                        .then(|| p.file_stem().and_then(|s| s.to_str()).map(|s| s.to_string()))
                        .flatten()
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

#[tauri::command]
fn drum_preset_save(state: State<'_, AppState>, name: String, config: DrumConfig) -> Result<DrumConfig, String> {
    let path = drum_preset_path(&state, &name)?;
    let mut cfg = config.sanitize();
    cfg.preset_name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&path, serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?)
        .map_err(|e| format!("Failed to save the preset: {}", e))?;
    store_drum(&state, cfg)
}

#[tauri::command]
fn drum_preset_load(state: State<'_, AppState>, name: String) -> Result<DrumConfig, String> {
    let path = drum_preset_path(&state, &name)?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Failed to read the preset: {}", e))?;
    let mut cfg: DrumConfig = serde_json::from_str(&text).map_err(|e| format!("Not a drum machine preset: {}", e))?;
    cfg.preset_name = name;
    store_drum(&state, cfg)
}

#[tauri::command]
fn drum_preset_delete(state: State<'_, AppState>, name: String) -> Result<(), String> {
    let path = drum_preset_path(&state, &name)?;
    std::fs::remove_file(&path).map_err(|e| format!("Failed to delete: {}", e))
}

/// Builds the Z16 Synth Kit on `part`: one key zone per Drum Machine track playing that part.
#[tauri::command]
async fn drum_synth_kit(state: State<'_, AppState>, part: usize) -> Result<ChannelSnapshot, String> {
    if part >= NUM_CHANNELS {
        return Err("Invalid part".to_string());
    }
    let cfg = lock_unpoisoned(&state.drum).clone();
    let notes: [u8; drum_machine::DM_TRACKS] = std::array::from_fn(|i| cfg.tracks[i].note);
    let dir = state.default_data_dir.join("kits").join(drum_kit::SYNTH_KIT_NAME);
    let zones = tauri::async_runtime::spawn_blocking(move || drum_kit::build_synth_kit(&dir, &notes))
        .await
        .map_err(|e| format!("Kit task failed: {}", e))??;
    let program = drum_kit::drum_program(drum_kit::SYNTH_KIT_NAME, zones);
    let _ = apply_channel_program(&state.audio, part, program);
    let chs = lock_unpoisoned(&state.audio.shadow_channels);
    Ok(ChannelSnapshot { index: part, program: chs[part].program.clone(), mix: chs[part].mix })
}

/// Loads a sample (WAV / FLAC) for a track: a key zone on the track's note in its part.
#[tauri::command]
async fn drum_load_sample(app: AppHandle, state: State<'_, AppState>, track: usize) -> Result<Option<ChannelSnapshot>, String> {
    if track >= drum_machine::DM_TRACKS {
        return Err("Invalid track".to_string());
    }
    let (part, note, name) = {
        let cfg = lock_unpoisoned(&state.drum);
        let t = &cfg.tracks[track];
        (t.part as usize, (t.note as i16 + cfg.transpose as i16).clamp(0, 127) as u8, t.name.clone())
    };
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone.dialog().file().add_filter("Audio sample", &["wav", "flac"]).blocking_pick_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;
    let Some(file_path) = picked else { return Ok(None) };
    let path = file_path.into_path().map_err(|e| format!("Invalid path: {}", e))?;
    let (sample, _) = voice_engine::load_sample_file(&path)?;
    let mut program = lock_unpoisoned(&state.audio.shadow_channels)[part].program.clone();
    let new_kit = program.zones.is_empty();
    if new_kit {
        // a synth preset on the part: start a drum kit there
        program = drum_kit::drum_program("Drum Kit", Vec::new());
    }
    drum_kit::set_note_zone(&mut program, note, sample);
    if let Some(z) = program.zones.last_mut() {
        z.name = format!("{} · {}", name, z.name);
    }
    // a new sample in the same preset: its original filter stays
    let origin = (!new_kit).then(|| lock_unpoisoned(&state.audio.filter_origin)[part]);
    let _ = apply_channel_program(&state.audio, part, program);
    if let Some(f) = origin {
        lock_unpoisoned(&state.audio.filter_origin)[part] = f;
    }
    let chs = lock_unpoisoned(&state.audio.shadow_channels);
    Ok(Some(ChannelSnapshot { index: part, program: chs[part].program.clone(), mix: chs[part].mix }))
}

/// Imports a MIDI file: up to 8 bars, quantized to 16ths, mapped to the tracks by note.
#[tauri::command]
async fn drum_import_midi(app: AppHandle, state: State<'_, AppState>) -> Result<Option<Vec<drum_machine::DmSteps>>, String> {
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone.dialog().file().add_filter("MIDI file", &["mid", "midi"]).blocking_pick_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;
    let Some(file_path) = picked else { return Ok(None) };
    let path = file_path.into_path().map_err(|e| format!("Invalid path: {}", e))?;
    let bytes = std::fs::read(&path).map_err(|e| format!("Failed to read: {}", e))?;
    let (ppq, notes) = drum_kit::parse_smf(&bytes)?;
    if notes.is_empty() {
        return Err("The MIDI file has no notes".to_string());
    }
    let track_notes: [u8; drum_machine::DM_TRACKS] = {
        let cfg = lock_unpoisoned(&state.drum);
        std::array::from_fn(|i| cfg.tracks[i].note)
    };
    Ok(Some(drum_kit::notes_to_patterns(ppq, &notes, &track_notes, drum_machine::DM_PATTERNS)))
}

/// MIDI Learn: arm an action (`None` disarms).
#[tauri::command]
fn drum_learn_arm(state: State<'_, AppState>, action: Option<u8>) {
    let v = action.filter(|&a| a < drum_machine::DL_ACTIONS).map_or(-1, |a| a as i32);
    state.audio.telemetry.dm_learn_armed.store(v, Ordering::Relaxed);
}

/// The learned controls (saved to `drum_learn.json`).
#[tauri::command]
fn drum_learn_get(state: State<'_, AppState>) -> Vec<drum_machine::DmLearn> {
    let map = state.audio.telemetry.dm_learn.lock().map(|m| m.clone()).unwrap_or_default();
    if let Ok(json) = serde_json::to_string_pretty(&map) {
        let _ = std::fs::write(state.default_data_dir.join(DRUM_LEARN_FILE), json);
    }
    map
}

/// Assigns CC `cc` (any MIDI channel) to an action without MIDI Learn.
#[tauri::command]
fn drum_learn_set_cc(state: State<'_, AppState>, action: u8, cc: u8) -> Result<Vec<drum_machine::DmLearn>, String> {
    if action >= drum_machine::DL_ACTIONS || cc == 0 || cc == 32 || cc >= 120 {
        return Err(format!("CC#{} can't be assigned (use 1-119, not 32)", cc));
    }
    if let Ok(mut m) = state.audio.telemetry.dm_learn.lock() {
        drum_machine::DmLearn { kind: 1, number: cc, channel: drum_machine::DL_ANY_CH, action }.assign(&mut m);
        state.audio.telemetry.dm_learn_any.store(true, Ordering::Relaxed);
    }
    Ok(drum_learn_get(state))
}

#[tauri::command]
fn drum_learn_clear(state: State<'_, AppState>, action: u8) -> Vec<drum_machine::DmLearn> {
    if let Ok(mut m) = state.audio.telemetry.dm_learn.lock() {
        m.retain(|l| l.action != action);
        state.audio.telemetry.dm_learn_any.store(!m.is_empty(), Ordering::Relaxed);
    }
    drum_learn_get(state)
}

const KEYBOARD_SPLIT_FILE: &str = "keyboard_split.json";

/// Clamps a KEYBOARD SPLIT configuration to valid values.
fn sanitize_split(mut cfg: KeyboardSplit) -> KeyboardSplit {
    cfg.midi_in = cfg.midi_in.clamp(1, 16);
    for s in cfg.splits.iter_mut() {
        s.lo = s.lo.min(127);
        s.hi = s.hi.min(127);
        s.latch_hold = s.latch_hold.clamp(1, keyboard_split::SPLIT_LATCH_MAX as u8);
        if s.latch_cc > 127 {
            s.latch_cc = keyboard_split::NO_CC;
        }
    }
    cfg
}

/// Sends a KEYBOARD SPLIT configuration to the MIDI thread (atomics) and the engine.
fn apply_keyboard_split(audio: &AudioEngine, cfg: &KeyboardSplit) {
    let t = &audio.telemetry;
    t.split_in_ch.store(cfg.active_channel().map_or(0, |c| c as u8 + 1), Ordering::Relaxed);
    t.split_union.store(cfg.union_parts(), Ordering::Relaxed);
    for (i, s) in cfg.splits.iter().enumerate() {
        t.split_ccs[i].store(s.latch_cc, Ordering::Relaxed);
    }
    audio.send(AudioCommand::SetKeyboardSplit(*cfg));
}

/// The stored configuration with the live LATCH states and learned CCs.
fn current_split(state: &AppState) -> KeyboardSplit {
    let mut cfg = *lock_unpoisoned(&state.keyboard_split);
    let t = &state.audio.telemetry;
    for (i, s) in cfg.splits.iter_mut().enumerate() {
        s.latch = t.split_latch_on[i].load(Ordering::Relaxed);
        s.latch_cc = t.split_ccs[i].load(Ordering::Relaxed);
    }
    cfg
}

fn store_split(state: &AppState, cfg: KeyboardSplit) -> Result<KeyboardSplit, String> {
    let cfg = sanitize_split(cfg);
    *lock_unpoisoned(&state.keyboard_split) = cfg;
    apply_keyboard_split(&state.audio, &cfg);
    let json = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&state.default_data_dir).map_err(|e| e.to_string())?;
    std::fs::write(state.default_data_dir.join(KEYBOARD_SPLIT_FILE), json)
        .map_err(|e| format!("Failed to save the keyboard split: {}", e))?;
    Ok(cfg)
}

#[tauri::command]
fn split_get(state: State<'_, AppState>) -> KeyboardSplit {
    current_split(&state)
}

/// Sets (and saves) the KEYBOARD SPLIT; latched notes of the previous setup are released.
#[tauri::command]
fn split_set(state: State<'_, AppState>, config: KeyboardSplit) -> Result<KeyboardSplit, String> {
    store_split(&state, config)
}

/// A split's LATCH on / off (off releases its latched notes).
#[tauri::command]
fn split_latch(state: State<'_, AppState>, split: usize, on: bool) {
    if split < keyboard_split::MAX_SPLITS {
        state.audio.send(AudioCommand::SplitLatch { split, on: Some(on) });
        lock_unpoisoned(&state.keyboard_split).splits[split].latch = on;
    }
}

/// Arms MIDI Learn of a split's LATCH CC (`None` disarms).
#[tauri::command]
fn split_arm_learn(state: State<'_, AppState>, split: Option<u8>) {
    let v = split.filter(|&s| (s as usize) < keyboard_split::MAX_SPLITS).map_or(-1, |s| s as i32);
    state.audio.telemetry.split_learn_armed.store(v, Ordering::Relaxed);
}

#[tauri::command]
async fn split_export_dialog(app: AppHandle, state: State<'_, AppState>) -> Result<Option<String>, String> {
    let cfg = current_split(&state);
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .set_file_name("Z16_Keyboard_Split.json")
            .add_filter("SY.CORE Z-16 Keyboard Split", &["json"])
            .blocking_save_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;
    let Some(file_path) = picked else { return Ok(None) };
    let path = file_path.into_path().map_err(|e| format!("Invalid save path: {}", e))?;
    let json = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| format!("Failed to export: {}", e))?;
    Ok(Some(path.display().to_string()))
}

#[tauri::command]
async fn split_import_dialog(app: AppHandle, state: State<'_, AppState>) -> Result<Option<KeyboardSplit>, String> {
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .add_filter("SY.CORE Z-16 Keyboard Split", &["json"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;
    let Some(file_path) = picked else { return Ok(None) };
    let path = file_path.into_path().map_err(|e| format!("Invalid path: {}", e))?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Failed to read: {}", e))?;
    let cfg: KeyboardSplit = serde_json::from_str(&text).map_err(|e| format!("Not a keyboard split file: {}", e))?;
    store_split(&state, cfg).map(Some)
}

fn snapshot_rack_parts(
    audio: &AudioEngine,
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

/// Applies a loaded Multi-Setup (BPM, bus matrix, macros, 16 channels) to the engine.
fn apply_multi_setup(audio: &AudioEngine, setup: bank_manager::MultiSetup) {
    audio.send(AudioCommand::SetBpm(setup.bpm));
    *lock_unpoisoned(&audio.shadow_bus_cfg) = setup.bus_config.clone();
    audio.send(AudioCommand::SetBusConfig(setup.bus_config));

    for (i, m) in setup.macros.iter().take(NUM_MACROS).enumerate() {
        audio.telemetry.macro_ccs[i].store(m.cc.min(127), Ordering::Relaxed);
        audio.send(AudioCommand::SetMacroValue {
            index: i,
            value: m.value,
            channels: audio_engine::ALL_PARTS,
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

// ==================== LAST SESSION (16 CHANNELS) AUTOSAVE ====================

const LAST_SESSION_FILE: &str = "last_session.x3multi.json";

fn current_session_json(audio: &AudioEngine) -> Result<String, String> {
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

/// Writes the session file only when it differs from `last`; atomic via temp + rename.
fn save_session_if_changed(audio: &AudioEngine, dir: &Path, last: &mut String) {
    let Ok(json) = current_session_json(audio) else {
        return;
    };
    if json == *last {
        return;
    }
    let _ = std::fs::create_dir_all(dir);
    let tmp = dir.join(format!("{}.tmp", LAST_SESSION_FILE));
    if std::fs::write(&tmp, &json).is_ok()
        && std::fs::rename(&tmp, dir.join(LAST_SESSION_FILE)).is_ok()
    {
        *last = json;
    }
}

/// Puts a program on a channel and returns it as applied. A program without any active
/// sequencer step keeps the sequence the channel already has (a generated sequence stays
/// available while presets are changed).
fn apply_channel_program(audio: &AudioEngine, channel: usize, mut program: ChannelProgram) -> ChannelProgram {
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
fn apply_loaded_preset(audio: &AudioEngine, channel: usize, program: ChannelProgram) -> ChannelProgram {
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

// ==================== TAURI IPC COMMANDS ====================

#[tauri::command]
fn subscribe_telemetry(state: State<'_, AppState>, on_frame: Channel<TelemetryFrame>) {
    let audio = Arc::clone(&state.audio);
    let mut seq_arm = audio.telemetry.seq_arm.load(Ordering::Relaxed);
    thread::spawn(move || loop {
        let frame = audio.telemetry.snapshot();
        if frame.seq_arm != seq_arm {
            // SEQ armed / disarmed by a MIDI CC in the engine: keep the control copy in step
            seq_arm = frame.seq_arm;
            for (c, ch) in lock_unpoisoned(&audio.shadow_channels).iter_mut().enumerate() {
                ch.mix.seq_enabled = seq_arm & (1 << c) != 0;
            }
        }
        if on_frame.send(frame).is_err() {
            break;
        }
        thread::sleep(Duration::from_millis(16));
    });
}

#[tauri::command]
async fn get_full_state(state: State<'_, AppState>) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        snapshot_rack_parts(&audio, &bank, &default_data_dir)
    })
    .await
    .map_err(|e| format!("Failed to read rack state: {}", e))
}

#[tauri::command]
fn audio_get_info(state: State<'_, AppState>) -> AudioHardwareInfo {
    state.audio.get_hardware_info()
}

#[tauri::command]
fn audio_list_driver_devices(driver: String) -> Vec<audio_engine::AudioDeviceInfo> {
    AudioEngine::list_devices(Some(&driver))
}

#[tauri::command]
fn audio_configure(
    state: State<'_, AppState>,
    driver: Option<String>,
    device: Option<String>,
    sample_rate: u32,
    buffer_size: u32,
) -> Result<AudioHardwareInfo, String> {
    let info = state
        .audio
        .configure(driver.clone(), device.clone(), sample_rate, buffer_size)?;
    update_device_config(&state.default_data_dir, |c| {
        c.audio_driver = driver.or_else(|| Some(info.active_driver.clone()));
        c.audio_device = device.or_else(|| Some(info.active_device.clone()));
        c.sample_rate = Some(sample_rate);
        c.buffer_size = Some(buffer_size);
    });
    Ok(info)
}

#[tauri::command]
fn audio_set_cpu_config(
    state: State<'_, AppState>,
    dsp_threads: u32,
    app_max_cores: u32,
    idle_sleep: bool,
) -> Result<AudioHardwareInfo, String> {
    let cfg = AudioCpuConfig {
        dsp_threads,
        app_max_cores,
        idle_sleep,
    };
    let info = state.audio.set_cpu_config(cfg)?;
    let persisted = AudioCpuConfig {
        dsp_threads: info.dsp_threads_setting,
        app_max_cores: info.app_max_cores,
        idle_sleep: info.idle_sleep,
    };
    let _ = save_audio_cpu_config(&state.default_data_dir, &persisted);
    Ok(info)
}

#[tauri::command]
fn midi_list_devices(state: State<'_, AppState>) -> MidiDeviceList {
    state.midi.list_inputs()
}

#[tauri::command]
fn midi_connect_in(state: State<'_, AppState>, port_name: String) -> Result<String, String> {
    let res = state.midi.connect_input(&port_name)?;
    let saved = if port_name.is_empty() || port_name.eq_ignore_ascii_case("None") {
        None
    } else {
        Some(res.clone())
    };
    update_device_config(&state.default_data_dir, |c| c.midi_in = saved);
    Ok(res)
}

/// Replaces a channel's step sequence (edits and Generate from the UI).
#[tauri::command]
fn channel_set_sequence(
    state: State<'_, AppState>,
    channel: usize,
    sequence: sequencer::SeqPattern,
) -> Result<(), String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    let mut seq = sequence;
    seq.normalize();
    let program = {
        let mut chs = lock_unpoisoned(&state.audio.shadow_channels);
        chs[channel].program.sequence = seq;
        chs[channel].program.seq_inherited = false;
        chs[channel].program.clone()
    };
    state.audio.send(AudioCommand::SetChannelProgram {
        channel,
        program: Arc::new(program),
    });
    Ok(())
}

/// Sequence session (stored and generated sequences that can be recalled), seq_session.json.
#[tauri::command]
fn seq_session_load(state: State<'_, AppState>) -> serde_json::Value {
    std::fs::read_to_string(state.default_data_dir.join("seq_session.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| serde_json::json!([]))
}

/// User templates (PRESET FX settings with their controllers, Modulation Matrix), templates.json:
/// `{ "fx": [ {name, created, fx, cords} ], "matrix": [ {name, created, slots} ] }`.
#[tauri::command]
fn templates_load(state: State<'_, AppState>) -> serde_json::Value {
    std::fs::read_to_string(state.default_data_dir.join("templates.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| serde_json::json!({ "fx": [], "matrix": [] }))
}

#[tauri::command]
fn templates_save(state: State<'_, AppState>, templates: serde_json::Value) -> Result<(), String> {
    let ok = templates.get("fx").map(|v| v.is_array()).unwrap_or(false)
        && templates.get("matrix").map(|v| v.is_array()).unwrap_or(false);
    if !ok {
        return Err("Templates must hold 'fx' and 'matrix' lists".to_string());
    }
    std::fs::create_dir_all(&state.default_data_dir)
        .map_err(|e| format!("Failed to prepare data folder: {}", e))?;
    let json = serde_json::to_string_pretty(&templates).map_err(|e| e.to_string())?;
    std::fs::write(state.default_data_dir.join("templates.json"), json)
        .map_err(|e| format!("Failed to save templates: {}", e))
}

#[tauri::command]
fn seq_session_save(state: State<'_, AppState>, entries: serde_json::Value) -> Result<(), String> {
    if !entries.is_array() {
        return Err("Sequence session must be a list".to_string());
    }
    std::fs::create_dir_all(&state.default_data_dir)
        .map_err(|e| format!("Failed to prepare data folder: {}", e))?;
    let json = serde_json::to_string_pretty(&entries)
        .map_err(|e| format!("Failed to serialize sequence session: {}", e))?;
    std::fs::write(state.default_data_dir.join("seq_session.json"), json)
        .map_err(|e| format!("Failed to save sequence session: {}", e))
}

/// Exports the whole sequence session to a .json file chosen by the user.
/// Returns the path written, or None when the dialog is cancelled.
#[tauri::command]
async fn seq_session_export(app: AppHandle, entries: serde_json::Value) -> Result<Option<String>, String> {
    if !entries.is_array() {
        return Err("Sequence session must be a list".to_string());
    }
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("SY.CORE sequence session (.json)", &["json"])
            .set_file_name("sycore-z16-seq-session.json")
            .blocking_save_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;
    let Some(fp) = picked else { return Ok(None) };
    let path = fp.into_path().map_err(|e| format!("Invalid path: {}", e))?;
    let doc = serde_json::json!({ "format": "sycore-z16-seq-session", "version": 1, "entries": entries });
    let json = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| format!("Failed to write '{}': {}", path.display(), e))?;
    Ok(Some(path.to_string_lossy().to_string()))
}

/// Reads a sequence session .json (an exported file, or a plain list of entries).
/// Returns the entries, or None when the dialog is cancelled.
#[tauri::command]
async fn seq_session_import(app: AppHandle) -> Result<Option<serde_json::Value>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("SY.CORE sequence session (.json)", &["json"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;
    let Some(fp) = picked else { return Ok(None) };
    let path = fp.into_path().map_err(|e| format!("Invalid path: {}", e))?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Failed to read '{}': {}", path.display(), e))?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("Invalid JSON: {}", e))?;
    let entries = match v {
        serde_json::Value::Array(_) => v,
        serde_json::Value::Object(mut o) => o.remove("entries").filter(|e| e.is_array())
            .ok_or_else(|| "Not a sequence session file (no 'entries' list)".to_string())?,
        _ => return Err("Not a sequence session file".to_string()),
    };
    Ok(Some(entries))
}

/// SEQ DENSITY (global, applied live): value 0.0..=1.0.
#[tauri::command]
fn seq_set_density(state: State<'_, AppState>, value: f32) {
    let v = if value.is_finite() { value.clamp(0.0, 1.0) } else { 1.0 };
    state.audio.telemetry.seq_density.store((v * 1000.0).round() as u32, Ordering::Relaxed);
    update_device_config(&state.default_data_dir, |c| c.seq_density = Some(v));
}

/// SEQ CLOCK: "Internal" ignores MIDI clock timing, anything else follows it when it arrives.
#[tauri::command]
fn seq_set_clock(state: State<'_, AppState>, mode: String) {
    let internal = mode.eq_ignore_ascii_case("Internal");
    state.audio.telemetry.seq_clock_mode.store(if internal { 1 } else { 0 }, Ordering::Relaxed);
    update_device_config(&state.default_data_dir, |c| {
        c.seq_clock = Some(if internal { "Internal".to_string() } else { "Auto".to_string() })
    });
}

/// MIDI CC of SEQ DENSITY (None removes it); `learn` arms MIDI Learn instead.
#[tauri::command]
fn seq_set_density_cc(state: State<'_, AppState>, cc: Option<u8>, learn: bool) {
    let tel = &state.audio.telemetry;
    if learn {
        tel.seq_density_learn.store(true, Ordering::Relaxed);
        return;
    }
    tel.seq_density_learn.store(false, Ordering::Relaxed);
    let cc = cc.filter(|c| *c < 128);
    tel.seq_density_cc.store(cc.unwrap_or(255), Ordering::Relaxed);
    update_device_config(&state.default_data_dir, |c| c.seq_density_cc = cc);
}

#[tauri::command]
fn seq_play(state: State<'_, AppState>, channel: usize, play: bool) {
    if channel < NUM_CHANNELS {
        state.audio.send(AudioCommand::SeqPlay { channel, play });
    }
}

/// Arms (Some) / disarms (None) MIDI Learn of a channel's sequencer trigger.
#[tauri::command]
fn seq_arm_learn(state: State<'_, AppState>, channel: Option<usize>) {
    let v = match channel {
        Some(c) if c < NUM_CHANNELS => c as i32,
        _ => -1,
    };
    state.audio.telemetry.seq_learn_armed.store(v, Ordering::Relaxed);
}

#[tauri::command]
fn midi_set_monitor(state: State<'_, AppState>, enabled: bool) {
    state
        .audio
        .telemetry
        .midi_monitor_on
        .store(enabled, Ordering::Relaxed);
}

#[tauri::command]
fn midi_panic(state: State<'_, AppState>) {
    state.audio.send(AudioCommand::Panic);
}

#[tauri::command]
fn set_bpm(state: State<'_, AppState>, bpm: f32) {
    state.audio.send(AudioCommand::SetBpm(bpm));
}

#[tauri::command]
fn macro_set_value(state: State<'_, AppState>, index: usize, value: f32) {
    if index < NUM_MACROS {
        state
            .audio
            .send(AudioCommand::SetMacroValue { index, value, channels: audio_engine::ALL_PARTS });
    }
}

#[tauri::command]
fn macro_set_cc(state: State<'_, AppState>, index: usize, cc: u8) {
    if index < NUM_MACROS {
        state.audio.telemetry.macro_ccs[index].store(cc.min(127), Ordering::Relaxed);
    }
}

#[tauri::command]
fn midi_arm_macro_learn(state: State<'_, AppState>, index: Option<u8>) {
    let val = match index {
        Some(i) if (i as usize) < NUM_MACROS => i as i32,
        _ => -1,
    };
    state
        .audio
        .telemetry
        .learn_armed_macro
        .store(val, Ordering::Relaxed);
}

/// Spectrum & harmonics of the channel's program (one note rendered offline, before insert FX).
#[tauri::command]
async fn channel_analyze(
    state: State<'_, AppState>,
    channel: usize,
    note: Option<u8>,
    with_fx: Option<bool>,
) -> Result<analyzer::SoundAnalysis, String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    let program = lock_unpoisoned(&state.audio.shadow_channels)[channel].program.clone();
    Ok(analyzer::analyze_program_ex(&program, note.unwrap_or(48).min(108), with_fx.unwrap_or(true)))
}

#[tauri::command]
fn channel_set_mix(state: State<'_, AppState>, channel: usize, mix: ChannelMix) {
    if channel < NUM_CHANNELS {
        {
            let mut chs = lock_unpoisoned(&state.audio.shadow_channels);
            chs[channel].mix = mix;
            chs[channel].program.fx.master_fx1_send = mix.aux_a_send.clamp(0.0, 1.0);
            chs[channel].program.fx.master_fx2_send = mix.aux_b_send.clamp(0.0, 1.0);
        }
        state.audio.send(AudioCommand::SetChannelMix { channel, mix });
    }
}

#[tauri::command]
fn channel_set_fx(state: State<'_, AppState>, channel: usize, fx: PresetFxConfig) {
    if channel < NUM_CHANNELS {
        {
            let mut chs = lock_unpoisoned(&state.audio.shadow_channels);
            chs[channel].program.fx = fx;
            chs[channel].mix.aux_a_send = fx.master_fx1_send.clamp(0.0, 1.0);
            chs[channel].mix.aux_b_send = fx.master_fx2_send.clamp(0.0, 1.0);
        }
        state.audio.send(AudioCommand::SetChannelFx { channel, fx });
    }
}

#[tauri::command]
fn channel_set_filter(state: State<'_, AppState>, channel: usize, filter: ZPlaneParams) {
    if channel < NUM_CHANNELS {
        lock_unpoisoned(&state.audio.shadow_channels)[channel]
            .program
            .filter = filter;
        state
            .audio
            .send(AudioCommand::SetChannelFilter { channel, filter });
    }
}

/// The channel's filter as its preset was loaded or last saved.
#[tauri::command]
fn channel_filter_origin(state: State<'_, AppState>, channel: usize) -> Result<ZPlaneParams, String> {
    lock_unpoisoned(&state.audio.filter_origin).get(channel).copied().ok_or_else(|| "Invalid channel".to_string())
}

#[tauri::command]
fn channel_set_synth(state: State<'_, AppState>, channel: usize, synth: SynthConfig) {
    if channel < NUM_CHANNELS {
        lock_unpoisoned(&state.audio.shadow_channels)[channel]
            .program
            .synth = synth;
        state
            .audio
            .send(AudioCommand::SetChannelSynth { channel, synth });
    }
}

#[tauri::command]
fn channel_set_env(state: State<'_, AppState>, channel: usize, env_idx: u8, env: EnvParams) {
    if channel < NUM_CHANNELS {
        {
            let mut chs = lock_unpoisoned(&state.audio.shadow_channels);
            match env_idx {
                0 => chs[channel].program.env1 = env,
                1 => chs[channel].program.env2 = env,
                _ => chs[channel].program.env3 = env,
            }
        }
        state.audio.send(AudioCommand::SetChannelEnv {
            channel,
            env_idx,
            env,
        });
    }
}

#[tauri::command]
fn channel_set_lfo(state: State<'_, AppState>, channel: usize, lfo_idx: u8, lfo: LfoParams) {
    if channel < NUM_CHANNELS {
        {
            let mut chs = lock_unpoisoned(&state.audio.shadow_channels);
            if lfo_idx == 0 {
                chs[channel].program.lfo1 = lfo;
            } else {
                chs[channel].program.lfo2 = lfo;
            }
        }
        state.audio.send(AudioCommand::SetChannelLfo {
            channel,
            lfo_idx,
            lfo,
        });
    }
}

#[tauri::command]
fn channel_set_mod_slot(
    state: State<'_, AppState>,
    channel: usize,
    slot_idx: usize,
    slot: ModMatrixSlot,
) {
    if channel < NUM_CHANNELS && slot_idx < crate::modulation_matrix::MOD_SLOTS {
        lock_unpoisoned(&state.audio.shadow_channels)[channel]
            .program
            .mod_matrix[slot_idx] = slot;
        state.audio.send(AudioCommand::SetChannelModSlot {
            channel,
            slot_idx,
            slot,
        });
    }
}

#[tauri::command]
fn channel_set_program(
    state: State<'_, AppState>,
    channel: usize,
    mut program: ChannelProgram,
    keep_zones: bool,
) -> Result<ChannelSnapshot, String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    if keep_zones {
        let chs = lock_unpoisoned(&state.audio.shadow_channels);
        let existing_zones = chs[channel].program.zones.clone();
        if !existing_zones.is_empty() {
            program.zones = existing_zones;
            program.synth.use_samples = true;
        }
    } else {
        program.zones.clear();
    }
    let _ = apply_channel_program(&state.audio, channel, program);
    let chs = lock_unpoisoned(&state.audio.shadow_channels);
    Ok(ChannelSnapshot {
        index: channel,
        program: chs[channel].program.clone(),
        mix: chs[channel].mix,
    })
}

#[tauri::command]
fn channel_trigger_note(
    state: State<'_, AppState>,
    channel: usize,
    note: u8,
    velocity: u8,
    note_on: bool,
    direct: Option<bool>,
) {
    if channel >= NUM_CHANNELS {
        return;
    }
    // direct: sounds as is, even when the channel's sequencer takes notes (KEY / FOLLOW)
    if direct.unwrap_or(false) {
        state.audio.send(if note_on {
            AudioCommand::AuditionOn { channel, note, velocity }
        } else {
            AudioCommand::AuditionOff { channel, note }
        });
        return;
    }
    if note_on {
        state.audio.send(AudioCommand::NoteOn {
            channel,
            note,
            velocity,
        });
    } else {
        state.audio.send(AudioCommand::NoteOff { channel, note });
    }
}

#[tauri::command]
fn bus_set_config(state: State<'_, AppState>, config: BusMatrixConfig) {
    *lock_unpoisoned(&state.audio.shadow_bus_cfg) = config.clone();
    state.audio.send(AudioCommand::SetBusConfig(config));
}

#[tauri::command]
fn channel_update_zone(
    state: State<'_, AppState>,
    channel: usize,
    zone_index: usize,
    low_key: u8,
    high_key: u8,
    root_key: u8,
    low_vel: u8,
    high_vel: u8,
    tune_semitones: i8,
    fine_cents: i8,
    volume: f32,
    pan: f32,
    sample_start: usize,
    loop_enabled: bool,
    loop_start: usize,
    loop_end: usize,
) -> Result<ChannelSnapshot, String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    let updated_prog = {
        let mut chs = lock_unpoisoned(&state.audio.shadow_channels);
        let prog = &mut chs[channel].program;
        let z = prog
            .zones
            .get_mut(zone_index)
            .ok_or_else(|| "Zone index out of range".to_string())?;
        z.low_key = low_key.min(127);
        z.high_key = high_key.min(127).max(z.low_key);
        z.root_key = root_key.min(127);
        z.low_vel = low_vel.min(127);
        z.high_vel = high_vel.min(127).max(z.low_vel);
        z.tune_semitones = tune_semitones.clamp(-36, 36);
        z.fine_cents = fine_cents.clamp(-100, 100);
        z.volume = volume.clamp(0.0, 2.0);
        z.pan = pan.clamp(-1.0, 1.0);
        let max_f = z.sample_frames.saturating_sub(1);
        z.sample_start = sample_start.min(max_f);
        z.loop_enabled = loop_enabled;
        z.loop_end = loop_end.min(max_f);
        z.loop_start = loop_start.min(z.loop_end.saturating_sub(1));
        prog.clone()
    };
    state.audio.send(AudioCommand::SetChannelProgram {
        channel,
        program: Arc::new(updated_prog.clone()),
    });
    let mix = lock_unpoisoned(&state.audio.shadow_channels)[channel].mix;
    Ok(ChannelSnapshot {
        index: channel,
        program: updated_prog,
        mix,
    })
}

#[tauri::command]
fn channel_remove_zone(
    state: State<'_, AppState>,
    channel: usize,
    zone_index: usize,
) -> Result<ChannelSnapshot, String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    let updated_prog = {
        let mut chs = lock_unpoisoned(&state.audio.shadow_channels);
        let prog = &mut chs[channel].program;
        if zone_index < prog.zones.len() {
            prog.zones.remove(zone_index);
        }
        if prog.zones.is_empty() {
            prog.synth.use_samples = false;
        }
        prog.clone()
    };
    state.audio.send(AudioCommand::SetChannelProgram {
        channel,
        program: Arc::new(updated_prog.clone()),
    });
    let mix = lock_unpoisoned(&state.audio.shadow_channels)[channel].mix;
    Ok(ChannelSnapshot {
        index: channel,
        program: updated_prog,
        mix,
    })
}

#[tauri::command]
async fn channel_add_wav_zone_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    channel: usize,
) -> Result<Option<ChannelSnapshot>, String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .add_filter("Audio Sample", &["wav", "WAV", "flac", "FLAC"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid path: {}", e))?;
    let sample = load_wav_file(&path_buf)?;
    let root = voice_engine::parse_note_from_filename(&sample.name).unwrap_or(60);

    let updated_prog = {
        let mut chs = lock_unpoisoned(&state.audio.shadow_channels);
        let prog = &mut chs[channel].program;
        let next_id = prog.zones.iter().map(|z| z.id).max().unwrap_or(0) + 1;
        prog.zones
            .push(KeyZone::from_sample(next_id, sample, 0, 127, root));
        prog.synth.use_samples = true;
        prog.clone()
    };
    state.audio.send(AudioCommand::SetChannelProgram {
        channel,
        program: Arc::new(updated_prog.clone()),
    });
    let mix = lock_unpoisoned(&state.audio.shadow_channels)[channel].mix;
    Ok(Some(ChannelSnapshot {
        index: channel,
        program: updated_prog,
        mix,
    }))
}

#[tauri::command]
async fn channel_load_sfz_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    channel: usize,
) -> Result<Option<ChannelSnapshot>, String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .add_filter("SFZ Multisample", &["sfz", "SFZ"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid path: {}", e))?;
    let prog = import_sfz_file(&path_buf)?;
    let prog = apply_channel_program(&state.audio, channel, prog);
    let mix = lock_unpoisoned(&state.audio.shadow_channels)[channel].mix;
    Ok(Some(ChannelSnapshot {
        index: channel,
        program: prog,
        mix,
    }))
}

#[tauri::command]
async fn channel_load_wav_folder_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    channel: usize,
) -> Result<Option<ChannelSnapshot>, String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone.dialog().file().blocking_pick_folder()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;

    let Some(folder_path) = picked else {
        return Ok(None);
    };
    let path_buf = folder_path
        .into_path()
        .map_err(|e| format!("Invalid folder path: {}", e))?;
    let prog = import_wav_folder(&path_buf)?;
    let prog = apply_channel_program(&state.audio, channel, prog);
    let mix = lock_unpoisoned(&state.audio.shadow_channels)[channel].mix;
    Ok(Some(ChannelSnapshot {
        index: channel,
        program: prog,
        mix,
    }))
}

// ==================== E-MU .E4B BANK IMPORTER COMMANDS ====================

#[tauri::command]
async fn e4b_open_bank_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<E4bBankSummary>, String> {
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .add_filter("E-MU E4 Bank (.e4b)", &["e4b", "E4B", "e4", "E4"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid E4B path: {}", e))?;

    let parsed = tauri::async_runtime::spawn_blocking(move || parse_e4b_bank(&path_buf))
        .await
        .map_err(|e| format!("E4B worker error: {}", e))??;

    let summary = parsed.summary.clone();
    *lock_unpoisoned(&state.loaded_e4b) = Some(parsed);
    Ok(Some(summary))
}

/// SoundFont 2: parsed into the same bank model as .E4B, so the bank browser,
/// load-to-channel and merge-to-bank commands work on it unchanged.
#[tauri::command]
async fn sf2_open_bank_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<E4bBankSummary>, String> {
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .add_filter("SoundFont 2 (.sf2)", &["sf2", "SF2"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;
    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid SF2 path: {}", e))?;
    let parsed = tauri::async_runtime::spawn_blocking(move || sf2_importer::parse_sf2_bank(&path_buf))
        .await
        .map_err(|e| format!("SF2 worker error: {}", e))??;
    let summary = parsed.summary.clone();
    *lock_unpoisoned(&state.loaded_e4b) = Some(parsed);
    Ok(Some(summary))
}

/// Picks several .sf2 and / or .zip files (batch import).
#[tauri::command]
async fn sf2_pick_files(app: AppHandle) -> Result<Vec<String>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("SoundFont 2 or zip (.sf2, .zip)", &["sf2", "SF2", "zip", "ZIP"])
            .blocking_pick_files()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;
    Ok(picked
        .unwrap_or_default()
        .into_iter()
        .filter_map(|f| f.into_path().ok())
        .map(|p| p.to_string_lossy().to_string())
        .collect())
}

#[derive(Debug, Clone, Serialize)]
struct Sf2BatchResult {
    state: FullRackState,
    /// .sf2 files imported
    files: usize,
    presets: usize,
    banks: Vec<String>,
    /// files or archive entries that failed, with the reason
    errors: Vec<String>,
    /// non-fatal notes (untranslated modulators, ...)
    warnings: usize,
}

/// The .sf2 files to import: loose ones as they are, the ones inside zips extracted to `tmp`.
fn sf2_collect_sources(paths: &[String], tmp: &std::path::Path, errors: &mut Vec<String>) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        let path = std::path::Path::new(p);
        let is_zip = path.extension().map(|e| e.eq_ignore_ascii_case("zip")).unwrap_or(false);
        if !is_zip {
            out.push(path.to_path_buf());
            continue;
        }
        let zip = match zip_reader::ZipArchive::open(path) {
            Ok(z) => z,
            Err(e) => {
                errors.push(format!("{}: {}", p, e));
                continue;
            }
        };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("zip");
        let dir = tmp.join(sanitize_name(stem));
        let mut found = 0;
        for entry in &zip.entries {
            let lower = entry.name.to_ascii_lowercase();
            if !lower.ends_with(".sf2") || lower.starts_with("__macosx/") || lower.contains("/._") {
                continue;
            }
            found += 1;
            let base = entry.name.rsplit('/').next().unwrap_or("bank.sf2");
            let dest = dir.join(sanitize_name(base));
            match zip.read(entry).and_then(|bytes| {
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                std::fs::write(&dest, bytes).map_err(|e| e.to_string())
            }) {
                Ok(()) => out.push(dest),
                Err(e) => errors.push(format!("{} / {}: {}", stem, entry.name, e)),
            }
        }
        if found == 0 {
            errors.push(format!("{}: no .sf2 inside", p));
        }
    }
    out
}

fn sanitize_name(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() || " ._-()".contains(c) { c } else { '_' })
        .collect()
}

/// Imports several .sf2 (loose or inside zips) into banks: one bank per .sf2, or all into one
/// new bank named `single_bank`. Samples are extracted to WAV (the banks don't need the
/// .sf2 / .zip afterwards).
#[tauri::command]
async fn sf2_import_files(
    state: State<'_, AppState>,
    paths: Vec<String>,
    single_bank: Option<String>,
    on_progress: Channel<ImportProgress>,
) -> Result<Sf2BatchResult, String> {
    if paths.is_empty() {
        return Err("No files selected".to_string());
    }
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<Sf2BatchResult, String> {
        let tmp = std::env::temp_dir().join(format!("sycore_sf2_import_{}", std::process::id()));
        let mut errors = Vec::new();
        let sources = sf2_collect_sources(&paths, &tmp, &mut errors);
        let total = sources.len();
        let mut banks = Vec::new();
        let mut presets = 0usize;
        let mut files = 0usize;
        let mut warnings = 0usize;
        let mut single_id: Option<String> = None;
        for (i, src) in sources.iter().enumerate() {
            let fname = src.file_name().and_then(|s| s.to_str()).unwrap_or("bank.sf2").to_string();
            let _ = on_progress.send(ImportProgress { done: i, total, name: format!("{} — reading", fname) });
            let parsed = match sf2_importer::parse_sf2_bank(src) {
                Ok(p) => p,
                Err(e) => {
                    errors.push(format!("{}: {}", fname, e));
                    continue;
                }
            };
            warnings += parsed.summary.warnings.len();
            let mut bm = lock_unpoisoned(&bank);
            let bank_id = match (&single_bank, &single_id) {
                (Some(_), Some(id)) => id.clone(),
                (Some(name), None) => {
                    let info = bm.create_bank(name)?;
                    banks.push(info.name.clone());
                    single_id = Some(info.id.clone());
                    info.id
                }
                (None, _) => {
                    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("SF2");
                    let name = if parsed.summary.bank_name.trim().is_empty() { stem } else { parsed.summary.bank_name.as_str() };
                    let info = bm.create_bank(name)?;
                    banks.push(info.name.clone());
                    info.id
                }
            };
            let merged = bm.merge_programs_into_bank_with_progress(&bank_id, &parsed.programs, true, |done, n, name| {
                let _ = on_progress.send(ImportProgress {
                    done: i,
                    total,
                    name: format!("{} — {} ({}/{})", fname, name, done, n),
                });
            });
            match merged {
                Ok(_) => {
                    presets += parsed.programs.len();
                    files += 1;
                }
                Err(e) => errors.push(format!("{}: {}", fname, e)),
            }
        }
        let _ = std::fs::remove_dir_all(&tmp);
        let _ = on_progress.send(ImportProgress { done: total, total, name: String::new() });
        Ok(Sf2BatchResult {
            state: snapshot_rack_parts(&audio, &bank, &default_data_dir),
            files,
            presets,
            banks,
            errors,
            warnings,
        })
    })
    .await
    .map_err(|e| format!("SF2 import task failed: {}", e))?
}

#[tauri::command]
fn e4b_load_preset_to_channel(
    state: State<'_, AppState>,
    preset_index: usize,
    channel: usize,
) -> Result<ChannelSnapshot, String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    let prog = {
        let guard = lock_unpoisoned(&state.loaded_e4b);
        let bank = guard
            .as_ref()
            .ok_or_else(|| "No E4B bank currently loaded".to_string())?;
        bank.programs
            .get(preset_index)
            .cloned()
            .ok_or_else(|| "E4B preset index out of range".to_string())?
    };
    let prog = apply_channel_program(&state.audio, channel, prog);
    let mix = lock_unpoisoned(&state.audio.shadow_channels)[channel].mix;
    Ok(ChannelSnapshot {
        index: channel,
        program: prog,
        mix,
    })
}

#[tauri::command]
async fn e4b_load_bank_to_multi(state: State<'_, AppState>) -> Result<FullRackState, String> {
    let programs = {
        let guard = lock_unpoisoned(&state.loaded_e4b);
        let bank = guard
            .as_ref()
            .ok_or_else(|| "No E4B bank currently loaded".to_string())?;
        bank.programs.clone()
    };
    for (ch, prog) in programs.into_iter().take(NUM_CHANNELS).enumerate() {
        let _ = apply_channel_program(&state.audio, ch, prog);
    }
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        snapshot_rack_parts(&audio, &bank, &default_data_dir)
    })
    .await
    .map_err(|e| format!("State snapshot failed: {}", e))
}

/// Progress of a long import, streamed to the UI's progress modal.
#[derive(Debug, Clone, Serialize)]
struct ImportProgress {
    done: usize,
    total: usize,
    /// Preset being processed ("" while the bank file is written).
    name: String,
}

#[tauri::command]
async fn e4b_merge_to_bank(
    state: State<'_, AppState>,
    target_bank_id: Option<String>,
    new_bank_name: Option<String>,
    preset_indices: Option<Vec<usize>>,
    collect_samples: bool,
    on_progress: Channel<ImportProgress>,
) -> Result<FullRackState, String> {
    let (e4b_name, selected_programs) = {
        let guard = lock_unpoisoned(&state.loaded_e4b);
        let bank = guard
            .as_ref()
            .ok_or_else(|| "No E4B bank currently loaded".to_string())?;
        let progs: Vec<ChannelProgram> = match preset_indices {
            Some(indices) if !indices.is_empty() => indices
                .into_iter()
                .filter_map(|i| bank.programs.get(i).cloned())
                .collect(),
            _ => bank.programs.clone(),
        };
        (bank.summary.bank_name.clone(), progs)
    };
    if selected_programs.is_empty() {
        return Err("No presets selected to merge from E4B".to_string());
    }
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        {
            let mut bm = lock_unpoisoned(&bank);
            let bank_id = if let Some(ref existing) = target_bank_id {
                if !existing.trim().is_empty() {
                    existing.clone()
                } else {
                    let name = new_bank_name
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(&e4b_name);
                    bm.create_bank(name)?.id
                }
            } else {
                let name = new_bank_name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&e4b_name);
                bm.create_bank(name)?.id
            };
            bm.merge_programs_into_bank_with_progress(
                &bank_id,
                &selected_programs,
                collect_samples,
                |done, total, name| {
                    let _ = on_progress.send(ImportProgress { done, total, name: name.to_string() });
                },
            )?;
        }
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("E4B merge task failed: {}", e))?
}

// ==================== BANK MANAGEMENT & IMPORT/EXPORT COMMANDS ====================

#[tauri::command]
async fn bank_select(
    state: State<'_, AppState>,
    bank_id: String,
) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).select_bank(&bank_id)?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Bank select task failed: {}", e))?
}

#[tauri::command]
async fn bank_create(state: State<'_, AppState>, name: String) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).create_bank(&name)?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Bank create task failed: {}", e))?
}

#[tauri::command]
async fn bank_delete(
    state: State<'_, AppState>,
    bank_id: String,
) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).delete_bank(&bank_id)?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Bank delete task failed: {}", e))?
}

/// Applies the name / category chosen in the SAVE dialog to the channel's program
/// (blank values keep the current ones) and returns a copy of it to save.
fn rename_channel_program(
    state: &AppState,
    channel: usize,
    preset_name: &str,
    category: Option<&str>,
) -> ChannelProgram {
    let mut chs = lock_unpoisoned(&state.audio.shadow_channels);
    let seq_armed = chs[channel].mix.seq_enabled;
    let prog = &mut chs[channel].program;
    prog.seq_armed = seq_armed;
    prog.seq_inherited = false;
    if !preset_name.trim().is_empty() {
        prog.name = preset_name.trim().to_string();
    }
    if let Some(cat) = category.map(str::trim).filter(|c| !c.is_empty()) {
        prog.category = cat.to_string();
    }
    prog.clone()
}

#[tauri::command]
async fn bank_save_channel_preset(
    state: State<'_, AppState>,
    channel: usize,
    bank_id: String,
    preset_name: String,
    collect_samples: bool,
    category: Option<String>,
) -> Result<FullRackState, String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    let prog = rename_channel_program(&state, channel, &preset_name, category.as_deref());
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).save_preset_to_bank(&bank_id, &prog, collect_samples)?;
        lock_unpoisoned(&audio.filter_origin)[channel] = prog.filter;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Preset save task failed: {}", e))?
}

#[tauri::command]
async fn bank_remove_preset(
    state: State<'_, AppState>,
    bank_id: String,
    preset_index: usize,
) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).remove_preset_from_bank(&bank_id, preset_index)?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Preset remove task failed: {}", e))?
}

#[tauri::command]
async fn bank_toggle_favorite(
    state: State<'_, AppState>,
    bank_id: String,
    preset_index: usize,
) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).toggle_favorite(&bank_id, preset_index)?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Favorite toggle task failed: {}", e))?
}

#[tauri::command]
async fn bank_assign_category(
    state: State<'_, AppState>,
    bank_id: String,
    preset_indices: Vec<usize>,
    category: String,
) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).assign_category_to_presets(&bank_id, &preset_indices, &category)?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Category assign task failed: {}", e))?
}

/// Moves or copies the selected presets of a bank into another bank.
#[tauri::command]
async fn bank_transfer_presets(
    state: State<'_, AppState>,
    src_bank_id: String,
    preset_indices: Vec<usize>,
    dst_bank_id: String,
    copy: bool,
) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).transfer_presets(&src_bank_id, &preset_indices, &dst_bank_id, copy)?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Preset transfer task failed: {}", e))?
}

#[tauri::command]
async fn bank_category_add(
    state: State<'_, AppState>,
    name: String,
) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).add_category(&name)?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Category add task failed: {}", e))?
}

#[tauri::command]
async fn bank_category_rename(
    state: State<'_, AppState>,
    old_name: String,
    new_name: String,
) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).rename_category(&old_name, &new_name)?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Category rename task failed: {}", e))?
}

#[tauri::command]
async fn bank_category_delete(
    state: State<'_, AppState>,
    name: String,
) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).delete_category(&name)?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Category delete task failed: {}", e))?
}

#[tauri::command]
async fn bank_export_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    bank_id: String,
    collect_samples: bool,
) -> Result<Option<String>, String> {
    let default_dir = lock_unpoisoned(&state.bank).banks_dir.clone();
    let default_name = format!("{}.x3bank.json", bank_id.replace(' ', "_"));
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        if default_dir.is_dir() {
            app_clone
                .dialog()
                .file()
                .set_directory(default_dir)
                .set_file_name(default_name)
                .add_filter("SY.CORE Z-16 Preset Bank (.x3bank.json)", &["json"])
                .blocking_save_file()
        } else {
            app_clone
                .dialog()
                .file()
                .set_file_name(default_name)
                .add_filter("SY.CORE Z-16 Preset Bank (.x3bank.json)", &["json"])
                .blocking_save_file()
        }
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid export path: {}", e))?;
    let bank = Arc::clone(&state.bank);
    let exported = tauri::async_runtime::spawn_blocking(move || {
        lock_unpoisoned(&bank).export_bank_to_path(&bank_id, &path_buf, collect_samples)
    })
    .await
    .map_err(|e| format!("Bank export task failed: {}", e))??;
    Ok(Some(exported))
}

#[tauri::command]
async fn bank_export_compact_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    bank_id: String,
) -> Result<Option<String>, String> {
    let default_dir = lock_unpoisoned(&state.bank).banks_dir.clone();
    let default_name = format!("{}_list.json", bank_id.replace(' ', "_"));
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        if default_dir.is_dir() {
            app_clone
                .dialog()
                .file()
                .set_directory(default_dir)
                .set_file_name(default_name)
                .add_filter("Compact Preset List (.json)", &["json"])
                .blocking_save_file()
        } else {
            app_clone
                .dialog()
                .file()
                .set_file_name(default_name)
                .add_filter("Compact Preset List (.json)", &["json"])
                .blocking_save_file()
        }
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid export path: {}", e))?;
    let bank = Arc::clone(&state.bank);
    let exported = tauri::async_runtime::spawn_blocking(move || {
        lock_unpoisoned(&bank).export_bank_compact_to_path(&bank_id, &path_buf)
    })
    .await
    .map_err(|e| format!("Compact export task failed: {}", e))??;
    Ok(Some(exported))
}

#[derive(serde::Serialize)]
struct PackExportResult {
    path: String,
    missing_samples: usize,
}

/// CREATE PACK: asks where to save the `.z16` and builds it from `bank_id`.
#[tauri::command]
async fn bank_pack_export_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    bank_id: String,
    name: String,
    author: String,
    description: String,
) -> Result<Option<PackExportResult>, String> {
    let base = if name.trim().is_empty() { bank_id.clone() } else { name.trim().to_string() };
    let default_name = format!(
        "{}.z16",
        base.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect::<String>()
    );
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .set_file_name(default_name)
            .add_filter("SY.CORE Z-16 Sound Pack (.z16)", &["z16"])
            .blocking_save_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;
    let Some(file_path) = picked else {
        return Ok(None);
    };
    let mut path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid pack path: {}", e))?;
    if !path_buf.extension().map(|e| e.eq_ignore_ascii_case("z16")).unwrap_or(false) {
        path_buf.set_extension("z16");
    }
    let bank = Arc::clone(&state.bank);
    let (path, missing_samples) = tauri::async_runtime::spawn_blocking(move || {
        lock_unpoisoned(&bank).export_pack_to_path(&bank_id, &path_buf, &name, &author, &description)
    })
    .await
    .map_err(|e| format!("Pack export task failed: {}", e))??;
    Ok(Some(PackExportResult { path, missing_samples }))
}

#[derive(serde::Serialize)]
struct PackPick {
    path: String,
    manifest: bank_manager::PackManifest,
    existing_names: Vec<String>,
}

/// IMPORT PACK, step 1: picks a `.z16` and returns its manifest (for the rename prompt).
#[tauri::command]
async fn bank_pack_pick_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<PackPick>, String> {
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .add_filter("SY.CORE Z-16 Sound Pack (.z16, .zip)", &["z16", "Z16", "zip", "ZIP"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;
    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid pack path: {}", e))?;
    let p = path_buf.clone();
    let manifest = tauri::async_runtime::spawn_blocking(move || BankManager::read_pack_manifest(&p))
        .await
        .map_err(|e| format!("Pack read task failed: {}", e))??;
    let existing_names = lock_unpoisoned(&state.bank).list_banks().into_iter().map(|b| b.name).collect();
    Ok(Some(PackPick { path: path_buf.to_string_lossy().to_string(), manifest, existing_names }))
}

/// IMPORT PACK, step 2: imports the picked `.z16` as a new bank named `bank_name`.
#[tauri::command]
async fn bank_pack_import(
    state: State<'_, AppState>,
    path: String,
    bank_name: Option<String>,
) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).import_pack_from_path(std::path::Path::new(&path), bank_name.as_deref())?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Pack import task failed: {}", e))?
}

#[tauri::command]
async fn bank_set_data_dir_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    copy_existing: bool,
) -> Result<Option<FullRackState>, String> {
    let (start_dir, prev_active) = {
        let bm = lock_unpoisoned(&state.bank);
        (bm.base_dir.clone(), bm.active_bank_id.clone())
    };
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        if start_dir.is_dir() {
            app_clone
                .dialog()
                .file()
                .set_directory(start_dir)
                .blocking_pick_folder()
        } else {
            app_clone.dialog().file().blocking_pick_folder()
        }
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;

    let Some(folder_path) = picked else {
        return Ok(None);
    };
    let new_dir = bank_manager::normalize_display_path(
        folder_path
            .into_path()
            .map_err(|e| format!("Invalid folder path: {}", e))?,
    );

    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();

    let snapshot = tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        let old_base_dir = lock_unpoisoned(&bank).base_dir.clone();
        let (next_bm, _warnings) = BankManager::prepare_switched_manager(
            &old_base_dir,
            &prev_active,
            new_dir,
            copy_existing,
        )?;
        let final_dir = next_bm.base_dir.clone();
        {
            let mut bm = lock_unpoisoned(&bank);
            *bm = next_bm;
        }
        let is_default = match (
            std::fs::canonicalize(&final_dir),
            std::fs::canonicalize(&default_data_dir),
        ) {
            (Ok(a), Ok(b)) => a == b,
            _ => final_dir == default_data_dir,
        };
        save_configured_data_dir(
            &default_data_dir,
            if is_default { None } else { Some(&final_dir) },
        )?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Folder switch task failed: {}", e))??;

    Ok(Some(snapshot))
}

#[tauri::command]
async fn bank_reset_data_dir(
    state: State<'_, AppState>,
    copy_existing: bool,
) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();

    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        let (old_base_dir, prev_active) = {
            let bm = lock_unpoisoned(&bank);
            (bm.base_dir.clone(), bm.active_bank_id.clone())
        };
        let (next_bm, _warnings) = BankManager::prepare_switched_manager(
            &old_base_dir,
            &prev_active,
            default_data_dir.clone(),
            copy_existing,
        )?;
        {
            let mut bm = lock_unpoisoned(&bank);
            *bm = next_bm;
        }
        save_configured_data_dir(&default_data_dir, None)?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Folder reset task failed: {}", e))?
}

#[tauri::command]
async fn bank_import_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    merge_into_bank_id: Option<String>,
    collect_samples: bool,
) -> Result<Option<FullRackState>, String> {
    let default_dir = lock_unpoisoned(&state.bank).banks_dir.clone();
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        if default_dir.is_dir() {
            app_clone
                .dialog()
                .file()
                .set_directory(default_dir)
                .add_filter("SY.CORE Z-16 Bank or Preset (.json)", &["json"])
                .blocking_pick_file()
        } else {
            app_clone
                .dialog()
                .file()
                .add_filter("SY.CORE Z-16 Bank or Preset (.json)", &["json"])
                .blocking_pick_file()
        }
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid import path: {}", e))?;

    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    let snapshot = tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        lock_unpoisoned(&bank).import_bank_from_path(
            &path_buf,
            merge_into_bank_id.as_deref(),
            collect_samples,
        )?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Bank import task failed: {}", e))??;
    Ok(Some(snapshot))
}

// ==================== PRESET & MULTI-SETUP BANK COMMANDS ====================

#[tauri::command]
async fn preset_load_to_channel(
    state: State<'_, AppState>,
    channel: usize,
    preset_index: usize,
) -> Result<ChannelSnapshot, String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    tauri::async_runtime::spawn_blocking(move || -> Result<ChannelSnapshot, String> {
        let prog = lock_unpoisoned(&bank).load_preset_by_index(preset_index)?;
        let prog = apply_loaded_preset(&audio, channel, prog);
        audio.telemetry.ch_preset_idx[channel].store(preset_index as u32, Ordering::Relaxed);
        let mix = lock_unpoisoned(&audio.shadow_channels)[channel].mix;
        Ok(ChannelSnapshot {
            index: channel,
            program: prog,
            mix,
        })
    })
    .await
    .map_err(|e| format!("Preset load task failed: {}", e))?
}

#[tauri::command]
async fn preset_load_json_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    channel: usize,
) -> Result<Option<ChannelSnapshot>, String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .add_filter("SY.CORE Z-16 Preset", &["json"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid path: {}", e))?;
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let snap = tauri::async_runtime::spawn_blocking(move || -> Result<ChannelSnapshot, String> {
        let prog = lock_unpoisoned(&bank).load_preset_from_path(&path_buf)?;
        let prog = apply_loaded_preset(&audio, channel, prog);
        let mix = lock_unpoisoned(&audio.shadow_channels)[channel].mix;
        Ok(ChannelSnapshot {
            index: channel,
            program: prog,
            mix,
        })
    })
    .await
    .map_err(|e| format!("Preset load task failed: {}", e))??;
    Ok(Some(snap))
}

/// Shows a "Save as" dialog for a JSON file built by the UI and writes it.
/// Returns the saved path, or None if the dialog was cancelled.
#[tauri::command]
async fn json_save_dialog(
    app: AppHandle,
    default_name: String,
    filter_name: String,
    content: String,
) -> Result<Option<String>, String> {
    serde_json::from_str::<serde_json::Value>(&content)
        .map_err(|e| format!("Invalid JSON to export: {}", e))?;
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .set_file_name(default_name)
            .add_filter(filter_name, &["json"])
            .blocking_save_file()
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;
    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid save path: {}", e))?;
    std::fs::write(&path_buf, content)
        .map_err(|e| format!("Failed to write '{}': {}", path_buf.display(), e))?;
    Ok(Some(path_buf.to_string_lossy().to_string()))
}

#[tauri::command]
async fn preset_save_channel_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    channel: usize,
    preset_name: String,
    collect_samples: bool,
    category: Option<String>,
) -> Result<Option<String>, String> {
    if channel >= NUM_CHANNELS {
        return Err("Invalid channel".to_string());
    }
    let prog = rename_channel_program(&state, channel, &preset_name, category.as_deref());

    let default_dir = lock_unpoisoned(&state.bank).presets_dir.clone();
    let default_name = format!("{}.json", prog.name.replace(' ', "_"));
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        if default_dir.is_dir() {
            app_clone
                .dialog()
                .file()
                .set_directory(default_dir)
                .set_file_name(default_name)
                .add_filter("SY.CORE Z-16 Channel Preset", &["json"])
                .blocking_save_file()
        } else {
            app_clone
                .dialog()
                .file()
                .set_file_name(default_name)
                .add_filter("SY.CORE Z-16 Channel Preset", &["json"])
                .blocking_save_file()
        }
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid save path: {}", e))?;
    let bank = Arc::clone(&state.bank);
    let filter = prog.filter;
    let saved = tauri::async_runtime::spawn_blocking(move || {
        lock_unpoisoned(&bank).save_channel_preset(&path_buf, &prog, collect_samples)
    })
    .await
    .map_err(|e| format!("Preset save task failed: {}", e))??;
    lock_unpoisoned(&state.audio.filter_origin)[channel] = filter;
    Ok(Some(saved))
}

#[tauri::command]
async fn multi_save_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    multi_name: String,
    collect_samples: bool,
) -> Result<Option<String>, String> {
    let default_dir = lock_unpoisoned(&state.bank).multis_dir.clone();
    let clean_name = if multi_name.trim().is_empty() {
        "SYCORE_Z16_Multi".to_string()
    } else {
        multi_name.trim().to_string()
    };
    let file_name = format!("{}.json", clean_name.replace(' ', "_"));
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        if default_dir.is_dir() {
            app_clone
                .dialog()
                .file()
                .set_directory(default_dir)
                .set_file_name(file_name)
                .add_filter("SY.CORE Z-16 Multi-Setup", &["json"])
                .blocking_save_file()
        } else {
            app_clone
                .dialog()
                .file()
                .set_file_name(file_name)
                .add_filter("SY.CORE Z-16 Multi-Setup", &["json"])
                .blocking_save_file()
        }
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid save path: {}", e))?;

    let chs = lock_unpoisoned(&state.audio.shadow_channels).clone();
    let bus_cfg = lock_unpoisoned(&state.audio.shadow_bus_cfg).clone();
    let bpm = (state.audio.telemetry.bpm_hundredths.load(Ordering::Relaxed) as f32) / 100.0;
    let mut macro_ccs = [0u8; NUM_MACROS];
    let mut macro_vals = [0.0f32; NUM_MACROS];
    for i in 0..NUM_MACROS {
        macro_ccs[i] = state.audio.telemetry.macro_ccs[i].load(Ordering::Relaxed);
        macro_vals[i] =
            (state.audio.telemetry.macro_values[i].load(Ordering::Relaxed) as f32) / 10000.0;
    }

    let bank = Arc::clone(&state.bank);
    let saved = tauri::async_runtime::spawn_blocking(move || {
        lock_unpoisoned(&bank).save_multi_setup(
            &path_buf,
            clean_name,
            bpm,
            &chs,
            &bus_cfg,
            &macro_ccs,
            &macro_vals,
            collect_samples,
        )
    })
    .await
    .map_err(|e| format!("Multi save task failed: {}", e))??;
    Ok(Some(saved))
}

#[tauri::command]
async fn multi_load_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<FullRackState>, String> {
    let default_dir = lock_unpoisoned(&state.bank).multis_dir.clone();
    let app_clone = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        if default_dir.is_dir() {
            app_clone
                .dialog()
                .file()
                .set_directory(default_dir)
                .add_filter("SY.CORE Z-16 Multi-Setup", &["json"])
                .blocking_pick_file()
        } else {
            app_clone
                .dialog()
                .file()
                .add_filter("SY.CORE Z-16 Multi-Setup", &["json"])
                .blocking_pick_file()
        }
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Invalid load path: {}", e))?;

    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    let snapshot = tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        let setup = lock_unpoisoned(&bank).load_multi_setup(Path::new(&path_buf))?;
        apply_multi_setup(&audio, setup);

        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Multi load task failed: {}", e))??;

    Ok(Some(snapshot))
}

// ==================== TAURI ENTRYPOINT ====================

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let default_data_dir = bank_manager::normalize_display_path(
                app.path()
                    .app_data_dir()
                    .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default().join("emu_x3_data")),
            );
            let active_data_dir = load_configured_data_dir(&default_data_dir);
            let initial_cpu_cfg = load_audio_cpu_config(&default_data_dir);
            let bank = Arc::new(Mutex::new(BankManager::new(active_data_dir)));
            let initial_channels = lock_unpoisoned(&bank).build_initial_channels();
            let audio = Arc::new(AudioEngine::new(initial_channels, initial_cpu_cfg));

            let (pc_tx, pc_rx) = bounded::<(usize, u16, u8)>(64);
            let bridge_parser = midi_router::MidiParser::new(
                audio.cmd_tx.clone(),
                pc_tx.clone(),
                Arc::clone(&audio.telemetry),
            );
            let midi = Arc::new(MidiRouter::new(
                audio.cmd_tx.clone(),
                pc_tx,
                Arc::clone(&audio.telemetry),
            ));

            // Background worker handling MIDI Program Change (0xC0 + Bank Select) without locking MIDI/Audio threads
            let audio_pc = Arc::clone(&audio);
            let bank_pc = Arc::clone(&bank);
            thread::spawn(move || {
                while let Ok((channel, bank_sel, pc)) = pc_rx.recv() {
                    // PC unticked in the MIXER: this channel ignores Program Change
                    if !lock_unpoisoned(&audio_pc.shadow_channels)[channel].mix.pc_enabled {
                        audio_pc.telemetry.push_midi_log(
                            (channel + 1) as u8,
                            "PC OFF",
                            format!("C{:X} {:02X}", channel, pc),
                            "Program Change ignored (PC off for this channel in the MIXER)".to_string(),
                        );
                        continue;
                    }
                    match lock_unpoisoned(&bank_pc)
                        .load_preset_by_pc(bank_sel as usize, pc as usize)
                    {
                        Ok((resolved_idx, prog)) => {
                            let pname = prog.name.clone();
                            let pcat = prog.category.clone();
                            let _ = apply_loaded_preset(&audio_pc, channel, prog);
                            audio_pc.telemetry.ch_preset_idx[channel]
                                .store(resolved_idx as u32, Ordering::Relaxed);
                            audio_pc
                                .telemetry
                                .pc_revision
                                .fetch_add(1, Ordering::Relaxed);
                            audio_pc.telemetry.push_midi_log(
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
                            audio_pc.telemetry.push_midi_log(
                                (channel + 1) as u8,
                                "PC ERR",
                                format!("C{:X} {:02X}", channel, pc),
                                err,
                            );
                        }
                    }
                }
            });

            // Restore the last audio device and MIDI input (by name). Failures fall
            // back to defaults and never overwrite the saved selection.
            let dev_cfg = load_device_config(&default_data_dir);
            if dev_cfg.audio_driver.is_some() || dev_cfg.audio_device.is_some() {
                let cur = audio.get_hardware_info();
                if let Err(e) = audio.configure(
                    dev_cfg.audio_driver.clone(),
                    dev_cfg.audio_device.clone(),
                    dev_cfg.sample_rate.unwrap_or(cur.sample_rate),
                    dev_cfg.buffer_size.unwrap_or(cur.buffer_size),
                ) {
                    eprintln!("Could not restore audio device: {}", e);
                }
            }
            if dev_cfg.seq_clock.as_deref() == Some("Internal") {
                audio.telemetry.seq_clock_mode.store(1, Ordering::Relaxed);
            }
            if let Some(d) = dev_cfg.seq_density {
                audio.telemetry.seq_density.store((d.clamp(0.0, 1.0) * 1000.0).round() as u32, Ordering::Relaxed);
            }
            if let Some(cc) = dev_cfg.seq_density_cc.filter(|c| *c < 128) {
                audio.telemetry.seq_density_cc.store(cc, Ordering::Relaxed);
            }
            if let Some(ref name) = dev_cfg.midi_in {
                if let Err(e) = midi.connect_input(name) {
                    audio.telemetry.push_midi_log(0, "SYS", "--".to_string(), format!("Saved MIDI IN not available: {}", e));
                }
            }

            // Restore the 16 channels as they were at the last close, then keep the
            // session file up to date (every 5 s when something changed, and on exit).
            let session_path = default_data_dir.join(LAST_SESSION_FILE);
            if session_path.is_file() {
                match lock_unpoisoned(&bank).load_multi_setup(&session_path) {
                    Ok(setup) => apply_multi_setup(&audio, setup),
                    Err(e) => eprintln!("Could not restore last session: {}", e),
                }
            }
            let audio_save = Arc::clone(&audio);
            let session_dir = default_data_dir.clone();
            thread::spawn(move || {
                let mut last = current_session_json(&audio_save).unwrap_or_default();
                loop {
                    thread::sleep(Duration::from_secs(5));
                    save_session_if_changed(&audio_save, &session_dir, &mut last);
                }
            });

            // Universal Bridge: register so the DAW plugin can attach (after the device restore)
            let bridge = match ubridge_ipc::BridgeServer::start(
                ubridge_ipc::AppInfo::new(daw_bridge::APP_ID, daw_bridge::DISPLAY_NAME, daw_bridge::NUM_OUTPUTS),
                daw_bridge::Z16Bridge::new(Arc::clone(&audio), bridge_parser),
            ) {
                Ok(b) => Some(b),
                Err(e) => {
                    eprintln!("Universal Bridge unavailable: {}", e);
                    None
                }
            };

            // KEYBOARD SPLIT as it was saved
            let split_cfg = std::fs::read_to_string(default_data_dir.join(KEYBOARD_SPLIT_FILE))
                .ok()
                .and_then(|t| serde_json::from_str::<KeyboardSplit>(&t).ok())
                .map(sanitize_split)
                .unwrap_or_default();
            apply_keyboard_split(&audio, &split_cfg);

            // DRUM MACHINE as it was, and its MIDI Learn
            let drum_cfg = std::fs::read_to_string(default_data_dir.join(DRUM_FILE))
                .ok()
                .and_then(|t| serde_json::from_str::<DrumConfig>(&t).ok())
                .map(DrumConfig::sanitize)
                .unwrap_or_default();
            apply_drum(&audio, &drum_cfg);
            if let Some(map) = std::fs::read_to_string(default_data_dir.join(DRUM_LEARN_FILE))
                .ok()
                .and_then(|t| serde_json::from_str::<Vec<drum_machine::DmLearn>>(&t).ok())
            {
                audio.telemetry.dm_learn_any.store(!map.is_empty(), Ordering::Relaxed);
                *lock_unpoisoned(&audio.telemetry.dm_learn) = map;
            }

            app.manage(AppState {
                audio,
                midi,
                bank,
                default_data_dir,
                loaded_e4b: Mutex::new(None),
                _bridge: bridge,
                keyboard_split: Mutex::new(split_cfg),
                drum: Mutex::new(drum_cfg),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            subscribe_telemetry,
            channel_analyze,
            get_full_state,
            audio_get_info,
            audio_list_driver_devices,
            audio_configure,
            audio_set_cpu_config,
            midi_list_devices,
            midi_connect_in,
            midi_panic,
            midi_set_monitor,
            channel_set_sequence,
            seq_play,
            seq_set_density,
            seq_set_clock,
            seq_set_density_cc,
            seq_session_load,
            seq_session_save,
            templates_load,
            templates_save,
            split_get,
            split_set,
            split_latch,
            split_arm_learn,
            split_export_dialog,
            split_import_dialog,
            drum_get,
            drum_set,
            drum_transport,
            drum_stop_at_end,
            drum_fill,
            drum_select,
            drum_gen_fill,
            drum_presets_list,
            drum_preset_save,
            drum_preset_load,
            drum_preset_delete,
            drum_synth_kit,
            drum_load_sample,
            drum_import_midi,
            drum_learn_arm,
            drum_learn_get,
            drum_learn_clear,
            drum_learn_set_cc,
            seq_session_export,
            seq_session_import,
            seq_arm_learn,
            set_bpm,
            macro_set_value,
            macro_set_cc,
            midi_arm_macro_learn,
            channel_set_mix,
            channel_set_fx,
            channel_set_filter,
            channel_filter_origin,
            channel_set_synth,
            channel_set_env,
            channel_set_lfo,
            channel_set_mod_slot,
            channel_set_program,
            channel_trigger_note,
            bus_set_config,
            channel_update_zone,
            channel_remove_zone,
            channel_add_wav_zone_dialog,
            channel_load_sfz_dialog,
            channel_load_wav_folder_dialog,
            e4b_open_bank_dialog,
            sf2_open_bank_dialog,
            sf2_pick_files,
            sf2_import_files,
            e4b_load_preset_to_channel,
            e4b_load_bank_to_multi,
            e4b_merge_to_bank,
            bank_select,
            bank_create,
            bank_delete,
            bank_save_channel_preset,
            bank_remove_preset,
            bank_toggle_favorite,
            bank_assign_category,
            bank_transfer_presets,
            bank_category_add,
            bank_category_rename,
            bank_category_delete,
            bank_export_dialog,
            bank_export_compact_dialog,
            bank_import_dialog,
            bank_pack_export_dialog,
            bank_pack_pick_dialog,
            bank_pack_import,
            bank_set_data_dir_dialog,
            bank_reset_data_dir,
            preset_load_to_channel,
            preset_load_json_dialog,
            preset_save_channel_dialog,
            multi_save_dialog,
            json_save_dialog,
            multi_load_dialog,
        ])
        .build(tauri::generate_context!())
        .expect("error while building SY.CORE Z-16")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                let state = app.state::<AppState>();
                let mut last = String::new();
                save_session_if_changed(&state.audio, &state.default_data_dir, &mut last);
            }
        });
}

#[cfg(test)]
mod sf2_batch_tests {
    use super::*;

    /// A zip holding the choir .sf2 twice (deflated, in a folder) plus junk: both .sf2 are
    /// extracted and parse; macOS resource forks and other files are skipped.
    #[test]
    fn zip_of_soundfonts_is_extracted_and_parsed() {
        let sf2 = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/554-Flobakks Choir  Aahs 736KB.sf2");
        let Ok(bytes) = std::fs::read(&sf2) else { return };
        let zip = crate::zip_reader::tests::build_zip(&[
            ("Choirs/Choir A.sf2", &bytes, true),
            ("Choirs/Choir B.SF2", &bytes, false),
            ("__MACOSX/Choirs/._Choir A.sf2", b"junk", false),
            ("readme.txt", b"hello", true),
        ]);
        let base = std::env::temp_dir().join("sycore_sf2_batch_test");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let zip_path = base.join("choirs.zip");
        std::fs::write(&zip_path, zip).unwrap();
        let mut errors = Vec::new();
        let sources = sf2_collect_sources(&[zip_path.to_string_lossy().to_string()], &base.join("x"), &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(sources.len(), 2);
        for s in &sources {
            let bank = sf2_importer::parse_sf2_bank(s).expect("parse extracted sf2");
            assert_eq!(bank.programs[0].zones.len(), 8);
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
