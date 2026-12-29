use crate::audio_engine::BusMatrixConfig;
use crate::modulation_matrix::{
    default_macros, EnvParams, LfoParams, LfoSyncDiv, LfoWave, MacroControl, ModDest,
    ModMatrixSlot, ModSource, MOD_SLOTS,
};
use crate::voice_engine::{
    load_wav_file, ChannelMix, ChannelProgram, ChannelRuntime, InsertFxSlot, InsertFxType,
    OutputBus, PresetFxConfig, SynthConfig, SynthWaveform, NUM_CHANNELS,
};
use crate::zplane_filter::{FilterModel, ZPlaneParams};
use serde::{Deserialize, Serialize};
use crate::shared_file::write_atomic;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetSummary {
    pub index: usize,
    pub name: String,
    pub category: String,
    pub file_path: String,
    pub is_factory: bool,
    pub zone_count: usize,
    #[serde(default)]
    pub favorite: bool,
    /// "synth" | "e4b" | "sf2" | "sfz" | "wav" (bank manager source filter)
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetBank {
    pub id: String,
    pub name: String,
    pub presets: Vec<ChannelProgram>,
    /// Master FX layout the presets were saved with (`FX_LAYOUT`); missing = 0 = old files.
    #[serde(default)]
    pub fx_layout: u32,
}

/// Master FX layout: 0 = FX1 Chorus/Delay + FX2 Reverb (files before Dec 2026),
/// 1 = FX1 Reverb + FX2 Chorus/Delay.
pub const FX_LAYOUT: u32 = 1;

/// Swaps a preset saved with layout 0 to layout 1, so it keeps its sound: the two Master FX
/// sends and the cords aimed at them change place.
fn swap_master_fx_sends(prog: &mut ChannelProgram) {
    let fx = &mut prog.fx;
    std::mem::swap(&mut fx.master_fx1_send, &mut fx.master_fx2_send);
    for slot in prog.mod_matrix.iter_mut() {
        slot.dest = match slot.dest {
            ModDest::AuxASend => ModDest::AuxBSend,
            ModDest::AuxBSend => ModDest::AuxASend,
            ModDest::AuxASendScale => ModDest::AuxBSendScale,
            ModDest::AuxBSendScale => ModDest::AuxASendScale,
            d => d,
        };
    }
}

fn migrate_bank_fx_layout(bank: &mut PresetBank) {
    if bank.fx_layout < FX_LAYOUT {
        bank.presets.iter_mut().for_each(swap_master_fx_sends);
        bank.fx_layout = FX_LAYOUT;
    }
}

#[derive(Debug, Deserialize)]
struct PresetMetaLite {
    #[serde(default)]
    name: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    zones: Vec<ZoneMetaLite>,
}

#[derive(Debug, Deserialize)]
struct ZoneMetaLite {
    #[serde(default)]
    sample_path: String,
}

#[derive(Debug, Deserialize)]
struct PresetBankMetaLite {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    presets: Vec<PresetMetaLite>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankInfo {
    pub id: String,
    pub name: String,
    pub preset_count: usize,
    pub file_path: String,
    pub is_factory: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiChannelEntry {
    pub program: ChannelProgram,
    pub mix: ChannelMix,
}

/// A preset on a pad of the PERFORMANCE.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerfPresetSound {
    pub id: u32,
    pub program: ChannelProgram,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiSetup {
    pub name: String,
    pub bpm: f32,
    pub channels: Vec<MultiChannelEntry>,
    pub bus_config: BusMatrixConfig,
    pub macros: Vec<MacroControl>,
    /// MIDI A..P of each part, when they aren't all as `macros`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub part_macros: Vec<[f32; 16]>,
    /// PERFORMANCE pads; `None` in files saved before it
    #[serde(default)]
    pub performance: Option<crate::performance::PerfConfig>,
    /// The sounds of its `PerfPad::presets`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub perf_presets: Vec<PerfPresetSound>,
    /// What was played on its stages
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub takes: crate::takes::Takes,
    /// Master FX layout (`FX_LAYOUT`); missing = 0 = old files.
    #[serde(default)]
    pub fx_layout: u32,
}

/// `manifest.json` at the root of a `.z16` sound pack (a zip holding the bank JSON and
/// its samples).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PackManifest {
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub preset_count: usize,
    #[serde(default)]
    pub sample_count: usize,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub app_version: String,
    /// Bank JSON inside the archive
    #[serde(default)]
    pub bank_file: String,
}

pub const PACK_FORMAT: &str = "sycore-z16-pack";
pub const PACK_BANK_FILE: &str = "bank.x3bank.json";

pub const FACTORY_BANK_ID: &str = "00_Factory_Bank";

pub const DEFAULT_CATEGORIES: &[&str] = &[
    "Pad",
    "Lead",
    "Bass",
    "Keys",
    "Electric Piano",
    "Piano",
    "Pluck",
    "Drone",
    "Arp/Seq",
    "Brass",
    "Choir",
    "Strings",
    "FX/Atmos",
    "Metallic",
    "Organ",
    "Guitar",
    "Drum/Perc",
    "E4B",
    "User",
];

pub fn normalize_display_path(p: PathBuf) -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let s = p.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{}", stripped));
        }
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        }
    }
    p
}

pub struct BankManager {
    pub base_dir: PathBuf,
    pub presets_dir: PathBuf,
    pub banks_dir: PathBuf,
    pub multis_dir: PathBuf,
    pub categories_path: PathBuf,
    pub categories: Vec<String>,
    pub active_bank_id: String,
    /// Whether the active bank is written for the next launch (not by plugin instances)
    pub remember_bank: bool,
    pub factory_presets: Vec<ChannelProgram>,
}

/// One row of EXPORT LIST: how to recall a preset of the bank by MIDI.
/// `no` = progressive number in the bank (1..N), `bank` = page of 128 (0-based),
/// `program` = Program Change as shown on hardware (1..128 = MIDI value + 1),
/// `msb` / `lsb` = Bank Select CC#0 / CC#32 raw values to send before it
/// (decoded by the MIDI router back into `bank`).
#[derive(Debug, Serialize, PartialEq)]
pub struct CompactPresetEntry {
    pub category: String,
    pub no: usize,
    pub name: String,
    pub msb: u8,
    pub lsb: u8,
    pub bank: usize,
    pub program: u8,
}

impl CompactPresetEntry {
    /// `idx` = 0-based position of the preset in the bank.
    pub fn new(idx: usize, name: &str, category: &str) -> Self {
        let bank = idx / 128;
        // MSB only for banks 0..127; beyond, 14-bit MSB:LSB
        let (msb, lsb) = if bank < 128 { (bank as u8, 0) } else { (((bank >> 7) & 0x7F) as u8, (bank & 0x7F) as u8) };
        Self {
            category: if category.trim().is_empty() { "User".to_string() } else { category.to_string() },
            no: idx + 1,
            name: name.to_string(),
            msb,
            lsb,
            bank,
            program: (idx % 128 + 1) as u8,
        }
    }
}

impl BankManager {
    pub fn new(base_dir: PathBuf) -> Self {
        let base_dir = normalize_display_path(base_dir);
        let _ = fs::create_dir_all(&base_dir);
        let presets_dir = base_dir.join("presets");
        let banks_dir = base_dir.join("banks");
        let multis_dir = base_dir.join("multis");
        let _ = fs::create_dir_all(&presets_dir);
        let _ = fs::create_dir_all(&banks_dir);
        let _ = fs::create_dir_all(&multis_dir);

        let factory_presets = build_factory_presets();

        // Keep legacy factory preset JSONs populated for single-preset browsing
        for (idx, preset) in factory_presets.iter().enumerate() {
            let fname = format!("{:02}_{}.json", idx + 1, sanitize_filename(&preset.name));
            let p = presets_dir.join(fname);
            if !p.exists() {
                if let Ok(json) = serde_json::to_string_pretty(preset) {
                    let _ = fs::write(&p, json);
                }
            }
        }

        // Ensure default Factory Bank exists in banks_dir
        let factory_bank_path = banks_dir.join(format!("{}.x3bank.json", FACTORY_BANK_ID));
        if !factory_bank_path.exists() {
            let mut initial_presets = factory_presets.clone();
            // Also migrate any extra user presets saved previously in presets_dir
            if let Ok(entries) = fs::read_dir(&presets_dir) {
                let mut legacy: Vec<PathBuf> = entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_file()
                            && p.extension()
                                .and_then(|e| e.to_str())
                                .map(|e| e.eq_ignore_ascii_case("json"))
                                .unwrap_or(false)
                    })
                    .collect();
                legacy.sort();
                for path in legacy {
                    if let Ok(text) = fs::read_to_string(&path) {
                        if let Ok(prog) = serde_json::from_str::<ChannelProgram>(&text) {
                            if !initial_presets.iter().any(|p| p.name == prog.name) {
                                initial_presets.push(prog);
                            }
                        }
                    }
                }
            }
            let bank = PresetBank {
                id: FACTORY_BANK_ID.to_string(),
                name: "Factory Bank".to_string(),
                presets: initial_presets,
                fx_layout: FX_LAYOUT,
            };
            if let Ok(json) = serde_json::to_string_pretty(&bank) {
                let _ = fs::write(&factory_bank_path, json);
            }
        }

        let categories_path = base_dir.join("categories.json");
        let mut categories: Vec<String> = fs::read_to_string(&categories_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| DEFAULT_CATEGORIES.iter().map(|s| s.to_string()).collect());
        if !categories.iter().any(|c| c.eq_ignore_ascii_case("User")) {
            categories.push("User".to_string());
        }
        if !categories_path.exists() {
            if let Ok(json) = serde_json::to_string_pretty(&categories) {
                let _ = fs::write(&categories_path, json);
            }
        }

        let mut mgr = Self {
            base_dir,
            presets_dir,
            banks_dir,
            multis_dir,
            categories_path,
            categories,
            active_bank_id: FACTORY_BANK_ID.to_string(),
            remember_bank: true,
            factory_presets,
        };
        // Reopen the bank that was active when the app was last closed, if it still exists
        if let Some(last) = mgr.load_last_bank_id() {
            if mgr.resolve_bank_path(&last).is_some() {
                mgr.active_bank_id = last;
            }
        }
        mgr
    }

    fn last_bank_path(&self) -> PathBuf {
        self.base_dir.join("last_bank.json")
    }

    fn load_last_bank_id(&self) -> Option<String> {
        let text = fs::read_to_string(self.last_bank_path()).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        v.get("active_bank_id")?.as_str().map(|s| s.to_string()).filter(|s| !s.trim().is_empty())
    }

    /// Sets the active bank and remembers it for the next launch.
    pub fn set_active_bank(&mut self, bank_id: &str) {
        self.active_bank_id = bank_id.to_string();
        if !self.remember_bank {
            return;
        }
        let json = serde_json::json!({ "active_bank_id": bank_id });
        if let Ok(text) = serde_json::to_string_pretty(&json) {
            let _ = write_atomic(&self.last_bank_path(), text);
        }
    }

    /// Prepares a new `BankManager` rooted at `new_base_dir` (optionally copying existing data)
    /// completely off-lock so callers can run this inside `spawn_blocking` without ever blocking
    /// or poisoning `state.bank`.
    pub fn prepare_switched_manager(
        old_base_dir: &Path,
        prev_active_bank_id: &str,
        new_base_dir: PathBuf,
        copy_existing: bool,
    ) -> Result<(Self, Vec<String>), String> {
        let new_base_dir = normalize_display_path(new_base_dir);
        if new_base_dir.as_os_str().is_empty() {
            return Err("Storage directory path cannot be empty".to_string());
        }
        fs::create_dir_all(&new_base_dir).map_err(|e| {
            format!(
                "Failed to access storage folder '{}': {}",
                new_base_dir.display(),
                e
            )
        })?;
        // Verify write access to banks subfolder before copying
        fs::create_dir_all(new_base_dir.join("banks")).map_err(|e| {
            format!(
                "Storage folder '{}' is not writable: {}",
                new_base_dir.display(),
                e
            )
        })?;

        let same = match (fs::canonicalize(old_base_dir), fs::canonicalize(&new_base_dir)) {
            (Ok(a), Ok(b)) => a == b,
            _ => old_base_dir == new_base_dir,
        };

        let mut warnings = Vec::new();
        if !same && copy_existing {
            let new_base_canon =
                fs::canonicalize(&new_base_dir).unwrap_or_else(|_| new_base_dir.clone());
            for sub in ["banks", "presets", "multis"] {
                let src_sub = old_base_dir.join(sub);
                if src_sub.is_dir() {
                    let dst_sub = new_base_dir.join(sub);
                    let sub_same = match (fs::canonicalize(&src_sub), fs::canonicalize(&dst_sub)) {
                        (Ok(a), Ok(b)) => a == b,
                        _ => src_sub == dst_sub,
                    };
                    if sub_same {
                        continue;
                    }
                    if let Err(e) = fs::create_dir_all(&dst_sub) {
                        warnings.push(format!("Could not create '{}': {}", dst_sub.display(), e));
                        continue;
                    }
                    let dst_sub_canon =
                        fs::canonicalize(&dst_sub).unwrap_or_else(|_| dst_sub.clone());
                    let skip_dirs = vec![new_base_canon.clone(), dst_sub_canon];
                    copy_dir_no_overwrite(&src_sub, &dst_sub, &skip_dirs, 0, &mut warnings);
                }
            }
            let src_cats = old_base_dir.join("categories.json");
            let dst_cats = new_base_dir.join("categories.json");
            if src_cats.is_file() && !dst_cats.exists() {
                if let Err(e) = fs::copy(&src_cats, &dst_cats) {
                    warnings.push(format!("Could not copy categories.json: {}", e));
                }
            }
        }

        let mut next = BankManager::new(new_base_dir);
        if !prev_active_bank_id.is_empty() && next.resolve_bank_path(prev_active_bank_id).is_some()
        {
            next.set_active_bank(prev_active_bank_id);
        } else if let Some(first) = next.list_banks().into_iter().next() {
            next.set_active_bank(&first.id);
        }
        Ok((next, warnings))
    }

    fn bank_stem_from_path(path: &Path) -> Option<String> {
        let fname = path.file_name()?.to_str()?;
        let stem = fname.strip_suffix(".x3bank.json")?;
        if stem.is_empty() {
            None
        } else {
            Some(stem.to_string())
        }
    }

    fn bank_file_path(&self, bank_id: &str) -> PathBuf {
        let safe = sanitize_filename(bank_id);
        self.banks_dir.join(format!("{}.x3bank.json", safe))
    }

    pub fn resolve_bank_path(&self, bank_id: &str) -> Option<PathBuf> {
        let direct = self.bank_file_path(bank_id);
        if direct.is_file() {
            return Some(direct);
        }
        let raw_direct = self.banks_dir.join(format!("{}.x3bank.json", bank_id));
        if raw_direct.is_file() {
            return Some(raw_direct);
        }
        let want_safe = sanitize_filename(bank_id);
        if let Ok(entries) = fs::read_dir(&self.banks_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(stem) = Self::bank_stem_from_path(&path) else {
                    continue;
                };
                if stem == bank_id || sanitize_filename(&stem) == want_safe {
                    return Some(path);
                }
                if let Ok(text) = fs::read_to_string(&path) {
                    if let Ok(meta) = serde_json::from_str::<PresetBankMetaLite>(&text) {
                        if meta.id == bank_id {
                            return Some(path);
                        }
                    }
                }
            }
        }
        None
    }

    fn read_bank_meta_by_id(&self, bank_id: &str) -> Result<(PathBuf, PresetBankMetaLite), String> {
        let path = self
            .resolve_bank_path(bank_id)
            .ok_or_else(|| format!("Bank '{}' not found in {}", bank_id, self.banks_dir.display()))?;
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read bank '{}': {}", bank_id, e))?;
        let mut meta: PresetBankMetaLite =
            serde_json::from_str(&text).map_err(|e| format!("Invalid bank JSON: {}", e))?;
        if meta.id.trim().is_empty() {
            meta.id = Self::bank_stem_from_path(&path).unwrap_or_else(|| sanitize_filename(bank_id));
        }
        if meta.name.trim().is_empty() {
            meta.name = meta.id.clone();
        }
        Ok((path, meta))
    }

    fn read_bank_by_id(&self, bank_id: &str) -> Result<PresetBank, String> {
        let path = self
            .resolve_bank_path(bank_id)
            .ok_or_else(|| format!("Bank '{}' not found in {}", bank_id, self.banks_dir.display()))?;
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read bank '{}': {}", bank_id, e))?;
        let mut bank: PresetBank =
            serde_json::from_str(&text).map_err(|e| format!("Invalid bank JSON: {}", e))?;
        if bank.id.trim().is_empty() {
            bank.id = Self::bank_stem_from_path(&path).unwrap_or_else(|| sanitize_filename(bank_id));
        }
        if bank.name.trim().is_empty() {
            bank.name = bank.id.clone();
        }
        migrate_bank_fx_layout(&mut bank);
        Ok(bank)
    }

    fn write_bank(&self, bank: &PresetBank) -> Result<PathBuf, String> {
        let path = self
            .resolve_bank_path(&bank.id)
            .unwrap_or_else(|| self.bank_file_path(&bank.id));
        // samples kept in the banks folder are stored relative to it: the data folder can move
        let mut bank = bank.clone();
        for z in bank.presets.iter_mut().flat_map(|p| p.zones.iter_mut()) {
            if let Ok(rel) = Path::new(&z.sample_path).strip_prefix(&self.banks_dir) {
                z.sample_path = rel.to_string_lossy().replace('\\', "/");
            }
        }
        let json = serde_json::to_string_pretty(&bank)
            .map_err(|e| format!("Failed to serialize bank: {}", e))?;
        write_atomic(&path, json).map_err(|e| format!("Failed to write bank: {}", e))?;
        Ok(path)
    }

    /// Creates the default 16-channel Multi-Rack preloaded with the 4 ready-to-play factory synth presets on CH 01–04.
    pub fn build_initial_channels(&self) -> [ChannelRuntime; NUM_CHANNELS] {
        std::array::from_fn(|i| {
            let mut ch = ChannelRuntime::default();
            if i < self.factory_presets.len() {
                ch.program = self.factory_presets[i].clone();
            } else {
                ch.program = self.factory_presets[i % self.factory_presets.len()].clone();
                ch.program.name = format!("Init Ch {:02}", i + 1);
                ch.program.category = "Init".to_string();
            }
            ch.mix.output_bus = OutputBus::Stereo1_2;
            ch.mix.level = if i < 4 { 0.86 } else { 0.80 };
            ch.mix.aux_a_send = ch.program.fx.master_fx1_send;
            ch.mix.aux_b_send = ch.program.fx.master_fx2_send;
            ch
        })
    }

    pub fn list_banks(&self) -> Vec<BankInfo> {
        let mut out = Vec::new();
        let mut files: Vec<PathBuf> = fs::read_dir(&self.banks_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.ends_with(".x3bank.json"))
                        .unwrap_or(false)
            })
            .collect();
        files.sort();

        for path in files {
            if let Ok(text) = fs::read_to_string(&path) {
                if let Ok(mut meta) = serde_json::from_str::<PresetBankMetaLite>(&text) {
                    if meta.id.trim().is_empty() {
                        meta.id = Self::bank_stem_from_path(&path)
                            .unwrap_or_else(|| "User_Bank".to_string());
                    }
                    if meta.name.trim().is_empty() {
                        meta.name = meta.id.clone();
                    }
                    out.push(BankInfo {
                        is_factory: meta.id == FACTORY_BANK_ID,
                        id: meta.id,
                        name: meta.name,
                        preset_count: meta.presets.len(),
                        file_path: path.to_string_lossy().to_string(),
                    });
                }
            }
        }

        if out.is_empty() {
            out.push(BankInfo {
                id: FACTORY_BANK_ID.to_string(),
                name: "Factory Bank".to_string(),
                preset_count: self.factory_presets.len(),
                file_path: self
                    .bank_file_path(FACTORY_BANK_ID)
                    .to_string_lossy()
                    .to_string(),
                is_factory: true,
            });
        }
        out
    }

    pub fn select_bank(&mut self, bank_id: &str) -> Result<(), String> {
        let (_path, meta) = self.read_bank_meta_by_id(bank_id)?;
        self.set_active_bank(&meta.id);
        Ok(())
    }

    pub fn create_bank(&mut self, name: &str) -> Result<BankInfo, String> {
        let trimmed = name.trim();
        let display_name = if trimmed.is_empty() {
            "User Bank".to_string()
        } else {
            trimmed.to_string()
        };
        let base_id = sanitize_filename(&display_name);
        let mut id = base_id.clone();
        let mut n = 2usize;
        while self.bank_file_path(&id).exists() {
            id = format!("{}_{}", base_id, n);
            n += 1;
        }
        let bank = PresetBank {
            id: id.clone(),
            name: display_name.clone(),
            presets: Vec::new(),
            fx_layout: FX_LAYOUT,
        };
        let path = self.write_bank(&bank)?;
        self.set_active_bank(&id);
        Ok(BankInfo {
            id,
            name: display_name,
            preset_count: 0,
            file_path: path.to_string_lossy().to_string(),
            is_factory: false,
        })
    }

    pub fn delete_bank(&mut self, bank_id: &str) -> Result<(), String> {
        if bank_id == FACTORY_BANK_ID {
            return Err("Factory Bank cannot be deleted".to_string());
        }
        if let Some(path) = self.resolve_bank_path(bank_id) {
            fs::remove_file(&path).map_err(|e| format!("Failed to delete bank: {}", e))?;
        }
        if self.active_bank_id == bank_id {
            self.set_active_bank(FACTORY_BANK_ID);
        }
        Ok(())
    }

    pub fn save_preset_to_bank(
        &mut self,
        bank_id: &str,
        program: &ChannelProgram,
        collect_samples: bool,
    ) -> Result<BankInfo, String> {
        let mut bank = self.read_bank_by_id(bank_id)?;
        let bank_path = self.bank_file_path(&bank.id);
        let mut to_store = program.clone();
        if collect_samples {
            collect_zone_samples(&mut to_store, &bank_path)?;
        }
        if let Some(existing) = bank
            .presets
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&to_store.name))
        {
            *existing = to_store;
        } else {
            bank.presets.push(to_store);
        }
        let path = self.write_bank(&bank)?;
        self.set_active_bank(&bank.id);
        Ok(BankInfo {
            is_factory: bank.id == FACTORY_BANK_ID,
            id: bank.id,
            name: bank.name,
            preset_count: bank.presets.len(),
            file_path: path.to_string_lossy().to_string(),
        })
    }

    /// Adds presets to the active bank. Those whose name is there already are left out: (added, left out).
    pub fn add_new_presets(&mut self, programs: Vec<ChannelProgram>) -> Result<(Vec<String>, Vec<String>), String> {
        let mut bank = self.read_bank_by_id(&self.active_bank_id)?;
        let (mut added, mut there) = (Vec::new(), Vec::new());
        for p in programs {
            if bank.presets.iter().any(|x| x.name.eq_ignore_ascii_case(&p.name)) {
                there.push(p.name);
            } else {
                added.push(p.name.clone());
                bank.presets.push(p);
            }
        }
        if !added.is_empty() {
            self.write_bank(&bank)?;
        }
        Ok((added, there))
    }

    pub fn remove_preset_from_bank(
        &mut self,
        bank_id: &str,
        preset_index: usize,
    ) -> Result<(), String> {
        let mut bank = self.read_bank_by_id(bank_id)?;
        if preset_index >= bank.presets.len() {
            return Err("Preset index out of range".to_string());
        }
        bank.presets.remove(preset_index);
        self.write_bank(&bank)?;
        Ok(())
    }

    /// Renames a preset in its bank (favorites follow) and returns the old name. Names are unique in
    /// a bank: saving finds the preset to overwrite by name.
    pub fn rename_preset(&mut self, bank_id: &str, preset_index: usize, new_name: &str) -> Result<String, String> {
        let new_name = new_name.trim();
        if new_name.is_empty() {
            return Err("The preset needs a name".to_string());
        }
        let mut bank = self.read_bank_by_id(bank_id)?;
        if bank.presets.iter().enumerate().any(|(i, p)| i != preset_index && p.name.eq_ignore_ascii_case(new_name)) {
            return Err(format!("\"{new_name}\" is already in this bank"));
        }
        let preset = bank.presets.get_mut(preset_index).ok_or("Preset index out of range")?;
        let old_name = std::mem::replace(&mut preset.name, new_name.to_string());
        self.write_bank(&bank)?;
        let mut favs = self.load_favorites();
        if let Some(f) = favs.get_mut(&bank.id).and_then(|l| l.iter_mut().find(|f| f.eq_ignore_ascii_case(&old_name))) {
            *f = new_name.to_string();
            if let Ok(json) = serde_json::to_string_pretty(&favs) {
                let _ = write_atomic(&self.favorites_path(), json);
            }
        }
        Ok(old_name)
    }

    /// Moves (or copies, `keep_in_source`) presets from one bank to another. A name already in
    /// the target gets " (2)", " (3)"...; favorites follow the moved presets. Sample paths stay
    /// valid (relative to the banks folder; made absolute if the banks are in different
    /// folders). Returns how many presets were transferred.
    pub fn transfer_presets(
        &mut self,
        src_bank_id: &str,
        preset_indices: &[usize],
        dst_bank_id: &str,
        keep_in_source: bool,
    ) -> Result<usize, String> {
        if src_bank_id == dst_bank_id {
            return Err("Source and target bank are the same".to_string());
        }
        let mut src = self.read_bank_by_id(src_bank_id)?;
        let mut dst = self.read_bank_by_id(dst_bank_id)?;
        let src_dir = self.resolve_bank_path(&src.id).and_then(|p| p.parent().map(|d| d.to_path_buf()));
        let dst_dir = self.resolve_bank_path(&dst.id).and_then(|p| p.parent().map(|d| d.to_path_buf()));
        let mut indices: Vec<usize> = preset_indices.iter().copied().filter(|&i| i < src.presets.len()).collect();
        indices.sort_unstable();
        indices.dedup();
        if indices.is_empty() {
            return Err("No valid presets selected".to_string());
        }
        let mut favs = self.load_favorites();
        let src_favs: Vec<String> = favs.get(&src.id).cloned().unwrap_or_default();
        let mut moved_favs: Vec<(String, String)> = Vec::new(); // (old name, new name)
        for &i in &indices {
            let mut prog = src.presets[i].clone();
            if src_dir != dst_dir {
                if let Some(ref dir) = src_dir {
                    for z in &mut prog.zones {
                        let p = Path::new(&z.sample_path);
                        if !z.sample_path.is_empty() && p.is_relative() {
                            z.sample_path = dir.join(p).to_string_lossy().to_string();
                        }
                    }
                }
            }
            let old_name = prog.name.clone();
            let mut name = old_name.clone();
            let mut n = 2;
            while dst.presets.iter().any(|p| p.name.eq_ignore_ascii_case(&name)) {
                name = format!("{} ({})", old_name, n);
                n += 1;
            }
            prog.name = name.clone();
            if src_favs.iter().any(|f| f.eq_ignore_ascii_case(&old_name)) {
                moved_favs.push((old_name, name));
            }
            dst.presets.push(prog);
        }
        self.write_bank(&dst)?;
        if !keep_in_source {
            for &i in indices.iter().rev() {
                src.presets.remove(i);
            }
            self.write_bank(&src)?;
        }
        if !moved_favs.is_empty() {
            for (old, new) in &moved_favs {
                if !keep_in_source {
                    if let Some(list) = favs.get_mut(&src.id) {
                        list.retain(|f| !f.eq_ignore_ascii_case(old));
                    }
                }
                favs.entry(dst.id.clone()).or_default().push(new.clone());
            }
            favs.retain(|_, v| !v.is_empty());
            if let Ok(json) = serde_json::to_string_pretty(&favs) {
                let _ = write_atomic(&self.favorites_path(), json);
            }
        }
        Ok(indices.len())
    }

    pub fn assign_category_to_presets(
        &mut self,
        bank_id: &str,
        preset_indices: &[usize],
        category: &str,
    ) -> Result<usize, String> {
        self.reload_categories();
        let trimmed = category.trim();
        if trimmed.is_empty() {
            return Err("Category cannot be empty".to_string());
        }
        let mut bank = self.read_bank_by_id(bank_id)?;
        let mut updated = 0usize;
        for &idx in preset_indices {
            if let Some(preset) = bank.presets.get_mut(idx) {
                preset.category = trimmed.to_string();
                updated += 1;
            }
        }
        if updated == 0 {
            return Err("No valid presets selected".to_string());
        }
        self.write_bank(&bank)?;
        if !self.categories.iter().any(|c| c.eq_ignore_ascii_case(trimmed)) {
            self.categories.push(trimmed.to_string());
            let _ = self.save_categories();
        }
        Ok(updated)
    }

    /// Takes the list another process may have changed since.
    fn reload_categories(&mut self) {
        let read = fs::read_to_string(&self.categories_path).ok().and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok());
        if let Some(c) = read.filter(|v| !v.is_empty()) {
            self.categories = c;
        }
    }

    fn save_categories(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(&self.categories)
            .map_err(|e| format!("Failed to serialize categories: {}", e))?;
        write_atomic(&self.categories_path, json)
            .map_err(|e| format!("Failed to write categories: {}", e))?;
        Ok(())
    }

    pub fn list_categories(&self) -> Vec<String> {
        self.categories.clone()
    }

    pub fn add_category(&mut self, name: &str) -> Result<(), String> {
        self.reload_categories();
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Category name cannot be empty".to_string());
        }
        if self.categories.iter().any(|c| c.eq_ignore_ascii_case(trimmed)) {
            return Err(format!("Category '{}' already exists", trimmed));
        }
        self.categories.push(trimmed.to_string());
        self.save_categories()?;
        Ok(())
    }

    fn rewrite_category_across_all_banks(&self, old_name: &str, new_name: &str) -> usize {
        let mut touched = 0usize;
        for info in self.list_banks() {
            if let Ok(mut bank) = self.read_bank_by_id(&info.id) {
                let mut changed = false;
                for preset in &mut bank.presets {
                    if preset.category.eq_ignore_ascii_case(old_name) {
                        preset.category = new_name.to_string();
                        touched += 1;
                        changed = true;
                    }
                }
                if changed {
                    let _ = self.write_bank(&bank);
                }
            }
        }
        touched
    }

    pub fn rename_category(&mut self, old_name: &str, new_name: &str) -> Result<usize, String> {
        self.reload_categories();
        let old_t = old_name.trim();
        let new_t = new_name.trim();
        if old_t.is_empty() || new_t.is_empty() {
            return Err("Category name cannot be empty".to_string());
        }
        if old_t.eq_ignore_ascii_case("User") {
            return Err("Default 'User' category cannot be renamed".to_string());
        }
        if !old_t.eq_ignore_ascii_case(new_t)
            && self.categories.iter().any(|c| c.eq_ignore_ascii_case(new_t))
        {
            return Err(format!("Category '{}' already exists", new_t));
        }
        if let Some(slot) = self
            .categories
            .iter_mut()
            .find(|c| c.eq_ignore_ascii_case(old_t))
        {
            *slot = new_t.to_string();
        } else {
            self.categories.push(new_t.to_string());
        }
        self.save_categories()?;
        Ok(self.rewrite_category_across_all_banks(old_t, new_t))
    }

    pub fn delete_category(&mut self, name: &str) -> Result<usize, String> {
        self.reload_categories();
        let trimmed = name.trim();
        if trimmed.eq_ignore_ascii_case("User") {
            return Err("Default 'User' category cannot be deleted".to_string());
        }
        let before = self.categories.len();
        self.categories.retain(|c| !c.eq_ignore_ascii_case(trimmed));
        if self.categories.len() == before {
            return Err(format!("Category '{}' not found", trimmed));
        }
        self.save_categories()?;
        Ok(self.rewrite_category_across_all_banks(trimmed, "User"))
    }

    /// Merges one or more ChannelPrograms (e.g., from an .E4B bank or another .x3bank.json) into `target_bank_id`.
    pub fn merge_programs_into_bank(
        &mut self,
        target_bank_id: &str,
        programs: &[ChannelProgram],
        collect_samples: bool,
    ) -> Result<(BankInfo, usize), String> {
        self.merge_programs_into_bank_with_progress(target_bank_id, programs, collect_samples, |_, _, _| {})
    }

    /// Same as `merge_programs_into_bank`, calling `on_progress(done, total, preset_name)`
    /// before each preset and once more (done == total) before the bank file is written.
    pub fn merge_programs_into_bank_with_progress(
        &mut self,
        target_bank_id: &str,
        programs: &[ChannelProgram],
        collect_samples: bool,
        mut on_progress: impl FnMut(usize, usize, &str),
    ) -> Result<(BankInfo, usize), String> {
        let mut bank = self.read_bank_by_id(target_bank_id)?;
        let bank_path = self.bank_file_path(&bank.id);
        let mut added = 0usize;
        let total = programs.len();

        for (i, prog) in programs.iter().enumerate() {
            on_progress(i, total, &prog.name);
            let mut item = prog.clone();
            if collect_samples {
                collect_zone_samples(&mut item, &bank_path)?;
            }
            // Deduplicate identical names by appending numeric suffix so existing presets are never silently lost
            let base_name = if item.name.trim().is_empty() {
                format!("Imported {:03}", bank.presets.len() + 1)
            } else {
                item.name.trim().to_string()
            };
            let mut candidate = base_name.clone();
            let mut suffix = 2usize;
            while bank
                .presets
                .iter()
                .any(|p| p.name.eq_ignore_ascii_case(&candidate))
            {
                candidate = format!("{} ({})", base_name, suffix);
                suffix += 1;
            }
            item.name = candidate;
            bank.presets.push(item);
            added += 1;
        }

        on_progress(total, total, "");
        let path = self.write_bank(&bank)?;
        self.set_active_bank(&bank.id);
        Ok((
            BankInfo {
                is_factory: bank.id == FACTORY_BANK_ID,
                id: bank.id,
                name: bank.name,
                preset_count: bank.presets.len(),
                file_path: path.to_string_lossy().to_string(),
            },
            added,
        ))
    }

    pub fn export_bank_to_path(
        &self,
        bank_id: &str,
        dest_path: &Path,
        collect_samples: bool,
    ) -> Result<String, String> {
        let mut bank = self.read_bank_by_id(bank_id)?;
        for prog in &mut bank.presets {
            rehydrate_program_samples(prog, &self.banks_dir);
            if collect_samples {
                collect_zone_samples(prog, dest_path)?;
            }
        }
        let json = serde_json::to_string_pretty(&bank)
            .map_err(|e| format!("Failed to serialize bank export: {}", e))?;
        fs::write(dest_path, json).map_err(|e| format!("Failed to write bank export: {}", e))?;
        Ok(dest_path.to_string_lossy().to_string())
    }

    pub fn export_bank_compact_to_path(
        &self,
        bank_id: &str,
        dest_path: &Path,
    ) -> Result<String, String> {
        let (_path, bank) = self.read_bank_meta_by_id(bank_id)?;
        let entries: Vec<CompactPresetEntry> = bank
            .presets
            .iter()
            .enumerate()
            .map(|(idx, prog)| CompactPresetEntry::new(idx, &prog.name, &prog.category))
            .collect();
        let json = serde_json::to_string_pretty(&entries)
            .map_err(|e| format!("Failed to serialize compact bank export: {}", e))?;
        fs::write(dest_path, json)
            .map_err(|e| format!("Failed to write compact bank export: {}", e))?;
        Ok(dest_path.to_string_lossy().to_string())
    }

    pub fn import_bank_from_path(
        &mut self,
        src_path: &Path,
        merge_into_bank_id: Option<&str>,
        collect_samples: bool,
    ) -> Result<(BankInfo, usize), String> {
        let text = fs::read_to_string(src_path)
            .map_err(|e| format!("Failed to read bank file '{}': {}", src_path.display(), e))?;
        let src_base_dir = src_path.parent().unwrap_or_else(|| Path::new("."));

        // Accept either a full PresetBank (.x3bank.json) or a single ChannelProgram (.json)
        let (import_name, mut programs) =
            if let Ok(mut bank) = serde_json::from_str::<PresetBank>(&text) {
                migrate_bank_fx_layout(&mut bank);
                (bank.name, bank.presets)
            } else if let Ok(single) = serde_json::from_str::<ChannelProgram>(&text) {
                let n = single.name.clone();
                (n, vec![single])
            } else {
                return Err("File is neither a valid SY.CORE Z-16 Bank (.x3bank.json) nor a Channel Preset (.json)".to_string());
            };

        for prog in &mut programs {
            rehydrate_program_samples(prog, src_base_dir);
        }

        let target_id = if let Some(existing_id) = merge_into_bank_id {
            existing_id.to_string()
        } else {
            let fallback_name = src_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Imported_Bank")
                .trim_end_matches(".x3bank")
                .to_string();
            let chosen_name = if import_name.trim().is_empty() {
                fallback_name
            } else {
                import_name
            };
            self.create_bank(&chosen_name)?.id
        };

        self.merge_programs_into_bank(&target_id, &programs, collect_samples)
    }

    /// Builds a `.z16` sound pack from a bank: zip with `manifest.json`, `bank.x3bank.json`
    /// and every sample (files copied, E4B/SF2 samples rendered to WAV) in `bank_samples/`.
    /// Returns (written path, zones whose sample could not be found).
    pub fn export_pack_to_path(
        &self,
        bank_id: &str,
        dest_path: &Path,
        name: &str,
        author: &str,
        description: &str,
    ) -> Result<(String, usize), String> {
        let mut bank = self.read_bank_by_id(bank_id)?;
        let tmp = unique_temp_dir("sycore_pack_out");
        fs::create_dir_all(&tmp).map_err(|e| format!("Failed to create temp folder: {}", e))?;
        let result = (|| -> Result<usize, String> {
            let json_path = tmp.join(PACK_BANK_FILE);
            let samples_prefix = "bank_samples/";
            let mut missing = 0usize;
            let mut categories: Vec<String> = Vec::new();
            for prog in &mut bank.presets {
                rehydrate_program_samples(prog, &self.banks_dir);
                collect_zone_samples(prog, &json_path)?;
                missing += prog
                    .zones
                    .iter()
                    .filter(|z| !z.sample_path.is_empty() && !z.sample_path.starts_with(samples_prefix))
                    .count();
                let cat = prog.category.trim();
                if !cat.is_empty() && !categories.iter().any(|c| c.eq_ignore_ascii_case(cat)) {
                    categories.push(cat.to_string());
                }
            }
            let pack_name = if name.trim().is_empty() { bank.name.clone() } else { name.trim().to_string() };
            bank.name = pack_name.clone();
            let json = serde_json::to_string_pretty(&bank)
                .map_err(|e| format!("Failed to serialize bank: {}", e))?;
            fs::write(&json_path, json).map_err(|e| format!("Failed to write bank: {}", e))?;

            let mut items: Vec<(String, PathBuf)> = vec![(PACK_BANK_FILE.to_string(), json_path)];
            let samples_dir = tmp.join("bank_samples");
            if let Ok(entries) = fs::read_dir(&samples_dir) {
                let mut files: Vec<PathBuf> =
                    entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
                files.sort();
                for f in files {
                    let fname = f.file_name().and_then(|s| s.to_str()).unwrap_or("sample.wav").to_string();
                    items.push((format!("{}{}", samples_prefix, fname), f));
                }
            }
            let manifest = PackManifest {
                format: PACK_FORMAT.to_string(),
                version: 1,
                name: pack_name,
                author: author.trim().to_string(),
                description: description.trim().to_string(),
                preset_count: bank.presets.len(),
                sample_count: items.len() - 1,
                categories,
                app_version: env!("CARGO_PKG_VERSION").to_string(),
                bank_file: PACK_BANK_FILE.to_string(),
            };
            let manifest_path = tmp.join("manifest.json");
            fs::write(
                &manifest_path,
                serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
            )
            .map_err(|e| format!("Failed to write manifest: {}", e))?;
            items.insert(0, ("manifest.json".to_string(), manifest_path));
            crate::zip_writer::write_zip(dest_path, &items)?;
            Ok(missing)
        })();
        let _ = fs::remove_dir_all(&tmp);
        Ok((dest_path.to_string_lossy().to_string(), result?))
    }

    /// Reads the manifest of a `.z16` pack (rebuilt from the bank JSON when absent).
    pub fn read_pack_manifest(src_path: &Path) -> Result<PackManifest, String> {
        let zip = crate::zip_reader::ZipArchive::open(src_path)?;
        if let Some(e) = zip.entries.iter().find(|e| e.name == "manifest.json") {
            if let Ok(m) = serde_json::from_slice::<PackManifest>(&zip.read(e)?) {
                if m.format == PACK_FORMAT {
                    return Ok(m);
                }
            }
        }
        let e = zip
            .entries
            .iter()
            .find(|e| e.name.ends_with(".x3bank.json"))
            .ok_or_else(|| "Not a SY.CORE Z-16 pack: no bank inside".to_string())?;
        let meta: PresetBankMetaLite = serde_json::from_slice(&zip.read(e)?)
            .map_err(|err| format!("Invalid bank JSON in pack: {}", err))?;
        let mut categories: Vec<String> = Vec::new();
        for p in &meta.presets {
            let c = p.category.trim();
            if !c.is_empty() && !categories.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                categories.push(c.to_string());
            }
        }
        Ok(PackManifest {
            format: PACK_FORMAT.to_string(),
            version: 1,
            name: if meta.name.trim().is_empty() { meta.id } else { meta.name },
            preset_count: meta.presets.len(),
            sample_count: zip.entries.iter().filter(|x| !x.name.ends_with('/') && !x.name.ends_with(".json")).count(),
            categories,
            bank_file: e.name.clone(),
            ..Default::default()
        })
    }

    /// Imports a `.z16` pack as a new bank named `bank_name` (pack name when empty; a
    /// " (2)"-style suffix is added if a bank with that name exists). Samples are copied to
    /// `banks/<id>_samples/`, unknown categories are added to the category list.
    pub fn import_pack_from_path(
        &mut self,
        src_path: &Path,
        bank_name: Option<&str>,
    ) -> Result<(BankInfo, usize), String> {
        self.reload_categories();
        let manifest = Self::read_pack_manifest(src_path)?;
        let zip = crate::zip_reader::ZipArchive::open(src_path)?;
        let tmp = unique_temp_dir("sycore_pack_in");
        fs::create_dir_all(&tmp).map_err(|e| format!("Failed to create temp folder: {}", e))?;
        let result = (|| -> Result<(BankInfo, usize), String> {
            for entry in &zip.entries {
                if entry.name.ends_with('/') {
                    continue;
                }
                let Some(rel) = safe_archive_path(&entry.name) else {
                    continue; // absolute or "..": never written outside the temp folder
                };
                let out = tmp.join(rel);
                if let Some(parent) = out.parent() {
                    fs::create_dir_all(parent).map_err(|e| format!("Failed to extract pack: {}", e))?;
                }
                fs::write(&out, zip.read(entry)?).map_err(|e| format!("Failed to extract pack: {}", e))?;
            }
            let bank_json = safe_archive_path(&manifest.bank_file)
                .map(|r| tmp.join(r))
                .filter(|p| p.is_file())
                .ok_or_else(|| "Pack bank file is missing".to_string())?;
            let text = fs::read_to_string(&bank_json).map_err(|e| format!("Failed to read pack bank: {}", e))?;
            let mut bank: PresetBank =
                serde_json::from_str(&text).map_err(|e| format!("Invalid bank JSON in pack: {}", e))?;
            migrate_bank_fx_layout(&mut bank);
            let json_dir = bank_json.parent().unwrap_or(&tmp).to_path_buf();
            let mut programs = bank.presets;
            for prog in &mut programs {
                // absolute paths into the extracted folder, so the samples are copied as they are
                for z in &mut prog.zones {
                    if z.sample_path.is_empty() || z.sample_path.contains("#S") {
                        continue;
                    }
                    let rel = Path::new(&z.sample_path);
                    if rel.is_relative() {
                        let abs = json_dir.join(rel);
                        if abs.is_file() {
                            z.sample_path = abs.to_string_lossy().to_string();
                        }
                    }
                }
                rehydrate_program_samples(prog, &json_dir);
            }

            let wanted = bank_name
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| if manifest.name.trim().is_empty() { bank.name.clone() } else { manifest.name.clone() });
            let display = self.unique_bank_name(&wanted);
            let id = self.create_bank(&display)?.id;

            let mut cats_changed = false;
            for prog in &programs {
                let c = prog.category.trim();
                if !c.is_empty() && !self.categories.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                    self.categories.push(c.to_string());
                    cats_changed = true;
                }
            }
            if cats_changed {
                self.save_categories()?;
            }
            self.merge_programs_into_bank(&id, &programs, true)
        })();
        let _ = fs::remove_dir_all(&tmp);
        result
    }

    /// `name`, or `name (2)`, `name (3)`… when a bank already has that display name.
    fn unique_bank_name(&self, name: &str) -> String {
        let existing: Vec<String> = self.list_banks().into_iter().map(|b| b.name).collect();
        let taken = |n: &str| existing.iter().any(|e| e.eq_ignore_ascii_case(n));
        if !taken(name) {
            return name.to_string();
        }
        (2..).map(|i| format!("{} ({})", name, i)).find(|n| !taken(n)).unwrap()
    }

    pub fn list_presets(&self) -> Vec<PresetSummary> {
        let favs = self.load_favorites();
        let mut out = self.list_presets_raw();
        let bank_favs = favs.get(&self.active_bank_id);
        for p in &mut out {
            p.favorite = bank_favs
                .map(|names| names.iter().any(|n| n.eq_ignore_ascii_case(&p.name)))
                .unwrap_or(false);
        }
        out
    }

    fn favorites_path(&self) -> PathBuf {
        self.base_dir.join("favorites.json")
    }

    /// Favorite preset names per bank id.
    fn load_favorites(&self) -> std::collections::BTreeMap<String, Vec<String>> {
        fs::read_to_string(self.favorites_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Toggles the favorite flag of a preset (by index in the bank); returns the new state.
    pub fn toggle_favorite(&mut self, bank_id: &str, preset_index: usize) -> Result<bool, String> {
        let (_path, meta) = self.read_bank_meta_by_id(bank_id)?;
        let name = meta
            .presets
            .get(preset_index)
            .map(|p| p.name.clone())
            .ok_or_else(|| "Preset index out of range".to_string())?;
        let mut favs = self.load_favorites();
        let list = favs.entry(meta.id.clone()).or_default();
        let now_fav = if let Some(pos) = list.iter().position(|n| n.eq_ignore_ascii_case(&name)) {
            list.remove(pos);
            false
        } else {
            list.push(name);
            true
        };
        favs.retain(|_, v| !v.is_empty());
        let json = serde_json::to_string_pretty(&favs)
            .map_err(|e| format!("Failed to serialize favorites: {}", e))?;
        write_atomic(&self.favorites_path(), json)
            .map_err(|e| format!("Failed to save favorites: {}", e))?;
        Ok(now_fav)
    }

    fn list_presets_raw(&self) -> Vec<PresetSummary> {
        if let Ok((path, bank)) = self.read_bank_meta_by_id(&self.active_bank_id) {
            let is_fact_bank = bank.id == FACTORY_BANK_ID;
            let bank_path = path.to_string_lossy().to_string();
            return bank
                .presets
                .iter()
                .enumerate()
                .map(|(idx, prog)| PresetSummary {
                    index: idx,
                    name: prog.name.clone(),
                    category: prog.category.clone(),
                    file_path: format!("{}#{}", bank_path, idx),
                    is_factory: is_fact_bank && idx < self.factory_presets.len(),
                    zone_count: prog.zones.len(),
                    favorite: false,
                    source: crate::voice_engine::preset_source_kind(
                        &prog.source,
                        &prog.category,
                        prog.zones.iter().map(|z| z.sample_path.as_str()),
                    )
                    .to_string(),
                })
                .collect();
        }

        self.factory_presets
            .iter()
            .enumerate()
            .map(|(idx, prog)| PresetSummary {
                index: idx,
                name: prog.name.clone(),
                category: prog.category.clone(),
                file_path: format!("factory://{}", idx),
                is_factory: true,
                zone_count: prog.zones.len(),
                favorite: false,
                source: prog.source_kind().to_string(),
            })
            .collect()
    }

    pub fn load_preset_by_pc(
        &self,
        bank_select: usize,
        pc: usize,
    ) -> Result<(usize, ChannelProgram), String> {
        if let Ok(bank) = self.read_bank_by_id(&self.active_bank_id) {
            if !bank.presets.is_empty() {
                let requested = bank_select.saturating_mul(128).saturating_add(pc);
                let idx = if requested < bank.presets.len() {
                    requested
                } else {
                    pc % bank.presets.len()
                };
                let mut prog = bank.presets[idx].clone();
                rehydrate_program_samples(&mut prog, &self.banks_dir);
                return Ok((idx, prog));
            }
        }
        if self.factory_presets.is_empty() {
            return Err("No presets available in active bank".to_string());
        }
        let idx = pc % self.factory_presets.len();
        Ok((idx, self.factory_presets[idx].clone()))
    }

    pub fn load_preset_by_index(&self, pc_index: usize) -> Result<ChannelProgram, String> {
        if let Ok(bank) = self.read_bank_by_id(&self.active_bank_id) {
            if !bank.presets.is_empty() {
                let mut prog = bank.presets[pc_index % bank.presets.len()].clone();
                rehydrate_program_samples(&mut prog, &self.banks_dir);
                return Ok(prog);
            }
        }
        if self.factory_presets.is_empty() {
            return Err("No presets available in active bank".to_string());
        }
        Ok(self.factory_presets[pc_index % self.factory_presets.len()].clone())
    }

    pub fn load_preset_from_path(&self, path: &Path) -> Result<ChannelProgram, String> {
        load_channel_preset_from_path(path)
    }

    pub fn save_channel_preset(
        &self,
        path: &Path,
        program: &ChannelProgram,
        collect_samples: bool,
    ) -> Result<String, String> {
        let mut to_save = program.clone();
        if collect_samples {
            collect_zone_samples(&mut to_save, path)?;
        }
        let json = serde_json::to_string_pretty(&to_save)
            .map_err(|e| format!("Failed to serialize preset: {}", e))?;
        fs::write(path, json).map_err(|e| format!("Failed to write preset: {}", e))?;
        Ok(path.to_string_lossy().to_string())
    }

    pub fn save_multi_setup(
        &self,
        path: &Path,
        name: String,
        bpm: f32,
        channels: &[ChannelRuntime; NUM_CHANNELS],
        bus_config: &BusMatrixConfig,
        macro_ccs: &[u8; 16],
        macro_vals: &[f32; 16],
        performance: Option<crate::performance::PerfConfig>,
        mut perf_presets: Vec<PerfPresetSound>,
        part_macros: Vec<[f32; 16]>,
        takes: crate::takes::Takes,
        collect_samples: bool,
    ) -> Result<String, String> {
        if collect_samples {
            for p in &mut perf_presets {
                collect_zone_samples(&mut p.program, path)?;
            }
        }
        let mut entries = Vec::with_capacity(NUM_CHANNELS);
        for ch in channels.iter() {
            let mut prog = ch.program.clone();
            if collect_samples {
                collect_zone_samples(&mut prog, path)?;
            }
            entries.push(MultiChannelEntry {
                program: prog,
                mix: ch.mix,
            });
        }
        let mut macros = default_macros();
        for (i, m) in macros.iter_mut().enumerate() {
            m.cc = macro_ccs[i];
            m.value = macro_vals[i];
        }
        let setup = MultiSetup {
            name,
            bpm,
            channels: entries,
            bus_config: bus_config.clone(),
            macros,
            part_macros,
            performance,
            perf_presets,
            takes,
            fx_layout: FX_LAYOUT,
        };
        let json = serde_json::to_string_pretty(&setup)
            .map_err(|e| format!("Failed to serialize Multi-Setup: {}", e))?;
        fs::write(path, json).map_err(|e| format!("Failed to write Multi-Setup: {}", e))?;
        Ok(path.to_string_lossy().to_string())
    }

    /// Serializes the rack as a Multi-Setup without copying samples (zones keep
    /// their original sample paths). Used for the automatic last-session file.
    pub fn build_multi_setup(
        name: String,
        bpm: f32,
        channels: &[ChannelRuntime; NUM_CHANNELS],
        bus_config: &BusMatrixConfig,
        macro_ccs: &[u8; 16],
        macro_vals: &[f32; 16],
    ) -> MultiSetup {
        let mut macros = default_macros();
        for (i, m) in macros.iter_mut().enumerate() {
            m.cc = macro_ccs[i];
            m.value = macro_vals[i];
        }
        MultiSetup {
            name,
            bpm,
            channels: channels
                .iter()
                .map(|ch| MultiChannelEntry { program: ch.program.clone(), mix: ch.mix })
                .collect(),
            bus_config: bus_config.clone(),
            macros,
            part_macros: Vec::new(),
            performance: None,
            perf_presets: Vec::new(),
            takes: Vec::new(),
            fx_layout: FX_LAYOUT,
        }
    }

    pub fn load_multi_setup(&self, path: &Path) -> Result<MultiSetup, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read Multi-Setup '{}': {}", path.display(), e))?;
        let setup: MultiSetup = serde_json::from_str(&text)
            .map_err(|e| format!("Invalid Multi-Setup JSON: {}", e))?;
        Ok(self.hydrate_multi_setup(setup, path.parent().unwrap_or_else(|| Path::new("."))))
    }

    /// Migrates an older setup and reads its samples. Relative sample paths are looked up in
    /// `base_dir`, then in the banks folder (presets loaded from a bank refer to it).
    pub fn hydrate_multi_setup(&self, mut setup: MultiSetup, base_dir: &Path) -> MultiSetup {
        if setup.fx_layout < FX_LAYOUT {
            for entry in &mut setup.channels {
                swap_master_fx_sends(&mut entry.program);
                std::mem::swap(&mut entry.mix.aux_a_send, &mut entry.mix.aux_b_send);
            }
            setup.fx_layout = FX_LAYOUT;
        }
        for entry in &mut setup.channels {
            rehydrate_program_samples_from(&mut entry.program, &[base_dir, &self.banks_dir, &self.base_dir]);
        }
        for p in &mut setup.perf_presets {
            rehydrate_program_samples_from(&mut p.program, &[base_dir, &self.banks_dir, &self.base_dir]);
        }
        setup
    }
}

fn load_channel_preset_from_path(path: &Path) -> Result<ChannelProgram, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read preset '{}': {}", path.display(), e))?;
    let mut prog: ChannelProgram =
        serde_json::from_str(&text).map_err(|e| format!("Invalid preset JSON: {}", e))?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    rehydrate_program_samples(&mut prog, base_dir);
    Ok(prog)
}

fn rehydrate_program_samples(prog: &mut ChannelProgram, base_dir: &Path) {
    rehydrate_program_samples_from(prog, &[base_dir]);
}

/// Reads the zones' samples. A relative path is looked up in `bases`, in order, and becomes
/// absolute once found: the program may be saved in another folder (session, multi, DAW project).
fn rehydrate_program_samples_from(prog: &mut ChannelProgram, bases: &[&Path]) {
    let resolve = |s: &str| -> PathBuf {
        let p = Path::new(s);
        if p.is_absolute() && p.exists() {
            return p.to_path_buf();
        }
        bases
            .iter()
            .map(|b| b.join(p))
            .find(|c| c.exists())
            .unwrap_or_else(|| bases.first().map_or_else(|| p.to_path_buf(), |b| b.join(p)))
    };
    let mut e4b_cache: std::collections::HashMap<String, crate::e4b_importer::ParsedE4bBank> =
        std::collections::HashMap::new();

    for z in &mut prog.zones {
        if z.sample.is_some() || z.sample_path.is_empty() {
            continue;
        }
        // Direct .e4b / SoundFont .sf2 sample reference (`<bank_path>#S<id>`)
        if let Some((bank_str, sid_str)) = z.sample_path.rsplit_once("#S") {
            if let Ok(sid) = sid_str.parse::<u16>() {
                if !e4b_cache.contains_key(bank_str) {
                    let resolved = resolve(bank_str);
                    let is_sf2 = resolved
                        .extension()
                        .map(|e| e.eq_ignore_ascii_case("sf2"))
                        .unwrap_or(false);
                    let parsed = if is_sf2 {
                        crate::sf2_importer::parse_sf2_bank(&resolved)
                    } else {
                        crate::e4b_importer::parse_e4b_bank(&resolved)
                    };
                    if let Ok(parsed) = parsed {
                        e4b_cache.insert(bank_str.to_string(), parsed);
                    }
                }
                if let Some(parsed) = e4b_cache.get(bank_str) {
                    let abs = resolve(bank_str);
                    if let Some(buf) = parsed.samples_by_id.get(&sid) {
                        z.sample_frames = buf.len();
                        z.sample_rate = buf.sample_rate as u32;
                        z.preview_peaks = buf.preview_peaks.clone();
                        z.sample = Some(std::sync::Arc::clone(buf));
                        z.sample_path = format!("{}#S{}", abs.to_string_lossy(), sid);
                    }
                }
            }
            continue;
        }
        let resolved = resolve(&z.sample_path);
        if let Ok(buf) = load_wav_file(&resolved) {
            z.sample_path = resolved.to_string_lossy().to_string();
            z.sample_frames = buf.len();
            z.sample_rate = buf.sample_rate as u32;
            z.preview_peaks = buf.preview_peaks.clone();
            z.sample = Some(buf);
        }
    }
}

fn collect_zone_samples(prog: &mut ChannelProgram, target_json: &Path) -> Result<(), String> {
    if prog.zones.is_empty() {
        return Ok(());
    }
    let parent = target_json.parent().unwrap_or_else(|| Path::new("."));
    let raw_stem = target_json
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("samples")
        .trim_end_matches(".x3bank");
    let stem = sanitize_filename(raw_stem);
    let samples_dir = parent.join(format!("{}_samples", stem));
    fs::create_dir_all(&samples_dir)
        .map_err(|e| format!("Failed to create sample collection folder: {}", e))?;

    let prog_tag = sanitize_filename(&prog.name);

    for (idx, z) in prog.zones.iter_mut().enumerate() {
        let src = Path::new(&z.sample_path);
        if src.exists() && src.is_file() {
            let fname = src
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("sample.wav");
            // same file name from another folder: keep both (suffix), never overwrite
            let src_len = fs::metadata(src).map(|m| m.len()).ok();
            let mut fname = fname.to_string();
            let mut dest = samples_dir.join(&fname);
            let mut n = 2usize;
            while dest != src && dest.is_file() && fs::metadata(&dest).map(|m| m.len()).ok() != src_len {
                let p = Path::new(src.file_name().and_then(|s| s.to_str()).unwrap_or("sample.wav"));
                let base = p.file_stem().and_then(|s| s.to_str()).unwrap_or("sample");
                fname = match p.extension().and_then(|s| s.to_str()) {
                    Some(ext) => format!("{}_{}.{}", base, n, ext),
                    None => format!("{}_{}", base, n),
                };
                dest = samples_dir.join(&fname);
                n += 1;
            }
            if dest != src && !dest.is_file() {
                let _ = fs::copy(src, &dest);
            }
            z.sample_path = format!("{}_samples/{}", stem, fname);
        } else if let Some(ref buf) = z.sample {
            // Export in-memory E4B extracted samples as clean 16-bit WAV when Collect Samples is enabled
            let fname = format!("{}_{:02}_{}.wav", prog_tag, idx + 1, sanitize_filename(&buf.name));
            let dest = samples_dir.join(&fname);
            let channels = if buf.right.is_empty() { 1 } else { 2 };
            let spec = hound::WavSpec {
                channels,
                sample_rate: (buf.sample_rate as u32).max(8000),
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            if let Ok(mut w) = hound::WavWriter::create(&dest, spec) {
                for i in 0..buf.left.len() {
                    let _ = w.write_sample((buf.left[i].clamp(-1.0, 1.0) * 32767.0) as i16);
                    if channels == 2 {
                        let _ = w.write_sample((buf.right[i].clamp(-1.0, 1.0) * 32767.0) as i16);
                    }
                }
                let _ = w.finalize();
                z.sample_path = format!("{}_samples/{}", stem, fname);
            }
        }
    }
    Ok(())
}

fn copy_dir_no_overwrite(
    src: &Path,
    dst: &Path,
    skip_dirs: &[PathBuf],
    depth: usize,
    warnings: &mut Vec<String>,
) {
    if depth > 24 || !src.is_dir() {
        return;
    }
    if let Ok(src_canon) = fs::canonicalize(src) {
        if skip_dirs.iter().any(|s| s == &src_canon) {
            return;
        }
    }
    if let Err(e) = fs::create_dir_all(dst) {
        warnings.push(format!("Failed to create '{}': {}", dst.display(), e));
        return;
    }
    let entries = match fs::read_dir(src) {
        Ok(e) => e,
        Err(e) => {
            warnings.push(format!("Failed to read '{}': {}", src.display(), e));
            return;
        }
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        // Skip symlinks/junctions to prevent filesystem cycles
        if ft.is_symlink() {
            continue;
        }
        let src_path = entry.path();
        if let Ok(canon) = fs::canonicalize(&src_path) {
            if skip_dirs.iter().any(|s| s == &canon) {
                continue;
            }
        }
        let dst_path = dst.join(entry.file_name());
        if ft.is_dir() {
            copy_dir_no_overwrite(&src_path, &dst_path, skip_dirs, depth + 1, warnings);
        } else if ft.is_file() && !dst_path.exists() {
            if let Err(e) = fs::copy(&src_path, &dst_path) {
                warnings.push(format!(
                    "Skipped '{}' -> '{}': {}",
                    src_path.display(),
                    dst_path.display(),
                    e
                ));
            }
        }
    }
}

/// A fresh, not yet created folder under the system temp dir.
fn unique_temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("{}_{}_{}", tag, std::process::id(), nanos))
}

/// Relative path of a zip entry, or None if it is absolute or climbs out with "..".
fn safe_archive_path(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in name.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return None,
            p if p.contains(':') => return None,
            p => out.push(p),
        }
    }
    if out.as_os_str().is_empty() { None } else { Some(out) }
}

fn sanitize_filename(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "Preset".to_string()
    } else {
        s
    }
}

// ==================== 4 FACTORY MORPH FILTER SYNTH PRESETS ====================

pub fn build_factory_presets() -> Vec<ChannelProgram> {
    // 1. Morph Acid Lead (demonstrates Cord-to-Cord modulation: MIDI A -> Coord 01)
    let mut acid_slots = [ModMatrixSlot::default(); MOD_SLOTS];
    acid_slots[0] = ModMatrixSlot {
        source: ModSource::Lfo1,
        amount: 0.12,
        dest: ModDest::FilterCutoff,
    };
    acid_slots[1] = ModMatrixSlot {
        source: ModSource::MidiA,
        amount: 0.85,
        dest: ModDest::Coord01,
    };
    acid_slots[2] = ModMatrixSlot {
        source: ModSource::Env2,
        amount: 0.65,
        dest: ModDest::FilterCutoff,
    };
    acid_slots[3] = ModMatrixSlot {
        source: ModSource::MidiB,
        amount: 0.80,
        dest: ModDest::FilterResonance,
    };
    acid_slots[4] = ModMatrixSlot {
        source: ModSource::MidiC,
        amount: 0.90,
        dest: ModDest::FilterMorph,
    };
    acid_slots[5] = ModMatrixSlot {
        source: ModSource::MidiD,
        amount: 0.75,
        dest: ModDest::FilterDrive,
    };
    acid_slots[6] = ModMatrixSlot {
        source: ModSource::Velocity,
        amount: 0.42,
        dest: ModDest::FilterCutoff,
    };
    acid_slots[7] = ModMatrixSlot {
        source: ModSource::ModWheel,
        amount: 0.35,
        dest: ModDest::Coord01,
    };
    acid_slots[8] = ModMatrixSlot {
        source: ModSource::MidiK,
        amount: 0.85,
        dest: ModDest::AuxASend,
    };
    acid_slots[9] = ModMatrixSlot {
        source: ModSource::MidiL,
        amount: 0.85,
        dest: ModDest::AuxBSend,
    };

    let acid_lead = ChannelProgram {
        name: "Morph Acid Lead".to_string(),
        category: "Lead".to_string(),
        synth: SynthConfig {
            use_samples: false,
            waveform: SynthWaveform::Saw,
            sub_level: 0.32,
            noise_level: 0.04,
            detune_cents: 14.0,
            fm_amount: 0.0,
            fm_ratio: 2.0,
            ..SynthConfig::default()
        },
        filter: ZPlaneParams {
            enabled: true,
            frame_a: FilterModel::Lp24Resonant,
            frame_b: FilterModel::PhaserNotch,
            morph: -0.55,
            cutoff_hz: 920.0,
            resonance: 0.62,
            drive: 0.48,
            poles: 12,
        },
        env1: EnvParams {
            delay_ms: 0.0,
            attack_ms: 2.0,
            hold_ms: 0.0,
            decay_ms: 280.0,
            sustain: 0.78,
            release_ms: 190.0,
        },
        env2: EnvParams {
            delay_ms: 0.0,
            attack_ms: 3.0,
            hold_ms: 12.0,
            decay_ms: 340.0,
            sustain: 0.18,
            release_ms: 220.0,
        },
        env3: EnvParams::default_aux(),
        lfo1: LfoParams {
            wave: LfoWave::Sine,
            rate_hz: 1.8,
            sync_to_clock: true,
            sync_div: LfoSyncDiv::Div1_2,
            delay_ms: 0.0,
            key_sync: false,
        },
        lfo2: LfoParams {
            wave: LfoWave::Triangle,
            rate_hz: 5.5,
            sync_to_clock: false,
            sync_div: LfoSyncDiv::Div1_8,
            delay_ms: 180.0,
            key_sync: true,
        },
        mod_matrix: acid_slots,
        fx: PresetFxConfig {
            master_fx1_send: 0.14,
            master_fx2_send: 0.18,
            slot1: InsertFxSlot {
                fx_type: InsertFxType::Drive,
                enabled: true,
                mix: 0.42,
                param1: 0.54,
                param2: 0.68,
                param3: 0.55,
            },
            slot2: InsertFxSlot {
                fx_type: InsertFxType::Delay,
                enabled: true,
                mix: 0.24,
                param1: 0.36,
                param2: 0.40,
                param3: 0.62,
            },
            ..PresetFxConfig::default()
        },
        zones: Vec::new(),
        sequence: Default::default(),
        seq_armed: false,
        seq_inherited: false,
        source: "synth".to_string(),
    };

    // 2. Formant Choir Pad
    let mut choir_slots = [ModMatrixSlot::default(); MOD_SLOTS];
    choir_slots[0] = ModMatrixSlot {
        source: ModSource::Lfo1,
        amount: 0.78,
        dest: ModDest::FilterMorph,
    };
    choir_slots[1] = ModMatrixSlot {
        source: ModSource::Lfo2,
        amount: 0.45,
        dest: ModDest::Pan,
    };
    choir_slots[2] = ModMatrixSlot {
        source: ModSource::Env2,
        amount: 0.35,
        dest: ModDest::FilterCutoff,
    };
    choir_slots[3] = ModMatrixSlot {
        source: ModSource::Aftertouch,
        amount: 0.55,
        dest: ModDest::FilterMorph,
    };
    choir_slots[4] = ModMatrixSlot {
        source: ModSource::MidiA,
        amount: 0.90,
        dest: ModDest::FilterMorph,
    };
    choir_slots[5] = ModMatrixSlot {
        source: ModSource::MidiK,
        amount: 0.85,
        dest: ModDest::AuxASend,
    };
    choir_slots[6] = ModMatrixSlot {
        source: ModSource::MidiL,
        amount: 0.85,
        dest: ModDest::AuxBSend,
    };

    let choir_pad = ChannelProgram {
        name: "Formant Choir Pad".to_string(),
        category: "Pad".to_string(),
        synth: SynthConfig {
            use_samples: false,
            waveform: SynthWaveform::Saw,
            sub_level: 0.18,
            noise_level: 0.09,
            detune_cents: 22.0,
            fm_amount: 0.0,
            fm_ratio: 2.0,
            ..SynthConfig::default()
        },
        filter: ZPlaneParams {
            enabled: true,
            frame_a: FilterModel::FormantAh,
            frame_b: FilterModel::FormantEe,
            morph: 0.0,
            cutoff_hz: 1650.0,
            resonance: 0.48,
            drive: 0.18,
            poles: 12,
        },
        env1: EnvParams {
            delay_ms: 0.0,
            attack_ms: 480.0,
            hold_ms: 60.0,
            decay_ms: 1200.0,
            sustain: 0.88,
            release_ms: 1450.0,
        },
        env2: EnvParams {
            delay_ms: 120.0,
            attack_ms: 700.0,
            hold_ms: 150.0,
            decay_ms: 1800.0,
            sustain: 0.55,
            release_ms: 1200.0,
        },
        env3: EnvParams::default_aux(),
        lfo1: LfoParams {
            wave: LfoWave::Sine,
            rate_hz: 0.24,
            sync_to_clock: false,
            sync_div: LfoSyncDiv::Div2_1,
            delay_ms: 0.0,
            key_sync: false,
        },
        lfo2: LfoParams {
            wave: LfoWave::Triangle,
            rate_hz: 0.16,
            sync_to_clock: false,
            sync_div: LfoSyncDiv::Div4_1,
            delay_ms: 0.0,
            key_sync: false,
        },
        mod_matrix: choir_slots,
        fx: PresetFxConfig {
            master_fx1_send: 0.42,
            master_fx2_send: 0.22,
            slot1: InsertFxSlot {
                fx_type: InsertFxType::Chorus,
                enabled: true,
                mix: 0.48,
                param1: 0.26,
                param2: 0.62,
                param3: 0.72,
            },
            slot2: InsertFxSlot {
                fx_type: InsertFxType::Phaser,
                enabled: true,
                mix: 0.28,
                param1: 0.18,
                param2: 0.55,
                param3: 0.42,
            },
            ..PresetFxConfig::default()
        },
        zones: Vec::new(),
        sequence: Default::default(),
        seq_armed: false,
        seq_inherited: false,
        source: "synth".to_string(),
    };

    // 3. Analog Sub Bass
    let mut bass_slots = [ModMatrixSlot::default(); MOD_SLOTS];
    bass_slots[0] = ModMatrixSlot {
        source: ModSource::Env2,
        amount: 0.58,
        dest: ModDest::FilterCutoff,
    };
    bass_slots[1] = ModMatrixSlot {
        source: ModSource::Velocity,
        amount: 0.35,
        dest: ModDest::FilterDrive,
    };
    bass_slots[2] = ModMatrixSlot {
        source: ModSource::KeyTrack,
        amount: 0.28,
        dest: ModDest::FilterCutoff,
    };
    bass_slots[3] = ModMatrixSlot {
        source: ModSource::MidiC,
        amount: 0.80,
        dest: ModDest::FilterDrive,
    };
    bass_slots[4] = ModMatrixSlot {
        source: ModSource::MidiK,
        amount: 0.75,
        dest: ModDest::AuxASend,
    };
    bass_slots[5] = ModMatrixSlot {
        source: ModSource::MidiL,
        amount: 0.65,
        dest: ModDest::AuxBSend,
    };

    let sub_bass = ChannelProgram {
        name: "Analog Sub Bass".to_string(),
        category: "Bass".to_string(),
        synth: SynthConfig {
            use_samples: false,
            waveform: SynthWaveform::Sub,
            sub_level: 0.72,
            noise_level: 0.0,
            detune_cents: 6.0,
            fm_amount: 0.0,
            fm_ratio: 1.0,
            ..SynthConfig::default()
        },
        filter: ZPlaneParams {
            enabled: true,
            frame_a: FilterModel::Lp24Resonant,
            frame_b: FilterModel::PeakTilt,
            morph: -0.82,
            cutoff_hz: 380.0,
            resonance: 0.34,
            drive: 0.55,
            poles: 12,
        },
        env1: EnvParams {
            delay_ms: 0.0,
            attack_ms: 1.5,
            hold_ms: 8.0,
            decay_ms: 260.0,
            sustain: 0.85,
            release_ms: 140.0,
        },
        env2: EnvParams {
            delay_ms: 0.0,
            attack_ms: 1.5,
            hold_ms: 6.0,
            decay_ms: 210.0,
            sustain: 0.14,
            release_ms: 120.0,
        },
        env3: EnvParams::default_aux(),
        lfo1: LfoParams {
            wave: LfoWave::Sine,
            rate_hz: 1.2,
            sync_to_clock: true,
            sync_div: LfoSyncDiv::Div1_4,
            delay_ms: 0.0,
            key_sync: true,
        },
        lfo2: LfoParams::default(),
        mod_matrix: bass_slots,
        fx: PresetFxConfig {
            master_fx1_send: 0.05,
            master_fx2_send: 0.0,
            slot1: InsertFxSlot {
                fx_type: InsertFxType::Drive,
                enabled: true,
                mix: 0.34,
                param1: 0.45,
                param2: 0.48,
                param3: 0.58,
            },
            slot2: InsertFxSlot {
                fx_type: InsertFxType::EqTilt,
                enabled: true,
                mix: 0.65,
                param1: 0.68,
                param2: 0.42,
                param3: 0.54,
            },
            ..PresetFxConfig::default()
        },
        zones: Vec::new(),
        sequence: Default::default(),
        seq_armed: false,
        seq_inherited: false,
        source: "synth".to_string(),
    };

    // 4. Metallic FM Keys
    let mut fm_slots = [ModMatrixSlot::default(); MOD_SLOTS];
    fm_slots[0] = ModMatrixSlot {
        source: ModSource::Env2,
        amount: 0.62,
        dest: ModDest::FilterMorph,
    };
    fm_slots[1] = ModMatrixSlot {
        source: ModSource::Velocity,
        amount: 0.52,
        dest: ModDest::FilterCutoff,
    };
    fm_slots[2] = ModMatrixSlot {
        source: ModSource::KeyTrack,
        amount: 0.40,
        dest: ModDest::FilterCutoff,
    };
    fm_slots[3] = ModMatrixSlot {
        source: ModSource::Lfo1,
        amount: 0.22,
        dest: ModDest::Pan,
    };
    fm_slots[4] = ModMatrixSlot {
        source: ModSource::MidiD,
        amount: 0.75,
        dest: ModDest::FilterResonance,
    };
    fm_slots[5] = ModMatrixSlot {
        source: ModSource::MidiK,
        amount: 0.85,
        dest: ModDest::AuxASend,
    };
    fm_slots[6] = ModMatrixSlot {
        source: ModSource::MidiL,
        amount: 0.85,
        dest: ModDest::AuxBSend,
    };

    let fm_keys = ChannelProgram {
        name: "Metallic FM Keys".to_string(),
        category: "Keys".to_string(),
        synth: SynthConfig {
            use_samples: false,
            waveform: SynthWaveform::FmBell,
            sub_level: 0.10,
            noise_level: 0.02,
            detune_cents: 8.0,
            fm_amount: 0.58,
            fm_ratio: 3.5,
            ..SynthConfig::default()
        },
        filter: ZPlaneParams {
            enabled: true,
            frame_a: FilterModel::CombMetallic,
            frame_b: FilterModel::Lp12Classic,
            morph: -0.35,
            cutoff_hz: 2800.0,
            resonance: 0.42,
            drive: 0.22,
            poles: 12,
        },
        env1: EnvParams {
            delay_ms: 0.0,
            attack_ms: 2.0,
            hold_ms: 0.0,
            decay_ms: 1150.0,
            sustain: 0.28,
            release_ms: 680.0,
        },
        env2: EnvParams {
            delay_ms: 0.0,
            attack_ms: 1.5,
            hold_ms: 0.0,
            decay_ms: 640.0,
            sustain: 0.12,
            release_ms: 420.0,
        },
        env3: EnvParams::default_aux(),
        lfo1: LfoParams {
            wave: LfoWave::Sine,
            rate_hz: 3.6,
            sync_to_clock: false,
            sync_div: LfoSyncDiv::Div1_8,
            delay_ms: 120.0,
            key_sync: false,
        },
        lfo2: LfoParams::default(),
        mod_matrix: fm_slots,
        fx: PresetFxConfig {
            master_fx1_send: 0.30,
            master_fx2_send: 0.24,
            slot1: InsertFxSlot {
                fx_type: InsertFxType::Chorus,
                enabled: true,
                mix: 0.36,
                param1: 0.32,
                param2: 0.48,
                param3: 0.78,
            },
            slot2: InsertFxSlot {
                fx_type: InsertFxType::Tremolo,
                enabled: true,
                mix: 0.45,
                param1: 0.38,
                param2: 0.55,
                param3: 0.85,
            },
            ..PresetFxConfig::default()
        },
        zones: Vec::new(),
        sequence: Default::default(),
        seq_armed: false,
        seq_inherited: false,
        source: "synth".to_string(),
    };

    vec![acid_lead, choir_pad, sub_bass, fm_keys]
}

#[cfg(test)]
mod transfer_tests {
    use super::*;

    fn named(name: &str) -> ChannelProgram {
        let mut p = ChannelProgram::default();
        p.name = name.to_string();
        p
    }

    /// A session or DAW project saved after loading a sampled bank preset finds the samples again
    /// (also one saved with the path still relative to the banks folder); the bank stays relative.
    #[test]
    fn bank_samples_survive_a_session_saved_elsewhere() {
        let dir = std::env::temp_dir().join("sycore_bank_rel_samples_test");
        let _ = fs::remove_dir_all(&dir);
        let mut mgr = BankManager::new(dir.clone());
        let id = mgr.create_bank("Samples").unwrap().id;
        let samples = mgr.banks_dir.join("kit_samples");
        fs::create_dir_all(&samples).unwrap();
        let spec = hound::WavSpec { channels: 1, sample_rate: 48000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(samples.join("a.wav"), spec).unwrap();
        for i in 0..64 { w.write_sample(i as i16 * 100).unwrap(); }
        w.finalize().unwrap();
        let mut prog = crate::drum_kit::drum_program("Kit", Vec::new());
        crate::drum_kit::set_note_zone(&mut prog, 36, load_wav_file(&samples.join("a.wav")).unwrap());
        let last = prog.zones.len() - 1;
        prog.zones[last].sample = None;
        prog.zones[last].sample_path = "kit_samples/a.wav".into();
        mgr.save_preset_to_bank(&id, &prog, false).unwrap();

        let loaded = mgr.load_preset_by_index(0).unwrap();
        assert!(loaded.zones[last].sample.is_some());
        assert!(Path::new(&loaded.zones[last].sample_path).is_absolute());
        mgr.save_preset_to_bank(&id, &loaded, false).unwrap();
        assert_eq!(mgr.read_bank_by_id(&id).unwrap().presets[0].zones[last].sample_path, "kit_samples/a.wav");

        for program in [loaded, prog] {
            let mut chs = mgr.build_initial_channels();
            chs[0].program = program;
            let setup = BankManager::build_multi_setup("S".into(), 120.0, &chs, &BusMatrixConfig::default(), &[0; 16], &[0.0; 16]);
            let other = dir.join("elsewhere");
            fs::create_dir_all(&other).unwrap();
            fs::write(other.join("s.json"), serde_json::to_string(&setup).unwrap()).unwrap();
            let back = mgr.load_multi_setup(&other.join("s.json")).unwrap();
            assert!(back.channels[0].program.zones[last].sample.is_some());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn move_and_copy_presets_between_banks() {
        let dir = std::env::temp_dir().join(format!("sycore_transfer_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut bm = BankManager::new(dir.clone());
        let a = bm.create_bank("Bank A").unwrap().id;
        let b = bm.create_bank("Bank B").unwrap().id;
        for n in ["Pad", "Lead", "Bass"] {
            bm.save_preset_to_bank(&a, &named(n), false).unwrap();
        }
        bm.save_preset_to_bank(&b, &named("Lead"), false).unwrap();
        bm.toggle_favorite(&a, 1).unwrap(); // "Lead" in A is a favorite

        // move Pad + Lead: Lead collides in B -> "Lead (2)", the favorite follows
        let moved = bm.transfer_presets(&a, &[1, 0], &b, false).unwrap();
        assert_eq!(moved, 2);
        let ba = bm.read_bank_by_id(&a).unwrap();
        let bb = bm.read_bank_by_id(&b).unwrap();
        assert_eq!(ba.presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["Bass"]);
        assert_eq!(bb.presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["Lead", "Pad", "Lead (2)"]);
        let favs = bm.load_favorites();
        assert!(favs.get(&a).map(|v| v.is_empty()).unwrap_or(true));
        assert_eq!(favs.get(&b).unwrap(), &vec!["Lead (2)".to_string()]);

        // copy Bass back and forth: the source keeps it
        assert_eq!(bm.transfer_presets(&a, &[0], &b, true).unwrap(), 1);
        assert_eq!(bm.read_bank_by_id(&a).unwrap().presets.len(), 1);
        assert_eq!(bm.read_bank_by_id(&b).unwrap().presets.len(), 4);
        assert!(bm.transfer_presets(&a, &[0], &a, false).is_err());
        assert!(bm.transfer_presets(&a, &[9], &b, false).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod pack_tests {
    use super::*;
    use crate::voice_engine::KeyZone;

    #[test]
    fn pack_export_then_import_with_rename() {
        let dir = std::env::temp_dir().join(format!("sycore_pack_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        let wav = dir.join("src").join("tone.wav");
        let spec = hound::WavSpec { channels: 1, sample_rate: 44100, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(&wav, spec).unwrap();
        for i in 0..2000 {
            w.write_sample(((i as f32 * 0.05).sin() * 12000.0) as i16).unwrap();
        }
        w.finalize().unwrap();

        let mut bm = BankManager::new(dir.join("data"));
        let a = bm.create_bank("My Bank").unwrap().id;
        let mut p = ChannelProgram::default();
        p.name = "Sampled".to_string();
        p.category = "Ethnic".to_string();
        p.zones = vec![KeyZone::from_sample(0, load_wav_file(&wav).unwrap(), 0, 127, 60)];
        bm.save_preset_to_bank(&a, &p, false).unwrap();

        let pack = dir.join("my.z16");
        let (_, missing) = bm.export_pack_to_path(&a, &pack, "Cool Pack", "me", "test").unwrap();
        assert_eq!(missing, 0);
        let m = BankManager::read_pack_manifest(&pack).unwrap();
        assert_eq!((m.name.as_str(), m.author.as_str(), m.preset_count, m.sample_count), ("Cool Pack", "me", 1, 1));
        assert_eq!(m.categories, vec!["Ethnic".to_string()]);

        // the source sample disappears: the pack must be self-contained
        fs::remove_file(&wav).unwrap();
        let (info, added) = bm.import_pack_from_path(&pack, Some("Renamed")).unwrap();
        assert_eq!((info.name.as_str(), added), ("Renamed", 1));
        let b = bm.read_bank_by_id(&info.id).unwrap();
        let zp = &b.presets[0].zones[0].sample_path;
        assert!(bm.banks_dir.join(zp).is_file(), "sample not copied: {}", zp);
        assert!(bm.categories.iter().any(|c| c == "Ethnic"));

        let (info2, _) = bm.import_pack_from_path(&pack, Some("renamed")).unwrap();
        assert_eq!(info2.name, "renamed (2)");
        let (info3, _) = bm.import_pack_from_path(&pack, None).unwrap();
        assert_eq!(info3.name, "Cool Pack");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn archive_paths_cannot_escape() {
        assert_eq!(safe_archive_path("bank_samples/a.wav"), Some(PathBuf::from("bank_samples").join("a.wav")));
        assert_eq!(safe_archive_path("/abs/a.wav"), Some(PathBuf::from("abs").join("a.wav")));
        assert_eq!(safe_archive_path("../evil.wav"), None);
        assert_eq!(safe_archive_path("a/../../evil"), None);
        assert_eq!(safe_archive_path("C:/Windows/x"), None);
    }
}

#[cfg(test)]
mod compact_list_tests {
    use super::CompactPresetEntry;

    #[test]
    fn entry_maps_index_to_bank_select_and_pc() {
        // third preset of the bank (index 2) -> no 3, PC 3 (MIDI value 2)
        let e = CompactPresetEntry::new(2, "Far Away", "Pad");
        assert_eq!((e.no, e.msb, e.lsb, e.bank, e.program), (3, 0, 0, 0, 3));
        let e = CompactPresetEntry::new(127, "X", "");
        assert_eq!((e.no, e.bank, e.program), (128, 0, 128));
        let e = CompactPresetEntry::new(133, "X", "");
        assert_eq!((e.no, e.msb, e.lsb, e.bank, e.program, e.category.as_str()), (134, 1, 0, 1, 6, "User"));
        let j = serde_json::to_string(&CompactPresetEntry::new(2, "Far Away", "Pad")).unwrap();
        assert_eq!(j, r#"{"category":"Pad","no":3,"name":"Far Away","msb":0,"lsb":0,"bank":0,"program":3}"#);
    }
}

#[cfg(test)]
mod fx_layout_tests {
    use super::*;

    /// A bank saved when FX1 was Chorus/Delay and FX2 Reverb keeps its sound when loaded:
    /// sends and the cords aimed at them change place, and the bank is marked as migrated.
    #[test]
    fn old_bank_sends_follow_their_effect() {
        let mut prog = ChannelProgram::default();
        prog.fx.master_fx1_send = 0.10; // old FX1 = chorus/delay
        prog.fx.master_fx2_send = 0.40; // old FX2 = reverb
        prog.mod_matrix[0] = ModMatrixSlot { source: ModSource::MidiK, amount: 0.8, dest: ModDest::AuxASend };
        prog.mod_matrix[1] = ModMatrixSlot { source: ModSource::MidiL, amount: 1.0, dest: ModDest::AuxBSendScale };
        let json = serde_json::json!({ "id": "x", "name": "x", "presets": [prog] }).to_string();
        let mut bank: PresetBank = serde_json::from_str(&json).unwrap();
        assert_eq!(bank.fx_layout, 0);
        migrate_bank_fx_layout(&mut bank);
        let p = &bank.presets[0];
        assert_eq!(bank.fx_layout, FX_LAYOUT);
        assert_eq!((p.fx.master_fx1_send, p.fx.master_fx2_send), (0.40, 0.10));
        assert_eq!(p.mod_matrix[0].dest, ModDest::AuxBSend);
        assert_eq!(p.mod_matrix[1].dest, ModDest::AuxASendScale);
        // a second load does not swap back
        migrate_bank_fx_layout(&mut bank);
        assert_eq!(bank.presets[0].fx.master_fx1_send, 0.40);
    }

    /// Old Multi-Setups name the Chorus/Delay "aux_a_*" and the Reverb "aux_b_*".
    #[test]
    fn old_bus_config_names_map_to_their_effect() {
        let mut v = serde_json::to_value(BusMatrixConfig::default()).unwrap();
        let o = v.as_object_mut().unwrap();
        for k in ["dly_return_bus", "dly_level", "dly_time_ms", "dly_feedback", "dly_chorus_depth",
                  "rev_return_bus", "rev_level", "rev_size", "rev_damp"] {
            o.remove(k);
        }
        o.insert("aux_a_time_ms".into(), 500.0.into());
        o.insert("aux_a_level".into(), 0.5.into());
        o.insert("aux_a_return_bus".into(), 2.into());
        o.insert("aux_a_feedback".into(), 0.2.into());
        o.insert("aux_a_chorus_depth".into(), 0.1.into());
        o.insert("aux_b_size".into(), 0.9.into());
        o.insert("aux_b_level".into(), 0.6.into());
        o.insert("aux_b_return_bus".into(), 3.into());
        o.insert("aux_b_damp".into(), 0.3.into());
        let c: BusMatrixConfig = serde_json::from_value(v).unwrap();
        assert_eq!((c.dly_time_ms, c.dly_level, c.dly_return_bus), (500.0, 0.5, 2));
        assert_eq!((c.rev_size, c.rev_level, c.rev_return_bus), (0.9, 0.6, 3));
    }
}
