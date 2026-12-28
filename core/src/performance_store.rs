//! Saved performances: `performances/<name>.json` in the app's folder, shared by the app and the
//! plugin instances. Each holds all that is needed to play it again: the 16 parts with their sounds
//! and mix, tempo and buses, the pads with their sequences, the Drum Machine and the keyboard split.

use crate::bank_manager::{BankManager, MultiSetup};
use crate::drum_machine::DrumConfig;
use crate::keyboard_split::KeyboardSplit;
use crate::performance::{PerfConfig, PerfInfo, PerfSeq};
use crate::shared_file::write_atomic;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub(crate) const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerformanceFile {
    pub version: u32,
    /// Its `performance` has the pads
    pub multi: MultiSetup,
    pub split: KeyboardSplit,
    pub drum: DrumConfig,
}

pub(crate) fn dir(app_dir: &Path) -> PathBuf {
    app_dir.join("performances")
}

/// The name as a file can have it.
pub fn clean_name(name: &str) -> Result<String, String> {
    let clean: String = name.chars().filter(|c| !"\\/:*?\"<>|".contains(*c) && !c.is_control()).collect();
    let clean = clean.trim().trim_end_matches('.').trim_end();
    if clean.is_empty() { Err("Name the performance".to_string()) } else { Ok(clean.to_string()) }
}

pub(crate) fn path(app_dir: &Path, name: &str) -> Result<PathBuf, String> {
    Ok(dir(app_dir).join(format!("{}.json", clean_name(name)?)))
}

pub fn list(app_dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir(app_dir))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

pub fn save(app_dir: &Path, name: &str, multi: MultiSetup, split: KeyboardSplit, drum: DrumConfig) -> Result<(), String> {
    let path = path(app_dir, name)?;
    std::fs::create_dir_all(dir(app_dir)).map_err(|e| e.to_string())?;
    let file = PerformanceFile { version: VERSION, multi, split, drum };
    let json = serde_json::to_string(&file).map_err(|e| e.to_string())?;
    write_atomic(&path, json).map_err(|e| format!("Failed to save the performance: {e}"))
}

/// A row of the list.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub name: String,
    /// `None`: the file can't be read
    pub bpm: Option<f32>,
    #[serde(flatten)]
    pub info: PerfInfo,
}

pub fn summaries(app_dir: &Path) -> Vec<Summary> {
    #[derive(Deserialize)]
    struct File {
        multi: Multi,
    }
    #[derive(Deserialize)]
    struct Multi {
        bpm: f32,
        performance: Option<Perf>,
    }
    #[derive(Deserialize)]
    struct Perf {
        #[serde(default)]
        info: PerfInfo,
    }
    list(app_dir)
        .into_iter()
        .map(|name| {
            let text = path(app_dir, &name).ok().and_then(|p| std::fs::read_to_string(p).ok());
            let multi = text.and_then(|t| serde_json::from_str::<File>(&t).ok()).map(|f| f.multi);
            Summary { name, bpm: multi.as_ref().map(|m| m.bpm), info: multi.and_then(|m| m.performance).map(|p| p.info).unwrap_or_default() }
        })
        .collect()
}

/// A sequence on a pad of a saved performance.
#[derive(Debug, Clone, Serialize)]
pub struct SavedSeq {
    pub performance: String,
    /// The part it was made for, and its sound
    pub part: u8,
    pub sound: String,
    /// Categories of the sound and of the performance
    pub category: String,
    pub style: String,
    #[serde(flatten)]
    pub seq: PerfSeq,
}

/// The sequences of every saved performance, to use them on any pad. A file that can't be read is
/// skipped: `load` says what is wrong with it.
pub fn sequences(app_dir: &Path) -> Vec<SavedSeq> {
    let mut out = Vec::new();
    for performance in list(app_dir) {
        let text = path(app_dir, &performance).and_then(|p| std::fs::read_to_string(p).map_err(|e| e.to_string()));
        out.extend(text.map(|t| sequences_in(&t, &performance).unwrap_or_default()).unwrap_or_default());
    }
    out
}

/// The sequences in the JSON of a performance; `None`: it can't be read.
pub(crate) fn sequences_in(json: &str, performance: &str) -> Option<Vec<SavedSeq>> {
    // only what is needed of the file: no zones, no Drum Machine
    #[derive(Deserialize)]
    struct File {
        multi: Multi,
    }
    #[derive(Deserialize)]
    struct Multi {
        channels: Vec<Channel>,
        performance: Option<PerfConfig>,
    }
    #[derive(Deserialize)]
    struct Channel {
        program: Program,
    }
    #[derive(Deserialize)]
    struct Program {
        name: String,
        #[serde(default)]
        category: String,
    }
    let file: File = serde_json::from_str(json).ok()?;
    let perf = file.multi.performance?;
    let mut out = Vec::new();
    for pad in perf.pads.into_iter().flatten() {
        let (sound, category) = file.multi.channels.get(pad.part as usize).map(|c| (c.program.name.clone(), c.program.category.clone())).unwrap_or_default();
        out.extend(pad.seqs.into_iter().flatten().map(|seq| SavedSeq {
            performance: performance.to_string(),
            part: pad.part,
            sound: sound.clone(),
            category: category.clone(),
            style: perf.info.category.clone(),
            seq,
        }));
    }
    Some(out)
}

/// Reads a performance and its samples from the disk.
pub fn load(app_dir: &Path, name: &str, bank: &BankManager) -> Result<PerformanceFile, String> {
    let text = std::fs::read_to_string(path(app_dir, name)?).map_err(|e| format!("Failed to read the performance: {e}"))?;
    let mut file: PerformanceFile = serde_json::from_str(&text).map_err(|e| format!("Not a performance: {e}"))?;
    file.multi = bank.hydrate_multi_setup(file.multi, &bank.base_dir);
    Ok(file)
}

pub fn delete(app_dir: &Path, name: &str) -> Result<(), String> {
    std::fs::remove_file(path(app_dir, name)?).map_err(|e| format!("Failed to delete: {e}"))
}
