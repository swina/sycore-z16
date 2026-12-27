//! The rack as a keyboard with pads, faders and encoders plays it while no PERFORMANCE is on: the part
//! that the page shows, the volumes and mutes of eight parts at a time, and on the DRUMS page the
//! patterns and the sounds. Whichever the keyboard: what it looks like is not here.

use crate::audio_engine::{AudioCommand, EngineCore};
use crate::lock_unpoisoned;
use crate::perf_controls::LEVEL_MAX;
use crate::voice_engine::{ChannelMix, PresetFxConfig, SynthConfig, NUM_CHANNELS};
use crate::{modulation_matrix::EnvParams, zplane_filter::ZPlaneParams};
use crossbeam_channel::{Receiver, Sender};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

/// Volumes and mutes that a keyboard has at once
pub const BANK: usize = 8;
pub const PADS: usize = 16;

/// What the page has to do, asked by a keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
pub enum Ask {
    /// Show this part
    Part(u8),
    /// Select this pattern of the Drum Machine
    Pattern(u8),
    /// Arm the sequencer of the part shown, or switch it off
    Arm,
    /// The PERFORMANCE was put on: show its page
    Performance,
    /// The sounds are now those of the PERFORMANCE (or of the rack): read all again
    Changed(bool),
}

/// Shared by the page, the keyboard and the engine.
pub struct RackState {
    /// The part that the page shows
    pub part: AtomicU8,
    /// The page shown is DRUMS
    pub drums: AtomicBool,
    /// The keys play the part shown, not the one of their MIDI channel
    pub keys: AtomicBool,
    /// A PERFORMANCE is on: there the keys have their own part
    pub performance: AtomicBool,
    /// 0: parts 1-8, 1: parts 9-16
    pub bank: AtomicU8,
    /// Goes up when a keyboard has moved something
    pub rev: AtomicU32,
    pub asks: (Sender<Ask>, Receiver<Ask>),
}

impl Default for RackState {
    fn default() -> Self {
        Self { part: AtomicU8::new(0), drums: Default::default(), keys: Default::default(), performance: Default::default(), bank: Default::default(), rev: Default::default(), asks: crossbeam_channel::bounded(64) }
    }
}

impl RackState {
    /// The part whose sound the encoders move.
    pub fn part(&self) -> usize {
        (self.part.load(Ordering::Relaxed) as usize).min(NUM_CHANNELS - 1)
    }

    /// The part of a fader, encoder or button of the eight.
    pub fn of_bank(&self, i: usize) -> usize {
        (self.bank.load(Ordering::Relaxed).min(1) as usize * BANK + i).min(NUM_CHANNELS - 1)
    }

    pub fn ask(&self, a: Ask) {
        let _ = self.asks.0.try_send(a); // nobody reads them while the window is closed
    }

    fn moved(&self) {
        self.rev.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Look {
    /// Nothing there: a pattern that is empty
    #[default]
    Empty,
    /// It could sound
    Idle,
    /// Its sequencer is armed and waits
    Armed,
    /// It sounds, or plays
    Playing,
    /// A pattern that comes at the next bar
    Coming,
    Muted,
    /// A sound of the drums, to be played
    Sound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pad {
    pub look: Look,
    pub selected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RackView {
    pub playing: bool,
    pub pads: [Pad; PADS],
    /// Of the eight parts of the bank
    pub muted: [bool; BANK],
    /// The sequencer of the part shown is armed
    pub armed: bool,
}

/// Quieter than this, a part is not said to sound (peak, ten-thousandths)
const HEARD: u32 = 30;

pub fn view(core: &EngineCore) -> RackView {
    let (t, rack) = (&core.telemetry, &core.telemetry.rack);
    let channels = lock_unpoisoned(&core.shadow_channels);
    let at = rack.part();
    let mut v = RackView { playing: t.perf_playing.load(Ordering::Relaxed) || t.dm_playing.load(Ordering::Relaxed), armed: channels[at].mix.seq_enabled, ..Default::default() };
    v.muted = std::array::from_fn(|i| channels[rack.of_bank(i)].mix.mute);
    if rack.drums.load(Ordering::Relaxed) {
        drop(channels);
        let drum = core.drum_play();
        let (now, next, on) = (t.dm_pattern.load(Ordering::Relaxed) as usize, t.dm_pending.load(Ordering::Relaxed) as usize, t.dm_playing.load(Ordering::Relaxed));
        for i in 0..BANK {
            let full = drum.patterns[i].iter().flatten().any(|s| s.on);
            let look = match () {
                _ if on && i == next => Look::Coming,
                _ if on && i == now => Look::Playing,
                _ if full => Look::Idle,
                _ => Look::Empty,
            };
            v.pads[i] = Pad { look, selected: !on && i == now };
            v.pads[BANK + i] = Pad { look: Look::Sound, selected: false };
        }
        return v;
    }
    for (i, pad) in v.pads.iter_mut().enumerate() {
        let mix = &channels[i].mix;
        let look = match () {
            _ if mix.mute => Look::Muted,
            _ if t.ch_peaks[i].load(Ordering::Relaxed) > HEARD => Look::Playing,
            _ if mix.seq_enabled => Look::Armed,
            _ => Look::Idle,
        };
        *pad = Pad { look, selected: i == at };
    }
    v
}

/// For a small display: which part, its preset, and how its sequencer is; on DRUMS the pattern.
pub fn titles(core: &EngineCore, patterns: impl Fn(usize) -> String) -> [String; 3] {
    let rack = &core.telemetry.rack;
    if rack.drums.load(Ordering::Relaxed) {
        let k = core.telemetry.dm_pattern.load(Ordering::Relaxed) as usize;
        return ["Drum Machine".into(), patterns(k), format!("Pattern {}", (b'A' + k.min(7) as u8) as char)];
    }
    let at = rack.part();
    let ch = &lock_unpoisoned(&core.shadow_channels)[at];
    let how = match (ch.mix.mute, ch.mix.seq_enabled) {
        (true, _) => "Muted",
        (_, true) => "SEQ armed",
        _ => "",
    };
    [format!("Part {}", at + 1), ch.program.name.clone(), how.into()]
}

pub fn select_part(core: &EngineCore, part: usize) {
    let rack = &core.telemetry.rack;
    let part = part.min(NUM_CHANNELS - 1) as u8;
    rack.part.store(part, Ordering::Relaxed);
    rack.ask(Ask::Part(part));
}

/// The part before or after; from the last to the first.
pub fn step_part(core: &EngineCore, by: i32) {
    select_part(core, (core.telemetry.rack.part() as i32 + by).rem_euclid(NUM_CHANNELS as i32) as usize);
}

pub fn set_bank(core: &EngineCore, second: bool) {
    core.telemetry.rack.bank.store(second as u8, Ordering::Relaxed);
}

pub fn arm(core: &EngineCore) {
    core.telemetry.rack.ask(Ask::Arm);
}

/// A pad pressed. A sound of the drums goes on until [`release`] of what is returned.
pub fn press_pad(core: &EngineCore, i: usize, velocity: u8) -> Option<(usize, u8)> {
    let rack = &core.telemetry.rack;
    if !rack.drums.load(Ordering::Relaxed) {
        if i < NUM_CHANNELS {
            select_part(core, i);
        }
        return None;
    }
    if i < BANK {
        rack.ask(Ask::Pattern(i as u8));
        return None;
    }
    let track = *core.drum_play().tracks.get(i - BANK)?;
    let held = (track.part as usize, track.note);
    core.send(AudioCommand::AuditionOn { channel: held.0, note: held.1, velocity: velocity.max(1) });
    Some(held)
}

pub fn release(core: &EngineCore, held: (usize, u8)) {
    core.send(AudioCommand::AuditionOff { channel: held.0, note: held.1 });
}

fn change_mix(core: &EngineCore, part: usize, change: impl FnOnce(&mut ChannelMix)) {
    let mut channels = lock_unpoisoned(&core.shadow_channels);
    let Some(ch) = channels.get_mut(part) else { return };
    change(&mut ch.mix);
    core.send(AudioCommand::SetChannelMix { channel: part, mix: ch.mix });
    core.telemetry.rack.moved();
}

pub fn toggle_mute(core: &EngineCore, part: usize) {
    change_mix(core, part, |m| m.mute = !m.mute);
}

/// 0..1, as the faders of the PERFORMANCE.
pub fn volume(core: &EngineCore, part: usize) -> f32 {
    lock_unpoisoned(&core.shadow_channels).get(part).map_or(0.0, |c| (c.mix.level / LEVEL_MAX).clamp(0.0, 1.0))
}

pub fn set_volume(core: &EngineCore, part: usize, value: f32) {
    if value.is_finite() {
        change_mix(core, part, |m| m.level = value.clamp(0.0, 1.0) * LEVEL_MAX);
    }
}

/// What a keyboard may have changed, for the page: every mix, and the sound of the part shown.
#[derive(Debug, Clone, Serialize)]
pub struct Changed {
    pub mixes: Vec<ChannelMix>,
    pub master: f32,
    pub part: usize,
    pub filter: ZPlaneParams,
    pub fx: PresetFxConfig,
    pub synth: SynthConfig,
    pub env1: EnvParams,
}

pub fn changed(core: &EngineCore) -> Changed {
    let master = lock_unpoisoned(&core.shadow_bus_cfg).master_gain;
    let part = core.telemetry.rack.part();
    let channels = lock_unpoisoned(&core.shadow_channels);
    let p = &channels[part].program;
    Changed { mixes: channels.iter().map(|c| c.mix).collect(), master, part, filter: p.filter, fx: p.fx, synth: p.synth, env1: p.env1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perf_controls::{knobs, set_knob, KnobPage, PerfParam};
    use crate::voice_engine::ChannelRuntime;

    #[test]
    fn a_keyboard_plays_the_rack() {
        let core = EngineCore::new(std::array::from_fn(|_| ChannelRuntime::default()), false);
        let rack = &core.telemetry.rack;
        let asked = || rack.asks.1.try_iter().collect::<Vec<_>>();
        // pads: the parts
        assert_eq!(press_pad(&core, 4, 100), None);
        assert_eq!((rack.part(), asked()), (4, vec![Ask::Part(4)]));
        assert!(view(&core).pads[4].selected && view(&core).pads.iter().filter(|p| p.selected).count() == 1);
        step_part(&core, 1);
        assert_eq!(titles(&core, |_| String::new())[0], "Part 6");
        (0..11).for_each(|_| step_part(&core, 1));
        assert_eq!(rack.part(), 0, "round the end");
        step_part(&core, -1);
        assert_eq!(rack.part(), 15);
        // volumes and mutes of a bank
        set_bank(&core, true);
        assert_eq!((rack.of_bank(0), rack.of_bank(7)), (8, 15));
        set_volume(&core, rack.of_bank(2), 0.5);
        toggle_mute(&core, rack.of_bank(2));
        let v = view(&core);
        assert!((volume(&core, 10) - 0.5).abs() < 1e-3 && v.muted[2] && v.pads[10].look == Look::Muted);
        assert!(changed(&core).mixes[10].mute && rack.rev.load(Ordering::Relaxed) == 2);
        // encoders: eight of the part shown, or one for each part of the bank
        let k = knobs(&core, KnobPage::Part);
        assert!(k.iter().flatten().count() == 8 && k[0].as_ref().unwrap().param == PerfParam::Cutoff);
        set_knob(&core, KnobPage::Part, 1, 1.0);
        set_knob(&core, KnobPage::Pan, 7, 1.0);
        let c = changed(&core);
        assert!(c.part == 15 && (c.filter.resonance - 0.95).abs() < 1e-3 && c.mixes[15].pan == 1.0 && c.mixes[7].pan == 0.0);
        assert_eq!(rack.rev.load(Ordering::Relaxed), 4);
        // DRUMS: patterns above, sounds below
        rack.drums.store(true, Ordering::Relaxed);
        asked();
        assert_eq!((press_pad(&core, 2, 90), asked()), (None, vec![Ask::Pattern(2)]));
        assert_eq!((press_pad(&core, 9, 90), asked()), (Some((9, 38)), vec![]), "the snare");
        assert_eq!(knobs(&core, KnobPage::Part)[0].as_ref().unwrap().pad, 9, "the encoders are on the drums");
        assert!(view(&core).pads[8..].iter().all(|p| p.look == Look::Sound));
    }
}
