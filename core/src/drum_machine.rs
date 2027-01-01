//! DRUM MACHINE: 11 tracks x 16 steps, 8 patterns (A–H), fill, chain, autofill, repeater.
//!
//! Each track plays one MIDI note on a part (default part 10 with the GM drum map), so the
//! drum sounds are the part's preset: a kit of samples (one key zone per track) or any synth.
//! `DrumConfig` is the full, saved state (names, UI settings); `DrumPlay` is the plain copy the
//! audio thread plays; `DrumRuntime` is the sample-accurate player (no allocation).

use serde::{Deserialize, Serialize};

pub const DM_TRACKS: usize = 11;
pub const DM_STEPS: usize = 16;
pub const DM_PATTERNS: usize = 8;
pub const DM_CHAIN: usize = 8;
/// Default drum part: part 10 (index 9), the GM drum channel.
pub const DM_DEFAULT_PART: u8 = 9;

/// Track roles (by index) and their GM notes.
pub const DM_TRACK_NAMES: [&str; DM_TRACKS] =
    ["Kick", "Snare", "Clap", "Closed HH", "Open HH", "Low Tom", "High Tom", "Cymbal", "Rim Shot", "Cowbell", "Tambourine"];
pub const DM_TRACK_NOTES: [u8; DM_TRACKS] = [36, 38, 39, 42, 46, 45, 50, 49, 37, 56, 54];
pub const T_KICK: usize = 0;
pub const T_SNARE: usize = 1;
pub const T_CLAP: usize = 2;
pub const T_CHH: usize = 3;
pub const T_OHH: usize = 4;
pub const T_LTOM: usize = 5;
pub const T_HTOM: usize = 6;
pub const T_CYM: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DmStep {
    pub on: bool,
    #[serde(default = "d_vel")]
    pub vel: u8,
    #[serde(default)]
    pub accent: bool,
    /// Hits per step, 1..=4
    #[serde(default = "d_one")]
    pub ratchet: u8,
    /// TIE: the note is held this many 16ths (4 = one beat), 0..=16; 0 = a short hit
    #[serde(default)]
    pub tie: u8,
}
fn d_vel() -> u8 {
    100
}
fn d_one() -> u8 {
    1
}
impl Default for DmStep {
    fn default() -> Self {
        Self { on: false, vel: 100, accent: false, ratchet: 1, tie: 0 }
    }
}
impl DmStep {
    pub fn hit(vel: u8) -> Self {
        Self { on: true, vel, accent: false, ratchet: 1, tie: 0 }
    }
}

pub type DmSteps = [[DmStep; DM_STEPS]; DM_TRACKS];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DmPattern {
    /// Slot name (up to 16 characters), e.g. "Verse"
    #[serde(default)]
    pub name: String,
    pub steps: DmSteps,
    /// Steps per track, 1..=16 (polymetry)
    pub lengths: [u8; DM_TRACKS],
}
impl Default for DmPattern {
    fn default() -> Self {
        Self { name: String::new(), steps: [[DmStep::default(); DM_STEPS]; DM_TRACKS], lengths: [16; DM_TRACKS] }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DmTrack {
    pub name: String,
    /// Part 0..15 the track plays
    pub part: u8,
    pub note: u8,
    /// 0..1, scales the velocity
    pub volume: f32,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub solo: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FillMode {
    /// At once, to the end of this bar
    Now,
    /// Armed, then the whole next bar
    #[default]
    Bar,
}

/// The full, saved Drum Machine state (presets, autosave, UI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrumConfig {
    pub tracks: [DmTrack; DM_TRACKS],
    pub patterns: [DmPattern; DM_PATTERNS],
    /// One-bar fill pattern
    pub fill: DmSteps,
    /// Pattern being edited / selected (0..7)
    pub active: u8,
    /// Chain slots: pattern 0..7 or -1 (empty)
    pub chain: [i8; DM_CHAIN],
    pub chain_on: bool,
    pub autofill_on: bool,
    pub autofill_bars: u16,
    /// Autofill plays a newly generated fill each time (otherwise the fill pattern)
    #[serde(default = "d_true")]
    pub autofill_new: bool,
    /// 0..0.5 of a 16th: every second 16th is delayed
    pub swing: f32,
    /// 0..1, scales every velocity
    pub master: f32,
    /// REPEAT on, and its division (2, 3 or 4 hits per step)
    pub repeat_on: bool,
    pub repeat_div: u8,
    /// Semitones added to every track's note, -24..+48
    pub transpose: i8,
    /// Pattern switches while playing wait for the next bar
    pub sync_retrig: bool,
    /// MIDI Start / Stop (and the DAW transport) start / stop the Drum Machine
    #[serde(default = "d_true")]
    pub follow_transport: bool,
    /// And the other way: its own PLAY / STOP start / stop the sequencers too (not asked for in a
    /// PERFORMANCE that is on, where they always go together)
    #[serde(default = "d_true")]
    pub lead_seqs: bool,
    pub fill_mode: FillMode,
    pub stop_at_end: bool,
    pub stop_with_fill: bool,
    /// Generator settings (UI): style, Simple / Complex, output to the fill
    #[serde(default)]
    pub style: String,
    #[serde(default = "d_true")]
    pub complex: bool,
    /// Fill SAVE step range (1..16)
    #[serde(default = "d_range")]
    pub fill_range: [u8; 2],
    #[serde(default)]
    pub preset_name: String,
    /// GROOVE amount of the generators / HUMANIZE (UI), 0..1
    #[serde(default = "d_half")]
    pub humanize: f32,
}
fn d_half() -> f32 {
    0.5
}
fn d_true() -> bool {
    true
}
fn d_range() -> [u8; 2] {
    [1, 16]
}

impl Default for DrumConfig {
    fn default() -> Self {
        let tracks = std::array::from_fn(|i| DmTrack {
            name: DM_TRACK_NAMES[i].to_string(),
            part: DM_DEFAULT_PART,
            note: DM_TRACK_NOTES[i],
            volume: 0.85,
            mute: false,
            solo: false,
        });
        let mut patterns: [DmPattern; DM_PATTERNS] = std::array::from_fn(|_| DmPattern::default());
        // a playable start: a basic beat on A
        let a = &mut patterns[0].steps;
        for s in [0, 4, 8, 12] {
            a[T_KICK][s] = DmStep::hit(110);
        }
        for s in [4, 12] {
            a[T_SNARE][s] = DmStep::hit(105);
        }
        for s in (0..16).step_by(2) {
            a[T_CHH][s] = DmStep::hit(if s % 4 == 0 { 92 } else { 70 });
        }
        Self {
            tracks,
            patterns,
            fill: [[DmStep::default(); DM_STEPS]; DM_TRACKS],
            active: 0,
            chain: [-1; DM_CHAIN],
            chain_on: false,
            autofill_on: false,
            autofill_bars: 4,
            autofill_new: true,
            swing: 0.0,
            master: 0.9,
            repeat_on: false,
            repeat_div: 2,
            transpose: 0,
            sync_retrig: true,
            follow_transport: true,
            lead_seqs: true,
            fill_mode: FillMode::Bar,
            stop_at_end: false,
            stop_with_fill: false,
            style: "House".to_string(),
            complex: true,
            fill_range: [1, 16],
            preset_name: String::new(),
            humanize: 0.5,
        }
    }
}

impl DrumConfig {
    /// Clamps every value into range.
    pub fn sanitize(mut self) -> Self {
        for t in self.tracks.iter_mut() {
            t.part = t.part.min(15);
            t.note = t.note.min(127);
            t.volume = if t.volume.is_finite() { t.volume.clamp(0.0, 1.0) } else { 0.85 };
            t.name.truncate(24);
        }
        let fix = |s: &mut DmStep| {
            s.vel = s.vel.clamp(1, 127);
            s.ratchet = s.ratchet.clamp(1, 4);
            s.tie = s.tie.min(DM_STEPS as u8);
        };
        for p in self.patterns.iter_mut() {
            p.name = p.name.chars().take(16).collect();
            for l in p.lengths.iter_mut() {
                *l = (*l).clamp(1, DM_STEPS as u8);
            }
            p.steps.iter_mut().flatten().for_each(fix);
        }
        self.fill.iter_mut().flatten().for_each(fix);
        self.active = self.active.min(DM_PATTERNS as u8 - 1);
        for c in self.chain.iter_mut() {
            if *c >= DM_PATTERNS as i8 {
                *c = -1;
            }
        }
        self.autofill_bars = self.autofill_bars.clamp(1, 128);
        self.swing = if self.swing.is_finite() { self.swing.clamp(0.0, 0.5) } else { 0.0 };
        self.master = if self.master.is_finite() { self.master.clamp(0.0, 1.0) } else { 0.9 };
        self.repeat_div = self.repeat_div.clamp(2, 4);
        self.transpose = self.transpose.clamp(-24, 48);
        self.fill_range = [self.fill_range[0].clamp(1, 16), self.fill_range[1].clamp(1, 16)];
        self.humanize = if self.humanize.is_finite() { self.humanize.clamp(0.0, 1.0) } else { 0.5 };
        self
    }

    pub fn to_play(&self) -> DrumPlay {
        let any_solo = self.tracks.iter().any(|t| t.solo);
        DrumPlay {
            tracks: std::array::from_fn(|i| {
                let t = &self.tracks[i];
                DmTrackPlay {
                    part: t.part.min(15),
                    note: (t.note as i16 + self.transpose as i16).clamp(0, 127) as u8,
                    volume: t.volume,
                    audible: !t.mute && (!any_solo || t.solo),
                }
            }),
            patterns: std::array::from_fn(|p| self.patterns[p].steps),
            lengths: std::array::from_fn(|p| self.patterns[p].lengths),
            fill: self.fill,
            chain: self.chain,
            chain_on: self.chain_on,
            autofill_on: self.autofill_on,
            autofill_bars: self.autofill_bars.max(1),
            autofill_new: self.autofill_new,
            swing: self.swing,
            master: self.master,
            repeat: if self.repeat_on { self.repeat_div.clamp(2, 4) } else { 0 },
            follow_transport: self.follow_transport,
            lead_seqs: self.lead_seqs,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DmTrackPlay {
    pub part: u8,
    /// Transpose included
    pub note: u8,
    pub volume: f32,
    /// Not muted, and soloed when any track is
    pub audible: bool,
}

/// What the audio thread plays (no heap data).
#[derive(Debug, Clone, Copy)]
pub struct DrumPlay {
    pub tracks: [DmTrackPlay; DM_TRACKS],
    pub patterns: [DmSteps; DM_PATTERNS],
    pub lengths: [[u8; DM_TRACKS]; DM_PATTERNS],
    pub fill: DmSteps,
    pub chain: [i8; DM_CHAIN],
    pub chain_on: bool,
    pub autofill_on: bool,
    pub autofill_bars: u16,
    pub autofill_new: bool,
    pub swing: f32,
    pub master: f32,
    /// 0 = off, else hits per step (overrides the ratchets)
    pub repeat: u8,
    pub follow_transport: bool,
    pub lead_seqs: bool,
}

impl Default for DrumPlay {
    fn default() -> Self {
        DrumConfig::default().to_play()
    }
}

/// As the sequencers' DENSITY: of a track's hits only the strongest `round(density * hits)` play (the
/// place in the bar decides, then the velocity, then who comes first).
fn density_keeps(steps: &[DmStep], at: usize, density: f32) -> bool {
    if density >= 0.999 {
        return true;
    }
    let weight = |i: usize| (crate::sequencer::metric_weight(i), steps[i].accent, steps[i].vel);
    let mine = weight(at);
    let hits = steps.iter().filter(|s| s.on).count();
    let stronger = (0..steps.len()).filter(|&i| i != at && steps[i].on && (weight(i) > mine || (weight(i) == mine && i < at))).count();
    stronger < (density.max(0.0) * hits as f32).round() as usize
}

// ---------------------------------------------------------------- MIDI Learn

/// MIDI Learn actions.
pub const DL_PLAY: u8 = 0;
pub const DL_FILL: u8 = 1;
/// REPEAT while held
pub const DL_REPEAT: u8 = 2;
/// Pattern A = 3 ... H = 10
pub const DL_PATTERN_A: u8 = 3;
/// Not a drum action: arms / disarms the SEQ of the parts listening to the CC's MIDI channel (CC only)
pub const DL_SEQ_ARM: u8 = DL_PATTERN_A + DM_PATTERNS as u8;
/// Controls of the PERFORMANCE page: this + `performance::PA_*`
pub const DL_PERF: u8 = DL_SEQ_ARM + 1;
/// Its encoders and sliders (CC only, they take the value): this + the control number
pub const DL_CTL: u8 = DL_PERF + crate::performance::PA_COUNT;
/// Its SHIFT, on while the control is held
pub const DL_SHIFT: u8 = DL_CTL + crate::perf_controls::CTL_PAN;
/// Its stages 1-8, then STORE
pub const DL_STAGE: u8 = DL_SHIFT + 1;
/// The pans of its pads (CC only): last, so that what was learned before keeps its number
pub const DL_PAN: u8 = DL_STAGE + crate::performance::PERF_STAGES as u8 + 1;
/// Its SOLO
pub const DL_SOLO: u8 = DL_PAN + crate::performance::PERF_PADS as u8;
/// Rest or longer note of a step recording (`SEQ_REC_STEP`); at other times its control is free
pub const DL_SEQ_STEP: u8 = DL_SOLO + 1;
/// REC TAKE of the PERFORMANCE page
pub const DL_TAKE: u8 = DL_SEQ_STEP + 1;
pub const DL_ACTIONS: u8 = DL_TAKE + 1;

/// The encoder or slider of the PERFORMANCE page that an action moves.
pub fn learned_ctl(action: u8) -> Option<u8> {
    match action {
        DL_CTL..DL_SHIFT => Some(action - DL_CTL),
        DL_PAN..DL_SOLO => Some(action - DL_PAN + crate::perf_controls::CTL_PAN),
        _ => None,
    }
}
/// `DmLearn::channel`: any MIDI channel
pub const DL_ANY_CH: u8 = 16;

/// A learned control: a note or CC (on a MIDI channel) that drives a Drum Machine action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DmLearn {
    /// 0 = note, 1 = CC
    pub kind: u8,
    pub number: u8,
    /// MIDI channel 0..15, or `DL_ANY_CH`
    pub channel: u8,
    pub action: u8,
    /// MIDI input it was learned on, 0 = any
    #[serde(default)]
    pub port: u32,
}

impl DmLearn {
    /// `port` 0: from a DAW, which doesn't say which input it was.
    pub fn matches(&self, kind: u8, number: u8, channel: u8, port: u32) -> bool {
        self.kind == kind
            && self.number == number
            && (self.channel >= DL_ANY_CH || self.channel == channel)
            && (self.port == 0 || port == 0 || self.port == port)
    }

    /// Puts this control in `map`, in place of its action's old one and of any control on the
    /// same message.
    pub fn assign(self, map: &mut Vec<DmLearn>) {
        map.retain(|l| {
            l.action != self.action
                && !(l.matches(self.kind, self.number, self.channel, self.port) || self.matches(l.kind, l.number, l.channel, l.port))
        });
        map.push(self);
    }
}

// ---------------------------------------------------------------- fill generator

/// The 6 fill archetypes.
pub const FILL_ARCHETYPES: [&str; 6] = ["Snare Roll", "Tom Cascade", "Kick Frenzy", "HH Frenzy", "Broken", "Crash & Build"];

/// Small xorshift RNG (audio thread safe).
#[derive(Debug, Clone, Copy)]
pub struct Rng(pub u32);
impl Rng {
    pub fn next(&mut self) -> u32 {
        let mut x = self.0.max(1);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    /// 0..1
    pub fn f(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1u32 << 24) as f32
    }
    pub fn range(&mut self, lo: u8, hi: u8) -> u8 {
        lo + (self.next() % (hi.saturating_sub(lo) as u32 + 1)) as u8
    }
}

/// A one-bar fill of archetype `kind` (0..5; out of range = random).
pub fn gen_fill(kind: usize, rng: &mut Rng) -> DmSteps {
    let kind = if kind < FILL_ARCHETYPES.len() { kind } else { (rng.next() % 6) as usize };
    let mut f = [[DmStep::default(); DM_STEPS]; DM_TRACKS];
    // the first half keeps time; the fill builds in the second half
    f[T_KICK][0] = DmStep::hit(112);
    for s in (0..8).step_by(2) {
        f[T_CHH][s] = DmStep::hit(if s % 4 == 0 { 88 } else { 66 });
    }
    f[T_SNARE][4] = DmStep::hit(104);
    match kind {
        0 => {
            // snare roll, crescendo, ratchets at the end
            for s in 8..16 {
                let v = 60 + (s as u8 - 8) * 8;
                f[T_SNARE][s] = DmStep { on: true, vel: v.min(127), accent: s == 15, ratchet: if s >= 14 { 2 } else { 1 }, tie: 0 };
            }
        }
        1 => {
            // tom cascade: high -> low, 16ths
            let order = [T_HTOM, T_HTOM, T_HTOM, T_LTOM, T_LTOM, T_LTOM, T_LTOM, T_KICK];
            for (i, s) in (8..16).enumerate() {
                f[order[i]][s] = DmStep::hit(rng.range(90, 118));
            }
            f[T_SNARE][8] = DmStep::hit(100);
        }
        2 => {
            // kick frenzy
            for s in 8..16 {
                if s % 2 == 0 || rng.f() < 0.55 {
                    f[T_KICK][s] = DmStep::hit(rng.range(96, 124));
                }
            }
            f[T_SNARE][12] = DmStep::hit(110);
        }
        3 => {
            // hi-hat frenzy: 16ths with ratchets, open hat at the end
            for s in 8..15 {
                f[T_CHH][s] = DmStep { on: true, vel: rng.range(64, 100), accent: false, ratchet: if rng.f() < 0.4 { rng.range(2, 3) } else { 1 }, tie: 0 };
            }
            f[T_OHH][15] = DmStep::hit(108);
            f[T_SNARE][12] = DmStep::hit(102);
        }
        4 => {
            // broken / syncopated
            for s in 8..16 {
                let r = rng.f();
                if r < 0.3 {
                    f[T_SNARE][s] = DmStep::hit(rng.range(80, 120));
                } else if r < 0.5 {
                    f[T_KICK][s] = DmStep::hit(rng.range(90, 120));
                } else if r < 0.62 {
                    f[T_CLAP][s] = DmStep::hit(rng.range(85, 115));
                } else if r < 0.75 {
                    f[T_HTOM][s] = DmStep::hit(rng.range(85, 115));
                }
            }
        }
        _ => {
            // crash & build: snare 8ths then 16ths rising, crash on the last step
            for s in 8..12 {
                if s % 2 == 0 {
                    f[T_SNARE][s] = DmStep::hit(70 + (s as u8 - 8) * 6);
                }
            }
            for s in 12..15 {
                f[T_SNARE][s] = DmStep::hit(96 + (s as u8 - 12) * 10);
                f[T_KICK][s] = DmStep::hit(100);
            }
            f[T_CYM][15] = DmStep { on: true, vel: 120, accent: true, ratchet: 1, tie: 0 };
            f[T_KICK][15] = DmStep::hit(118);
        }
    }
    f
}

// ---------------------------------------------------------------- runtime

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillState {
    #[default]
    Off,
    Armed,
    Active,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DmEvent {
    pub part: u8,
    pub note: u8,
    /// 0 = note off
    pub vel: u8,
}

/// Events to play now (no allocation).
pub struct DmOut {
    buf: [DmEvent; 64],
    n: usize,
}
impl Default for DmOut {
    fn default() -> Self {
        Self { buf: [DmEvent::default(); 64], n: 0 }
    }
}
impl DmOut {
    fn push(&mut self, e: DmEvent) {
        if self.n < self.buf.len() {
            self.buf[self.n] = e;
            self.n += 1;
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = &DmEvent> {
        self.buf[..self.n].iter()
    }
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
}

/// Timing of the step that starts now.
#[derive(Debug, Clone, Copy)]
pub struct DmClock {
    pub bpm: f32,
    pub sample_rate: f32,
    /// External MIDI clock: (position now in ticks, samples per tick)
    pub ext: Option<(f64, f64)>,
}

const QUEUE: usize = 192;
/// Ticks (24 PPQN) per 16th
const TICKS_PER_STEP: f64 = 6.0;

#[derive(Debug, Clone, Copy)]
pub struct DrumRuntime {
    pub playing: bool,
    /// 16ths since start
    pub count: u64,
    /// samples until the next 16th
    to_next: f64,
    start_tick: f64,
    pub pattern: u8,
    pub pending: Option<u8>,
    pub fill: FillState,
    fill_steps: DmSteps,
    pub stop_pending: bool,
    stop_after_fill: bool,
    pub chain_pos: u8,
    /// bars completed since start
    pub bars: u64,
    /// REPEAT held from MIDI (Learn)
    pub repeat_held: bool,
    /// DENSITY of the PERFORMANCE, 0..=1: lower, and each track loses its weakest hits first
    pub density: f32,
    /// AUTOFILL of each pattern in the PERFORMANCE: every so many bars, 0 = none; `None` = the one of
    /// the configuration
    pub fills: [Option<u8>; DM_PATTERNS],
    /// Bar the pattern came in with, and which one it is
    since: (u64, u8),
    queue: [(f64, DmEvent); QUEUE],
    qn: usize,
    rng: Rng,
}

impl Default for DrumRuntime {
    fn default() -> Self {
        Self {
            playing: false,
            count: 0,
            to_next: 0.0,
            start_tick: 0.0,
            pattern: 0,
            pending: None,
            fill: FillState::Off,
            fill_steps: [[DmStep::default(); DM_STEPS]; DM_TRACKS],
            stop_pending: false,
            stop_after_fill: false,
            chain_pos: 0,
            bars: 0,
            repeat_held: false,
            density: 1.0,
            fills: [None; DM_PATTERNS],
            since: (0, 0),
            queue: [(0.0, DmEvent::default()); QUEUE],
            qn: 0,
            rng: Rng(0x9E37_79B9),
        }
    }
}

impl DrumRuntime {
    fn first_chain(cfg: &DrumPlay) -> Option<(u8, u8)> {
        cfg.chain.iter().enumerate().find(|(_, &p)| p >= 0).map(|(i, &p)| (i as u8, p as u8))
    }

    /// A new configuration: the user fill follows it.
    pub fn set_config(&mut self, cfg: &DrumPlay) {
        self.fill_steps = cfg.fill;
    }

    pub fn start(&mut self, cfg: &DrumPlay, selected: u8) {
        self.playing = true;
        self.count = 0;
        self.to_next = 0.0;
        self.start_tick = f64::NAN;
        self.bars = 0;
        self.pending = None;
        self.fill = FillState::Off;
        self.fill_steps = cfg.fill; // stopped during a fill made on the spot: that one is over
        self.stop_pending = false;
        self.stop_after_fill = false;
        self.pattern = selected.min(DM_PATTERNS as u8 - 1);
        if cfg.chain_on {
            if let Some((pos, p)) = Self::first_chain(cfg) {
                self.chain_pos = pos;
                self.pattern = p;
            }
        }
        self.since = (0, self.pattern);
    }

    /// Stops; the note offs still queued are returned (the note ons are dropped).
    pub fn stop(&mut self) -> DmOut {
        let mut out = DmOut::default();
        for i in 0..self.qn {
            let e = self.queue[i].1;
            if e.vel == 0 {
                out.push(e);
            }
        }
        self.qn = 0;
        self.playing = false;
        self.pending = None;
        self.fill = FillState::Off;
        self.stop_pending = false;
        self.stop_after_fill = false;
        out
    }

    /// MIDI Start (0xFA): the clock grid starts again.
    pub fn clock_reset(&mut self) {
        if self.playing {
            self.start_tick = 0.0;
            self.count = 0;
        }
    }

    /// Pattern tab: at once (stopped, or SYNC RETRIG off) or at the next bar.
    pub fn select(&mut self, p: u8, quantized: bool) {
        let p = p.min(DM_PATTERNS as u8 - 1);
        if self.playing && quantized {
            self.pending = if p == self.pattern { None } else { Some(p) };
        } else {
            self.pattern = p;
            self.pending = None;
        }
    }

    /// Nobody has written a fill: a new one, each time.
    fn fill_or_new(&mut self) {
        if !self.fill_steps.iter().flatten().any(|s| s.on) {
            self.fill_steps = gen_fill(usize::MAX, &mut self.rng);
        }
    }

    /// FILL: NOW plays it to the end of this bar; BAR arms it for the next bar (again: cancels).
    pub fn trigger_fill(&mut self, now: bool) {
        if !self.playing {
            return;
        }
        if now {
            self.fill_or_new();
            self.fill = FillState::Active;
        } else {
            self.fill = if self.fill == FillState::Armed { FillState::Off } else { FillState::Armed };
        }
    }

    /// STOP@END: stop at the next bar (with a fill as the ending); asked again: stops at once.
    /// Returns true when the stop is immediate (the caller then calls `stop`).
    pub fn stop_at_end(&mut self, with_fill: bool, now: bool) -> bool {
        if !self.playing {
            return false;
        }
        if self.stop_pending || self.stop_after_fill {
            return true;
        }
        if with_fill {
            if self.fill == FillState::Active {
                self.stop_pending = true; // the fill playing is the ending
            } else if now {
                self.fill = FillState::Active;
                self.stop_pending = true;
            } else {
                self.fill = FillState::Armed;
                self.stop_after_fill = true;
            }
        } else {
            self.stop_pending = true;
        }
        false
    }

    /// PLAY while an ending is armed calls it off.
    pub fn cancel_stop(&mut self) {
        if self.stop_after_fill {
            self.fill = FillState::Off;
        }
        self.stop_pending = false;
        self.stop_after_fill = false;
    }

    /// Frames until the next event (step or queued hit).
    pub fn frames_to_event(&self) -> usize {
        if !self.playing && self.qn == 0 {
            return usize::MAX;
        }
        let mut best = if self.playing { self.to_next.max(0.0).ceil() as usize } else { usize::MAX };
        for i in 0..self.qn {
            best = best.min(self.queue[i].0.max(0.0).ceil() as usize);
        }
        best
    }

    pub fn advance(&mut self, frames: usize) {
        let f = frames as f64;
        if self.playing {
            self.to_next -= f;
        }
        for i in 0..self.qn {
            self.queue[i].0 -= f;
        }
    }

    /// Choke: a note still held (tie) ends now, before the same note plays again.
    fn cut_note(&mut self, part: u8, note: u8, out: &mut DmOut) {
        let mut i = 0;
        while i < self.qn {
            let e = self.queue[i].1;
            if e.vel == 0 && e.part == part && e.note == note {
                out.push(e);
                self.qn -= 1;
                self.queue[i] = self.queue[self.qn];
            } else {
                i += 1;
            }
        }
    }

    fn enqueue(&mut self, at: f64, e: DmEvent, out: &mut DmOut) {
        if at < 0.5 {
            out.push(e);
        } else if self.qn < QUEUE {
            self.queue[self.qn] = (at, e);
            self.qn += 1;
        } else if e.vel == 0 {
            out.push(e); // full queue: never leave a note hanging
        }
    }

    /// Plays what is due now: queued hits, and the next step when it starts.
    pub fn process_due(&mut self, cfg: &DrumPlay, clk: &DmClock) -> DmOut {
        let mut out = DmOut::default();
        let mut i = 0;
        while i < self.qn {
            if self.queue[i].0 < 0.5 {
                out.push(self.queue[i].1);
                self.qn -= 1;
                self.queue[i] = self.queue[self.qn];
            } else {
                i += 1;
            }
        }
        if self.playing && self.to_next < 0.5 {
            self.step(cfg, clk, &mut out);
        }
        out
    }

    /// Bar boundary: fill, ending, pattern switch / chain, autofill. False = stopped.
    fn on_bar(&mut self, cfg: &DrumPlay, out: &mut DmOut) -> bool {
        self.bars += 1;
        if self.fill == FillState::Active {
            self.fill = FillState::Off;
            self.fill_steps = cfg.fill;
        }
        if self.stop_pending {
            let offs = self.stop();
            offs.iter().for_each(|e| out.push(*e));
            return false;
        }
        if self.fill == FillState::Armed {
            self.fill_or_new();
            self.fill = FillState::Active;
            if self.stop_after_fill {
                self.stop_after_fill = false;
                self.stop_pending = true;
            }
        }
        if cfg.chain_on && cfg.chain.iter().any(|&p| p >= 0) {
            for k in 1..=DM_CHAIN {
                let pos = (self.chain_pos as usize + k) % DM_CHAIN;
                if cfg.chain[pos] >= 0 {
                    self.chain_pos = pos as u8;
                    self.pattern = cfg.chain[pos] as u8;
                    break;
                }
            }
            self.pending = None;
        } else if let Some(p) = self.pending.take() {
            self.pattern = p;
        }
        if self.since.1 != self.pattern {
            self.since = (self.bars, self.pattern);
        }
        // a pattern with its own counts from when it came in: the fill is on the last bar of each turn
        let (every, bar) = match self.fills[self.pattern as usize] {
            Some(n) => (n as u64, self.bars.saturating_sub(self.since.0)),
            None => (if cfg.autofill_on { cfg.autofill_bars.max(1) as u64 } else { 0 }, self.bars),
        };
        if every > 0 && self.fill == FillState::Off && (bar + 1) % every == 0 {
            if cfg.autofill_new {
                self.fill_steps = gen_fill(usize::MAX, &mut self.rng);
            }
            self.fill = FillState::Active;
        }
        true
    }

    fn step(&mut self, cfg: &DrumPlay, clk: &DmClock, out: &mut DmOut) {
        let g = (self.count % DM_STEPS as u64) as usize;
        if g == 0 && self.count > 0 && !self.on_bar(cfg, out) {
            return;
        }
        // length of this 16th (swing: even 16ths longer, odd shorter)
        let swing = cfg.swing.clamp(0.0, 0.5) as f64;
        let base = 60.0 / (clk.bpm.clamp(20.0, 400.0) as f64) * clk.sample_rate as f64 / 4.0;
        let mut dur = if self.count % 2 == 0 { base * (1.0 + swing) } else { base * (1.0 - swing) };
        if let Some((pos, spt)) = clk.ext {
            if self.start_tick.is_nan() || self.count == 0 {
                self.start_tick = if self.start_tick.is_nan() { pos } else { self.start_tick };
            }
            let n = self.count + 1;
            let next_at = self.start_tick + n as f64 * TICKS_PER_STEP + if n % 2 == 1 { swing * TICKS_PER_STEP } else { 0.0 };
            dur = ((next_at - pos) * spt).max(1.0);
            self.to_next = dur;
        } else {
            if self.start_tick.is_nan() {
                self.start_tick = 0.0;
            }
            self.to_next += dur;
        }

        let fill_on = self.fill == FillState::Active;
        let p = self.pattern as usize;
        let repeat = if cfg.repeat >= 2 { cfg.repeat } else if self.repeat_held { 2 } else { 0 };
        for t in 0..DM_TRACKS {
            let tr = cfg.tracks[t];
            if !tr.audible {
                continue;
            }
            // the fill replaces the tracks it plays, the others go on (augment)
            let use_fill = fill_on && self.fill_steps[t].iter().any(|s| s.on);
            let (steps, at) = if use_fill {
                (&self.fill_steps[t][..], g)
            } else {
                let len = cfg.lengths[p][t].clamp(1, DM_STEPS as u8) as usize;
                (&cfg.patterns[p][t][..len], (self.count % len as u64) as usize)
            };
            let st = steps[at];
            if !st.on || !density_keeps(steps, at, self.density) {
                continue;
            }
            let mut vel = st.vel as f32;
            if st.accent {
                vel = (vel + 32.0).min(127.0);
            }
            vel *= tr.volume * cfg.master;
            let hits = if repeat >= 2 { repeat } else { st.ratchet.clamp(1, 4) } as usize;
            let sub = dur / hits as f64;
            let gate = (sub * 0.85).max(1.0);
            // TIE: the last hit is held `tie` 16ths from the step start
            let tie_end = if st.tie > 0 { base * st.tie as f64 * 0.98 } else { 0.0 };
            self.cut_note(tr.part, tr.note, out);
            for k in 0..hits {
                let taper = if repeat >= 2 { 1.0 - 0.14 * k as f32 } else if k > 0 { 0.82 } else { 1.0 };
                let v = (vel * taper).round().clamp(1.0, 127.0) as u8;
                let at = sub * k as f64;
                self.enqueue(at, DmEvent { part: tr.part, note: tr.note, vel: v }, out);
                let off = if k + 1 == hits && tie_end > at + gate { tie_end } else { at + gate };
                self.enqueue(off, DmEvent { part: tr.part, note: tr.note, vel: 0 }, out);
            }
        }
        self.count += 1;
    }

    /// Step of the bar now playing (0..15), for the UI.
    pub fn bar_step(&self) -> u8 {
        if self.count == 0 {
            0
        } else {
            ((self.count - 1) % DM_STEPS as u64) as u8
        }
    }

    /// Step each track is on (polymetry), for the UI.
    pub fn track_step(&self, cfg: &DrumPlay, t: usize) -> u8 {
        if self.count == 0 {
            return 0;
        }
        if self.fill == FillState::Active && self.fill_steps[t].iter().any(|s| s.on) {
            return self.bar_step();
        }
        let len = cfg.lengths[self.pattern as usize][t].clamp(1, DM_STEPS as u8) as u64;
        ((self.count - 1) % len) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48000.0;
    fn clk() -> DmClock {
        DmClock { bpm: 120.0, sample_rate: SR, ext: None }
    }

    /// Runs the runtime for `frames`, collecting (frame, event).
    fn run(rt: &mut DrumRuntime, cfg: &DrumPlay, frames: usize) -> Vec<(usize, DmEvent)> {
        let mut t = 0usize;
        let mut evs = vec![];
        while t < frames {
            let out = rt.process_due(cfg, &clk());
            evs.extend(out.iter().map(|e| (t, *e)));
            let step = rt.frames_to_event().clamp(1, 256).min(frames - t);
            rt.advance(step);
            t += step;
        }
        evs
    }

    #[test]
    fn density_drops_the_weakest_hits_first() {
        let mut steps = [DmStep::default(); DM_STEPS];
        for i in (0..16).step_by(2) {
            steps[i] = DmStep::hit(90); // 8ths
        }
        let left = |d: f32| (0..16).filter(|&i| steps[i].on && density_keeps(&steps, i, d)).collect::<Vec<_>>();
        assert_eq!(left(1.0), [0, 2, 4, 6, 8, 10, 12, 14]);
        assert_eq!(left(0.5), [0, 4, 8, 12]);
        assert_eq!(left(0.25), [0, 8]);
        assert!(left(0.0).is_empty());
    }

    #[test]
    fn default_beat_plays_on_time() {
        let cfg = DrumConfig::default().to_play();
        let mut rt = DrumRuntime::default();
        rt.start(&cfg, 0);
        // one bar at 120 BPM = 2 s = 96000 frames; a 16th = 6000
        let evs = run(&mut rt, &cfg, 96000);
        let kicks: Vec<usize> = evs.iter().filter(|(_, e)| e.note == 36 && e.vel > 0).map(|(f, _)| *f).collect();
        assert_eq!(kicks, vec![0, 24000, 48000, 72000]);
        let offs = evs.iter().filter(|(_, e)| e.vel == 0).count();
        let ons = evs.iter().filter(|(_, e)| e.vel > 0).count();
        assert!(offs >= ons - 3, "every hit gets its note off ({ons} on, {offs} off)");
    }

    #[test]
    fn quantized_switch_waits_for_the_bar() {
        let mut c = DrumConfig::default();
        c.patterns[1].steps[T_KICK][0] = DmStep::hit(100);
        c.tracks[T_KICK].note = 36;
        let cfg = c.to_play();
        let mut rt = DrumRuntime::default();
        rt.start(&cfg, 0);
        run(&mut rt, &cfg, 30000);
        rt.select(1, true);
        assert_eq!((rt.pattern, rt.pending), (0, Some(1)));
        run(&mut rt, &cfg, 70000);
        assert_eq!(rt.pattern, 1);
    }

    #[test]
    fn ratchet_and_repeat_split_the_step() {
        let mut c = DrumConfig::default();
        c.patterns[0] = DmPattern::default();
        c.patterns[0].steps[T_SNARE][0] = DmStep { on: true, vel: 100, accent: false, ratchet: 3, tie: 0 };
        let cfg = c.to_play();
        let mut rt = DrumRuntime::default();
        rt.start(&cfg, 0);
        let evs = run(&mut rt, &cfg, 6000);
        let hits: Vec<usize> = evs.iter().filter(|(_, e)| e.vel > 0).map(|(f, _)| *f).collect();
        assert_eq!(hits, vec![0, 2000, 4000]);
        let mut c2 = c.clone();
        c2.repeat_on = true;
        c2.repeat_div = 4;
        let cfg2 = c2.to_play();
        let mut rt2 = DrumRuntime::default();
        rt2.start(&cfg2, 0);
        let evs2 = run(&mut rt2, &cfg2, 6000);
        assert_eq!(evs2.iter().filter(|(_, e)| e.vel > 0).count(), 4);
    }

    #[test]
    fn tie_holds_the_note_and_a_new_hit_chokes_it() {
        let mut c = DrumConfig::default();
        c.patterns[0] = DmPattern::default();
        c.patterns[0].steps[T_CYM][0] = DmStep { tie: 8, ..DmStep::hit(100) }; // 2 beats
        c.patterns[0].steps[T_CYM][4] = DmStep::hit(90); // plays again after 1 beat
        let cfg = c.to_play();
        let mut rt = DrumRuntime::default();
        rt.start(&cfg, 0);
        let evs = run(&mut rt, &cfg, 96000);
        let cym: Vec<(usize, u8)> = evs.iter().filter(|(_, e)| e.note == 49).map(|(f, e)| (*f, e.vel)).collect();
        // on at 0, cut at the next hit (24000), on again; that one ends after its short gate
        assert!(cym[0].0 == 0 && cym[0].1 > 0);
        assert_eq!(cym[1], (24000, 0));
        assert!(cym[2].0 == 24000 && cym[2].1 > 0);
        assert!(cym[3].1 == 0 && cym[3].0 < 30000);
        // alone, the tie holds 2 beats (~48000 frames)
        c.patterns[0].steps[T_CYM][4] = DmStep::default();
        let cfg = c.to_play();
        let mut rt = DrumRuntime::default();
        rt.start(&cfg, 0);
        let evs = run(&mut rt, &cfg, 96000);
        let off = evs.iter().find(|(_, e)| e.note == 49 && e.vel == 0).map(|(f, _)| *f).unwrap();
        assert!((46000..=48100).contains(&off), "off at {off}");
    }

    #[test]
    fn polymetry_wraps_per_track() {
        let mut c = DrumConfig::default();
        c.patterns[0] = DmPattern::default();
        c.patterns[0].steps[T_KICK][0] = DmStep::hit(100);
        c.patterns[0].lengths[T_KICK] = 3;
        let cfg = c.to_play();
        let mut rt = DrumRuntime::default();
        rt.start(&cfg, 0);
        let evs = run(&mut rt, &cfg, 6000 * 10);
        let kicks: Vec<usize> = evs.iter().filter(|(_, e)| e.vel > 0).map(|(f, _)| *f / 6000).collect();
        assert_eq!(kicks, vec![0, 3, 6, 9]);
    }

    #[test]
    fn stop_at_end_with_bar_fill_plays_fill_then_stops() {
        let mut c = DrumConfig::default();
        c.fill = gen_fill(0, &mut Rng(7));
        let cfg = c.to_play();
        let mut rt = DrumRuntime::default();
        rt.set_config(&cfg);
        rt.start(&cfg, 0);
        run(&mut rt, &cfg, 10000);
        assert!(!rt.stop_at_end(true, false));
        run(&mut rt, &cfg, 96000); // into the fill bar
        assert_eq!(rt.fill, FillState::Active);
        assert!(rt.playing);
        run(&mut rt, &cfg, 96000);
        assert!(!rt.playing, "stops after the fill bar");
    }

    /// FILL is heard also when no fill was written, and leaves nothing behind.
    #[test]
    fn an_empty_fill_is_made_when_asked() {
        let on = |rt: &DrumRuntime| rt.fill_steps.iter().flatten().filter(|s| s.on).count();
        let cfg = DrumConfig::default().to_play();
        let mut rt = DrumRuntime::default();
        rt.start(&cfg, 0);
        run(&mut rt, &cfg, 3000);
        for now in [true, false] {
            assert_eq!((rt.fill, on(&rt)), (FillState::Off, 0));
            rt.trigger_fill(now);
            if !now {
                run(&mut rt, &cfg, 96000);
            }
            assert!(rt.fill == FillState::Active && on(&rt) > 4);
            run(&mut rt, &cfg, 96000);
        }
        assert_eq!((rt.fill, on(&rt)), (FillState::Off, 0));
        // stopped in the middle of it: not kept
        rt.trigger_fill(true);
        rt.stop();
        rt.start(&cfg, 0);
        assert_eq!(on(&rt), 0);
        // a written one is played as it is, also when it is written while playing
        let mut c = DrumConfig::default();
        c.fill[T_CLAP][3] = DmStep::hit(90);
        rt.set_config(&c.to_play());
        rt.trigger_fill(true);
        assert_eq!(on(&rt), 1);
    }

    #[test]
    fn chain_and_autofill() {
        let mut c = DrumConfig::default();
        c.chain = [0, 2, -1, 1, -1, -1, -1, -1];
        c.chain_on = true;
        c.autofill_on = true;
        c.autofill_bars = 2;
        let cfg = c.to_play();
        let mut rt = DrumRuntime::default();
        rt.start(&cfg, 5);
        assert_eq!(rt.pattern, 0);
        run(&mut rt, &cfg, 3000); // sample in the middle of each bar
        let mut seen = vec![rt.pattern];
        let mut fills = 0;
        for _ in 0..4 {
            run(&mut rt, &cfg, 96000);
            seen.push(rt.pattern);
            if rt.fill == FillState::Active {
                fills += 1;
            }
        }
        assert_eq!(seen, vec![0, 2, 1, 0, 2]);
        assert_eq!(fills, 2, "a fill every 2nd bar");
    }

    #[test]
    fn a_pattern_may_have_its_own_autofill() {
        let mut c = DrumConfig::default();
        c.autofill_on = true;
        c.autofill_bars = 2;
        let cfg = c.to_play();
        let mut rt = DrumRuntime::default();
        rt.fills = [None, Some(3), Some(0), None, None, None, None, None];
        rt.start(&cfg, 1);
        run(&mut rt, &cfg, 3000);
        // which of the next `n` bars are fills
        let fills = |rt: &mut DrumRuntime, n: usize| {
            (0..n).map(|_| { run(rt, &cfg, 96000); (rt.fill == FillState::Active) as u8 }).collect::<Vec<_>>()
        };
        assert_eq!(fills(&mut rt, 6), [0, 1, 0, 0, 1, 0], "bars 3 and 6");
        rt.select(2, true);
        assert_eq!(fills(&mut rt, 4), [0; 4], "off for this one");
        rt.select(1, true);
        assert_eq!(fills(&mut rt, 4), [0, 0, 1, 0], "from when it comes in");
        rt.select(0, true); // bars 16-19 of the whole
        assert_eq!(fills(&mut rt, 4), [1, 0, 1, 0], "as in the configuration");
    }

    #[test]
    fn config_roundtrip_and_sanitize() {
        let mut c = DrumConfig::default();
        c.swing = 3.0;
        c.patterns[0].lengths[0] = 0;
        let c = c.sanitize();
        assert_eq!((c.swing, c.patterns[0].lengths[0]), (0.5, 1));
        let j = serde_json::to_string(&c).unwrap();
        let back: DrumConfig = serde_json::from_str(&j).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn fills_are_one_bar_and_differ() {
        let mut rng = Rng(42);
        for k in 0..6 {
            let f = gen_fill(k, &mut rng);
            assert!(f.iter().flatten().any(|s| s.on), "archetype {k} plays");
        }
    }
}
