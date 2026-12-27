//! What a new installation starts with: the factory pack as a bank, and the Z16 Synth Kit on the
//! drum part, so the Drum Machine sounds at once, and a demo performance. Nothing here is a recording: the presets are pure
//! synthesis and the kit is rendered by `drum_kit`.

use crate::audio_engine::EngineCore;
use crate::bank_manager::BankManager;
use crate::drum_kit::{self, Kit};
use crate::drum_machine::{DM_DEFAULT_PART, DM_TRACK_NOTES};
use crate::performance_store;
use crate::sequencer::SeqPattern;
use crate::session;
use crate::shared_file::write_atomic;
use crate::zip_reader::ZipArchive;
use serde::{Deserialize, Serialize};
use std::path::Path;

const PACK: &[u8] = include_bytes!("../../packs/Z-16_Factory_2026.z16");

/// The demo performances (`examples/more_demos.rs --pack`): one JSON file each, as the app saves them
pub(crate) const DEMOS: &[u8] = include_bytes!("../../packs/Demo_Performances.zip");
/// The one that is on at the first start
pub const DEMO_NAME: &str = "Berlin Night Train";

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
    match drum_kit::build_kit(Kit::Synth, app_dir, &DM_TRACK_NOTES) {
        Ok(kit) => {
            session::apply_channel_program(core, DM_DEFAULT_PART as usize, kit);
        }
        Err(e) => eprintln!("Default drum kit not loaded: {e}"),
    }
}

/// Puts the demos among the saved performances, the first time (no `performances` folder yet): true
/// if it did. Like the factory pack, once deleted they don't come back.
pub fn install_demo(app_dir: &Path) -> bool {
    let _ = std::fs::create_dir_all(app_dir);
    if std::fs::create_dir(performance_store::dir(app_dir)).is_err() {
        return false;
    }
    write_demos(app_dir).inspect_err(|e| eprintln!("Demo performance not installed: {e}")).is_ok()
}

fn write_demos(app_dir: &Path) -> Result<(), String> {
    // in the packs the kit's paths start from the app's folder. As text: read as performances they
    // would take most of a first start
    let here = serde_json::to_string(&app_dir.to_string_lossy()).map_err(|e| e.to_string())?;
    let here = format!("\"sample_path\":\"{}/kits/", here.trim_matches('"'));
    let pack = ZipArchive::from_bytes(DEMOS.to_vec())?;
    let mut ready: Vec<Kit> = Vec::new();
    for entry in &pack.entries {
        let name = entry.name.trim_end_matches(".json");
        let json = String::from_utf8(pack.read(entry)?).map_err(|e| e.to_string())?;
        for kit in kits_in(&json) {
            if !ready.contains(&kit) {
                drum_kit::build_kit(kit, app_dir, &DM_TRACK_NOTES)?;
                ready.push(kit);
            }
        }
        write_atomic(&performance_store::path(app_dir, name)?, json.replace("\"sample_path\":\"kits/", &here)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The drum kits whose files a packed performance plays.
fn kits_in(json: &str) -> impl Iterator<Item = Kit> + '_ {
    Kit::ALL.into_iter().filter(move |k| json.contains(&format!("\"kits/{}/", k.name())))
}

/// A sequence that comes with the installation.
#[derive(Debug, Clone, Serialize)]
pub struct FactorySeq {
    pub id: String,
    pub name: String,
    /// Of the sound it was made for
    pub category: String,
    pub style: String,
    pub performance: String,
    pub sound: String,
    pub bpm: f32,
    pub sequence: SeqPattern,
}

/// The factory sequences: those of the demos, read from the pack inside the program. So they are
/// there also if the demos were changed or deleted, and nothing the user made gets among them.
pub fn sequences() -> Result<Vec<FactorySeq>, String> {
    #[derive(Deserialize)]
    struct File {
        multi: Multi,
    }
    #[derive(Deserialize)]
    struct Multi {
        bpm: f32,
    }
    let pack = ZipArchive::from_bytes(DEMOS.to_vec())?;
    let mut out = Vec::new();
    for entry in &pack.entries {
        let performance = entry.name.trim_end_matches(".json");
        let json = String::from_utf8(pack.read(entry)?).map_err(|e| e.to_string())?;
        let bpm = serde_json::from_str::<File>(&json).map_err(|e| e.to_string())?.multi.bpm;
        for (i, s) in performance_store::sequences_in(&json, performance).unwrap_or_default().into_iter().enumerate() {
            let mut sequence = s.seq.sequence;
            sequence.steps.truncate(sequence.length as usize); // the others are empty
            out.push(FactorySeq {
                id: format!("factory:{performance}:{i}"),
                name: s.seq.name,
                category: s.category,
                style: s.style,
                performance: s.performance,
                sound: s.sound,
                bpm,
                sequence,
            });
        }
    }
    Ok(out)
}

/// Starts the app with the demo on, stopped: only for an installation without a session.
/// The plugin doesn't: its sequences would play along with the DAW's project.
pub fn load_demo(core: &EngineCore, app_dir: &Path, bank: &BankManager) -> Result<(), String> {
    let file = performance_store::load(app_dir, DEMO_NAME, bank)?;
    // the app reads the Drum Machine from its file, now and at the next start
    let drum = app_dir.join(session::DRUM_FILE);
    if !drum.exists() {
        let json = serde_json::to_string(&file.drum).map_err(|e| e.to_string())?;
        write_atomic(&drum, json).map_err(|e| e.to_string())?;
    }
    session::load_performance_multi(core, DEMO_NAME, file.multi);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_is_installed_once_and_plays_on_any_computer() {
        let dir = std::env::temp_dir().join("sycore_demo_test");
        let _ = std::fs::remove_dir_all(&dir);
        let pack = ZipArchive::from_bytes(DEMOS.to_vec()).unwrap();
        let demos: Vec<(String, String)> = pack.entries.iter().map(|e| (e.name.trim_end_matches(".json").to_string(), String::from_utf8(pack.read(e).unwrap()).unwrap())).collect();
        assert!(demos.iter().all(|(_, d)| !d.contains(":\\\\") && !d.contains("Users")), "a path of the author's computer");
        assert!(install_demo(&dir));
        let bank = open_banks(&dir);
        let file = performance_store::load(&dir, DEMO_NAME, &bank).unwrap();
        // the others have the presets of the played part and all the stages, each with something to play
        for (name, _) in demos.iter().filter(|(n, _)| n != DEMO_NAME) {
            let demo = performance_store::load(&dir, name, &bank).unwrap();
            let perf = demo.multi.performance.unwrap();
            assert_eq!(&perf.name, name);
            assert!(!perf.info.category.is_empty() && !perf.info.description.is_empty() && !perf.info.key.is_empty());
            let voices: Vec<u32> = perf.pads.iter().flatten().flat_map(|p| p.presets.iter().flatten()).map(|p| p.id).collect();
            assert_eq!(voices, demo.multi.perf_presets.iter().map(|p| p.id).collect::<Vec<_>>());
            assert_eq!(voices.len(), 6);
            for stage in &perf.stages {
                let stage = stage.as_ref().expect("a stage is empty");
                assert!(stage.pads.iter().flatten().any(|s| s.on && s.part != 0));
                for (pad, s) in perf.pads.iter().zip(&stage.pads) {
                    let (Some(pad), Some(s)) = (pad, s) else { continue };
                    let there = s.slot.is_none_or(|k| pad.part == crate::performance::PERF_DRUMS || pad.seqs[k as usize].is_some() || pad.presets[k as usize].is_some());
                    assert!(pad.part == s.part && there && (!s.on || s.slot.is_some()));
                }
            }
            assert!(demo.multi.channels[DM_DEFAULT_PART as usize].program.zones.iter().all(|z| z.sample.is_some()));
        }
        let kit = &file.multi.channels[DM_DEFAULT_PART as usize].program;
        assert!(!kit.zones.is_empty() && kit.zones.iter().all(|z| z.sample.is_some()), "the kit is silent");
        for c in &file.multi.channels {
            assert!(c.program.zones.iter().all(|z| Path::new(&z.sample_path).starts_with(&dir)));
        }

        let core = EngineCore::new(bank.build_initial_channels(), true);
        load_demo(&core, &dir, &bank).unwrap();
        let now = session::current_setup(&core, "now");
        let perf = now.performance.expect("no performance");
        assert_eq!((perf.name.as_str(), perf.enabled, now.bpm), (DEMO_NAME, true, file.multi.bpm));
        assert!(dir.join(session::DRUM_FILE).is_file());

        let seqs = performance_store::sequences(&dir);
        assert_eq!(seqs.len(), 18 + (demos.len() - 1) * 24);
        let berlin: Vec<_> = seqs.iter().filter(|s| s.performance == DEMO_NAME).collect();
        assert_eq!((berlin.len(), berlin[6].part, berlin[6].sound.as_str(), berlin[6].seq.name.as_str()), (18, 1, "Engine Room Bass", "Night Engine"));
        std::fs::write(performance_store::dir(&dir).join("Broken.json"), "{").unwrap();
        assert_eq!(performance_store::sequences(&dir).len(), 18 + (demos.len() - 1) * 24);
        performance_store::delete(&dir, "Broken").unwrap();

        performance_store::delete(&dir, DEMO_NAME).unwrap();
        assert!(!install_demo(&dir), "a deleted demo came back");
        assert_eq!(performance_store::list(&dir).len(), demos.len() - 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_kits_of_a_demo_are_found() {
        let of = |s: &str| kits_in(s).collect::<Vec<_>>();
        assert_eq!(of(r#"{"sample_path":"kits/Z16 Studio Kit/01_Kick.wav"},{"sample_path":"kits/Z16 Synth Kit/02_Snare.wav"}"#), [Kit::Synth, Kit::Studio]);
        assert!(of(r#"{"name":"Z16 Studio Kit"}"#).is_empty());
        let pack = ZipArchive::from_bytes(DEMOS.to_vec()).unwrap();
        assert!(pack.entries.iter().all(|e| of(&String::from_utf8(pack.read(e).unwrap()).unwrap()).len() == 1));
    }

    #[test]
    fn the_factory_sequences_are_those_of_the_demos() {
        let all = sequences().unwrap();
        assert_eq!(all.len(), 450);
        let ids: std::collections::HashSet<_> = all.iter().map(|s| &s.id).collect();
        assert_eq!(ids.len(), all.len());
        assert!(all.iter().all(|s| !s.name.is_empty() && !s.category.is_empty() && !s.style.is_empty() && s.bpm > 30.0));
        assert!(all.iter().all(|s| s.sequence.steps.len() == s.sequence.length as usize && s.sequence.steps.iter().any(|x| x.active)));
        assert!(serde_json::to_string(&all).unwrap().len() < 3_000_000);
    }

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
