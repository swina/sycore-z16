//! What a new installation starts with: the factory pack as a bank, and the Z16 Synth Kit on the
//! drum part, so the Drum Machine sounds at once. Nothing here is a recording: the presets are pure
//! synthesis and the kit is rendered by `drum_kit`.

use crate::audio_engine::EngineCore;
use crate::bank_manager::BankManager;
use crate::drum_kit;
use crate::drum_machine::{DM_DEFAULT_PART, DM_TRACK_NOTES};
use crate::session;
use std::path::Path;

const PACK: &[u8] = include_bytes!("../../packs/Z-16_Factory_2026.z16");

/// The banks of the app whose folder is `app_dir`. The first time (no `banks` folder yet) the
/// factory pack is installed and selected; a user who deletes it later doesn't get it back.
pub fn open_banks(app_dir: &Path) -> BankManager {
    let data_dir = session::load_configured_data_dir(app_dir);
    let _ = std::fs::create_dir_all(&data_dir);
    // `create_dir` succeeds for one process only, also when a DAW opens several instances at once
    let first = std::fs::create_dir(data_dir.join("banks")).is_ok();
    let mut bank = BankManager::new(data_dir);
    if first {
        if let Err(e) = install_pack(&mut bank) {
            eprintln!("Factory pack not installed: {e}");
        }
    }
    bank
}

fn install_pack(bank: &mut BankManager) -> Result<(), String> {
    let file = bank.base_dir.join("factory_pack.tmp");
    std::fs::write(&file, PACK).map_err(|e| e.to_string())?;
    let result = bank.import_pack_from_path(&file, None);
    let _ = std::fs::remove_file(&file);
    bank.set_active_bank(&result?.0.id);
    Ok(())
}

/// Puts the Z16 Synth Kit on the default drum part. For parts nothing was restored on.
pub fn load_default_kit(core: &EngineCore, app_dir: &Path) {
    match drum_kit::build_synth_kit(&drum_kit::synth_kit_dir(app_dir), &DM_TRACK_NOTES) {
        Ok(zones) => {
            let kit = drum_kit::drum_program(drum_kit::SYNTH_KIT_NAME, zones);
            session::apply_channel_program(core, DM_DEFAULT_PART as usize, kit);
        }
        Err(e) => eprintln!("Default drum kit not loaded: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pack_is_installed_once_and_has_no_samples() {
        let dir = std::env::temp_dir().join("sycore_factory_test");
        let _ = std::fs::remove_dir_all(&dir);
        let bank = open_banks(&dir);
        let id = bank.active_bank_id.clone();
        let presets = bank.list_presets();
        assert!(presets.len() > 40, "{} presets", presets.len());
        for i in 0..presets.len() {
            let p = bank.load_preset_by_index(i).unwrap();
            assert!(p.zones.is_empty() && !p.synth.use_samples, "{} uses samples", p.name);
        }
        drop(bank);

        let mut again = open_banks(&dir);
        assert_eq!((again.list_banks().len(), &again.active_bank_id), (2, &id));
        again.delete_bank(&id).unwrap();
        assert_eq!(open_banks(&dir).list_banks().len(), 1, "a deleted pack came back");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
