//! Per-channel step sequencer.
//!
//! `SeqPattern` is part of a `ChannelProgram`, so a sequence is saved and loaded with
//! its preset. `SeqRuntime` is the playback state that lives in the audio thread
//! (`RtDspState`): the clock is counted in samples, so steps land sample-accurately
//! and never depend on the UI. Generation happens in the UI (port of the
//! sycore-refactor seq-gen); the engine only plays what it is given.

use crate::modulation_matrix::SeqPRoute;
use serde::{Deserialize, Serialize};

pub const SEQ_MAX_STEPS: usize = 64;
pub const SEQ_MAX_NOTES: usize = 4;
/// Parameters per step (SEQ P1..P8 sources of the Modulation Matrix).
pub const SEQ_PARAMS: usize = 8;
/// Telemetry value of a channel whose sequencer is stopped.
pub const SEQ_STEP_STOPPED: u8 = 255;
/// Telemetry value of a channel without a MIDI trigger.
pub const SEQ_TRIGGER_NONE: u16 = 0xFFFF;
/// Trigger channel value meaning "any MIDI channel".
pub const SEQ_TRIGGER_ANY_CH: u8 = 16;

fn d_notes() -> Vec<u8> {
    vec![60]
}
fn d_velocity() -> u8 {
    100
}
fn d_gate() -> u8 {
    75
}
fn d_probability() -> u8 {
    100
}
fn d_params() -> [u8; SEQ_PARAMS] {
    [64; SEQ_PARAMS]
}
fn d_length() -> u8 {
    16
}
fn d_root() -> u8 {
    60
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SeqStep {
    #[serde(default)]
    pub active: bool,
    /// 1..=4 MIDI notes (a chord when more than one).
    #[serde(default = "d_notes")]
    pub notes: Vec<u8>,
    #[serde(default = "d_velocity")]
    pub velocity: u8,
    /// Note length, % of the step (1..=100).
    #[serde(default = "d_gate")]
    pub gate: u8,
    /// Held into the next step (legato: the next notes start before these end).
    #[serde(default)]
    pub tie: bool,
    /// TIE length in steps: the notes are held through this many steps and overlap the step
    /// after them (legato). 0 = `tie` alone decides (1 step).
    #[serde(default)]
    pub tie_steps: u8,
    #[serde(default)]
    pub accent: bool,
    /// Chance the step plays, % (0..=100).
    #[serde(default = "d_probability")]
    pub probability: u8,
    /// P1..P8, 0..=127: read by the SEQ P1..P8 modulation sources while the step plays.
    #[serde(default = "d_params")]
    pub params: [u8; SEQ_PARAMS],
}

impl SeqStep {
    /// Steps the notes are held for (0 = not tied).
    pub fn tie_len(&self) -> u8 {
        if self.tie_steps > 0 {
            self.tie_steps
        } else {
            u8::from(self.tie)
        }
    }
}

impl Default for SeqStep {
    fn default() -> Self {
        Self {
            active: false,
            notes: d_notes(),
            velocity: d_velocity(),
            gate: d_gate(),
            tie: false,
            tie_steps: 0,
            accent: false,
            probability: d_probability(),
            params: d_params(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SeqRate {
    Div1_128,
    Div1_64T,
    Div1_64,
    Div1_64D,
    Div1_32T,
    Div1_32,
    Div1_32D,
    #[default]
    Div1_16,
    Div1_16T,
    Div1_16D,
    Div1_8,
    Div1_8T,
    Div1_8D,
    Div1_4,
    Div1_4T,
    Div1_4D,
    Div1_2,
    Div1_2D,
    Div1_1,
    Div2_1,
    Div3_1,
    Div4_1,
}

impl SeqRate {
    /// Step length in quarter notes (beats): T = triplet (2/3), D = dotted (3/2).
    pub fn quarters(self) -> f64 {
        match self {
            SeqRate::Div1_128 => 1.0 / 32.0,
            SeqRate::Div1_64T => 1.0 / 24.0,
            SeqRate::Div1_64 => 1.0 / 16.0,
            SeqRate::Div1_64D => 3.0 / 32.0,
            SeqRate::Div1_32T => 1.0 / 12.0,
            SeqRate::Div1_32 => 1.0 / 8.0,
            SeqRate::Div1_32D => 3.0 / 16.0,
            SeqRate::Div1_16 => 0.25,
            SeqRate::Div1_16T => 1.0 / 6.0,
            SeqRate::Div1_16D => 3.0 / 8.0,
            SeqRate::Div1_8 => 0.5,
            SeqRate::Div1_8T => 1.0 / 3.0,
            SeqRate::Div1_8D => 0.75,
            SeqRate::Div1_4 => 1.0,
            SeqRate::Div1_4T => 2.0 / 3.0,
            SeqRate::Div1_4D => 1.5,
            SeqRate::Div1_2 => 2.0,
            SeqRate::Div1_2D => 3.0,
            SeqRate::Div1_1 => 4.0,
            SeqRate::Div2_1 => 8.0,
            SeqRate::Div3_1 => 12.0,
            SeqRate::Div4_1 => 16.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SeqDirection {
    #[default]
    Forward,
    Reverse,
    PingPong,
    Random,
}

/// What starts and stops the sequence (the PLAY button and a learned trigger always work too).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SeqTriggerMode {
    /// PLAY / STOP and the learned MIDI trigger only.
    #[default]
    Manual,
    /// MIDI transport: Start / Continue start it, Stop stops it.
    Transport,
    /// A note held on the channel starts it, releasing the last note stops it.
    Key,
}

/// How the sequence's pitch reacts to the notes received on the channel.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SeqKeyMode {
    /// The sequence keeps its own key.
    #[default]
    Stay,
    /// The last note received transposes the sequence by (note - root_note).
    Follow,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum SeqTriggerKind {
    Cc,
    Note,
}

/// The MIDI message (learned) that starts / stops the sequence.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct SeqTrigger {
    pub kind: SeqTriggerKind,
    /// CC number or note number.
    pub number: u8,
    /// MIDI channel 0..=15, or 16 = any.
    pub channel: u8,
}

impl SeqTrigger {
    /// Packs the trigger for lock-free telemetry: number (7 bits), channel (5 bits), kind (bit 12).
    pub fn encode(t: Option<SeqTrigger>) -> u16 {
        match t {
            None => SEQ_TRIGGER_NONE,
            Some(t) => {
                let kind = if t.kind == SeqTriggerKind::Note { 1u16 } else { 0 };
                (t.number as u16 & 0x7F)
                    | ((t.channel.min(SEQ_TRIGGER_ANY_CH) as u16) << 7)
                    | (kind << 12)
            }
        }
    }

    pub fn decode(v: u16) -> Option<SeqTrigger> {
        if v == SEQ_TRIGGER_NONE {
            return None;
        }
        Some(SeqTrigger {
            kind: if (v >> 12) & 1 == 1 {
                SeqTriggerKind::Note
            } else {
                SeqTriggerKind::Cc
            },
            number: (v & 0x7F) as u8,
            channel: ((v >> 7) & 0x1F) as u8,
        })
    }

    pub fn matches(&self, kind: SeqTriggerKind, number: u8, midi_channel: usize) -> bool {
        self.kind == kind
            && self.number == number
            && (self.channel == SEQ_TRIGGER_ANY_CH || self.channel as usize == midi_channel)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SeqPattern {
    /// Steps played, 1..=64 (pages of 16 in the UI).
    #[serde(default = "d_length")]
    pub length: u8,
    #[serde(default)]
    pub rate: SeqRate,
    /// 0.0..=0.5: every second step is delayed by this share of a step.
    #[serde(default)]
    pub swing: f32,
    #[serde(default)]
    pub direction: SeqDirection,
    /// Semitones added to every note.
    #[serde(default)]
    pub transpose: i8,
    #[serde(default)]
    pub steps: Vec<SeqStep>,
    #[serde(default)]
    pub trigger: Option<SeqTrigger>,
    #[serde(default)]
    pub trigger_mode: SeqTriggerMode,
    #[serde(default)]
    pub key_mode: SeqKeyMode,
    /// Where P1..P8 act (destination + amount), independent of the preset's matrix.
    #[serde(default)]
    pub p_routes: [SeqPRoute; 8],
    /// Note the sequence is written in: with Follow, this note plays it untransposed.
    #[serde(default = "d_root")]
    pub root_note: u8,
    /// Generator settings, kept with the preset for the UI (not used by the engine).
    #[serde(default)]
    pub gen: serde_json::Value,
}

impl Default for SeqPattern {
    fn default() -> Self {
        Self {
            length: d_length(),
            rate: SeqRate::default(),
            swing: 0.0,
            direction: SeqDirection::default(),
            transpose: 0,
            steps: Vec::new(),
            trigger: None,
            trigger_mode: SeqTriggerMode::default(),
            key_mode: SeqKeyMode::default(),
            root_note: d_root(),
            p_routes: [SeqPRoute::default(); 8],
            gen: serde_json::Value::Null,
        }
    }
}

impl SeqPattern {
    /// External clock (24 PPQN): where step number `count` (since start) begins, in ticks from
    /// the start, swing included (odd steps are delayed by `swing` of a step).
    pub fn step_start_ticks(&self, count: u64) -> f64 {
        let tps = self.rate.quarters() * 24.0;
        let swing = self.swing.clamp(0.0, 0.5) as f64;
        count as f64 * tps + if count % 2 == 1 { swing * tps } else { 0.0 }
    }

    /// Notes received on the channel drive the sequence (they don't play on their own).
    pub fn takes_notes(&self) -> bool {
        self.trigger_mode == SeqTriggerMode::Key || self.key_mode == SeqKeyMode::Follow
    }

    /// Clamps values into range and pads / trims the steps to 64.
    pub fn normalize(&mut self) {
        self.length = self.length.clamp(1, SEQ_MAX_STEPS as u8);
        self.swing = if self.swing.is_finite() { self.swing.clamp(0.0, 0.5) } else { 0.0 };
        self.transpose = self.transpose.clamp(-48, 48);
        self.root_note = self.root_note.min(127);
        for r in &mut self.p_routes {
            r.amount = if r.amount.is_finite() { r.amount.clamp(-1.0, 1.0) } else { 0.0 };
        }
        self.steps.resize_with(SEQ_MAX_STEPS, SeqStep::default);
        for s in &mut self.steps {
            s.notes.truncate(SEQ_MAX_NOTES);
            for n in &mut s.notes {
                *n = (*n).min(127);
            }
            if s.notes.is_empty() {
                s.notes.push(60);
            }
            s.tie_steps = s.tie_steps.min((SEQ_MAX_STEPS - 1) as u8);
            s.velocity = s.velocity.clamp(1, 127);
            s.gate = s.gate.clamp(1, 100);
            s.probability = s.probability.min(100);
            for v in &mut s.params {
                *v = (*v).min(127);
            }
        }
        if let Some(t) = &mut self.trigger {
            t.number = t.number.min(127);
            t.channel = t.channel.min(SEQ_TRIGGER_ANY_CH);
        }
    }

    /// Length of step number `count` (since start) in samples, swing applied to every second step.
    pub fn step_samples(&self, bpm: f32, sample_rate: f32, count: u64) -> f64 {
        let base = 60.0 / (bpm.clamp(20.0, 400.0) as f64) * sample_rate as f64 * self.rate.quarters();
        let swing = self.swing.clamp(0.0, 0.5) as f64;
        if count % 2 == 0 {
            base * (1.0 + swing)
        } else {
            base * (1.0 - swing)
        }
    }
}

/// Metric weight of a step in its 16-step bar: 1 of the bar 5, half bar 4, beats 3, 8ths 2, 16ths 1.
pub fn metric_weight(step: usize) -> u8 {
    let p = step % 16;
    if p == 0 {
        5
    } else if p % 8 == 0 {
        4
    } else if p % 4 == 0 {
        3
    } else if p % 2 == 0 {
        2
    } else {
        1
    }
}

impl SeqPattern {
    /// Live SEQ DENSITY (0.0..=1.0, applied while playing, the pattern unchanged): in the bar of
    /// step `idx`, only the strongest `round(density * active)` active steps play; weaker steps
    /// (16ths, then 8ths, beats...) drop out first, an earlier step winning a tie.
    pub fn density_keeps(&self, idx: usize, density: f32) -> bool {
        if density >= 0.999 {
            return true;
        }
        if density <= 0.001 {
            return false;
        }
        let len = (self.length as usize).clamp(1, SEQ_MAX_STEPS);
        let bar = idx / 16 * 16;
        let end = (bar + 16).min(len);
        let active = |i: usize| self.steps.get(i).map(|s| s.active).unwrap_or(false);
        if !active(idx) {
            return false;
        }
        let mut count = 0usize;
        let mut rank = 0usize; // active steps of the bar stronger than idx
        let w_idx = metric_weight(idx);
        for i in bar..end {
            if !active(i) {
                continue;
            }
            count += 1;
            let w = metric_weight(i);
            if i != idx && (w > w_idx || (w == w_idx && i < idx)) {
                rank += 1;
            }
        }
        let keep = (density * count as f32).round() as usize;
        rank < keep
    }
}

/// Playback state of one channel's sequencer (audio thread, no allocation).
#[derive(Debug, Clone, Copy)]
pub struct SeqRuntime {
    pub playing: bool,
    /// Index of the step playing now (-1 before the first one).
    pub pos: i32,
    /// Ping-pong direction, +1 / -1.
    pub pp_dir: i32,
    /// Steps played since start (swing parity).
    pub count: u64,
    /// Samples until the next step.
    pub to_next: f64,
    /// Notes sounding now and samples until they end (< 0: held until the next step).
    pub held: [u8; SEQ_MAX_NOTES],
    pub held_n: usize,
    pub off_in: f64,
    /// Keys held on the channel (bit per MIDI note), for Key trigger / Follow.
    pub keys: u128,
    /// Semitones from the last key received (Follow).
    pub key_transpose: i32,
    /// External clock position (in ticks, fractional) when this sequence started.
    pub start_tick: f64,
    /// Steps still covered by a tie (they don't play; the tied notes go on).
    pub tie_left: u8,
    rng: u32,
}

impl SeqRuntime {
    pub fn new(seed: u32) -> Self {
        Self {
            playing: false,
            pos: -1,
            pp_dir: 1,
            count: 0,
            to_next: 0.0,
            held: [0; SEQ_MAX_NOTES],
            held_n: 0,
            off_in: -1.0,
            keys: 0,
            key_transpose: 0,
            start_tick: 0.0,
            tie_left: 0,
            rng: seed | 1,
        }
    }

    /// Starts from the first step (it plays at once).
    pub fn start(&mut self) {
        self.playing = true;
        self.pos = -1;
        self.pp_dir = 1;
        self.count = 0;
        self.to_next = 0.0;
        self.off_in = -1.0;
        self.tie_left = 0;
    }

    /// xorshift32, 0.0..1.0
    pub fn rand(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Moves to the next step for `dir` over `len` steps and returns its index.
    pub fn advance(&mut self, dir: SeqDirection, len: usize) -> usize {
        let len = len.clamp(1, SEQ_MAX_STEPS) as i32;
        let next = match dir {
            SeqDirection::Forward => (self.pos + 1).rem_euclid(len),
            SeqDirection::Reverse => {
                if self.pos < 0 {
                    len - 1
                } else {
                    (self.pos - 1).rem_euclid(len)
                }
            }
            SeqDirection::PingPong => {
                if len == 1 {
                    0
                } else if self.pos < 0 {
                    self.pp_dir = 1;
                    0
                } else {
                    let mut n = self.pos + self.pp_dir;
                    if n >= len {
                        self.pp_dir = -1;
                        n = len - 2;
                    } else if n < 0 {
                        self.pp_dir = 1;
                        n = 1;
                    }
                    n.clamp(0, len - 1)
                }
            }
            SeqDirection::Random => (self.rand() * len as f32) as i32 % len,
        };
        self.pos = next;
        next as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tie_length_from_old_and_new_fields() {
        let mut st = SeqStep::default();
        assert_eq!(st.tie_len(), 0);
        st.tie = true; // presets saved before TIE STEPS
        assert_eq!(st.tie_len(), 1);
        st.tie_steps = 3;
        assert_eq!(st.tie_len(), 3);
        let old: SeqStep = serde_json::from_str(r#"{"active":true,"notes":[60],"tie":true}"#).unwrap();
        assert_eq!(old.tie_len(), 1);
    }

    #[test]
    fn step_length_and_swing() {
        let p = SeqPattern::default(); // 1/16, no swing
        // 120 BPM, 48 kHz: a quarter = 24000 samples, a 16th = 6000
        assert!((p.step_samples(120.0, 48000.0, 0) - 6000.0).abs() < 1e-6);
        let mut s = p.clone();
        s.swing = 0.25;
        let pair = s.step_samples(120.0, 48000.0, 0) + s.step_samples(120.0, 48000.0, 1);
        assert!((pair - 12000.0).abs() < 1e-6, "swing keeps the pair length");
        assert!(s.step_samples(120.0, 48000.0, 0) > s.step_samples(120.0, 48000.0, 1));
    }

    #[test]
    fn clock_ticks_per_step() {
        let mut p = SeqPattern::default(); // 1/16 = 6 ticks
        assert_eq!(p.step_start_ticks(0), 0.0);
        assert_eq!(p.step_start_ticks(4), 24.0); // a beat later
        p.swing = 0.5;
        assert_eq!(p.step_start_ticks(1), 9.0); // 6 + half a step
        p.swing = 0.0;
        p.rate = SeqRate::Div1_128; // 0.75 ticks: fractional positions work too
        assert!((p.step_start_ticks(4) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn all_rates() {
        // 120 BPM, 48 kHz: a beat = 24000 samples
        let len = |r: SeqRate| SeqPattern { rate: r, ..Default::default() }.step_samples(120.0, 48000.0, 0);
        assert!((len(SeqRate::Div1_128) - 750.0).abs() < 1e-6);
        assert!((len(SeqRate::Div1_64T) - 1000.0).abs() < 1e-6);
        assert!((len(SeqRate::Div1_16D) - 9000.0).abs() < 1e-6);
        assert!((len(SeqRate::Div1_4T) - 16000.0).abs() < 1e-6);
        assert!((len(SeqRate::Div4_1) - 384000.0).abs() < 1e-6);
        let old: SeqRate = serde_json::from_str("\"Div1_8T\"").unwrap();
        assert_eq!(old, SeqRate::Div1_8T);
    }

    #[test]
    fn directions() {
        let mut r = SeqRuntime::new(7);
        let seq: Vec<usize> = (0..6).map(|_| r.advance(SeqDirection::Forward, 4)).collect();
        assert_eq!(seq, vec![0, 1, 2, 3, 0, 1]);
        let mut r = SeqRuntime::new(7);
        let seq: Vec<usize> = (0..6).map(|_| r.advance(SeqDirection::Reverse, 4)).collect();
        assert_eq!(seq, vec![3, 2, 1, 0, 3, 2]);
        let mut r = SeqRuntime::new(7);
        let seq: Vec<usize> = (0..8).map(|_| r.advance(SeqDirection::PingPong, 4)).collect();
        assert_eq!(seq, vec![0, 1, 2, 3, 2, 1, 0, 1]);
        let mut r = SeqRuntime::new(7);
        assert!((0..100).all(|_| r.advance(SeqDirection::Random, 5) < 5));
    }

    #[test]
    fn modes_default_and_notes() {
        let mut p: SeqPattern = serde_json::from_str("{}").unwrap();
        assert_eq!(p.trigger_mode, SeqTriggerMode::Manual);
        assert_eq!(p.key_mode, SeqKeyMode::Stay);
        assert_eq!(p.root_note, 60);
        assert!(!p.takes_notes());
        p.key_mode = SeqKeyMode::Follow;
        assert!(p.takes_notes());
        p.key_mode = SeqKeyMode::Stay;
        p.trigger_mode = SeqTriggerMode::Key;
        assert!(p.takes_notes());
    }

    #[test]
    fn density_thins_the_weakest_steps_first() {
        let mut p = SeqPattern { length: 16, ..Default::default() };
        p.normalize();
        for s in &mut p.steps[..16] {
            s.active = true;
        }
        let playing = |p: &SeqPattern, d: f32| (0..16).filter(|&i| p.density_keeps(i, d)).collect::<Vec<_>>();
        assert_eq!(playing(&p, 1.0).len(), 16);
        assert_eq!(playing(&p, 0.0).len(), 0);
        assert_eq!(playing(&p, 0.25), vec![0, 4, 8, 12]); // beats stay
        assert_eq!(playing(&p, 0.5), vec![0, 2, 4, 6, 8, 10, 12, 14]); // 8ths stay
        assert_eq!(playing(&p, 1.0 / 16.0), vec![0]); // the 1 of the bar last
        // only active steps count: 16ths 1,3,5,7 + the 1 of the bar
        let mut q = SeqPattern { length: 16, ..Default::default() };
        q.normalize();
        for i in [0, 1, 3, 5, 7] {
            q.steps[i].active = true;
        }
        assert_eq!(playing(&q, 0.4), vec![0, 1]);
    }

    #[test]
    fn trigger_roundtrip() {
        for t in [
            SeqTrigger { kind: SeqTriggerKind::Cc, number: 80, channel: 0 },
            SeqTrigger { kind: SeqTriggerKind::Note, number: 127, channel: 15 },
            SeqTrigger { kind: SeqTriggerKind::Cc, number: 0, channel: SEQ_TRIGGER_ANY_CH },
        ] {
            assert_eq!(SeqTrigger::decode(SeqTrigger::encode(Some(t))), Some(t));
        }
        assert_eq!(SeqTrigger::decode(SeqTrigger::encode(None)), None);
    }

    #[test]
    fn old_presets_load_with_an_empty_sequence() {
        let p: SeqPattern = serde_json::from_str("{}").unwrap();
        assert_eq!(p.length, 16);
        let mut p = p;
        p.normalize();
        assert_eq!(p.steps.len(), SEQ_MAX_STEPS);
        assert!(p.steps.iter().all(|s| !s.active));
    }
}
