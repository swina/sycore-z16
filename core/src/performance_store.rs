//! Saved performances: `performances/<name>.json` in the app's folder, shared by the app and the
//! plugin instances. Each holds all that is needed to play it again: the 16 parts with their sounds
//! and mix, tempo and buses, the pads with their sequences, the Drum Machine and the keyboard split.

use crate::bank_manager::{BankManager, MultiSetup};
use crate::drum_machine::DrumConfig;
use crate::keyboard_split::KeyboardSplit;
use crate::shared_file::write_atomic;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;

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

fn path(app_dir: &Path, name: &str) -> Result<PathBuf, String> {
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
