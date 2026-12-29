//! The rack and the PERFORMANCE share the 16 parts, but each has its own state: what is changed in one
//! doesn't touch the other. One is on the engine, the other waits as a [`Side`]; going from one to the
//! other changes them over. Not the pads and stages, which belong to the PERFORMANCE alone.

use crate::audio_engine::{AudioCommand, EngineCore};
use crate::bank_manager::MultiSetup;
use crate::drum_machine::DrumConfig;
use crate::keyboard_split::KeyboardSplit;
use crate::performance::PerfConfig;
use crate::session;
use crate::voice_engine::NUM_CHANNELS;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;

/// Everything that sounds: parts, mixer, buses, macros, tempo, split and drums.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Side {
    pub setup: MultiSetup,
    pub split: KeyboardSplit,
    pub drum: DrumConfig,
    /// Place in the bank of the preset of each part
    presets: [u32; NUM_CHANNELS],
    /// Of the rack: nothing was changed in it, so the next time it begins as the performance is then
    #[serde(default)]
    pub follows: bool,
}

impl Side {
    /// As it is now on the engine.
    pub fn now(core: &EngineCore, split: KeyboardSplit, drum: DrumConfig) -> Self {
        Self { setup: session::current_setup(core, ""), split, drum, presets: std::array::from_fn(|i| core.telemetry.ch_preset_idx[i].load(Ordering::Relaxed)), follows: false }
    }

    /// A rack that begins as this.
    pub fn copied(self) -> Self {
        Self { follows: true, ..self }
    }

    /// A rack of its own, also if it was a copy.
    pub fn kept(self) -> Self {
        Self { follows: false, ..self }
    }

    /// The same sounds, mixer, split and drums. Not what changes by only playing: tempo, sequencers
    /// armed, pattern chosen.
    pub fn sounds_like(&self, other: &Side) -> bool {
        let of = |s: &Side| {
            let mut channels = s.setup.channels.clone();
            for c in &mut channels {
                c.mix.seq_enabled = false;
                c.program.zones.iter_mut().for_each(|z| z.preview_peaks.clear()); // made again when a file is read
            }
            serde_json::to_string(&(channels, &s.setup.bus_config, &s.setup.macros)).ok()
        };
        let drum = |s: &Side| DrumConfig { active: 0, ..s.drum.clone() };
        self.split == other.split && drum(self) == drum(other) && of(self) == of(other)
    }
}

/// The PERFORMANCE as a file has it, also while the rack is on: `waiting` is then its side.
pub fn performance_side(core: &EngineCore, waiting: &Side, name: &str) -> Side {
    let mut side = waiting.clone();
    let mut perf = PerfConfig { enabled: true, ..core.performance() };
    keep_on(&mut perf, waiting);
    side.setup.name = name.to_string();
    side.setup.perf_presets = session::used_presets(core, &perf);
    side.setup.takes = crate::takes::used(core, &perf);
    side.setup.performance = Some(perf);
    side
}

/// Which pads are on as `side` has them: the drums played in the rack light theirs.
fn keep_on(perf: &mut PerfConfig, side: &Side) {
    let Some(was) = &side.setup.performance else { return };
    for (pad, was) in perf.pads.iter_mut().zip(&was.pads) {
        if let (Some(p), Some(w)) = (pad, was) {
            if p.part == w.part {
                p.on = w.on;
            }
        }
    }
}

/// Stops everything: a change of all the sounds is not for while it plays.
fn stop(core: &EngineCore, drum: &DrumConfig) {
    core.send(AudioCommand::SeqTransport { play: false });
    core.send(AudioCommand::DrumTransport { play: false, selected: drum.active });
}

/// Turns the PERFORMANCE on or off. `here`: what is on the engine, that has to wait; `other`: what was
/// waiting, `None` the first time (then the sounds stay, as with a rack that `follows`). Gives back what goes on the engine but is
/// kept by the host: split and drums.
pub fn change_over(core: &EngineCore, on: bool, here: &Side, other: Option<Side>) -> Option<(KeyboardSplit, DrumConfig)> {
    stop(core, &here.drum);
    let mut perf = PerfConfig { enabled: on, ..core.performance() };
    let Some(mut side) = other.filter(|s| on || !s.follows) else {
        core.set_performance(perf, true);
        return None;
    };
    if on {
        keep_on(&mut perf, &side);
    }
    side.setup.perf_presets = session::used_presets(core, &perf);
    side.setup.takes = crate::takes::used(core, &perf);
    side.setup.performance = Some(perf);
    session::restore_multi_setup(core, side.setup);
    for (cell, i) in core.telemetry.ch_preset_idx.iter().zip(side.presets) {
        cell.store(i, Ordering::Relaxed);
    }
    session::cue_drums(core, &side.drum);
    Some((side.split, side.drum))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock_unpoisoned;
    use crate::performance::PerfPad;
    use crate::voice_engine::{ChannelProgram, ChannelRuntime};

    #[test]
    fn a_loaded_performance_arms_a_played_part_only_if_its_preset_is() {
        use crate::performance::{PerfPreset, PerfSeq};
        let core = EngineCore::new(std::array::from_fn(|_| ChannelRuntime::default()), false);
        let pad = |part: u8| PerfPad { part, on: true, slot: Some(0), seqs: Vec::new(), presets: Vec::new(), params: crate::perf_controls::PerfParam::DEFAULTS };
        let played = |part| Some(PerfPad { presets: vec![Some(PerfPreset { id: 1, name: "Solo".into(), category: String::new() })], ..pad(part) });
        let sequenced = Some(PerfPad { seqs: vec![Some(PerfSeq { name: "Bass".into(), sequence: Default::default() })], ..pad(2) });
        core.set_performance(PerfConfig { enabled: true, pads: vec![played(0), played(1), sequenced], ..PerfConfig::default() }, true);
        for (part, preset_armed) in [(0, false), (1, true), (2, false)] {
            session::apply_channel_program(&core, part, ChannelProgram { seq_armed: preset_armed, ..Default::default() });
            lock_unpoisoned(&core.shadow_channels)[part].mix.seq_enabled = true;
        }
        let armed = || [0, 1, 2].map(|c| lock_unpoisoned(&core.shadow_channels)[c].mix.seq_enabled);
        session::load_performance_multi(&core, "x", session::current_setup(&core, "x"), &mut Default::default());
        assert_eq!(armed(), [false, true, true]);
    }

    #[test]
    fn each_side_is_found_as_it_was_left() {
        let core = EngineCore::new(std::array::from_fn(|_| ChannelRuntime::default()), false);
        let put = |part: usize, name: &str| session::apply_channel_program(&core, part, ChannelProgram { name: name.into(), ..Default::default() });
        let name = |part: usize| lock_unpoisoned(&core.shadow_channels)[part].program.name.clone();
        let level = |v: f32| lock_unpoisoned(&core.shadow_channels)[1].mix.level = v;
        let drum = |swing: f32| DrumConfig { swing, ..DrumConfig::default() };
        let now = |swing: f32| Side::now(&core, KeyboardSplit::default(), drum(swing));
        let pad = |part: u8, on: bool| Some(PerfPad { part, on, slot: None, seqs: Vec::new(), presets: Vec::new(), params: crate::perf_controls::PerfParam::DEFAULTS });
        core.set_performance(PerfConfig { enabled: true, pads: vec![pad(1, true), pad(2, false)], ..PerfConfig::default() }, true);
        put(1, "Bass");
        level(0.5);
        core.telemetry.ch_preset_idx[1].store(7, Ordering::Relaxed);

        // the first time the rack begins as the performance
        let perf = now(0.1);
        assert!(change_over(&core, false, &perf, None).is_none());
        assert!(!core.performance_on() && name(1) == "Bass");
        // untouched, even if it was played, it is still a copy
        lock_unpoisoned(&core.shadow_channels)[1].mix.seq_enabled ^= true;
        core.telemetry.bpm_hundredths.store(9_900, Ordering::Relaxed);
        let still_a_copy = |perf: &Side| now(0.1).sounds_like(perf);
        assert!(still_a_copy(&perf));
        // then back from a file, where the performance has another sound meanwhile: the rack takes it
        let copy = now(0.1).copied();
        change_over(&core, true, &copy, Some(perf.clone()));
        put(1, "New Bass");
        let copy: Side = serde_json::from_str(&serde_json::to_string(&copy).unwrap()).unwrap();
        assert!(change_over(&core, false, &now(0.1), Some(copy)).is_none());
        assert!(!core.performance_on() && name(1) == "New Bass");
        // and what is restored is the same as what was taken
        change_over(&core, false, &perf, Some(perf.clone()));
        assert!(now(0.1).sounds_like(&perf));

        // the rack goes its way, and a pad is assigned on the page meanwhile
        put(1, "Lead");
        level(1.0);
        core.telemetry.ch_preset_idx[1].store(3, Ordering::Relaxed);
        core.telemetry.perf_on.store(0, Ordering::Relaxed);
        let mut cfg = core.performance();
        cfg.pads[2] = pad(5, false);
        cfg.stages[0] = Some(Default::default());
        core.set_performance(cfg, true);

        // SAVE meanwhile: the sounds of the performance, with its pads as they are now
        let file = performance_side(&core, &perf, "Mine");
        let p = file.setup.performance.as_ref().unwrap();
        assert_eq!((file.setup.name.as_str(), file.setup.channels[1].program.name.as_str(), file.drum.swing), ("Mine", "Bass", 0.1));
        assert!(p.enabled && p.pads[2].is_some() && p.pads[0].as_ref().unwrap().on);

        assert!(!still_a_copy(&perf), "a sound and a volume");

        // back: sounds, volumes and drums of the performance, with the pads as they are now
        let rack = now(0.4);
        let (_, d) = change_over(&core, true, &rack, Some(perf)).unwrap();
        assert_eq!((name(1).as_str(), lock_unpoisoned(&core.shadow_channels)[1].mix.level, d.swing), ("Bass", 0.5, 0.1));
        assert_eq!(core.telemetry.ch_preset_idx[1].load(Ordering::Relaxed), 7);
        let p = core.performance();
        assert!(p.enabled && p.pads[2].as_ref().unwrap().part == 5 && p.stages[0].is_some());
        assert_eq!([0, 1].map(|i| p.pads[i].as_ref().unwrap().on), [true, false], "on and off as they were left");
        // and the rack again; also after a file, as when the app is closed in between
        let file: Side = serde_json::from_str(&serde_json::to_string(&rack).unwrap()).unwrap();
        let (_, d) = change_over(&core, false, &now(0.1), Some(file)).unwrap();
        assert_eq!((name(1).as_str(), d.swing, core.performance_on()), ("Lead", 0.4, false));
        assert_eq!(core.telemetry.ch_preset_idx[1].load(Ordering::Relaxed), 3);
    }
}
