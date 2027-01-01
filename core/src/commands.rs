//! The UI's backend calls on a [`HostInstance`]: same names, camelCase arguments and results as the
//! standalone app's Tauri commands, as JSON, so the same web page drives both.
//!
//! What a plugin instance changes stays in the instance (and so in the DAW project), not in the app's
//! settings. Banks, templates, drum presets and the sequence session are shared with the app; the
//! commands that write them are in [`crate::commands_files`].

use crate::audio_engine::{AudioCommand, ALL_PARTS};
use crate::drum_machine::{self, DmLearn};
use crate::commands_files::{self, UiHost};
use crate::host::HostInstance;
use crate::keyboard_split::MAX_SPLITS;
use crate::modulation_matrix::{MOD_SLOTS, NUM_MACROS};
use crate::session::{self, ChannelSnapshot};
use crate::voice_engine::{ChannelMix, ChannelProgram, PresetFxConfig, NUM_CHANNELS};
use crate::{analyzer, lock_unpoisoned};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Reads argument `name`; a missing one is `null` (so `None` for an `Option`).
pub(crate) fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    serde_json::from_value(args.get(name).cloned().unwrap_or(Value::Null)).map_err(|e| format!("Argument '{name}': {e}"))
}

pub(crate) fn ok(v: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

pub(crate) fn channel(args: &Value) -> Result<usize, String> {
    arg::<usize>(args, "channel").and_then(|c| if c < NUM_CHANNELS { Ok(c) } else { Err("Invalid channel".into()) })
}

fn learn_slot(v: Option<u8>, count: usize) -> i32 {
    v.filter(|&i| (i as usize) < count).map_or(-1, |i| i as i32)
}

/// Runs one command. It may read the disk: never call it on the audio thread.
pub fn dispatch(inst: &HostInstance, ui: &dyn UiHost, cmd: &str, a: &Value) -> Result<Value, String> {
    let core = &*inst.core;
    let tel = &core.telemetry;
    let snapshot = |c: usize| {
        let chs = lock_unpoisoned(&core.shadow_channels);
        ChannelSnapshot { index: c, program: chs[c].program.clone(), mix: chs[c].mix }
    };
    let rack = || session::snapshot_rack_parts(core, &inst.bank, &inst.app_dir);
    // changes a part's program on the control side
    let edit = |c: usize, f: &mut dyn FnMut(&mut ChannelProgram)| f(&mut lock_unpoisoned(&core.shadow_channels)[c].program);

    match cmd {
        "get_full_state" => return ok(rack()),
        "channel_analyze" => {
            let program = snapshot(channel(a)?).program;
            let note = arg::<Option<u8>>(a, "note")?.unwrap_or(48).min(108);
            return ok(analyzer::analyze_program_ex(&program, note, arg::<Option<bool>>(a, "withFx")?.unwrap_or(true)));
        }

        // ---- the host has the audio device and the MIDI ports
        "audio_get_info" => {
            let ch = tel.active_hw_channels.load(Ordering::Relaxed);
            return ok(json!({
                "drivers": ["DAW"], "active_driver": "DAW", "devices": [{ "name": "DAW", "max_channels": ch, "default_sample_rate": 48000 }],
                "active_device": "DAW", "active_channels": ch, "sample_rate": 48000, "buffer_size": 0, "status": "Driven by the DAW",
                "logical_cores": 1, "dsp_threads_setting": 1, "effective_dsp_threads": 1, "app_max_cores": 0, "idle_sleep": true,
                "affinity_status": "DAW",
            }));
        }
        "audio_list_driver_devices" => return ok(json!([])),
        "midi_list_devices" | "midi_refresh" => return ok(json!({ "inputs": [{ "name": "DAW", "id": 0, "role": "Play", "connected": true, "busy": false }], "clock": "DAW" })),
        "midi_set_monitor" => tel.midi_monitor_on.store(arg(a, "enabled")?, Ordering::Relaxed),
        "rack_shown" => {
            tel.rack.part.store(arg::<u8>(a, "part")?.min(15), Ordering::Relaxed);
            tel.rack.drums.store(arg(a, "drums")?, Ordering::Relaxed);
        }
        "rack_changed" => return ok(crate::rack_control::changed(core)),
        "seq_record" => tel.set_seq_record(arg(a, "channel")?, arg(a, "midiChannel")?),
        "midi_panic" => core.send(AudioCommand::Panic),
        "open_manual" => crate::manual::open()?,
        // the tempo is the host's
        "set_bpm" => {}

        // ---- parts
        "channel_set_mix" => {
            let (channel, mix): (_, ChannelMix) = (channel(a)?, arg(a, "mix")?);
            {
                let ch = &mut lock_unpoisoned(&core.shadow_channels)[channel];
                ch.mix = mix;
                ch.program.fx.master_fx1_send = mix.aux_a_send.clamp(0.0, 1.0);
                ch.program.fx.master_fx2_send = mix.aux_b_send.clamp(0.0, 1.0);
            }
            core.send(AudioCommand::SetChannelMix { channel, mix });
        }
        "channel_set_fx" => {
            let (channel, fx): (_, PresetFxConfig) = (channel(a)?, arg(a, "fx")?);
            {
                let ch = &mut lock_unpoisoned(&core.shadow_channels)[channel];
                ch.program.fx = fx;
                ch.mix.aux_a_send = fx.master_fx1_send.clamp(0.0, 1.0);
                ch.mix.aux_b_send = fx.master_fx2_send.clamp(0.0, 1.0);
            }
            core.send(AudioCommand::SetChannelFx { channel, fx });
        }
        "channel_set_filter" => {
            let (channel, filter) = (channel(a)?, arg(a, "filter")?);
            edit(channel, &mut |p| p.filter = filter);
            core.send(AudioCommand::SetChannelFilter { channel, filter });
        }
        "channel_filter_origin" => return ok(lock_unpoisoned(&core.filter_origin)[channel(a)?]),
        "channel_set_synth" => {
            let (channel, synth) = (channel(a)?, arg(a, "synth")?);
            edit(channel, &mut |p| p.synth = synth);
            core.send(AudioCommand::SetChannelSynth { channel, synth });
        }
        "channel_set_env" => {
            let (channel, env_idx, env) = (channel(a)?, arg::<u8>(a, "envIdx")?, arg(a, "env")?);
            edit(channel, &mut |p| match env_idx {
                0 => p.env1 = env,
                1 => p.env2 = env,
                _ => p.env3 = env,
            });
            core.send(AudioCommand::SetChannelEnv { channel, env_idx, env });
        }
        "channel_set_lfo" => {
            let (channel, lfo_idx, lfo) = (channel(a)?, arg::<u8>(a, "lfoIdx")?, arg(a, "lfo")?);
            edit(channel, &mut |p| if lfo_idx == 0 { p.lfo1 = lfo } else { p.lfo2 = lfo });
            core.send(AudioCommand::SetChannelLfo { channel, lfo_idx, lfo });
        }
        "channel_set_mod_slot" => {
            let (channel, slot_idx, slot) = (channel(a)?, arg::<usize>(a, "slotIdx")?, arg(a, "slot")?);
            if slot_idx < MOD_SLOTS {
                edit(channel, &mut |p| p.mod_matrix[slot_idx] = slot);
                core.send(AudioCommand::SetChannelModSlot { channel, slot_idx, slot });
            }
        }
        "channel_set_program" => {
            let (channel, mut program): (_, ChannelProgram) = (channel(a)?, arg(a, "program")?);
            let zones = if arg(a, "keepZones")? { snapshot(channel).program.zones } else { Vec::new() };
            if !zones.is_empty() {
                program.synth.use_samples = true;
            }
            program.zones = zones;
            session::apply_channel_program(core, channel, program);
            return ok(snapshot(channel));
        }
        "channel_set_sequence" => {
            let channel = channel(a)?;
            let mut seq: crate::sequencer::SeqPattern = arg(a, "sequence")?;
            seq.normalize();
            let program = {
                let p = &mut lock_unpoisoned(&core.shadow_channels)[channel].program;
                p.sequence = seq;
                p.seq_inherited = false;
                p.clone()
            };
            core.send(AudioCommand::SetChannelProgram { channel, program: Arc::new(program) });
        }
        "channel_trigger_note" => {
            let (channel, note, velocity) = (channel(a)?, arg(a, "note")?, arg(a, "velocity")?);
            let direct = arg::<Option<bool>>(a, "direct")?.unwrap_or(false);
            core.send(match (arg(a, "noteOn")?, direct) {
                (true, true) => AudioCommand::AuditionOn { channel, note, velocity },
                (false, true) => AudioCommand::AuditionOff { channel, note },
                (true, false) => AudioCommand::NoteOn { channel, note, velocity },
                (false, false) => AudioCommand::NoteOff { channel, note },
            });
        }
        "bus_set_config" => {
            let config: crate::audio_engine::BusMatrixConfig = arg(a, "config")?;
            *lock_unpoisoned(&core.shadow_bus_cfg) = config.clone();
            core.send(AudioCommand::SetBusConfig(config));
        }
        "macro_set_value" => {
            let index = arg(a, "index")?;
            if index < NUM_MACROS {
                core.send(AudioCommand::SetMacroValue { index, value: arg(a, "value")?, channels: ALL_PARTS });
            }
        }
        "macro_set_cc" => {
            if let Some(m) = tel.macro_ccs.get(arg::<usize>(a, "index")?) {
                m.store(arg::<u8>(a, "cc")?.min(127), Ordering::Relaxed);
            }
        }
        "midi_arm_macro_learn" => tel.learn_armed_macro.store(learn_slot(arg(a, "index")?, NUM_MACROS), Ordering::Relaxed),

        // ---- banks (the choice of the bank is this instance's)
        "bank_select" => {
            let id: String = arg(a, "bankId")?;
            {
                let mut bank = lock_unpoisoned(&inst.bank);
                if bank.resolve_bank_path(&id).is_none() {
                    return Err("Bank not found".into());
                }
                bank.active_bank_id = id;
            }
            return ok(rack());
        }
        "preset_load_to_channel" => {
            let (channel, index) = (channel(a)?, arg::<usize>(a, "presetIndex")?);
            let program = lock_unpoisoned(&inst.bank).load_preset_by_index(index)?;
            session::apply_loaded_preset(core, channel, program);
            tel.ch_preset_idx[channel].store(index as u32, Ordering::Relaxed);
            return ok(snapshot(channel));
        }
        "templates_load" => return Ok(inst.templates.load()),
        "seq_session_load" => return Ok(inst.seq_session.load()),

        // ---- sequencers
        "seq_play" => core.send(AudioCommand::SeqPlay { channel: channel(a)?, play: arg(a, "play")? }),
        "seq_set_density" => tel.seq_density.store((arg::<f32>(a, "value")?.clamp(0.0, 1.0) * 1000.0).round() as u32, Ordering::Relaxed),
        "seq_set_clock" => tel.seq_clock_mode.store(arg::<String>(a, "mode")?.eq_ignore_ascii_case("Internal") as u8, Ordering::Relaxed),
        "seq_set_density_cc" => {
            let learn = arg(a, "learn")?;
            tel.seq_density_learn.store(learn, Ordering::Relaxed);
            if !learn {
                let cc = arg::<Option<u8>>(a, "cc")?.filter(|c| *c < 128);
                tel.seq_density_cc.store(cc.unwrap_or(255), Ordering::Relaxed);
            }
        }
        "seq_arm_learn" => tel.seq_learn_armed.store(learn_slot(arg(a, "channel")?, NUM_CHANNELS), Ordering::Relaxed),

        // ---- keyboard split
        "split_get" => return ok(session::live_split(core, *lock_unpoisoned(&inst.split))),
        "split_set" => {
            inst.set_split(arg(a, "config")?);
            return ok(*lock_unpoisoned(&inst.split));
        }
        "split_latch" => {
            let (split, on) = (arg::<usize>(a, "split")?, arg(a, "on")?);
            if split < MAX_SPLITS {
                core.send(AudioCommand::SplitLatch { split, on: Some(on) });
                lock_unpoisoned(&inst.split).splits[split].latch = on;
            }
        }
        "split_arm_learn" => tel.split_learn_armed.store(learn_slot(arg(a, "split")?, MAX_SPLITS), Ordering::Relaxed),

        // ---- performance
        "perf_get" => return ok(core.performance()),
        "perf_set" => {
            core.set_performance(arg(a, "config")?, false);
            return ok(core.performance());
        }
        "perf_assign_preset" => {
            session::perf_assign_preset(core, &inst.bank, arg(a, "pad")?, arg(a, "slot")?, arg(a, "presetIndex")?)?;
            return ok(core.performance());
        }
        "perf_edit_pad" => {
            session::perf_edit_pad(core, &inst.bank, arg(a, "pad")?, arg(a, "slot")?, arg(a, "sound")?)?;
            return ok(core.performance());
        }
        "perf_show_preset" => {
            session::perf_show_preset(core, arg(a, "pad")?, arg(a, "slot")?);
            return ok(core.performance());
        }
        "perf_move_pad" => return ok(session::perf_move_pad(core, arg(a, "from")?, arg(a, "to")?)?),
        "part_copy_sound" => session::copy_sound(core, arg(a, "from")?, arg(a, "to")?)?,
        "perf_undo_pad" => return ok(session::perf_undo_pad(core)),
        "perf_takes" => return ok(crate::takes::shown(core)),
        "perf_take_get" => return ok(crate::takes::get(core, arg(a, "stage")?)),
        "perf_take_put" => return ok(crate::takes::put(core, arg(a, "stage")?, arg(a, "take")?, arg(a, "first")?)),
        "perf_take" => return ok(crate::takes::ask(core, arg(a, "stage")?, arg(a, "what")?)),
        "perf_press" => session::perf_press(core, arg(a, "action")?),
        "drum_patterns_load" => return Ok(inst.drum_patterns.load()),
        "drum_audition" => session::audition_drums(core, &lock_unpoisoned(&inst.drum), arg(a, "pattern")?),
        "seq_audition" => session::audition_sequence(core, channel(a)?, arg(a, "sequence")?),
        "perf_shift" => tel.perf_shift.store(arg(a, "on")?, Ordering::Relaxed),
        "perf_controls" => return ok(crate::perf_controls::all(core)),
        "perf_control" => {
            crate::perf_controls::set(core, arg(a, "ctl")?, arg(a, "value")?);
            return ok(crate::perf_controls::all(core));
        }
        "perf_select" => {
            session::perf_select(core, arg(a, "pad")?);
            return ok(core.performance());
        }

        // ---- drum machine
        "drum_get" => return ok(&*lock_unpoisoned(&inst.drum)),
        "drum_set" => {
            inst.set_drum(arg(a, "config")?);
            return ok(&*lock_unpoisoned(&inst.drum));
        }
        "drum_transport" => core.send(AudioCommand::DrumTransport { play: arg(a, "play")?, selected: arg(a, "selected")? }),
        "drum_stop_at_end" => core.send(AudioCommand::DrumStopAtEnd { with_fill: arg(a, "withFill")?, now: arg(a, "now")? }),
        "drum_fill" => core.send(AudioCommand::DrumFill { now: arg(a, "now")? }),
        "drum_select" => core.send(AudioCommand::DrumSelect { pattern: arg(a, "pattern")?, quantized: arg(a, "quantized")? }),
        "drum_gen_fill" => {
            let seed = std::time::UNIX_EPOCH.elapsed().map_or(1, |d| d.subsec_nanos()) | 1;
            let kind = arg::<Option<u8>>(a, "kind")?.map_or(usize::MAX, |k| k as usize);
            return ok(drum_machine::gen_fill(kind, &mut drum_machine::Rng(seed)));
        }
        "drum_learn_arm" => tel.dm_learn_armed.store(learn_slot(arg(a, "action")?, drum_machine::DL_ACTIONS as usize), Ordering::Relaxed),
        "drum_learn_get" => return ok(&*lock_unpoisoned(&tel.dm_learn)),
        "drum_learn_set_cc" => {
            let (action, cc): (u8, u8) = (arg(a, "action")?, arg(a, "cc")?);
            if action >= drum_machine::DL_ACTIONS || cc == 0 || cc == 32 || cc >= 120 {
                return Err(format!("CC#{cc} can't be assigned (use 1-119, not 32)"));
            }
            let mut map = lock_unpoisoned(&tel.dm_learn).clone();
            DmLearn { kind: 1, number: cc, channel: drum_machine::DL_ANY_CH, action, port: 0 }.assign(&mut map);
            session::apply_drum_learn(core, map.clone());
            return ok(map);
        }
        "drum_learn_clear" => {
            let action: u8 = arg(a, "action")?;
            let mut map = lock_unpoisoned(&tel.dm_learn).clone();
            map.retain(|l| l.action != action);
            session::apply_drum_learn(core, map.clone());
            return ok(map);
        }

        _ => {
            return commands_files::dispatch(inst, ui, cmd, a).unwrap_or_else(|| Err(format!("Not available in the plugin: {cmd}")));
        }
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dialogs that answer with a fixed file.
    struct Ui(Option<std::path::PathBuf>);
    impl UiHost for Ui {
        fn pick_files(&self, _: commands_files::FileQuery, _: bool) -> Vec<std::path::PathBuf> {
            self.0.clone().into_iter().collect()
        }
        fn pick_folder(&self, _: Option<std::path::PathBuf>) -> Option<std::path::PathBuf> {
            self.0.clone()
        }
        fn save_file(&self, _: commands_files::FileQuery) -> Option<std::path::PathBuf> {
            self.0.clone()
        }
        fn progress(&self, _: Value) {}
    }

    /// Two instances on the same folder: presets and banks are shared, the current bank is not.
    #[test]
    fn banks_and_files() {
        let dir = std::env::temp_dir().join("sycore_commands_files_test");
        let _ = std::fs::remove_dir_all(&dir);
        let (a, b) = (HostInstance::new(&dir), HostInstance::new(&dir));
        let last_bank = || std::fs::read_to_string(dir.join("last_bank.json")).unwrap();
        let app_bank = last_bank();
        let file = Ui(Some(dir.join("out.json")));
        let call = |i: &HostInstance, cmd: &str, args: Value| dispatch(i, &file, cmd, &args);

        let s = call(&a, "bank_create", json!({ "name": "Mine" })).unwrap();
        let id = s["active_bank_id"].clone();
        let save = json!({ "channel": 0, "bankId": id, "presetName": "First", "collectSamples": false, "category": "Lead" });
        let s = call(&a, "bank_save_channel_preset", save).unwrap();
        assert_eq!((&s["presets"][0]["name"], &s["channels"][0]["program"]["category"]), (&json!("First"), &json!("Lead")));
        let sb = call(&b, "get_full_state", json!({})).unwrap();
        assert_ne!(sb["active_bank_id"], id);
        assert!(sb["banks"].as_array().unwrap().iter().any(|x| x["id"] == id));
        assert_eq!(last_bank(), app_bank, "the app's current bank changed");
        call(&a, "bank_toggle_favorite", json!({ "bankId": id, "presetIndex": 0 })).unwrap();
        let rename = |i: usize, name: &str| call(&a, "bank_rename_preset", json!({ "bankId": id, "presetIndex": i, "name": name, "channels": [0, 1] }));
        let other = call(&a, "get_full_state", json!({})).unwrap()["channels"][1]["program"]["name"].clone();
        let s = rename(0, " Renamed ").unwrap();
        assert_eq!((&s["presets"][0]["name"], &s["presets"][0]["favorite"], s["presets"].as_array().unwrap().len()), (&json!("Renamed"), &json!(true), 1));
        assert_eq!((&s["channels"][0]["program"]["name"], &s["channels"][1]["program"]["name"]), (&json!("Renamed"), &other));
        let save = json!({ "channel": 0, "bankId": id, "presetName": "Second", "collectSamples": false, "category": "Lead" });
        call(&a, "bank_save_channel_preset", save).unwrap();
        assert!(rename(1, "renamed").is_err() && rename(1, "  ").is_err() && rename(9, "X").is_err());
        rename(1, "SECOND").unwrap();
        call(&a, "bank_category_add", json!({ "name": "From A" })).unwrap();
        let s = call(&b, "bank_category_add", json!({ "name": "From B" })).unwrap();
        assert!(s["categories"].as_array().unwrap().contains(&json!("From A")));

        call(&a, "preset_save_channel_dialog", json!({ "channel": 0, "presetName": "Out", "collectSamples": false })).unwrap();
        let p = call(&b, "preset_load_json_dialog", json!({ "channel": 7 })).unwrap();
        assert_eq!(p["program"]["name"], "Out");
        let (cancel, args) = (Ui(None), json!({ "channel": 7 }));
        assert_eq!(dispatch(&b, &cancel, "preset_load_json_dialog", &args), Ok(Value::Null));
        call(&a, "multi_save_dialog", json!({ "multiName": "M", "collectSamples": false })).unwrap();
        assert_eq!(call(&b, "multi_load_dialog", json!({})).unwrap()["channels"][0]["program"]["name"], "Out");

        let kit = call(&a, "drum_synth_kit", json!({ "part": 9 })).unwrap();
        let zones = kit["program"]["zones"].as_array().unwrap().len();
        assert!(zones > 1);
        let wave = |zone: usize| call(&a, "zone_waveform", json!({ "channel": 9, "zoneIndex": zone, "bins": 900 })).unwrap();
        let kick = wave(0);
        let of = |k: &str| kick[k].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
        let (lo, hi) = (of("min"), of("max"));
        assert_eq!((lo.len(), hi.len()), (900, 900));
        assert!(lo.iter().zip(&hi).all(|(l, h)| l <= h) && hi.iter().any(|h| *h > 0.5) && lo.iter().any(|l| *l < -0.5));
        assert_eq!(wave(99), Value::Null);
        let left = call(&a, "channel_remove_zone", json!({ "channel": 9, "zoneIndex": 0 })).unwrap();
        assert_eq!(left["program"]["zones"].as_array().unwrap().len(), zones - 1);
        let mut drum = call(&a, "drum_get", json!({})).unwrap();
        drum["swing"] = json!(0.0);
        let mut perf = call(&a, "perf_get", json!({})).unwrap();
        perf["enabled"] = json!(true);
        perf["pads"][2] = json!({ "part": 9, "on": true });
        call(&a, "perf_set", json!({ "config": perf })).unwrap();
        assert_eq!(call(&a, "performance_save", json!({ "name": " Live: one? ", "info": { "category": " Test  jam ", "key": "D", "scale": "Dorian", "description": "x".repeat(300) } })).unwrap(), "Live one");
        assert!(call(&a, "performance_save", json!({ "name": "?" })).is_err());
        let rows = call(&b, "performances_list", json!({})).unwrap();
        let one = rows.as_array().unwrap().iter().find(|r| r["name"] == "Live one").unwrap();
        assert_eq!((&one["category"], &one["key"], &one["scale"], one["description"].as_str().unwrap().len()), (&json!("Test jam"), &json!("D"), &json!("Dorian"), 200));
        assert!(rows.as_array().unwrap().iter().all(|r| r["bpm"].as_f64().unwrap() > 30.0 && r["category"] != "" && r["description"] != ""));
        // saved again without saying anything: as it was
        call(&a, "performance_save", json!({ "name": "Live one" })).unwrap();
        assert_eq!(call(&b, "performances_list", json!({})).unwrap(), rows);
        let names: Vec<_> = rows.as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().to_lowercase()).collect();
        assert!(names.len() > 10 && names.contains(&crate::factory::DEMO_NAME.to_lowercase()) && names.windows(2).all(|w| w[0] <= w[1]));
        let s = call(&b, "performance_load", json!({ "name": "Live one" })).unwrap();
        assert_eq!(s["channels"][9]["program"]["zones"].as_array().unwrap().len(), zones - 1);
        assert_eq!(s["channels"][0]["program"]["name"], call(&a, "get_full_state", json!({})).unwrap()["channels"][0]["program"]["name"]);
        assert!(lock_unpoisoned(&b.core.shadow_channels)[9].program.zones.iter().all(|z| z.sample.is_some()), "samples not read");
        let p = call(&b, "perf_get", json!({})).unwrap();
        assert_eq!((&p["name"], &p["enabled"], &p["pads"][2]["part"], &p["pads"][2]["on"]), (&json!("Live one"), &json!(true), &json!(9), &json!(true)));
        let cued = b.core.telemetry.dm_playing.load(Ordering::Relaxed);
        assert!(!cued);
        call(&a, "performance_delete", json!({ "name": "Live one" })).unwrap();
        assert!(call(&b, "performance_load", json!({ "name": "Live one" })).is_err());
        call(&a, "drum_preset_save", json!({ "name": "Beat", "config": drum })).unwrap();
        assert_eq!(call(&b, "drum_presets_list", json!({})).unwrap(), json!(["Beat"]));
        assert_eq!(call(&b, "drum_preset_load", json!({ "name": "Beat" })).unwrap()["preset_name"], "Beat");
        // sequences: out of one instance and into the other, as MIDI and as JSON
        let all = call(&a, "seq_factory", json!({})).unwrap();
        let one = json!([all[0]]);
        for cmd in ["seq_export_midi", "seq_session_export"] {
            assert!(call(&a, cmd, json!({ "entries": one, "name": "One", "bpm": 120.0 })).unwrap().is_string());
            let got = call(&b, "seq_session_import", json!({})).unwrap();
            assert_eq!((&got["entries"][0]["name"], got["errors"].as_array().unwrap().len()), (&one[0]["name"], 0));
            assert_eq!(dispatch(&b, &cancel, cmd, &json!({ "entries": one, "name": "", "bpm": 120.0 })), Ok(Value::Null));
        }
        assert_eq!(dispatch(&b, &cancel, "seq_session_import", &json!({})), Ok(Value::Null));
        // and drum patterns
        let all = call(&a, "drum_patterns_factory", json!({})).unwrap();
        let one = json!([all[0]]);
        for cmd in ["drum_patterns_midi", "drum_patterns_export"] {
            assert!(call(&a, cmd, json!({ "entries": one, "name": "One", "bpm": 120.0 })).unwrap().is_string());
            let got = call(&b, "drum_patterns_import", json!({})).unwrap();
            assert_eq!((got["entries"].as_array().unwrap().len(), got["errors"].as_array().unwrap().len()), (1, 0));
        }
        call(&a, "drum_patterns_save", json!({ "entries": one })).unwrap();
        assert_eq!(call(&b, "drum_patterns_load", json!({})).unwrap(), one);
        drop((a, b));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_ui_calls_reach_the_instance() {
        let dir = std::env::temp_dir().join("sycore_commands_test");
        let _ = std::fs::remove_dir_all(&dir);
        let inst = HostInstance::new(&dir);
        let call = |cmd: &str, args: Value| dispatch(&inst, &Ui(None), cmd, &args);

        let state = call("get_full_state", json!({})).unwrap();
        assert_eq!(state["channels"].as_array().unwrap().len(), 16);
        let mut filter = state["channels"][2]["program"]["filter"].clone();
        filter["cutoff_hz"] = json!(777.0);
        assert_eq!(call("channel_set_filter", json!({ "channel": 2, "filter": filter })), Ok(Value::Null));
        assert_eq!(call("get_full_state", json!({})).unwrap()["channels"][2]["program"]["filter"]["cutoff_hz"], 777.0);
        assert_ne!(call("channel_filter_origin", json!({ "channel": 2 })).unwrap()["cutoff_hz"], 777.0);

        let p = call("preset_load_to_channel", json!({ "channel": 9, "presetIndex": 1 })).unwrap();
        assert_eq!(p["program"]["name"], state["presets"][1]["name"]);
        assert_eq!(call("seq_arm_learn", json!({ "channel": null })), Ok(Value::Null));

        assert!(call("channel_set_filter", json!({ "channel": 99, "filter": {} })).is_err());
        assert!(call("channel_set_filter", json!({ "channel": 1, "filter": {} })).is_err());
        assert!(call("no_such_command", json!({})).is_err());
        drop(inst);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
