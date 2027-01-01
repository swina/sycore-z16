mod audio_engine;
mod daw_bridge;
mod keyboards;
mod launchkey;
mod midi_router;
mod player;
mod compare;
mod master;
mod mp3;
mod recorder;
mod setlist;
mod surface;

use z16_core::performance::{PerfConfig, PerfInfo};
use z16_core::shared_file::SharedLists;
use z16_core::{
    analyzer, bank_manager, drum_kit, drum_library, drum_machine, e4b_importer, factory, keyboard_split, lock_unpoisoned,
    master_tone, modulation_matrix, performance_store, seq_library, sequencer, session, sf2_importer, two_sides::{self, Side}, voice_engine, zplane_filter,
};

use audio_engine::{
    AudioCommand, AudioCpuConfig, AudioEngine, AudioHardwareInfo, BusMatrixConfig, TelemetryFrame,
};
use bank_manager::BankManager;
use crossbeam_channel::bounded;
use drum_machine::DrumConfig;
use keyboard_split::KeyboardSplit;
use session::{
    apply_channel_program, apply_drum, apply_keyboard_split, apply_loaded_preset, apply_multi_setup,
    current_session_json, sanitize_split, snapshot_rack_parts, ChannelSnapshot,
    FullRackState, StorageConfig, DRUM_FILE,
    DRUM_LEARN_FILE, KEYBOARD_SPLIT_FILE, LAST_SESSION_FILE,
};
use sf2_importer::sf2_collect_sources;
use e4b_importer::{parse_e4b_bank, E4bBankSummary, ParsedE4bBank};
use midi_router::{InputRole, InputSetting, MidiDeviceList, MidiRouter, MidiSettings};
use modulation_matrix::{EnvParams, LfoParams, ModMatrixSlot, NUM_MACROS};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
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
    /// Every MIDI input used (`midi_in`: the one of the versions with a single input)
    #[serde(default)]
    midi: MidiSettings,
    /// SEQ DENSITY 0.0..=1.0 and its MIDI CC
    #[serde(default)]
    seq_density: Option<f32>,
    #[serde(default)]
    seq_density_cc: Option<u8>,
    /// SEQ CLOCK: "Auto" (follow MIDI clock) or "Internal"
    #[serde(default)]
    seq_clock: Option<String>,
    /// Folder of the recordings (`None`: in the music folder)
    #[serde(default)]
    rec_dir: Option<PathBuf>,
    /// REC leaves out the tracks of the setlist
    #[serde(default)]
    rec_no_tracks: bool,
    /// REC writes 32-bit float, before the soft limiter
    #[serde(default)]
    rec_for_master: bool,
    /// The keys (MIDI channel 1) play the part that the page shows
    #[serde(default)]
    keys_play_shown: bool,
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
    /// Lists that plugin instances may change too
    pub templates: SharedLists,
    pub seq_session: SharedLists,
    pub drum_patterns: SharedLists,
    /// The rack while the PERFORMANCE is on, the performance while it is off; `None`: not left yet
    other_side: Mutex<Option<Side>>,
    /// The setlist, and what plays it
    setlist: Mutex<setlist::Setlist>,
    player: setlist::Player,
}

// ==================== DRUM MACHINE ====================

const DRUM_PRESETS_DIR: &str = "drum_presets";

/// Sends the Drum Machine to the engine (and the MIDI thread's settings).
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

/// PERFORMANCE pads, with their live state.
#[tauri::command]
fn perf_get(state: State<'_, AppState>) -> PerfConfig {
    state.audio.performance()
}

#[tauri::command]
fn perf_set(state: State<'_, AppState>, config: PerfConfig) -> PerfConfig {
    state.audio.set_performance(config, false);
    state.audio.performance()
}

/// Puts a preset of the active bank on a lower pad (`None`: the sound the part has now).
#[tauri::command]
async fn perf_assign_preset(app: AppHandle, pad: usize, slot: usize, preset_index: Option<usize>) -> Result<PerfConfig, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        session::perf_assign_preset(&state.audio, &state.bank, pad, slot, preset_index)?;
        Ok(state.audio.performance())
    })
    .await
    .map_err(|e| format!("Preset task failed: {}", e))?
}

/// EDIT: changes a preset pad, and its part with it.
#[tauri::command]
async fn perf_edit_pad(app: AppHandle, pad: usize, slot: usize, sound: session::PadSound) -> Result<PerfConfig, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        session::perf_edit_pad(&state.audio, &state.bank, pad, slot, sound)?;
        Ok(state.audio.performance())
    })
    .await
    .map_err(|e| format!("Preset task failed: {}", e))?
}

/// EDIT: the part takes the sound of a preset pad.
#[tauri::command]
fn perf_show_preset(state: State<'_, AppState>, pad: usize, slot: usize) -> PerfConfig {
    session::perf_show_preset(&state.audio, pad, slot);
    state.audio.performance()
}

/// EDIT: two pads change places, and their parts with them: which ones.
#[tauri::command]
fn perf_move_pad(state: State<'_, AppState>, from: usize, to: usize) -> Result<Option<(u8, u8)>, String> {
    session::perf_move_pad(&state.audio, from, to)
}

/// The sound of a part on another one too.
#[tauri::command]
fn part_copy_sound(state: State<'_, AppState>, from: usize, to: usize) -> Result<(), String> {
    session::copy_sound(&state.audio, from, to)
}

/// Takes back the last `perf_edit_pad`: the pad and slot, if there was one.
#[tauri::command]
fn perf_undo_pad(state: State<'_, AppState>) -> Option<(usize, usize)> {
    session::perf_undo_pad(&state.audio)
}

/// The takes of the stages: how long, and how they play.
#[tauri::command]
fn perf_takes(state: State<'_, AppState>) -> z16_core::takes::ShownTakes {
    z16_core::takes::shown(&state.audio)
}

#[tauri::command]
fn perf_take(state: State<'_, AppState>, stage: usize, what: z16_core::takes::Asked) -> z16_core::takes::ShownTakes {
    z16_core::takes::ask(&state.audio, stage, what)
}

/// The take of a stage, for the piano roll.
#[tauri::command]
fn perf_take_get(state: State<'_, AppState>, stage: usize) -> Option<z16_core::takes::StageTake> {
    z16_core::takes::get(&state.audio, stage)
}

#[tauri::command]
fn perf_take_put(state: State<'_, AppState>, stage: usize, take: z16_core::takes::Take, first: bool) -> z16_core::takes::ShownTakes {
    z16_core::takes::put(&state.audio, stage, take, first)
}

/// Returns the path, or None when the dialog is cancelled.
#[tauri::command]
async fn perf_take_export(app: AppHandle, stage: usize, name: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let take = z16_core::takes::get(&state.audio, stage).ok_or("No take on this stage")?;
        let bpm = state.audio.telemetry.bpm_hundredths.load(Ordering::Relaxed) as f32 / 100.0;
        let file = format!("{}.mid", seq_library::file_stem(&name));
        let Some(fp) = app.dialog().file().add_filter("MIDI file (.mid)", &["mid"]).set_file_name(file).blocking_save_file() else { return Ok(None) };
        let path = fp.into_path().map_err(|e| format!("Invalid path: {e}"))?;
        std::fs::write(&path, z16_core::takes::to_midi(&take, bpm, &name)).map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
        Ok(Some(path.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| format!("Export task failed: {e}"))?
}

/// A MIDI file as a take, not put on the stage yet, and how many tracks with notes it has.
#[tauri::command]
async fn perf_take_import(app: AppHandle, part: u8) -> Result<Option<(z16_core::takes::Take, usize)>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(fp) = app.dialog().file().add_filter("MIDI file", &["mid", "midi"]).blocking_pick_file() else { return Ok(None) };
        let path = fp.into_path().map_err(|e| format!("Invalid path: {e}"))?;
        z16_core::takes::from_midi(&std::fs::read(&path).map_err(|e| format!("Failed to read: {e}"))?, part).map(Some)
    })
    .await
    .map_err(|e| format!("Import task failed: {e}"))?
}

/// A control of the page pressed (`performance::PA_*`).
#[tauri::command]
fn perf_press(state: State<'_, AppState>, action: u8) {
    session::perf_press(&state.audio, action);
}

/// Saved performances (`performances/*.json`).
#[tauri::command]
async fn performances_list(state: State<'_, AppState>) -> Result<Vec<performance_store::Summary>, String> {
    Ok(performance_store::summaries(&state.default_data_dir))
}

/// The sequences on the pads of every saved performance.
#[tauri::command]
async fn performance_sequences(app: AppHandle) -> Result<Vec<performance_store::SavedSeq>, String> {
    tauri::async_runtime::spawn_blocking(move || performance_store::sequences(&app.state::<AppState>().default_data_dir))
        .await
        .map_err(|e| format!("Performance sequences task failed: {}", e))
}

#[tauri::command]
async fn performance_save(app: AppHandle, name: String, info: Option<PerfInfo>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let name = performance_store::clean_name(&name)?;
        session::name_performance(&state.audio, &name, info);
        // from the rack too, what is saved is the performance
        let waiting = lock_unpoisoned(&state.other_side).clone().filter(|_| !state.audio.performance_on());
        let side = match waiting {
            Some(w) => two_sides::performance_side(&state.audio, &w, &name),
            None => this_side(&state),
        };
        performance_store::save(&state.default_data_dir, &name, session::renamed(side.setup, &name), side.split, side.drum)?;
        Ok(name)
    })
    .await
    .map_err(|e| format!("Performance save task failed: {}", e))?
}

/// The sounds of the performance as presets of the active bank.
#[tauri::command]
async fn performance_sounds_to_bank(app: AppHandle) -> Result<session::SoundsSaved, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        session::performance_sounds_to_bank(&state.audio, &state.bank)
    })
    .await
    .map_err(|e| format!("Sounds save task failed: {}", e))?
}

const OTHER_SIDE_FILE: &str = "other_side.json";

/// Keeps the side that waits on the disk too: it is still there after closing the app.
fn write_other_side(state: &AppState, side: Option<&Side>) {
    let path = state.default_data_dir.join(OTHER_SIDE_FILE);
    let done = match side {
        Some(s) => serde_json::to_vec(s).map_err(|e| e.to_string()).and_then(|json| z16_core::shared_file::write_atomic(&path, json).map_err(|e| e.to_string())),
        None if path.exists() => std::fs::remove_file(&path).map_err(|e| e.to_string()),
        None => Ok(()),
    };
    if let Err(e) = done {
        eprintln!("The side that waits was not written: {e}");
    }
}

fn this_side(state: &AppState) -> Side {
    Side::now(&state.audio, current_split(state), lock_unpoisoned(&state.drum).clone())
}

/// PERFORMANCE on or off: its sounds and those of the rack change over.
fn switch_performance(state: &AppState, on: bool) {
    let mut other = lock_unpoisoned(&state.other_side);
    if state.audio.performance_on() == on {
        return;
    }
    let mut here = this_side(state);
    // a rack left as it was found goes on taking the sounds of the performance
    here.follows = on && other.as_ref().is_some_and(|perf| here.sounds_like(perf));
    if let Some((split, drum)) = two_sides::change_over(&state.audio, on, &here, other.take()) {
        if let Err(e) = store_split(state, split).and_then(|_| store_drum(state, drum)) {
            state.audio.telemetry.push_midi_log(0, "SYS", "--".to_string(), format!("PERFORMANCE: {e}"));
        }
    }
    write_other_side(state, Some(&here));
    *other = Some(here);
    state.audio.telemetry.rack.ask(z16_core::rack_control::Ask::Changed(on));
}

/// Puts a saved performance on: parts, sounds, pads, Drum Machine, split and tempo.
fn load_performance(state: &AppState, name: &str) -> Result<(), String> {
    let file = performance_store::load(&state.default_data_dir, name, &lock_unpoisoned(&state.bank))?;
    put_performance(state, name, file)
}

/// It is on when it is loaded, however it was saved. The rack, if that was on, waits.
fn put_performance(state: &AppState, name: &str, mut file: performance_store::PerformanceFile) -> Result<(), String> {
    if !state.audio.performance_on() {
        let mut other = lock_unpoisoned(&state.other_side);
        let mut rack = this_side(state);
        rack.follows = other.as_ref().is_some_and(|perf| rack.sounds_like(perf));
        write_other_side(state, Some(&rack));
        *other = Some(rack);
    }
    if let Some(p) = &mut file.multi.performance {
        p.enabled = true;
    }
    session::load_performance_multi(&state.audio, name, file.multi, &mut file.drum);
    store_split(state, file.split)?;
    session::cue_drums(&state.audio, &file.drum);
    store_drum(state, file.drum)?;
    Ok(())
}

/// Puts on a performance to begin from. An empty one doesn't empty the rack: if that was still a copy of the
/// performance, it keeps the sounds it has now.
fn new_performance(state: &AppState, template: Option<&str>) -> Result<(), String> {
    let file = z16_core::factory::new_performance(&state.audio, &state.default_data_dir, template, &lock_unpoisoned(&state.bank))?;
    if template.is_none() && state.audio.performance_on() {
        let mut other = lock_unpoisoned(&state.other_side);
        if other.as_ref().is_none_or(|rack| rack.follows) {
            let rack = this_side(state).kept();
            write_other_side(state, Some(&rack));
            *other = Some(rack);
        }
    }
    put_performance(state, "", file)?;
    if template.is_none() {
        let mut other = lock_unpoisoned(&state.other_side);
        if let Some(rack) = other.take_if(|rack| rack.follows) {
            let rack = rack.kept();
            write_other_side(state, Some(&rack));
            *other = Some(rack);
        }
    }
    Ok(())
}

/// The app as the Launchkey sees it.
struct LaunchkeyApp(AppHandle);

impl launchkey::App for LaunchkeyApp {
    fn pattern(&self, i: usize) -> String {
        let state = self.0.state::<AppState>();
        let drum = lock_unpoisoned(&state.drum);
        drum.patterns.get(i).map(|p| if p.name.is_empty() { format!("Pattern {}", (b'A' + i as u8) as char) } else { p.name.clone() }).unwrap_or_default()
    }

    fn performances(&self) -> Vec<String> {
        performance_store::list(&self.0.state::<AppState>().default_data_dir)
    }

    fn load(&self, name: &str) {
        let state = self.0.state::<AppState>();
        if let Err(e) = load_performance(&state, name) {
            state.audio.telemetry.push_midi_log(0, "SYS", "--".to_string(), format!("Launchkey: {name} not loaded: {e}"));
        }
        // saved while it was off: the keyboard would lose its pads
        performance_changed(&state);
    }

    fn always(&self) {
        let state = self.0.state::<AppState>();
        let was = state.midi.settings();
        let s = state.midi.set_launchkey(launchkey::LaunchkeyUse::Always);
        keys_with_the_rack(&state, &was, &s);
        save_midi_settings(&state, s);
        state.audio.telemetry.midi_rev.fetch_add(1, Ordering::Relaxed); // the page shows it
    }
}

/// Another performance was put on, not by the page: it is on, and the page shows it.
fn performance_changed(state: &AppState) {
    let perf = state.audio.performance();
    if !perf.enabled {
        state.audio.set_performance(PerfConfig { enabled: true, ..perf }, false);
    }
    state.audio.telemetry.perf_loads.fetch_add(1, Ordering::Relaxed);
}

// ==================== SETLIST ====================

/// The app as the setlist sees it.
struct SetlistApp {
    app: AppHandle,
    audio: Arc<AudioEngine>,
}

impl setlist::Host for SetlistApp {
    type Perf = performance_store::PerformanceFile;

    fn rate(&self) -> u32 {
        self.audio.out_rate()
    }

    fn performance(&self) -> String {
        self.audio.performance().name
    }

    fn read(&self, name: &str) -> Result<Self::Perf, String> {
        let state = self.app.state::<AppState>();
        let bank = lock_unpoisoned(&state.bank);
        performance_store::load(&state.default_data_dir, name, &bank)
    }

    fn put(&self, name: &str, p: Self::Perf) -> Result<(), String> {
        let state = self.app.state::<AppState>();
        let done = put_performance(&state, name, p);
        performance_changed(&state);
        // a stage recalled before the engine has stopped would wait for a bar that never comes
        for _ in 0..40 {
            if !self.audio.telemetry.perf_playing.load(Ordering::Relaxed) {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        done
    }

    fn stage(&self, n: u8) {
        self.audio.telemetry.perf_store.store(false, Ordering::Relaxed); // recalled, never written
        session::perf_press(&self.audio, z16_core::performance::PA_STAGE + n);
    }

    fn play(&self, on: bool) {
        self.audio.send(AudioCommand::SeqTransport { play: on });
    }
}

fn store_setlist(state: &AppState, list: setlist::Setlist) -> Result<setlist::Setlist, String> {
    let list = list.sanitize();
    *lock_unpoisoned(&state.setlist) = list.clone();
    state.player.ask(setlist::Ask::Set(list.clone()));
    setlist::save_current(&state.default_data_dir, &list)?;
    Ok(list)
}

#[tauri::command]
fn setlist_get(state: State<'_, AppState>) -> setlist::Setlist {
    lock_unpoisoned(&state.setlist).clone()
}

#[tauri::command]
fn setlist_set(state: State<'_, AppState>, list: setlist::Setlist) -> Result<setlist::Setlist, String> {
    store_setlist(&state, list)
}

#[tauri::command]
fn setlists_list(state: State<'_, AppState>) -> Vec<String> {
    setlist::names(&state.default_data_dir)
}

#[tauri::command]
fn setlist_save(state: State<'_, AppState>, name: String) -> Result<setlist::Setlist, String> {
    let list = lock_unpoisoned(&state.setlist).clone();
    let list = setlist::save(&state.default_data_dir, &name, list)?;
    store_setlist(&state, list)
}

/// Opens a saved one; what plays stops.
#[tauri::command]
fn setlist_load(state: State<'_, AppState>, name: String) -> Result<setlist::Setlist, String> {
    let list = setlist::load(&state.default_data_dir, &name)?;
    state.player.ask(setlist::Ask::Stop);
    store_setlist(&state, list)
}

#[tauri::command]
fn setlist_delete(state: State<'_, AppState>, name: String) -> Result<(), String> {
    setlist::delete(&state.default_data_dir, &name)
}

#[derive(Serialize)]
struct TracksPicked {
    items: Vec<setlist::Item>,
    errors: Vec<String>,
}

/// Audio files for the setlist, with their length.
#[tauri::command]
async fn setlist_pick_tracks(app: AppHandle) -> Result<TracksPicked, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let picked = app.dialog().file().add_filter("Audio (MP3, WAV, FLAC)", &player::EXTENSIONS).blocking_pick_files().unwrap_or_default();
        let mut out = TracksPicked { items: Vec::new(), errors: Vec::new() };
        for f in picked {
            match f.into_path().map_err(|e| e.to_string()).and_then(|p| setlist::track(&p)) {
                Ok(i) => out.items.push(i),
                Err(e) => out.errors.push(e),
            }
        }
        out
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))
}

#[tauri::command]
fn setlist_ask(state: State<'_, AppState>, ask: setlist::Ask) {
    state.player.ask(ask);
}

#[tauri::command]
fn setlist_status(state: State<'_, AppState>) -> setlist::Status {
    state.player.status()
}

/// Whether REC takes the tracks too; `on`: changes it.
#[tauri::command]
fn rec_tracks(state: State<'_, AppState>, on: Option<bool>) -> bool {
    if let Some(on) = on {
        update_device_config(&state.default_data_dir, |c| c.rec_no_tracks = !on);
        state.audio.set_rec_tracks(on);
    }
    !load_device_config(&state.default_data_dir).rec_no_tracks
}

/// Whether REC writes what a master is best made from; `on`: changes it, from the next recording.
#[tauri::command]
fn rec_for_master(state: State<'_, AppState>, on: Option<bool>) -> bool {
    if let Some(on) = on {
        update_device_config(&state.default_data_dir, |c| c.rec_for_master = on);
    }
    load_device_config(&state.default_data_dir).rec_for_master
}

#[tauri::command]
async fn performance_load(app: AppHandle, name: String) -> Result<FullRackState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        load_performance(&state, &name)?;
        Ok(snapshot_rack_parts(&state.audio, &state.bank, &state.default_data_dir))
    })
    .await
    .map_err(|e| format!("Performance load task failed: {}", e))?
}

/// What a new performance may begin from.
#[tauri::command]
fn performance_templates() -> Result<Vec<performance_store::Summary>, String> {
    z16_core::factory::templates()
}

/// A new performance, without a name: from a template, or empty (`None`).
#[tauri::command]
async fn performance_new(app: AppHandle, template: Option<String>) -> Result<FullRackState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        new_performance(&state, template.as_deref())?;
        Ok(snapshot_rack_parts(&state.audio, &state.bank, &state.default_data_dir))
    })
    .await
    .map_err(|e| format!("New performance task failed: {}", e))?
}

#[tauri::command]
fn performance_delete(state: State<'_, AppState>, name: String) -> Result<(), String> {
    performance_store::delete(&state.default_data_dir, &name)
}

/// Where REC writes: the folder chosen, or `SY.CORE Z-16` in the user's music folder.
fn recordings_dir(app: &AppHandle) -> PathBuf {
    if let Some(dir) = load_device_config(&app.state::<AppState>().default_data_dir).rec_dir {
        return dir;
    }
    match app.path().audio_dir() {
        Ok(music) => music.join("SY.CORE Z-16"),
        Err(_) => app.state::<AppState>().default_data_dir.join("recordings"),
    }
}

#[tauri::command]
fn rec_dir_get(app: AppHandle) -> String {
    recordings_dir(&app).to_string_lossy().into_owned()
}

/// Chooses the folder of the recordings; `None` if the dialog is cancelled.
#[tauri::command]
async fn rec_dir_dialog(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let now = recordings_dir(&app);
        let mut dialog = app.dialog().file();
        if let Some(dir) = now.ancestors().find(|d| d.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(picked) = dialog.blocking_pick_folder() else { return Ok(None) };
        let dir = bank_manager::normalize_display_path(picked.into_path().map_err(|e| format!("Invalid folder path: {}", e))?);
        update_device_config(&app.state::<AppState>().default_data_dir, |c| c.rec_dir = Some(dir));
        Ok(Some(rec_dir_get(app)))
    })
    .await
    .map_err(|e| format!("Dialog error: {}", e))?
}

/// Back to the music folder.
#[tauri::command]
fn rec_dir_reset(app: AppHandle) -> String {
    update_device_config(&app.state::<AppState>().default_data_dir, |c| c.rec_dir = None);
    rec_dir_get(app)
}

/// Shows the recordings in the file manager.
#[tauri::command]
fn rec_dir_open(app: AppHandle) -> Result<(), String> {
    let dir = recordings_dir(&app);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Can't open {}: {}", dir.display(), e))?;
    show_folder(&dir)
}

fn show_folder(dir: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(if cfg!(target_os = "windows") {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    if cfg!(target_os = "linux") {
        cmd.env_remove("LD_LIBRARY_PATH"); // the AppImage's libraries are not for other programs
    }
    let mut child = cmd.arg(dir).spawn().map_err(|e| format!("Can't open {}: {}", dir.display(), e))?;
    thread::spawn(move || child.wait());
    Ok(())
}

/// REC: the output of the app in a WAV with the name of the performance, at once or from PLAY.
#[tauri::command]
async fn rec_start(app: AppHandle, with_play: bool) -> Result<recorder::RecStatus, String> {
    let audio = Arc::clone(&app.state::<AppState>().audio);
    let perf = audio.performance();
    let bpm = audio.telemetry.bpm_hundredths.load(Ordering::Relaxed) as f32 / 100.0;
    let name = recorder::file_name(&perf.name, &perf.info, bpm);
    let whole = load_device_config(&app.state::<AppState>().default_data_dir).rec_for_master;
    audio.record(&recordings_dir(&app), &name, with_play, whole)?;
    Ok(audio.recorder().status())
}

/// Ends it; `None` if it had ended already (the device changed, a DAW took the audio).
#[tauri::command]
async fn rec_stop(app: AppHandle) -> Result<Option<recorder::RecDone>, String> {
    let audio = Arc::clone(&app.state::<AppState>().audio);
    tauri::async_runtime::spawn_blocking(move || audio.recorder().stop())
        .await
        .map_err(|e| format!("Recording task failed: {}", e))
}

#[tauri::command]
fn rec_status(state: State<'_, AppState>) -> recorder::RecStatus {
    state.audio.recorder().status()
}

static MASTER: LazyLock<master::Job> = LazyLock::new(master::Job::default);

/// The file to be mastered; `None` if the dialog is cancelled.
#[tauri::command]
async fn master_pick(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app.dialog().file().add_filter("Audio (WAV, FLAC, MP3)", &player::EXTENSIONS);
        let dir = recordings_dir(&app);
        if dir.is_dir() {
            dialog = dialog.set_directory(dir);
        }
        let Some(picked) = dialog.blocking_pick_file() else { return Ok(None) };
        let path = picked.into_path().map_err(|e| format!("Invalid path: {e}"))?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| format!("Dialog error: {e}"))?
}

#[tauri::command]
async fn master_analyze(path: PathBuf) -> Result<master::Analysis, String> {
    tauri::async_runtime::spawn_blocking(move || MASTER.analyze(&path)).await.map_err(|e| format!("Master task failed: {e}"))?
}

/// Makes the master in a temporary file, to be listened to; the one before goes.
#[tauri::command]
async fn master_run(path: PathBuf, settings: master::Settings) -> Result<master::Done, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let done = MASTER.run(&path, settings, &master::temporary())?;
        master::forget(Some(Path::new(&done.path)));
        Ok(done)
    })
    .await.map_err(|e| format!("Master task failed: {e}"))?
}

/// Puts it beside the recording, with what it is for (`CD`...) in its name.
#[tauri::command]
async fn master_save(made: PathBuf, original: PathBuf, kind: String) -> Result<String, String> {
    if made.parent() != Some(master::temporary().as_path()) {
        return Err("This is not a master made here".to_string());
    }
    tauri::async_runtime::spawn_blocking(move || Ok(master::save(&made, &original, &kind)?.to_string_lossy().into_owned())).await.map_err(|e| format!("Master task failed: {e}"))?
}

/// Its MP3, beside the recording too.
#[tauri::command]
async fn master_mp3(made: PathBuf, original: PathBuf, kind: String, artist: String, kbps: u32) -> Result<master::Mp3, String> {
    if made.parent() != Some(master::temporary().as_path()) {
        return Err("This is not a master made here".to_string());
    }
    tauri::async_runtime::spawn_blocking(move || MASTER.mp3(&made, &original, &kind, &artist, kbps)).await.map_err(|e| format!("Master task failed: {e}"))?
}

#[tauri::command]
fn master_status() -> master::Status {
    MASTER.status()
}

#[tauri::command]
fn master_cancel() {
    MASTER.cancel();
}

/// Plays original and master together, one of them heard, from so many seconds.
#[tauri::command]
async fn master_listen(app: AppHandle, listen: compare::Listen) -> Result<(), String> {
    let audio = Arc::clone(&app.state::<AppState>().audio);
    tauri::async_runtime::spawn_blocking(move || audio.listening.play(&listen, audio.out_rate())).await.map_err(|e| format!("Listening failed: {e}"))?
}

/// Which one is heard, at what level (dB) each, and equalizer and compressor.
#[tauri::command]
fn master_listen_set(state: State<'_, AppState>, master: bool, levels: [f32; 2], tone: master_tone::Tone, bands: master_tone::Levels) {
    state.audio.listening.set(master, levels, &tone, &bands);
}

#[tauri::command]
fn master_listen_stop(state: State<'_, AppState>) {
    state.audio.listening.stop();
}

/// Spectra of original and master as they play; `None`: nothing does.
#[tauri::command(async)]
fn master_listen_live(state: State<'_, AppState>) -> Option<[Vec<f64>; 2]> {
    state.audio.listening.live()
}

/// The curve of the equalizer, and how much louder it makes this spectrum.
#[tauri::command]
fn master_curve(eq: [master_tone::EqBand; master_tone::EQ_BANDS], spectrum: Vec<f64>, rate: u32) -> master_tone::Curve {
    master_tone::curve(&eq, &spectrum, rate)
}

/// An equalizer for this spectrum.
#[tauri::command]
fn master_suggest(spectrum: Vec<f64>) -> [master_tone::EqBand; master_tone::EQ_BANDS] {
    master_tone::suggest(&spectrum)
}

/// Seconds from the beginning; `None`: nothing plays.
#[tauri::command]
fn master_listen_at(state: State<'_, AppState>) -> Option<f64> {
    state.audio.listening.at()
}

/// Shows the folder of a file in the file manager.
#[tauri::command]
fn master_show(path: PathBuf) -> Result<(), String> {
    let dir = path.parent().filter(|d| d.is_dir()).ok_or("The folder is not there any more")?;
    show_folder(dir)
}

/// SHIFT of the PERFORMANCE page: with it the sequence pads write a new sequence.
#[tauri::command]
fn perf_shift(state: State<'_, AppState>, on: bool) {
    state.audio.telemetry.perf_shift.store(on, Ordering::Relaxed);
}

/// Lets a sequence be heard on a part, in loop (`None`: stops).
#[tauri::command]
fn seq_audition(state: State<'_, AppState>, channel: usize, sequence: Option<sequencer::SeqPattern>) {
    session::audition_sequence(&state.audio, channel, sequence);
}

/// The encoders and sliders of the page as they are now.
#[tauri::command]
fn perf_controls(state: State<'_, AppState>) -> z16_core::perf_controls::Controls {
    z16_core::perf_controls::all(&state.audio)
}

/// Moves one of them (0..1).
#[tauri::command]
fn perf_control(state: State<'_, AppState>, ctl: u8, value: f32) -> z16_core::perf_controls::Controls {
    z16_core::perf_controls::set(&state.audio, ctl, value);
    z16_core::perf_controls::all(&state.audio)
}

/// Selects a pad without switching it.
#[tauri::command]
fn perf_select(state: State<'_, AppState>, pad: u8) -> PerfConfig {
    session::perf_select(&state.audio, pad);
    state.audio.performance()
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

/// The kits that can be built, with the sounds of their tracks.
#[tauri::command]
fn drum_kits() -> [drum_kit::KitInfo; 3] {
    drum_kit::Kit::ALL.map(drum_kit::Kit::info)
}

/// Builds a kit (the Synth Kit if it isn't said which) on `part`: one key zone per Drum Machine track, and the other GM drum notes.
#[tauri::command]
async fn drum_synth_kit(state: State<'_, AppState>, part: usize, kit: Option<drum_kit::Kit>) -> Result<ChannelSnapshot, String> {
    if part >= NUM_CHANNELS {
        return Err("Invalid part".to_string());
    }
    let cfg = lock_unpoisoned(&state.drum).clone();
    let notes: [u8; drum_machine::DM_TRACKS] = std::array::from_fn(|i| cfg.tracks[i].note);
    let app_dir = state.default_data_dir.clone();
    let program = tauri::async_runtime::spawn_blocking(move || drum_kit::build_kit(kit.unwrap_or_default(), &app_dir, &notes))
        .await
        .map_err(|e| format!("Kit task failed: {}", e))??;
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
    Ok(Some(drum_kit::notes_to_patterns(ppq, &notes, &drum_notes(&state), drum_machine::DM_PATTERNS)))
}

/// The user's drum patterns (`drum_patterns.json`).
#[tauri::command]
fn drum_patterns_load(state: State<'_, AppState>) -> serde_json::Value {
    state.drum_patterns.load()
}

#[tauri::command]
fn drum_patterns_save(state: State<'_, AppState>, entries: serde_json::Value) -> Result<(), String> {
    state.drum_patterns.save(entries)
}

#[tauri::command]
async fn drum_patterns_factory() -> Result<Vec<drum_library::Entry>, String> {
    tauri::async_runtime::spawn_blocking(drum_library::factory_patterns).await.map_err(|e| format!("Factory patterns task failed: {e}"))?
}

/// Those of the saved performances and drum presets.
#[tauri::command]
async fn drum_patterns_saved(app: AppHandle) -> Result<Vec<drum_library::Entry>, String> {
    tauri::async_runtime::spawn_blocking(move || drum_library::saved_patterns(&app.state::<AppState>().default_data_dir)).await.map_err(|e| format!("Saved patterns task failed: {e}"))
}

fn drum_notes(state: &AppState) -> [u8; drum_machine::DM_TRACKS] {
    let cfg = lock_unpoisoned(&state.drum);
    std::array::from_fn(|i| cfg.tracks[i].note)
}

/// Exports drum patterns to a .json file chosen by the user.
#[tauri::command]
async fn drum_patterns_export(app: AppHandle, entries: Vec<serde_json::Value>, name: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let file = format!("{}.json", seq_library::file_stem(&name));
        let picked = app.dialog().file().add_filter("SY.CORE drum patterns (.json)", &["json"]).set_file_name(file).blocking_save_file();
        let Some(fp) = picked else { return Ok(None) };
        let path = fp.into_path().map_err(|e| format!("Invalid path: {e}"))?;
        std::fs::write(&path, drum_library::to_json(&entries)?).map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
        Ok(Some(path.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| format!("Export task failed: {e}"))?
}

/// As MIDI: one to a file, more to a folder, a file each.
#[tauri::command]
async fn drum_patterns_midi(app: AppHandle, entries: Vec<serde_json::Value>, bpm: f32) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let notes = drum_notes(&app.state::<AppState>());
        let path = if let [one] = entries.as_slice() {
            let (name, bytes) = drum_library::to_midi(one, bpm, &notes)?;
            let file = format!("{}.mid", seq_library::file_stem(&name));
            let picked = app.dialog().file().add_filter("MIDI file (.mid)", &["mid"]).set_file_name(file).blocking_save_file();
            let Some(fp) = picked else { return Ok(None) };
            let path = fp.into_path().map_err(|e| format!("Invalid path: {e}"))?;
            std::fs::write(&path, bytes).map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
            path
        } else {
            let Some(fp) = app.dialog().file().blocking_pick_folder() else { return Ok(None) };
            let dir = fp.into_path().map_err(|e| format!("Invalid path: {e}"))?;
            drum_library::midi_to_folder(&dir, &entries, bpm, &notes)?;
            dir
        };
        Ok(Some(path.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| format!("Export task failed: {e}"))?
}

/// Reads patterns from .json and MIDI files: `{ entries, errors }`; `None`: the dialog is cancelled.
#[tauri::command]
async fn drum_patterns_import(app: AppHandle) -> Result<Option<serde_json::Value>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let picked = app.dialog().file().add_filter("Drum patterns (.mid, .json)", &["mid", "midi", "json"]).blocking_pick_files();
        let Some(files) = picked else { return Ok(None) };
        let paths = files.into_iter().map(|f| f.into_path()).collect::<Result<Vec<_>, _>>().map_err(|e| format!("Invalid path: {e}"))?;
        Ok(Some(drum_library::read_files(&paths, &drum_notes(&app.state::<AppState>()))))
    })
    .await
    .map_err(|e| format!("Import task failed: {e}"))?
}

/// Lets a pattern be heard, in loop (`None`: stops).
#[tauri::command]
fn drum_audition(state: State<'_, AppState>, pattern: Option<drum_library::Packed>) {
    session::audition_drums(&state.audio, &lock_unpoisoned(&state.drum), pattern);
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
        drum_machine::DmLearn { kind: 1, number: cc, channel: drum_machine::DL_ANY_CH, action, port: 0 }.assign(&mut m);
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


/// The stored configuration with the live LATCH states and learned CCs.
fn current_split(state: &AppState) -> KeyboardSplit {
    session::live_split(&state.audio, *lock_unpoisoned(&state.keyboard_split))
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

// ==================== LAST SESSION (16 CHANNELS) AUTOSAVE ====================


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

// ==================== TAURI IPC COMMANDS ====================

#[tauri::command]
fn subscribe_telemetry(state: State<'_, AppState>, on_frame: Channel<TelemetryFrame>) {
    let audio = Arc::clone(&state.audio);
    let seq_arm = AtomicU32::new(audio.telemetry.seq_arm.load(Ordering::Relaxed));
    thread::spawn(move || loop {
        let frame = audio.telemetry.snapshot();
        session::sync_seq_arm(&audio, &seq_arm);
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
    state.midi.list()
}

/// The inputs, after trying again those that another program had.
#[tauri::command]
fn midi_refresh(state: State<'_, AppState>) -> MidiDeviceList {
    state.midi.refresh();
    state.midi.list()
}

fn save_midi_settings(state: &AppState, midi: MidiSettings) {
    update_device_config(&state.default_data_dir, |c| {
        c.midi_in = midi.inputs.iter().find(|i| i.role == InputRole::Play).map(|i| i.name.clone());
        c.midi = midi;
    });
}

/// What a MIDI input is used for: Off, Play or Control.
#[tauri::command]
fn midi_set_input(state: State<'_, AppState>, name: String, role: InputRole) -> MidiDeviceList {
    let s = state.midi.set_input(&name, role);
    save_midi_settings(&state, s);
    state.midi.list()
}

/// The input that gives MIDI Clock and Start / Stop; `None` = none.
#[tauri::command]
fn midi_set_clock(state: State<'_, AppState>, name: Option<String>) -> MidiDeviceList {
    let s = state.midi.set_clock(name);
    save_midi_settings(&state, s);
    state.midi.list()
}

/// Whether Start / Stop of that input are followed too, or only its tempo.
#[tauri::command]
fn midi_set_transport(state: State<'_, AppState>, on: bool) -> MidiDeviceList {
    let s = state.midi.set_transport(on);
    save_midi_settings(&state, s);
    state.midi.list()
}

/// The pads choose the parts of the rack from now on: the keys play the one chosen, unless it is
/// switched off afterwards.
fn keys_with_the_rack(state: &AppState, was: &MidiSettings, now: &MidiSettings) {
    if now.launchkey_rack && !was.launchkey_rack {
        update_device_config(&state.default_data_dir, |c| c.keys_play_shown = true);
        state.audio.telemetry.rack.keys.store(true, Ordering::Relaxed);
    }
}

/// When a Launchkey MK4 plays the app: never, while the PERFORMANCE is on, always.
#[tauri::command]
fn midi_set_launchkey(state: State<'_, AppState>, when: launchkey::LaunchkeyUse) -> MidiDeviceList {
    let was = state.midi.settings();
    let s = state.midi.set_launchkey(when);
    keys_with_the_rack(&state, &was, &s);
    save_midi_settings(&state, s);
    state.midi.list()
}

/// The profile of the keyboard on an input (`None`: only notes and MIDI Learn).
#[tauri::command]
fn midi_set_keyboard(state: State<'_, AppState>, name: String, id: Option<String>) -> MidiDeviceList {
    let s = state.midi.set_keyboard(&name, id);
    save_midi_settings(&state, s);
    state.midi.list()
}

/// Saves a profile; one of the ready ones is hidden by it.
#[tauri::command]
fn keyboard_save(state: State<'_, AppState>, id: String, profile: keyboards::Profile) -> Result<MidiDeviceList, String> {
    keyboards::save(&state.default_data_dir, &id, &profile)?;
    state.midi.keyboard_changed(&id);
    Ok(state.midi.list())
}

/// A profile of its own for the keyboard on an input, to be taught.
#[tauri::command]
fn keyboard_new(state: State<'_, AppState>, name: String, profile: keyboards::Profile) -> Result<MidiDeviceList, String> {
    let id = keyboards::free_id(&state.default_data_dir, &profile.name);
    keyboards::save(&state.default_data_dir, &id, &profile)?;
    Ok(midi_set_keyboard(state, name, Some(id)))
}

/// Deletes the user's profile: a ready one is again as it was.
#[tauri::command]
fn keyboard_remove(state: State<'_, AppState>, id: String) -> Result<MidiDeviceList, String> {
    keyboards::remove(&state.default_data_dir, &id)?;
    state.midi.keyboard_changed(&id);
    Ok(state.midi.list())
}

#[tauri::command]
async fn keyboard_export(app: AppHandle, id: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let profile = keyboards::get(&app.state::<AppState>().default_data_dir, &id).ok_or("The profile is not there any more")?;
        let picked = app.dialog().file().add_filter("Keyboard profile (.json)", &["json"]).set_file_name(format!("{id}.json")).blocking_save_file();
        let Some(fp) = picked else { return Ok(None) };
        let path = fp.into_path().map_err(|e| format!("Invalid path: {e}"))?;
        std::fs::write(&path, keyboards::to_json(&profile)?).map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
        Ok(Some(path.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| format!("Export task failed: {e}"))?
}

/// Puts the profile of a file on an input; `None`: the dialog is cancelled.
#[tauri::command]
async fn keyboard_import(app: AppHandle, name: String) -> Result<Option<MidiDeviceList>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(fp) = app.dialog().file().add_filter("Keyboard profile (.json)", &["json"]).blocking_pick_file() else { return Ok(None) };
        let path = fp.into_path().map_err(|e| format!("Invalid path: {e}"))?;
        let state = app.state::<AppState>();
        let id = keyboards::import(&state.default_data_dir, &path)?;
        Ok(Some(midi_set_keyboard(state, name, Some(id))))
    })
    .await
    .map_err(|e| format!("Import task failed: {e}"))?
}

/// The next control moved on this input is for `keyboard_caught`, and does nothing; `None`: as always.
#[tauri::command]
fn keyboard_catch(state: State<'_, AppState>, name: Option<String>) {
    state.midi.catch(name.as_deref());
}

#[tauri::command]
fn keyboard_caught(state: State<'_, AppState>) -> Option<keyboards::Caught> {
    state.midi.caught()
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
    state.seq_session.load()
}

/// User templates (PRESET FX settings with their controllers, Modulation Matrix), templates.json:
/// `{ "fx": [ {name, created, fx, cords} ], "matrix": [ {name, created, slots} ] }`.
#[tauri::command]
fn templates_load(state: State<'_, AppState>) -> serde_json::Value {
    state.templates.load()
}

#[tauri::command]
fn templates_save(state: State<'_, AppState>, templates: serde_json::Value) -> Result<(), String> {
    state.templates.save(templates)
}

#[tauri::command]
fn seq_session_save(state: State<'_, AppState>, entries: serde_json::Value) -> Result<(), String> {
    state.seq_session.save(entries)
}

/// The sequences that come with the installation.
#[tauri::command]
async fn seq_factory() -> Result<Vec<factory::FactorySeq>, String> {
    tauri::async_runtime::spawn_blocking(factory::sequences).await.map_err(|e| format!("Factory sequences task failed: {e}"))?
}

/// Exports sequences to a .json file chosen by the user.
/// Returns the path written, or None when the dialog is cancelled.
#[tauri::command]
async fn seq_session_export(app: AppHandle, entries: Vec<serde_json::Value>, name: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let file = format!("{}.json", seq_library::file_stem(&name));
        let picked = app.dialog().file().add_filter("SY.CORE sequences (.json)", &["json"]).set_file_name(file).blocking_save_file();
        let Some(fp) = picked else { return Ok(None) };
        let path = fp.into_path().map_err(|e| format!("Invalid path: {e}"))?;
        std::fs::write(&path, seq_library::to_json(&entries)?).map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
        Ok(Some(path.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| format!("Export task failed: {e}"))?
}

/// Exports sequences as MIDI: one to a file, more to a folder, a file each.
/// Returns the path, or None when the dialog is cancelled.
#[tauri::command]
async fn seq_export_midi(app: AppHandle, entries: Vec<serde_json::Value>, bpm: f32) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = if let [one] = entries.as_slice() {
            let (name, bytes) = seq_library::to_midi(one, bpm)?;
            let file = format!("{}.mid", seq_library::file_stem(&name));
            let picked = app.dialog().file().add_filter("MIDI file (.mid)", &["mid"]).set_file_name(file).blocking_save_file();
            let Some(fp) = picked else { return Ok(None) };
            let path = fp.into_path().map_err(|e| format!("Invalid path: {e}"))?;
            std::fs::write(&path, bytes).map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
            path
        } else {
            let Some(fp) = app.dialog().file().blocking_pick_folder() else { return Ok(None) };
            let dir = fp.into_path().map_err(|e| format!("Invalid path: {e}"))?;
            seq_library::midi_to_folder(&dir, &entries, bpm)?;
            dir
        };
        Ok(Some(path.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| format!("Export task failed: {e}"))?
}

/// Reads sequences from .json and MIDI files: `{ entries, errors }`, or None when the dialog is
/// cancelled.
#[tauri::command]
async fn seq_session_import(app: AppHandle) -> Result<Option<serde_json::Value>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let picked = app.dialog().file().add_filter("Sequences (.mid, .json)", &["mid", "midi", "json"]).blocking_pick_files();
        let Some(files) = picked else { return Ok(None) };
        let paths = files.into_iter().map(|f| f.into_path()).collect::<Result<Vec<_>, _>>().map_err(|e| format!("Invalid path: {e}"))?;
        Ok(Some(seq_library::read_files(&paths)))
    })
    .await
    .map_err(|e| format!("Import task failed: {e}"))?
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

/// Whether the keys (MIDI channel 1) play the part that the page shows; `on`: changes it.
#[tauri::command]
fn midi_keys_shown(state: State<'_, AppState>, on: Option<bool>) -> bool {
    let keys = &state.audio.telemetry.rack.keys;
    if let Some(on) = on {
        update_device_config(&state.default_data_dir, |c| c.keys_play_shown = on);
        keys.store(on, Ordering::Relaxed);
    }
    keys.load(Ordering::Relaxed)
}

/// What the page shows: a keyboard plays that part, and on DRUMS the drums.
#[tauri::command]
fn rack_shown(state: State<'_, AppState>, part: u8, drums: bool) {
    let rack = &state.audio.telemetry.rack;
    rack.part.store(part.min(15), Ordering::Relaxed);
    rack.drums.store(drums, Ordering::Relaxed);
}

/// Mixes, and the sound of the part shown, after a keyboard has moved something.
#[tauri::command]
fn rack_changed(state: State<'_, AppState>) -> z16_core::rack_control::Changed {
    z16_core::rack_control::changed(&state.audio)
}

/// The rack is a copy of the performance: nothing was changed in it.
#[tauri::command]
fn rack_follows(state: State<'_, AppState>) -> bool {
    let other = lock_unpoisoned(&state.other_side);
    if state.audio.performance_on() {
        other.as_ref().is_none_or(|rack| rack.follows)
    } else {
        other.as_ref().is_some_and(|perf| this_side(&state).sounds_like(perf))
    }
}

/// The rack takes sounds, mixer, split, drums and tempo of the performance, over what it had. With the
/// rack on they change at once, and the page reads everything again.
#[tauri::command]
fn rack_copy_performance(state: State<'_, AppState>) -> Result<(), String> {
    let mut other = lock_unpoisoned(&state.other_side);
    if state.audio.performance_on() {
        let rack = this_side(&state).copied();
        write_other_side(&state, Some(&rack));
        *other = Some(rack);
        return Ok(());
    }
    let perf = other.clone().ok_or("The rack and the performance are still the same")?;
    if let Some((split, drum)) = two_sides::change_over(&state.audio, false, &this_side(&state), Some(perf)) {
        store_split(&state, split)?;
        store_drum(&state, drum)?;
    }
    Ok(())
}

/// Step recording on a part (`None`: off) from a MIDI channel, 0..=15 or 16 = any.
#[tauri::command]
fn seq_record(state: State<'_, AppState>, channel: Option<usize>, midi_channel: u8) {
    state.audio.telemetry.set_seq_record(channel, midi_channel);
}

#[tauri::command]
fn midi_set_monitor(state: State<'_, AppState>, enabled: bool) {
    state
        .audio
        .telemetry
        .midi_monitor_on
        .store(enabled, Ordering::Relaxed);
}

/// The user manual of this version, in the browser.
#[tauri::command]
async fn open_manual() -> Result<(), String> {
    z16_core::manual::open()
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
    if channel < NUM_CHANNELS && slot_idx < modulation_matrix::MOD_SLOTS {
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

/// Waveform of a zone's sample for the display, one min / max pair per column.
#[tauri::command]
async fn zone_waveform(state: State<'_, AppState>, channel: usize, zone_index: usize, bins: usize) -> Result<Option<voice_engine::Waveform>, String> {
    let audio = Arc::clone(&state.audio);
    tauri::async_runtime::spawn_blocking(move || session::zone_waveform(&audio, channel, zone_index, bins))
        .await
        .map_err(|e| format!("Waveform task failed: {}", e))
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

// ==================== .E4B BANK IMPORTER COMMANDS ====================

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
            .add_filter("E4B Bank (.e4b)", &["e4b", "E4B", "e4", "E4"])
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
    let was = chs[channel].program.name.clone();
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
    let prog = prog.clone();
    drop(chs);
    session::keep_on_pad(&state.audio, channel, &was);
    prog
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

/// Renames a preset in its bank, and the parts among `channels` that hold it.
#[tauri::command]
async fn bank_rename_preset(
    state: State<'_, AppState>,
    bank_id: String,
    preset_index: usize,
    name: String,
    channels: Vec<usize>,
) -> Result<FullRackState, String> {
    let audio = Arc::clone(&state.audio);
    let bank = Arc::clone(&state.bank);
    let default_data_dir = state.default_data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<FullRackState, String> {
        session::rename_bank_preset(&audio, &bank, &bank_id, preset_index, &name, &channels)?;
        Ok(snapshot_rack_parts(&audio, &bank, &default_data_dir))
    })
    .await
    .map_err(|e| format!("Preset rename task failed: {}", e))?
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

    let performance = state.audio.performance();
    let perf_presets = session::used_presets(&state.audio, &performance);
    let part_macros = session::own_macros(&state.audio);
    let takes = z16_core::takes::used(&state.audio, &performance);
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
            Some(performance),
            perf_presets,
            part_macros,
            takes,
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
        let was_on = audio.performance_on();
        apply_multi_setup(&audio, setup);
        // it may say by itself if the PERFORMANCE is on: then the side that waits is of something else
        if audio.performance_on() != was_on {
            let state = app.state::<AppState>();
            *lock_unpoisoned(&state.other_side) = None;
            write_other_side(&state, None);
        }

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
            let initial_cpu_cfg = load_audio_cpu_config(&default_data_dir);
            let bank = Arc::new(Mutex::new(factory::open_banks(&default_data_dir)));
            let initial_channels = lock_unpoisoned(&bank).build_initial_channels();
            let audio = Arc::new(AudioEngine::new(initial_channels, initial_cpu_cfg));

            let (pc_tx, pc_rx) = bounded::<session::Control>(64);
            let bridge_parser = midi_router::MidiParser::new(
                audio.cmd_tx.clone(),
                pc_tx.clone(),
                Arc::clone(&audio.telemetry),
            );
            let midi = Arc::new(MidiRouter::new(
                audio.cmd_tx.clone(),
                pc_tx,
                Arc::clone(&audio.telemetry),
                default_data_dir.clone(),
            ));

            // Program Change (0xC0 + Bank Select) without locking the MIDI / audio threads
            let audio_pc = Arc::clone(&audio);
            let bank_pc = Arc::clone(&bank);
            thread::spawn(move || session::run_controls(&audio_pc, &bank_pc, pc_rx));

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
            audio.telemetry.rack.keys.store(dev_cfg.keys_play_shown, Ordering::Relaxed);
            if dev_cfg.seq_clock.as_deref() == Some("Internal") {
                audio.telemetry.seq_clock_mode.store(1, Ordering::Relaxed);
            }
            if let Some(d) = dev_cfg.seq_density {
                audio.telemetry.seq_density.store((d.clamp(0.0, 1.0) * 1000.0).round() as u32, Ordering::Relaxed);
            }
            if let Some(cc) = dev_cfg.seq_density_cc.filter(|c| *c < 128) {
                audio.telemetry.seq_density_cc.store(cc, Ordering::Relaxed);
            }
            let midi_cfg = match (dev_cfg.midi, dev_cfg.midi_in) {
                (m, Some(name)) if m.inputs.is_empty() && m.clock.is_none() => {
                    MidiSettings { clock: Some(name.clone()), inputs: vec![InputSetting { name, role: InputRole::Play, keyboard: None }], ..m }
                }
                (m, _) => m,
            };
            midi.set_core(Arc::clone(&audio));
            midi.set_settings(midi_cfg);
            // devices plugged in later, or again, open by themselves
            let midi_watch = Arc::clone(&midi);
            thread::spawn(move || loop {
                thread::sleep(Duration::from_secs(2));
                midi_watch.sync();
            });

            // Restore the 16 channels as they were at the last close, then keep the
            // session file up to date (every 5 s when something changed, and on exit).
            let new_demo = factory::install_demo(&default_data_dir);
            let session_path = default_data_dir.join(LAST_SESSION_FILE);
            if session_path.is_file() {
                match lock_unpoisoned(&bank).load_multi_setup(&session_path) {
                    Ok(mut setup) => {
                        if let Some(p) = &mut setup.performance {
                            p.disarm();
                        }
                        if setup.performance.as_ref().is_some_and(|p| p.enabled) {
                            session::arm_as_presets(&mut setup);
                        }
                        apply_multi_setup(&audio, setup);
                    }
                    Err(e) => eprintln!("Could not restore last session: {}", e),
                }
            } else {
                factory::load_default_kit(&audio, &default_data_dir);
                if new_demo {
                    if let Err(e) = factory::load_demo(&audio, &default_data_dir, &lock_unpoisoned(&bank)) {
                        eprintln!("Demo performance not loaded: {e}");
                    }
                }
            }
            // the side of rack and PERFORMANCE that was waiting
            let other_side = std::fs::read_to_string(default_data_dir.join(OTHER_SIDE_FILE)).ok().and_then(|t| serde_json::from_str::<Side>(&t).ok()).map(|mut s| {
                s.setup = lock_unpoisoned(&bank).hydrate_multi_setup(s.setup, &default_data_dir);
                if let Some(p) = &mut s.setup.performance {
                    p.disarm();
                }
                if s.setup.performance.as_ref().is_some_and(|p| p.enabled) {
                    session::arm_as_presets(&mut s.setup);
                }
                s
            });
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
            session::cue_drums(&audio, &drum_cfg);
            if let Some(map) = std::fs::read_to_string(default_data_dir.join(DRUM_LEARN_FILE))
                .ok()
                .and_then(|t| serde_json::from_str::<Vec<drum_machine::DmLearn>>(&t).ok())
            {
                session::apply_drum_learn(&audio, map);
            }

            let templates = session::shared_templates(&default_data_dir);
            let seq_session = session::shared_seq_session(&default_data_dir);
            let drum_patterns = session::shared_drum_patterns(&default_data_dir);
            thread::spawn(master::forget_old);
            audio.set_rec_tracks(!load_device_config(&default_data_dir).rec_no_tracks);
            let current = setlist::load_current(&default_data_dir);
            let host = SetlistApp { app: app.handle().clone(), audio: Arc::clone(&audio) };
            let player = setlist::Player::start(host, audio.tracks(), current.clone());
            app.manage(AppState {
                setlist: Mutex::new(current),
                player,
                audio,
                midi,
                bank,
                default_data_dir,
                loaded_e4b: Mutex::new(None),
                _bridge: bridge,
                keyboard_split: Mutex::new(split_cfg),
                drum: Mutex::new(drum_cfg),
                templates,
                seq_session,
                drum_patterns,
                other_side: Mutex::new(other_side),
            });
            let state = app.state::<AppState>();
            let of_app = app.handle().clone();
            let _ = state.audio.perf_switch.set(Box::new(move |on| switch_performance(&of_app.state::<AppState>(), on)));
            state.midi.start_launchkey(Arc::clone(&state.audio), LaunchkeyApp(app.handle().clone()));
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
            midi_refresh,
            midi_set_input,
            midi_set_clock,
            midi_set_transport,
            midi_set_launchkey,
            midi_set_keyboard,
            keyboard_save,
            keyboard_new,
            keyboard_remove,
            keyboard_export,
            keyboard_import,
            keyboard_catch,
            keyboard_caught,
            midi_panic,
            open_manual,
            midi_set_monitor,
            seq_record,
            midi_keys_shown,
            rack_shown,
            rack_changed,
            rack_follows,
            rack_copy_performance,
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
            perf_get,
            perf_set,
            perf_press,
            perf_takes,
            perf_move_pad,
            part_copy_sound,
            perf_take,
            perf_take_get,
            perf_take_put,
            perf_take_export,
            perf_take_import,
            perf_assign_preset,
            perf_edit_pad,
            perf_show_preset,
            perf_undo_pad,
            perf_select,
            seq_audition,
            perf_shift,
            perf_controls,
            perf_control,
            performances_list,
            performance_sequences,
            performance_save,
            performance_sounds_to_bank,
            performance_load,
            performance_templates,
            performance_new,
            performance_delete,
            rec_start,
            rec_stop,
            rec_status,
            rec_dir_get,
            rec_dir_dialog,
            rec_dir_reset,
            rec_dir_open,
            rec_tracks,
            rec_for_master,
            master_pick,
            master_analyze,
            master_run,
            master_save,
            master_status,
            master_cancel,
            master_mp3,
            master_show,
            master_listen,
            master_listen_set,
            master_listen_stop,
            master_listen_at,
            master_listen_live,
            master_curve,
            master_suggest,
            setlist_get,
            setlist_set,
            setlists_list,
            setlist_save,
            setlist_load,
            setlist_delete,
            setlist_pick_tracks,
            setlist_ask,
            setlist_status,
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
            drum_kits,
            drum_load_sample,
            drum_import_midi,
            drum_learn_arm,
            drum_learn_get,
            drum_learn_clear,
            drum_learn_set_cc,
            seq_session_export,
            seq_session_import,
            seq_export_midi,
            seq_factory,
            drum_patterns_load,
            drum_patterns_save,
            drum_patterns_factory,
            drum_patterns_saved,
            drum_patterns_export,
            drum_patterns_midi,
            drum_patterns_import,
            drum_audition,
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
            zone_waveform,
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
            bank_rename_preset,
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
                state.midi.stop_launchkey();
                state.audio.recorder().stop();
                master::forget(None);
                let mut last = String::new();
                save_session_if_changed(&state.audio, &state.default_data_dir, &mut last);
            }
        });
}
