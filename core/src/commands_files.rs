//! The part of [`crate::commands`] that writes the banks, opens file dialogs or imports files.

use crate::performance_store;
use crate::audio_engine::AudioCommand;
use crate::bank_manager::BankManager;
use crate::commands::{arg, channel, ok};
use crate::drum_machine::{self, DrumConfig};
use crate::host::HostInstance;
use crate::session::{self, ChannelSnapshot};
use crate::shared_file::write_atomic;
use crate::voice_engine::{self, ChannelProgram, KeyZone, NUM_CHANNELS};
use crate::{drum_kit, drum_library, e4b_importer, lock_unpoisoned, seq_library, sf2_importer};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// What a file dialog shows.
#[derive(Default)]
pub struct FileQuery {
    pub filter: String,
    pub extensions: &'static [&'static str],
    pub dir: Option<PathBuf>,
    pub name: Option<String>,
}

/// What the commands need from the window that calls them. Dialogs block until they are closed.
pub trait UiHost {
    fn pick_files(&self, q: FileQuery, many: bool) -> Vec<PathBuf>;
    fn pick_folder(&self, dir: Option<PathBuf>) -> Option<PathBuf>;
    fn save_file(&self, q: FileQuery) -> Option<PathBuf>;
    /// Progress of an import: `{ done, total, name }`
    fn progress(&self, p: Value);
}

const JSON: &[&str] = &["json"];

/// Commands that wait for a dialog or run long: the window runs them beside the others.
pub fn is_slow(cmd: &str) -> bool {
    cmd.ends_with("_dialog")
        || matches!(
            cmd,
            "perf_take_export" | "perf_take_import" | "drum_load_sample" | "drum_import_midi" | "drum_synth_kit" | "sf2_pick_files" | "sf2_import_files"
                | "seq_session_export" | "seq_session_import" | "seq_export_midi" | "seq_factory" | "performance_sequences"
                | "drum_patterns_export" | "drum_patterns_import" | "drum_patterns_midi" | "drum_patterns_factory" | "drum_patterns_saved"
                | "e4b_merge_to_bank" | "bank_pack_import"
        )
}

fn query(filter: &str, extensions: &'static [&'static str]) -> FileQuery {
    FileQuery { filter: filter.into(), extensions, ..Default::default() }
}

/// A name chosen by the user as a file name.
fn file_name(name: &str) -> String {
    name.trim().chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect()
}

fn drum_preset_path(inst: &HostInstance, name: &str) -> Result<PathBuf, String> {
    let clean: String = name.trim().chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
    if clean.is_empty() {
        return Err("Name the preset".to_string());
    }
    Ok(inst.app_dir.join("drum_presets").join(format!("{clean}.json")))
}

/// Applies the name / category chosen in the SAVE dialog to the channel's program (blank values
/// keep the current ones) and returns a copy of it to save.
pub(crate) fn rename_program(inst: &HostInstance, c: usize, a: &Value) -> Result<ChannelProgram, String> {
    let (name, category): (String, Option<String>) = (arg(a, "presetName")?, arg(a, "category")?);
    let mut chs = lock_unpoisoned(&inst.core.shadow_channels);
    let was = chs[c].program.name.clone();
    let armed = chs[c].mix.seq_enabled;
    let p = &mut chs[c].program;
    p.seq_armed = armed;
    p.seq_inherited = false;
    if !name.trim().is_empty() {
        p.name = name.trim().to_string();
    }
    if let Some(cat) = category.filter(|c| !c.trim().is_empty()) {
        p.category = cat.trim().to_string();
    }
    let p = p.clone();
    drop(chs);
    session::keep_on_pad(&inst.core, c, &was);
    Ok(p)
}

/// Runs one command; `None`: not one of these.
pub(crate) fn dispatch(inst: &HostInstance, ui: &dyn UiHost, cmd: &str, a: &Value) -> Option<Result<Value, String>> {
    match run(inst, ui, cmd, a) {
        Ok(Some(v)) => Some(Ok(v)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

fn run(inst: &HostInstance, ui: &dyn UiHost, cmd: &str, a: &Value) -> Result<Option<Value>, String> {
    let core = &*inst.core;
    let bank = || lock_unpoisoned(&inst.bank);
    let rack = || ok(session::snapshot_rack_parts(core, &inst.bank, &inst.app_dir));
    let snapshot = |c: usize| {
        let chs = lock_unpoisoned(&core.shadow_channels);
        ok(ChannelSnapshot { index: c, program: chs[c].program.clone(), mix: chs[c].mix })
    };
    // changes a part's zones and sends the program to the engine
    let edit_zones = |c: usize, f: &mut dyn FnMut(&mut ChannelProgram) -> Result<(), String>| {
        let program = {
            let p = &mut lock_unpoisoned(&core.shadow_channels)[c].program;
            f(p)?;
            p.clone()
        };
        core.send(AudioCommand::SetChannelProgram { channel: c, program: Arc::new(program) });
        snapshot(c)
    };
    // a cancelled dialog answers null
    let pick = |q: FileQuery| ui.pick_files(q, false).into_iter().next();
    macro_rules! picked {
        ($e:expr) => {
            match $e {
                Some(v) => v,
                None => return Ok(Some(Value::Null)),
            }
        };
    }
    let save_text = |q: FileQuery, text: String| -> Result<Value, String> {
        let Some(path) = ui.save_file(q) else { return Ok(Value::Null) };
        std::fs::write(&path, text).map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
        ok(path)
    };
    let pretty = |v: &Value| serde_json::to_string_pretty(v).map_err(|e| e.to_string());

    let v = match cmd {
        // ---- banks
        "bank_create" => {
            bank().create_bank(&arg::<String>(a, "name")?)?;
            rack()?
        }
        "bank_delete" => {
            bank().delete_bank(&arg::<String>(a, "bankId")?)?;
            rack()?
        }
        "bank_save_channel_preset" => {
            let c = channel(a)?;
            let (id, collect): (String, bool) = (arg(a, "bankId")?, arg(a, "collectSamples")?);
            let p = rename_program(inst, c, a)?;
            bank().save_preset_to_bank(&id, &p, collect)?;
            lock_unpoisoned(&core.filter_origin)[c] = p.filter;
            rack()?
        }
        "bank_remove_preset" => {
            bank().remove_preset_from_bank(&arg::<String>(a, "bankId")?, arg(a, "presetIndex")?)?;
            rack()?
        }
        "bank_rename_preset" => {
            let (id, name, chs): (String, String, Vec<usize>) = (arg(a, "bankId")?, arg(a, "name")?, arg(a, "channels")?);
            session::rename_bank_preset(core, &inst.bank, &id, arg(a, "presetIndex")?, &name, &chs)?;
            rack()?
        }
        "bank_toggle_favorite" => {
            bank().toggle_favorite(&arg::<String>(a, "bankId")?, arg(a, "presetIndex")?)?;
            rack()?
        }
        "bank_assign_category" => {
            let (id, idx, cat): (String, Vec<usize>, String) = (arg(a, "bankId")?, arg(a, "presetIndices")?, arg(a, "category")?);
            bank().assign_category_to_presets(&id, &idx, &cat)?;
            rack()?
        }
        "bank_transfer_presets" => {
            let (src, idx, dst): (String, Vec<usize>, String) = (arg(a, "srcBankId")?, arg(a, "presetIndices")?, arg(a, "dstBankId")?);
            bank().transfer_presets(&src, &idx, &dst, arg(a, "copy")?)?;
            rack()?
        }
        "bank_category_add" => {
            bank().add_category(&arg::<String>(a, "name")?)?;
            rack()?
        }
        "bank_category_rename" => {
            bank().rename_category(&arg::<String>(a, "oldName")?, &arg::<String>(a, "newName")?)?;
            rack()?
        }
        "bank_category_delete" => {
            bank().delete_category(&arg::<String>(a, "name")?)?;
            rack()?
        }
        "bank_export_dialog" | "bank_export_compact_dialog" => {
            let id: String = arg(a, "bankId")?;
            let compact = cmd == "bank_export_compact_dialog";
            let base = id.replace(' ', "_");
            let dir = Some(bank().banks_dir.clone());
            let q = if compact {
                FileQuery { dir, name: Some(format!("{base}_list.json")), ..query("Compact Preset List (.json)", JSON) }
            } else {
                FileQuery { dir, name: Some(format!("{base}.x3bank.json")), ..query("SY.CORE Z-16 Preset Bank (.x3bank.json)", JSON) }
            };
            let path = picked!(ui.save_file(q));
            ok(if compact {
                bank().export_bank_compact_to_path(&id, &path)?
            } else {
                bank().export_bank_to_path(&id, &path, arg(a, "collectSamples")?)?
            })?
        }
        "bank_import_dialog" => {
            let dir = Some(bank().banks_dir.clone());
            let path = picked!(pick(FileQuery { dir, ..query("SY.CORE Z-16 Bank or Preset (.json)", JSON) }));
            let into: Option<String> = arg(a, "mergeIntoBankId")?;
            bank().import_bank_from_path(&path, into.as_deref(), arg(a, "collectSamples")?)?;
            rack()?
        }
        "bank_pack_export_dialog" => {
            let (id, name, author, text): (String, String, String, String) =
                (arg(a, "bankId")?, arg(a, "name")?, arg(a, "author")?, arg(a, "description")?);
            let base = if name.trim().is_empty() { &id } else { name.trim() };
            let base: String = base.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
            let q = FileQuery { name: Some(format!("{base}.z16")), ..query("SY.CORE Z-16 Sound Pack (.z16)", &["z16"]) };
            let mut path = picked!(ui.save_file(q));
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("z16")) {
                path.set_extension("z16");
            }
            let (path, missing) = bank().export_pack_to_path(&id, &path, &name, &author, &text)?;
            json!({ "path": path, "missing_samples": missing })
        }
        "bank_pack_pick_dialog" => {
            let path = picked!(pick(query("SY.CORE Z-16 Sound Pack (.z16, .zip)", &["z16", "zip"])));
            let manifest = BankManager::read_pack_manifest(&path)?;
            let names: Vec<String> = bank().list_banks().into_iter().map(|b| b.name).collect();
            json!({ "path": path, "manifest": manifest, "existing_names": names })
        }
        "bank_pack_import" => {
            let (path, name): (PathBuf, Option<String>) = (arg(a, "path")?, arg(a, "bankName")?);
            bank().import_pack_from_path(&path, name.as_deref())?;
            rack()?
        }
        "bank_set_data_dir_dialog" | "bank_reset_data_dir" => {
            return Err("The banks folder is shared with the standalone app: change it there".to_string());
        }

        // ---- presets and multis as files
        "preset_load_json_dialog" => {
            let c = channel(a)?;
            let path = picked!(pick(query("SY.CORE Z-16 Preset", JSON)));
            let p = bank().load_preset_from_path(&path)?;
            session::apply_loaded_preset(core, c, p);
            snapshot(c)?
        }
        "preset_save_channel_dialog" => {
            let c = channel(a)?;
            let p = rename_program(inst, c, a)?;
            let dir = Some(bank().presets_dir.clone());
            let name = Some(format!("{}.json", file_name(&p.name).replace(' ', "_")));
            let path = picked!(ui.save_file(FileQuery { dir, name, ..query("SY.CORE Z-16 Channel Preset", JSON) }));
            let saved = bank().save_channel_preset(&path, &p, arg(a, "collectSamples")?)?;
            lock_unpoisoned(&core.filter_origin)[c] = p.filter;
            ok(saved)?
        }
        "multi_save_dialog" => {
            let name: String = arg(a, "multiName")?;
            let name = if name.trim().is_empty() { "SYCORE_Z16_Multi" } else { name.trim() };
            let dir = Some(bank().multis_dir.clone());
            let file = Some(format!("{}.json", file_name(name).replace(' ', "_")));
            let path = picked!(ui.save_file(FileQuery { dir, name: file, ..query("SY.CORE Z-16 Multi-Setup", JSON) }));
            let m = session::current_setup(core, name);
            let chs = lock_unpoisoned(&core.shadow_channels).clone();
            let (ccs, values) = (std::array::from_fn(|i| m.macros[i].cc), std::array::from_fn(|i| m.macros[i].value));
            ok(bank().save_multi_setup(&path, m.name, m.bpm, &chs, &m.bus_config, &ccs, &values, m.performance, m.perf_presets, m.part_macros, m.takes, arg(a, "collectSamples")?)?)?
        }
        "multi_load_dialog" => {
            let dir = Some(bank().multis_dir.clone());
            let path = picked!(pick(FileQuery { dir, ..query("SY.CORE Z-16 Multi-Setup", JSON) }));
            let setup = bank().load_multi_setup(&path)?;
            session::apply_multi_setup(core, setup);
            rack()?
        }
        "json_save_dialog" => {
            let (name, filter, content): (String, String, String) = (arg(a, "defaultName")?, arg(a, "filterName")?, arg(a, "content")?);
            serde_json::from_str::<Value>(&content).map_err(|e| format!("Invalid JSON to export: {e}"))?;
            save_text(FileQuery { name: Some(name), ..query(&filter, JSON) }, content)?
        }
        "templates_save" => {
            inst.templates.save(arg(a, "templates")?)?;
            Value::Null
        }
        "seq_session_save" => {
            inst.seq_session.save(arg(a, "entries")?)?;
            Value::Null
        }
        "seq_factory" => ok(crate::factory::sequences()?)?,
        "seq_session_export" => {
            let (entries, name): (Vec<Value>, String) = (arg(a, "entries")?, arg(a, "name")?);
            let name = Some(format!("{}.json", seq_library::file_stem(&name)));
            save_text(FileQuery { name, ..query("SY.CORE sequences (.json)", JSON) }, seq_library::to_json(&entries)?)?
        }
        "seq_export_midi" => {
            let (entries, bpm): (Vec<Value>, f32) = (arg(a, "entries")?, arg(a, "bpm")?);
            if let [one] = entries.as_slice() {
                let (name, bytes) = seq_library::to_midi(one, bpm)?;
                let name = Some(format!("{}.mid", seq_library::file_stem(&name)));
                let path = picked!(ui.save_file(FileQuery { name, ..query("MIDI file (.mid)", &["mid"]) }));
                std::fs::write(&path, bytes).map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
                ok(path)?
            } else {
                let dir = picked!(ui.pick_folder(None));
                seq_library::midi_to_folder(&dir, &entries, bpm)?;
                ok(dir)?
            }
        }
        "seq_session_import" => {
            let paths = ui.pick_files(query("Sequences (.mid, .json)", &["mid", "midi", "json"]), true);
            if paths.is_empty() { Value::Null } else { seq_library::read_files(&paths) }
        }
        "drum_patterns_save" => {
            inst.drum_patterns.save(arg(a, "entries")?)?;
            Value::Null
        }
        "drum_patterns_factory" => ok(drum_library::factory_patterns()?)?,
        "drum_patterns_saved" => ok(drum_library::saved_patterns(&inst.app_dir))?,
        "drum_patterns_export" => {
            let (entries, name): (Vec<Value>, String) = (arg(a, "entries")?, arg(a, "name")?);
            let name = Some(format!("{}.json", seq_library::file_stem(&name)));
            save_text(FileQuery { name, ..query("SY.CORE drum patterns (.json)", JSON) }, drum_library::to_json(&entries)?)?
        }
        "drum_patterns_midi" => {
            let (entries, bpm): (Vec<Value>, f32) = (arg(a, "entries")?, arg(a, "bpm")?);
            let notes = drum_notes(inst);
            if let [one] = entries.as_slice() {
                let (name, bytes) = drum_library::to_midi(one, bpm, &notes)?;
                let name = Some(format!("{}.mid", seq_library::file_stem(&name)));
                let path = picked!(ui.save_file(FileQuery { name, ..query("MIDI file (.mid)", &["mid"]) }));
                std::fs::write(&path, bytes).map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
                ok(path)?
            } else {
                let dir = picked!(ui.pick_folder(None));
                drum_library::midi_to_folder(&dir, &entries, bpm, &notes)?;
                ok(dir)?
            }
        }
        "drum_patterns_import" => {
            let paths = ui.pick_files(query("Drum patterns (.mid, .json)", &["mid", "midi", "json"]), true);
            if paths.is_empty() { Value::Null } else { drum_library::read_files(&paths, &drum_notes(inst)) }
        }
        "split_export_dialog" => {
            let cfg = session::live_split(core, *lock_unpoisoned(&inst.split));
            let q = FileQuery { name: Some("Z16_Keyboard_Split.json".into()), ..query("SY.CORE Z-16 Keyboard Split", JSON) };
            save_text(q, pretty(&ok(cfg)?)?)?
        }
        "split_import_dialog" => {
            let path = picked!(pick(query("SY.CORE Z-16 Keyboard Split", JSON)));
            let text = std::fs::read_to_string(&path).map_err(|e| format!("Failed to read: {e}"))?;
            inst.set_split(serde_json::from_str(&text).map_err(|e| format!("Not a keyboard split file: {e}"))?);
            ok(*lock_unpoisoned(&inst.split))?
        }

        // ---- samples and zones
        "channel_update_zone" => {
            let c = channel(a)?;
            let i: usize = arg(a, "zoneIndex")?;
            edit_zones(c, &mut |p| {
                let z = p.zones.get_mut(i).ok_or("Zone index out of range")?;
                z.low_key = arg::<u8>(a, "lowKey")?.min(127);
                z.high_key = arg::<u8>(a, "highKey")?.min(127).max(z.low_key);
                z.root_key = arg::<u8>(a, "rootKey")?.min(127);
                z.low_vel = arg::<u8>(a, "lowVel")?.min(127);
                z.high_vel = arg::<u8>(a, "highVel")?.min(127).max(z.low_vel);
                z.tune_semitones = arg::<i8>(a, "tuneSemitones")?.clamp(-36, 36);
                z.fine_cents = arg::<i8>(a, "fineCents")?.clamp(-100, 100);
                z.volume = arg::<f32>(a, "volume")?.clamp(0.0, 2.0);
                z.pan = arg::<f32>(a, "pan")?.clamp(-1.0, 1.0);
                let last = z.sample_frames.saturating_sub(1);
                z.sample_start = arg::<usize>(a, "sampleStart")?.min(last);
                z.loop_enabled = arg(a, "loopEnabled")?;
                z.loop_end = arg::<usize>(a, "loopEnd")?.min(last);
                z.loop_start = arg::<usize>(a, "loopStart")?.min(z.loop_end.saturating_sub(1));
                Ok(())
            })?
        }
        "zone_waveform" => ok(session::zone_waveform(core, channel(a)?, arg(a, "zoneIndex")?, arg(a, "bins")?))?,
        "channel_remove_zone" => {
            let i: usize = arg(a, "zoneIndex")?;
            edit_zones(channel(a)?, &mut |p| {
                if i < p.zones.len() {
                    p.zones.remove(i);
                }
                if p.zones.is_empty() {
                    p.synth.use_samples = false;
                }
                Ok(())
            })?
        }
        "channel_add_wav_zone_dialog" => {
            let c = channel(a)?;
            let path = picked!(pick(query("Audio Sample", &["wav", "flac"])));
            let sample = voice_engine::load_wav_file(&path)?;
            let root = voice_engine::parse_note_from_filename(&sample.name).unwrap_or(60);
            edit_zones(c, &mut |p| {
                let id = p.zones.iter().map(|z| z.id).max().unwrap_or(0) + 1;
                p.zones.push(KeyZone::from_sample(id, Arc::clone(&sample), 0, 127, root));
                p.synth.use_samples = true;
                Ok(())
            })?
        }
        "channel_load_sfz_dialog" => {
            let c = channel(a)?;
            let path = picked!(pick(query("SFZ Multisample", &["sfz"])));
            session::apply_channel_program(core, c, voice_engine::import_sfz_file(&path)?);
            snapshot(c)?
        }
        "channel_load_wav_folder_dialog" => {
            let c = channel(a)?;
            let path = picked!(ui.pick_folder(None));
            session::apply_channel_program(core, c, voice_engine::import_wav_folder(&path)?);
            snapshot(c)?
        }
        "e4b_open_bank_dialog" | "sf2_open_bank_dialog" => {
            let parsed = if cmd == "e4b_open_bank_dialog" {
                e4b_importer::parse_e4b_bank(&picked!(pick(query("E4B Bank (.e4b)", &["e4b", "e4"]))))?
            } else {
                sf2_importer::parse_sf2_bank(&picked!(pick(query("SoundFont 2 (.sf2)", &["sf2"]))))?
            };
            let summary = ok(&parsed.summary)?;
            *lock_unpoisoned(&inst.loaded_e4b) = Some(parsed);
            summary
        }
        "e4b_load_preset_to_channel" | "e4b_load_bank_to_multi" => {
            let programs = lock_unpoisoned(&inst.loaded_e4b).as_ref().ok_or("No E4B bank currently loaded")?.programs.clone();
            if cmd == "e4b_load_bank_to_multi" {
                for (c, p) in programs.into_iter().take(NUM_CHANNELS).enumerate() {
                    session::apply_channel_program(core, c, p);
                }
                rack()?
            } else {
                let c = channel(a)?;
                let p = programs.into_iter().nth(arg(a, "presetIndex")?).ok_or("E4B preset index out of range")?;
                session::apply_channel_program(core, c, p);
                snapshot(c)?
            }
        }
        "e4b_merge_to_bank" => {
            let (name, mut programs) = {
                let guard = lock_unpoisoned(&inst.loaded_e4b);
                let b = guard.as_ref().ok_or("No E4B bank currently loaded")?;
                (b.summary.bank_name.clone(), b.programs.clone())
            };
            if let Some(idx) = arg::<Option<Vec<usize>>>(a, "presetIndices")?.filter(|v| !v.is_empty()) {
                programs = idx.into_iter().filter_map(|i| programs.get(i).cloned()).collect();
            }
            if programs.is_empty() {
                return Err("No presets selected to merge from E4B".to_string());
            }
            let not_blank = |s: &String| !s.trim().is_empty();
            let mut bm = bank();
            let id = match arg::<Option<String>>(a, "targetBankId")?.filter(not_blank) {
                Some(id) => id,
                None => bm.create_bank(&arg::<Option<String>>(a, "newBankName")?.filter(not_blank).unwrap_or(name))?.id,
            };
            bm.merge_programs_into_bank_with_progress(&id, &programs, arg(a, "collectSamples")?, |done, total, name| {
                ui.progress(json!({ "done": done, "total": total, "name": name }));
            })?;
            drop(bm);
            rack()?
        }
        "sf2_pick_files" => ok(ui.pick_files(query("SoundFont 2 or zip (.sf2, .zip)", &["sf2", "zip"]), true))?,
        "sf2_import_files" => import_sf2(inst, ui, arg(a, "paths")?, arg(a, "singleBank")?)?,

        // ---- drum machine files
        "performances_list" => ok(performance_store::summaries(&inst.app_dir))?,
        "performance_sequences" => ok(performance_store::sequences(&inst.app_dir))?,
        "performance_save" => {
            let name = performance_store::clean_name(&arg::<String>(a, "name")?)?;
            session::name_performance(core, &name, arg(a, "info")?);
            let split = session::live_split(core, *lock_unpoisoned(&inst.split));
            let drum = lock_unpoisoned(&inst.drum).clone();
            performance_store::save(&inst.app_dir, &name, session::current_setup(core, &name), split, drum)?;
            ok(name)?
        }
        "performance_sounds_to_bank" => ok(session::performance_sounds_to_bank(core, &inst.bank)?)?,
        "performance_load" => {
            let name: String = arg(a, "name")?;
            let mut file = performance_store::load(&inst.app_dir, &name, &bank())?;
            session::load_performance_multi(core, &name, file.multi, &mut file.drum);
            inst.set_split(file.split);
            session::cue_drums(core, &file.drum);
            inst.set_drum(file.drum);
            rack()?
        }
        "performance_templates" => ok(crate::factory::templates()?)?,
        "performance_new" => {
            let template: Option<String> = arg(a, "template")?;
            let mut file = crate::factory::new_performance(core, &inst.app_dir, template.as_deref(), &bank())?;
            session::load_performance_multi(core, "", file.multi, &mut file.drum);
            inst.set_split(file.split);
            session::cue_drums(core, &file.drum);
            inst.set_drum(file.drum);
            rack()?
        }
        "performance_delete" => {
            performance_store::delete(&inst.app_dir, &arg::<String>(a, "name")?)?;
            Value::Null
        }
        "drum_presets_list" => {
            let mut names: Vec<String> = std::fs::read_dir(inst.app_dir.join("drum_presets"))
                .map(|d| {
                    d.flatten()
                        .map(|e| e.path())
                        .filter(|p| p.extension().is_some_and(|x| x == "json"))
                        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                        .collect()
                })
                .unwrap_or_default();
            names.sort_by_key(|n| n.to_lowercase());
            ok(names)?
        }
        "drum_preset_save" => {
            let path = drum_preset_path(inst, &arg::<String>(a, "name")?)?;
            let mut cfg = arg::<DrumConfig>(a, "config")?.sanitize();
            cfg.preset_name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            std::fs::create_dir_all(inst.app_dir.join("drum_presets")).map_err(|e| e.to_string())?;
            write_atomic(&path, pretty(&ok(&cfg)?)?).map_err(|e| format!("Failed to save the preset: {e}"))?;
            inst.set_drum(cfg);
            ok(&*lock_unpoisoned(&inst.drum))?
        }
        "drum_preset_load" => {
            let name: String = arg(a, "name")?;
            let text = std::fs::read_to_string(drum_preset_path(inst, &name)?).map_err(|e| format!("Failed to read the preset: {e}"))?;
            let mut cfg: DrumConfig = serde_json::from_str(&text).map_err(|e| format!("Not a drum machine preset: {e}"))?;
            cfg.preset_name = name;
            inst.set_drum(cfg);
            ok(&*lock_unpoisoned(&inst.drum))?
        }
        "drum_preset_delete" => {
            std::fs::remove_file(drum_preset_path(inst, &arg::<String>(a, "name")?)?).map_err(|e| format!("Failed to delete: {e}"))?;
            Value::Null
        }
        "drum_kits" => ok(drum_kit::Kit::ALL.map(drum_kit::Kit::info))?,
        "drum_synth_kit" => {
            let part = arg::<usize>(a, "part")?;
            if part >= NUM_CHANNELS {
                return Err("Invalid part".to_string());
            }
            let notes = drum_notes(inst);
            let kit = arg::<Option<drum_kit::Kit>>(a, "kit")?.unwrap_or_default();
            session::apply_channel_program(core, part, drum_kit::build_kit(kit, &inst.app_dir, &notes)?);
            snapshot(part)?
        }
        "drum_load_sample" => {
            let track: usize = arg(a, "track")?;
            if track >= drum_machine::DM_TRACKS {
                return Err("Invalid track".to_string());
            }
            let (part, note, name) = {
                let cfg = lock_unpoisoned(&inst.drum);
                let t = &cfg.tracks[track];
                (t.part as usize, (t.note as i16 + cfg.transpose as i16).clamp(0, 127) as u8, t.name.clone())
            };
            let path = picked!(pick(query("Audio sample", &["wav", "flac"])));
            let (sample, _) = voice_engine::load_sample_file(&path)?;
            let mut p = lock_unpoisoned(&core.shadow_channels)[part].program.clone();
            let new_kit = p.zones.is_empty();
            if new_kit {
                p = drum_kit::drum_program("Drum Kit", Vec::new());
            }
            drum_kit::set_note_zone(&mut p, note, sample);
            if let Some(z) = p.zones.last_mut() {
                z.name = format!("{} · {}", name, z.name);
            }
            // a new sample in the same preset: its original filter stays
            let origin = lock_unpoisoned(&core.filter_origin)[part];
            session::apply_channel_program(core, part, p);
            if !new_kit {
                lock_unpoisoned(&core.filter_origin)[part] = origin;
            }
            snapshot(part)?
        }
        "perf_take_export" => {
            let (stage, name): (usize, String) = (arg(a, "stage")?, arg(a, "name")?);
            let take = crate::takes::get(core, stage).ok_or("No take on this stage")?;
            let bpm = core.telemetry.bpm_hundredths.load(std::sync::atomic::Ordering::Relaxed) as f32 / 100.0;
            let file = Some(format!("{}.mid", seq_library::file_stem(&name)));
            let path = picked!(ui.save_file(FileQuery { name: file, ..query("MIDI file (.mid)", &["mid"]) }));
            std::fs::write(&path, crate::takes::to_midi(&take, bpm, &name)).map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
            ok(path)?
        }
        "perf_take_import" => {
            let path = picked!(pick(query("MIDI file", &["mid", "midi"])));
            ok(crate::takes::from_midi(&std::fs::read(&path).map_err(|e| format!("Failed to read: {e}"))?, arg(a, "part")?)?)?
        }
        "drum_import_midi" => {
            let path = picked!(pick(query("MIDI file", &["mid", "midi"])));
            let (ppq, notes) = drum_kit::parse_smf(&std::fs::read(&path).map_err(|e| format!("Failed to read: {e}"))?)?;
            if notes.is_empty() {
                return Err("The MIDI file has no notes".to_string());
            }
            ok(drum_kit::notes_to_patterns(ppq, &notes, &drum_notes(inst), drum_machine::DM_PATTERNS))?
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}

fn drum_notes(inst: &HostInstance) -> [u8; drum_machine::DM_TRACKS] {
    let cfg = lock_unpoisoned(&inst.drum);
    std::array::from_fn(|i| cfg.tracks[i].note)
}

/// Imports several .sf2 (loose or inside zips): one bank per .sf2, or all into one new bank.
fn import_sf2(inst: &HostInstance, ui: &dyn UiHost, paths: Vec<String>, single: Option<String>) -> Result<Value, String> {
    if paths.is_empty() {
        return Err("No files selected".to_string());
    }
    let nanos = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos());
    let tmp = std::env::temp_dir().join(format!("sycore_sf2_import_{}_{nanos}", std::process::id()));
    let mut errors = Vec::new();
    let sources = sf2_importer::sf2_collect_sources(&paths, &tmp, &mut errors);
    let total = sources.len();
    let (mut banks, mut presets, mut files, mut warnings) = (Vec::new(), 0usize, 0usize, 0usize);
    let mut single_id: Option<String> = None;
    let mut import = || -> Result<(), String> {
        for (i, src) in sources.iter().enumerate() {
            let file = src.file_name().map_or("bank.sf2".into(), |s| s.to_string_lossy().into_owned());
            ui.progress(json!({ "done": i, "total": total, "name": format!("{file} — reading") }));
            let parsed = match sf2_importer::parse_sf2_bank(src) {
                Ok(p) => p,
                Err(e) => {
                    errors.push(format!("{file}: {e}"));
                    continue;
                }
            };
            warnings += parsed.summary.warnings.len();
            let mut bm = lock_unpoisoned(&inst.bank);
            let id = match &single_id {
                Some(id) => id.clone(),
                None => {
                    let own = parsed.summary.bank_name.trim();
                    let stem = src.file_stem().map_or("SF2".into(), |s| s.to_string_lossy().into_owned());
                    let info = bm.create_bank(single.as_deref().unwrap_or(if own.is_empty() { &stem } else { own }))?;
                    banks.push(info.name);
                    if single.is_some() {
                        single_id = Some(info.id.clone());
                    }
                    info.id
                }
            };
            let merged = bm.merge_programs_into_bank_with_progress(&id, &parsed.programs, true, |done, n, name| {
                ui.progress(json!({ "done": i, "total": total, "name": format!("{file} — {name} ({done}/{n})") }));
            });
            match merged {
                Ok(_) => {
                    presets += parsed.programs.len();
                    files += 1;
                }
                Err(e) => errors.push(format!("{file}: {e}")),
            }
        }
        Ok(())
    };
    let done = import();
    let _ = std::fs::remove_dir_all(&tmp);
    done?;
    ui.progress(json!({ "done": total, "total": total, "name": "" }));
    Ok(json!({
        "state": session::snapshot_rack_parts(&inst.core, &inst.bank, &inst.app_dir),
        "files": files, "presets": presets, "banks": banks, "errors": errors, "warnings": warnings,
    }))
}
