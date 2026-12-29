//! PERFORMANCE: a general transport and one pad per part (and one for the Drum Machine) that bring it
//! in and out in time. While it is on, its parts follow the transport whatever the TRIGGER of their
//! sequence (the presets are not changed) and a part whose pad is off ignores the notes received.

use crate::drum_machine::DmClock;
use crate::perf_controls::{PerfParam, ENCODERS};
use crate::sequencer::SeqPattern;
use serde::{Deserialize, Serialize};

/// Pad of the Drum Machine; 0..=15 are the parts.
pub const PERF_DRUMS: u8 = 16;
/// 16ths in a bar (4/4, as in the Drum Machine)
const BAR: u64 = 16;
const TICKS_PER_16TH: f64 = 6.0;

/// When a pad pressed while playing takes effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PerfQuant {
    Now,
    Beat,
    #[default]
    Bar,
    Bars2,
    Bars4,
}

impl PerfQuant {
    pub fn next(self) -> Self {
        match self {
            Self::Bar => Self::Beat,
            Self::Beat => Self::Bars2,
            Self::Bars2 => Self::Bars4,
            Self::Bars4 => Self::Now,
            Self::Now => Self::Bar,
        }
    }

    /// In 16ths; 0 = at once.
    pub(crate) fn sixteenths(self) -> u64 {
        match self {
            Self::Now => 0,
            Self::Beat => 4,
            Self::Bar => BAR,
            Self::Bars2 => 2 * BAR,
            Self::Bars4 => 4 * BAR,
        }
    }
}

/// Pads of the upper row (parts) and of the lower one (the selected part's sequences, or the patterns
/// A-H of the Drum Machine).
pub const PERF_PADS: usize = 8;
pub const PERF_SLOTS: usize = 8;

/// Controls of the page, for `session::perf_press` and MIDI Learn (`drum_machine::DL_PERF` + these).
pub const PA_PLAY: u8 = 0;
pub const PA_ENABLE: u8 = 1;
pub const PA_PREV: u8 = 2;
pub const PA_NEXT: u8 = 3;
pub const PA_CHANGE: u8 = 4;
pub const PA_EDIT: u8 = 5;
/// Pads 1-8, then 9-16
pub const PA_PAD: u8 = 6;
pub const PA_COUNT: u8 = PA_PAD + (PERF_PADS + PERF_SLOTS) as u8;

/// Stages 1-8: recalled, or written if STORE was pressed before. Not among the `PA_COUNT` ones: the
/// learned controls after those would change number.
pub const PERF_STAGES: usize = 8;
pub const PA_STAGE: u8 = 100;
pub const PA_STORE: u8 = PA_STAGE + PERF_STAGES as u8;
/// SOLO: only the part of the selected pad is heard
pub const PA_SOLO: u8 = PA_STORE + 1;
/// REC TAKE: what is played is recorded for the stages, one after the other (`takes`)
pub const PA_TAKE: u8 = PA_SOLO + 1;

pub fn action_name(a: u8) -> String {
    match a {
        PA_STORE => "PERFORM STORE STAGE".into(),
        PA_SOLO => "PERFORM SOLO".into(),
        PA_TAKE => "PERFORM REC TAKE".into(),
        a if a >= PA_STAGE => format!("PERFORM STAGE {}", a - PA_STAGE + 1),
        PA_PLAY => "PERFORM PLAY/STOP".into(),
        PA_ENABLE => "PERFORMANCE ON/OFF".into(),
        PA_PREV => "PERFORM PREV PAD".into(),
        PA_NEXT => "PERFORM NEXT PAD".into(),
        PA_CHANGE => "PERFORM CHANGE".into(),
        PA_EDIT => "PERFORM EDIT".into(),
        a => format!("PERFORM PAD {}", a - PA_PAD + 1),
    }
}

/// A sequence a part can switch to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerfSeq {
    pub name: String,
    pub sequence: SeqPattern,
}

/// A preset a part played from the keyboard can switch to. The sound itself is in
/// `EngineCore::perf_presets` and in the files (`MultiSetup::perf_presets`), under this id: here it
/// would travel to the page and back at every change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerfPreset {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub category: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerfPad {
    /// 0..=15 or [`PERF_DRUMS`]
    pub part: u8,
    #[serde(default)]
    pub on: bool,
    /// The one last chosen in `seqs`, or in `presets`
    #[serde(default)]
    pub slot: Option<u8>,
    #[serde(default)]
    pub seqs: Vec<Option<PerfSeq>>,
    /// Pads 9-16 of the part played from the keyboard: it has these or `seqs`
    #[serde(default)]
    pub presets: Vec<Option<PerfPreset>>,
    /// What the three encoders under the pad move
    #[serde(default = "default_params")]
    pub params: [PerfParam; ENCODERS],
}

fn default_params() -> [PerfParam; ENCODERS] {
    PerfParam::DEFAULTS
}

/// What a pad does in a stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagePad {
    /// The part it was: if the pad has another one now, it is left alone
    pub part: u8,
    pub on: bool,
    /// Its sequence, or the drum pattern
    #[serde(default)]
    pub slot: Option<u8>,
}

/// A combination of pads 1-8 with their sequences, recalled with one press.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PerfStage {
    /// Empty: only its number
    #[serde(default)]
    pub name: String,
    pub pads: Vec<Option<StagePad>>,
    /// Encoders and volume of each pad
    #[serde(default)]
    pub values: Vec<Vec<StageValue>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StageValue {
    /// `None`: the volume
    pub param: Option<PerfParam>,
    /// 0..=1, as the encoders have it
    pub value: f32,
}

impl PerfPad {
    /// Pads 9-16 are its sequences, or the drum patterns.
    pub fn has_sequences(&self) -> bool {
        self.part == PERF_DRUMS || self.seqs.iter().any(Option::is_some)
    }

    pub fn has_presets(&self) -> bool {
        self.presets.iter().any(Option::is_some)
    }

    /// Played from the keyboard, as the page says (`perfPlayed`). `keys`: the parts on MIDI channel 1.
    pub fn is_played(&self, keys: u32) -> bool {
        self.part != PERF_DRUMS && (self.has_presets() || (!self.has_sequences() && keys & (1 << self.part) != 0))
    }
}

/// What the list of the performances says of one, written by the user.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PerfInfo {
    pub category: String,
    pub key: String,
    pub scale: String,
    pub description: String,
}

impl PerfInfo {
    fn sanitize(&mut self) {
        for (text, max) in [(&mut self.category, 30), (&mut self.key, 4), (&mut self.scale, 30), (&mut self.description, 200)] {
            *text = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect();
        }
    }
}

/// What a STOP waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PerfStop {
    #[default]
    Now,
    BarEnd,
    FadeOut,
}

/// How PLAY and STOP of the page begin and end the performance. The transport of a DAW, of a MIDI
/// clock or of the setlist is followed at once.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerfTransport {
    pub fade_in_on: bool,
    /// Seconds, 0..=`PERF_FADE_MAX`
    pub fade_in: f32,
    pub stop: PerfStop,
    /// `BarEnd`: bars still played, 1..=`PERF_STOP_BARS_MAX`, the one of the STOP included
    pub stop_bars: u8,
    pub fade_out: f32,
}

pub const PERF_FADE_MAX: f32 = 5.0;
pub const PERF_STOP_BARS_MAX: u8 = 8;

impl Default for PerfTransport {
    fn default() -> Self {
        Self { fade_in_on: false, fade_in: 2.0, stop: PerfStop::Now, stop_bars: 1, fade_out: 2.0 }
    }
}

/// Saved in the session, in Multi-Setups and in the DAW project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerfConfig {
    /// Name it was saved with or loaded from
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub info: PerfInfo,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub quant: PerfQuant,
    #[serde(default)]
    pub transport: PerfTransport,
    /// Pad whose sequences the lower row shows
    #[serde(default)]
    pub selected: u8,
    /// DENSITY of the Drum Machine while it is in the performance, 0..=1
    #[serde(default = "full")]
    pub drum_density: f32,
    /// AUTOFILL of the drum patterns on pads 9-16: every so many bars, 0 = none; `None` = as on the
    /// DRUMS page
    #[serde(default)]
    pub drum_fills: [Option<u8>; PERF_SLOTS],
    /// Pads 1-8; `None` = free
    #[serde(default)]
    pub pads: Vec<Option<PerfPad>>,
    #[serde(default)]
    pub stages: Vec<Option<PerfStage>>,
}

fn full() -> f32 {
    1.0
}

impl Default for PerfConfig {
    fn default() -> Self {
        Self { name: String::new(), info: PerfInfo::default(), enabled: false, quant: PerfQuant::default(), transport: PerfTransport::default(), selected: 0, drum_density: full(), drum_fills: [None; PERF_SLOTS], pads: vec![None; PERF_PADS], stages: vec![None; PERF_STAGES] }
    }
}

impl PerfConfig {
    pub fn sanitize(mut self) -> Self {
        let mut seen = 0u32;
        self.info.sanitize();
        for s in [&mut self.transport.fade_in, &mut self.transport.fade_out] {
            *s = if s.is_finite() { s.clamp(0.0, PERF_FADE_MAX) } else { 0.0 };
        }
        self.transport.stop_bars = self.transport.stop_bars.clamp(1, PERF_STOP_BARS_MAX);
        self.pads.resize(PERF_PADS, None);
        self.stages.resize(PERF_STAGES, None);
        for s in self.stages.iter_mut().flatten() {
            s.name = s.name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(24).collect();
            s.pads.resize(PERF_PADS, None);
            s.values.resize(PERF_PADS, Vec::new());
            s.pads.iter_mut().flatten().for_each(|p| p.slot = p.slot.filter(|k| (*k as usize) < PERF_SLOTS));
        }
        self.selected = self.selected.min(PERF_PADS as u8 - 1);
        self.drum_fills.iter_mut().flatten().for_each(|n| *n = (*n).min(128));
        self.drum_density = if self.drum_density.is_finite() { self.drum_density.clamp(0.0, 1.0) } else { 1.0 };
        for slot in &mut self.pads {
            let ok = slot.as_ref().is_some_and(|p| p.part <= PERF_DRUMS && seen & (1 << p.part) == 0);
            match slot {
                Some(p) if ok => {
                    seen |= 1 << p.part;
                    p.slot = p.slot.filter(|s| (*s as usize) < PERF_SLOTS);
                    p.seqs.resize(PERF_SLOTS, None);
                    p.presets.resize(PERF_SLOTS, None);
                    for q in p.seqs.iter_mut().flatten() {
                        // the steps past the end are not kept: there can be 64 sequences here
                        q.sequence.normalize();
                        q.sequence.steps.truncate(q.sequence.length as usize);
                    }
                }
                _ => *slot = None,
            }
        }
        self
    }

    pub fn play(&self) -> PerfPlay {
        let mask = |on_only: bool| self.pads.iter().flatten().filter(|p| p.on || !on_only).fold(0, |m, p| m | 1u32 << p.part);
        PerfPlay { enabled: self.enabled, quant: self.quant, members: mask(false), on: mask(true), fills: self.drum_fills }
    }

    /// Takes the pads' state from the engine's mask.
    pub fn with_on(mut self, on: u32) -> Self {
        for p in self.pads.iter_mut().flatten() {
            p.on = on & (1 << p.part) != 0;
        }
        self
    }

    /// How a performance without a stage 1 begins, or the app: no sequence armed, they come in one at a time from pads 9-16. The
    /// parts without sequences stay as they were, ready for the keyboard.
    pub fn disarm(&mut self) {
        for p in self.pads.iter_mut().flatten().filter(|p| p.has_sequences()) {
            p.on = false;
        }
    }

    /// Selects the next (previous) pad that has a part.
    pub fn step_selected(&mut self, back: bool) {
        let n = PERF_PADS;
        let from = self.selected as usize;
        if let Some(i) = (1..n).map(|d| (from + if back { n - d } else { d }) % n).find(|&i| self.pads[i].is_some()) {
            self.selected = i as u8;
        }
    }
}

/// What the audio thread needs of the configuration. Bit `n` of a mask is pad `n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PerfPlay {
    pub enabled: bool,
    pub quant: PerfQuant,
    pub members: u32,
    pub on: u32,
    /// `PerfConfig::drum_fills`
    pub fills: [Option<u8>; PERF_SLOTS],
}

/// The transport's clock (always kept, so that the performance can be switched on while playing) and
/// the state of the pads.
#[derive(Debug, Clone, Copy)]
pub struct PerfRuntime {
    pub cfg: PerfPlay,
    /// Pads that change at the next boundary
    pub pending: u32,
    pub playing: bool,
    /// The last `process_due` began a bar
    pub on_bar: bool,
    /// It began a 16th
    pub stepped: bool,
    /// 16ths begun since the start
    count: u64,
    to_next: f64,
    /// Frames of the 16th now playing
    long: f64,
    start_tick: f64,
}

impl PerfRuntime {
    pub fn new(cfg: PerfPlay) -> Self {
        Self { cfg, pending: 0, playing: false, on_bar: false, stepped: false, count: 0, to_next: 0.0, long: 1.0, start_tick: f64::NAN }
    }

    /// Changes wait for the next boundary (else they are made at once).
    pub fn waits(&self) -> bool {
        self.playing && self.cfg.quant != PerfQuant::Now
    }

    /// `pad` belongs to the performance, and the performance is on.
    pub fn has(&self, pad: usize) -> bool {
        self.cfg.enabled && self.cfg.members & (1 << pad) != 0
    }

    pub fn is_on(&self, pad: usize) -> bool {
        self.cfg.on & (1 << pad) != 0
    }

    /// The part's pad is off: it takes no notes and its sequence doesn't start.
    pub fn silences(&self, pad: usize) -> bool {
        self.has(pad) && !self.is_on(pad)
    }

    /// New configuration. Unless `restore`, pads already there keep their live state.
    pub fn configure(&mut self, new: PerfPlay, restore: bool) {
        let kept = if restore { 0 } else { self.cfg.members & new.members };
        self.pending &= kept;
        self.cfg = PerfPlay { on: (self.cfg.on & kept) | (new.on & new.members & !kept), ..new };
    }

    pub fn start(&mut self) {
        // pads pressed just before a stop count for the new start
        self.cfg.on ^= std::mem::take(&mut self.pending);
        (self.playing, self.count, self.to_next, self.start_tick) = (true, 0, 0.0, f64::NAN);
    }

    pub fn stop(&mut self) {
        self.cfg.on ^= std::mem::take(&mut self.pending);
        self.playing = false;
        self.count = 0;
    }

    /// MIDI Start: the clock grid begins again here.
    pub fn clock_reset(&mut self) {
        (self.count, self.start_tick) = (0, 0.0);
    }

    /// A pad pressed. True when it changes at once; otherwise at the next boundary (pressed again
    /// before it: called off).
    pub fn toggle(&mut self, pad: usize) -> bool {
        let bit = 1u32 << pad;
        if self.cfg.members & bit == 0 {
            return false;
        }
        if self.waits() {
            self.pending ^= bit;
            return false;
        }
        self.cfg.on ^= bit;
        true
    }

    pub fn frames_to_event(&self) -> usize {
        if self.playing { self.to_next.max(0.0).ceil() as usize } else { usize::MAX }
    }

    pub fn advance(&mut self, frames: usize) {
        if self.playing {
            self.to_next -= frames as f64;
        }
    }

    /// Steps the clock when a 16th is due. True on a boundary: the pending pads have just changed.
    /// Called before the sequencers and the drums, so that who enters or leaves does it on this frame.
    pub fn process_due(&mut self, clk: &DmClock) -> bool {
        (self.on_bar, self.stepped) = (false, false);
        // a little early on purpose: on the frame a step falls on, never one after it
        if !self.playing || self.to_next >= 0.501 {
            return false;
        }
        self.stepped = true;
        self.on_bar = self.count % BAR == 0;
        let q = self.cfg.quant.sixteenths();
        let boundary = q == 0 || self.count % q == 0;
        if boundary {
            self.cfg.on ^= std::mem::take(&mut self.pending);
        }
        if let Some((pos, spt)) = clk.ext {
            if self.start_tick.is_nan() {
                self.start_tick = pos - self.count as f64 * TICKS_PER_16TH;
            }
            let next_at = self.start_tick + (self.count + 1) as f64 * TICKS_PER_16TH;
            self.to_next = ((next_at - pos) * spt).max(1.0);
        } else {
            self.start_tick = f64::NAN; // an external clock that comes later joins from here
            self.to_next += 60.0 / (clk.bpm.clamp(20.0, 400.0) as f64) * clk.sample_rate as f64 / 4.0;
        }
        self.long = self.to_next.max(1.0);
        self.count += 1;
        boundary
    }

    /// Where it is, in ticks of the takes, also inside a 16th.
    pub fn ticks(&self) -> f64 {
        let inside = (1.0 - self.to_next / self.long).clamp(0.0, 1.0);
        (self.count.saturating_sub(1) as f64 + if self.count > 0 { inside } else { 0.0 }) * crate::takes::TICKS_16TH as f64
    }

    /// Frames of a tick now.
    pub fn frames_per_tick(&self) -> f64 {
        self.long / crate::takes::TICKS_16TH as f64
    }

    /// 16th now playing, from the start (0 when stopped).
    pub fn position(&self) -> u32 {
        self.count.saturating_sub(1) as u32
    }
}
