//! PERFORMANCE: a general transport and one pad per part (and one for the Drum Machine) that bring it
//! in and out in time. While it is on, its parts follow the transport whatever the TRIGGER of their
//! sequence (the presets are not changed) and a part whose pad is off ignores the notes received.

use crate::drum_machine::DmClock;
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
    /// In 16ths; 0 = at once.
    fn sixteenths(self) -> u64 {
        match self {
            Self::Now => 0,
            Self::Beat => 4,
            Self::Bar => BAR,
            Self::Bars2 => 2 * BAR,
            Self::Bars4 => 4 * BAR,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerfPad {
    /// 0..=15 or [`PERF_DRUMS`]
    pub part: u8,
    #[serde(default)]
    pub on: bool,
    /// Colour in the UI's palette
    #[serde(default)]
    pub color: u8,
}

/// Saved in the session, in Multi-Setups and in the DAW project.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PerfConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub quant: PerfQuant,
    /// In the order shown
    #[serde(default)]
    pub pads: Vec<PerfPad>,
}

impl PerfConfig {
    pub fn sanitize(mut self) -> Self {
        let mut seen = 0u32;
        self.pads.retain(|p| {
            let new = p.part <= PERF_DRUMS && seen & (1 << p.part) == 0;
            if new {
                seen |= 1 << p.part;
            }
            new
        });
        self
    }

    pub fn play(&self) -> PerfPlay {
        let mask = |on_only: bool| self.pads.iter().filter(|p| p.on || !on_only).fold(0, |m, p| m | 1u32 << p.part);
        PerfPlay { enabled: self.enabled, quant: self.quant, members: mask(false), on: mask(true) }
    }

    /// Takes the pads' state from the engine's mask.
    pub fn with_on(mut self, on: u32) -> Self {
        for p in &mut self.pads {
            p.on = on & (1 << p.part) != 0;
        }
        self
    }
}

/// What the audio thread needs of the configuration. Bit `n` of a mask is pad `n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PerfPlay {
    pub enabled: bool,
    pub quant: PerfQuant,
    pub members: u32,
    pub on: u32,
}

/// The transport's clock (always kept, so that the performance can be switched on while playing) and
/// the state of the pads.
#[derive(Debug, Clone, Copy)]
pub struct PerfRuntime {
    pub cfg: PerfPlay,
    /// Pads that change at the next boundary
    pub pending: u32,
    pub playing: bool,
    /// 16ths begun since the start
    count: u64,
    to_next: f64,
    start_tick: f64,
}

impl PerfRuntime {
    pub fn new(cfg: PerfPlay) -> Self {
        Self { cfg, pending: 0, playing: false, count: 0, to_next: 0.0, start_tick: f64::NAN }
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
        if self.playing && self.cfg.quant != PerfQuant::Now {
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
        // a little early on purpose: on the frame a step falls on, never one after it
        if !self.playing || self.to_next >= 0.501 {
            return false;
        }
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
        self.count += 1;
        boundary
    }

    /// 16th now playing, from the start (0 when stopped).
    pub fn position(&self) -> u32 {
        self.count.saturating_sub(1) as u32
    }
}
