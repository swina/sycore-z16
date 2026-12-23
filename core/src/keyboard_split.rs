//! KEYBOARD SPLIT: up to 3 note ranges of one MIDI channel (the keyboard), each playing its own
//! parts (one or more), each with its own LATCH (FIFO / BLOCK, up to 5 notes) that a MIDI CC can
//! switch (MIDI Learn). The parser sends the keyboard's notes here; the engine plays the result.

use crate::voice_engine::LatchMode;
use serde::{Deserialize, Serialize};

pub const MAX_SPLITS: usize = 3;
/// Most notes a split's LATCH holds.
pub const SPLIT_LATCH_MAX: usize = 5;
/// `latch_cc` value meaning "no CC learned".
pub const NO_CC: u8 = 255;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KeySplit {
    pub enabled: bool,
    /// Lowest / highest MIDI note of the range (inclusive). Ranges may overlap (layers).
    pub lo: u8,
    pub hi: u8,
    /// Bit mask of the parts (0..15) this range plays.
    pub parts: u16,
    /// LATCH on: notes stay on after the key is released.
    #[serde(default)]
    pub latch: bool,
    #[serde(default)]
    pub latch_mode: LatchMode,
    /// Notes the LATCH holds, 1..=5.
    #[serde(default = "default_hold")]
    pub latch_hold: u8,
    /// MIDI CC that switches LATCH on / off (rising edge >= 64), `NO_CC` = none.
    #[serde(default = "no_cc")]
    pub latch_cc: u8,
}

fn default_hold() -> u8 {
    1
}
fn no_cc() -> u8 {
    NO_CC
}

impl KeySplit {
    #[inline]
    pub fn contains(&self, note: u8) -> bool {
        self.enabled && self.parts != 0 && note >= self.lo.min(self.hi) && note <= self.hi.max(self.lo)
    }
    #[inline]
    pub fn hold(&self) -> usize {
        (self.latch_hold as usize).clamp(1, SPLIT_LATCH_MAX)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KeyboardSplit {
    pub enabled: bool,
    /// MIDI channel of the keyboard, 1..=16. Its notes go through the splits instead of the
    /// parts' MIDI IN; its other messages (bend, wheel, sustain, CCs) reach every split's parts.
    pub midi_in: u8,
    pub splits: [KeySplit; MAX_SPLITS],
}

impl Default for KeyboardSplit {
    fn default() -> Self {
        let s = |enabled, lo, hi, part: u16| KeySplit {
            enabled,
            lo,
            hi,
            parts: 1 << part,
            latch: false,
            latch_mode: LatchMode::Fifo,
            latch_hold: 1,
            latch_cc: NO_CC,
        };
        Self { enabled: false, midi_in: 1, splits: [s(true, 0, 59, 0), s(true, 60, 127, 1), s(false, 0, 127, 2)] }
    }
}

impl KeyboardSplit {
    /// The keyboard's MIDI channel (0..15) while the split is on.
    pub fn active_channel(&self) -> Option<usize> {
        (self.enabled && (1..=16).contains(&self.midi_in)).then(|| self.midi_in as usize - 1)
    }
    /// Every part some enabled split plays.
    pub fn union_parts(&self) -> u16 {
        self.splits.iter().filter(|s| s.enabled).fold(0, |m, s| m | s.parts)
    }
}

/// Notes to play, without allocating (audio thread): (parts, note, velocity; 0 = note off).
pub struct SplitActions {
    buf: [(u16, u8, u8); 4 * MAX_SPLITS + MAX_SPLITS * SPLIT_LATCH_MAX],
    n: usize,
}

impl Default for SplitActions {
    fn default() -> Self {
        Self { buf: [(0, 0, 0); 4 * MAX_SPLITS + MAX_SPLITS * SPLIT_LATCH_MAX], n: 0 }
    }
}

impl SplitActions {
    fn push(&mut self, parts: u16, note: u8, vel: u8) {
        if self.n < self.buf.len() {
            self.buf[self.n] = (parts, note, vel);
            self.n += 1;
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = &(u16, u8, u8)> {
        self.buf[..self.n].iter()
    }
}

/// LATCH state of the splits (engine side).
#[derive(Debug, Clone, Copy, Default)]
pub struct SplitRuntime {
    latched: [([u8; SPLIT_LATCH_MAX], usize); MAX_SPLITS],
    pub latch_on: [bool; MAX_SPLITS],
}

impl SplitRuntime {
    pub fn note_on(&mut self, cfg: &KeyboardSplit, note: u8, vel: u8) -> SplitActions {
        let mut out = SplitActions::default();
        for (i, sp) in cfg.splits.iter().enumerate() {
            if !sp.contains(note) {
                continue;
            }
            if !self.latch_on[i] {
                out.push(sp.parts, note, vel);
                continue;
            }
            let (mut list, mut n) = self.latched[i];
            if let Some(pos) = list[..n].iter().position(|&x| x == note) {
                // played again: retrigger, now the newest
                list.copy_within(pos + 1..n, pos);
                n -= 1;
                out.push(sp.parts, note, 0);
            } else if n >= sp.hold() {
                if sp.latch_mode == LatchMode::Block {
                    continue;
                }
                let oldest = list[0];
                list.copy_within(1..n, 0);
                n -= 1;
                out.push(sp.parts, oldest, 0);
            }
            list[n] = note;
            n += 1;
            self.latched[i] = (list, n);
            out.push(sp.parts, note, vel);
        }
        out
    }

    pub fn note_off(&mut self, cfg: &KeyboardSplit, note: u8) -> SplitActions {
        let mut out = SplitActions::default();
        for (i, sp) in cfg.splits.iter().enumerate() {
            if !sp.contains(note) {
                continue;
            }
            let (list, n) = &self.latched[i];
            // latched: the key release is ignored (released by FIFO or LATCH off)
            if self.latch_on[i] && list[..*n].contains(&note) {
                continue;
            }
            out.push(sp.parts, note, 0);
        }
        out
    }

    /// LATCH on / off (`None` = toggle). Off releases the split's latched notes.
    pub fn set_latch(&mut self, cfg: &KeyboardSplit, i: usize, on: Option<bool>) -> SplitActions {
        let mut out = SplitActions::default();
        if i >= MAX_SPLITS {
            return out;
        }
        let on = on.unwrap_or(!self.latch_on[i]);
        self.latch_on[i] = on;
        if !on {
            self.release(cfg, i, &mut out);
        }
        out
    }

    /// Releases every latched note (before a new configuration).
    pub fn release_all(&mut self, cfg: &KeyboardSplit) -> SplitActions {
        let mut out = SplitActions::default();
        for i in 0..MAX_SPLITS {
            self.release(cfg, i, &mut out);
        }
        out
    }

    fn release(&mut self, cfg: &KeyboardSplit, i: usize, out: &mut SplitActions) {
        let (list, n) = self.latched[i];
        for &note in &list[..n] {
            out.push(cfg.splits[i].parts, note, 0);
        }
        self.latched[i].1 = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> KeyboardSplit {
        let mut c = KeyboardSplit::default();
        c.enabled = true;
        c.splits[0].parts = 0b0011; // parts 1 + 2
        c
    }

    fn acts(a: &SplitActions) -> Vec<(u16, u8, u8)> {
        a.iter().copied().collect()
    }

    #[test]
    fn notes_go_to_their_range() {
        let c = cfg();
        let mut rt = SplitRuntime::default();
        assert_eq!(acts(&rt.note_on(&c, 48, 100)), vec![(0b0011, 48, 100)]);
        assert_eq!(acts(&rt.note_on(&c, 72, 90)), vec![(1 << 1, 72, 90)]);
        assert_eq!(acts(&rt.note_off(&c, 48)), vec![(0b0011, 48, 0)]);
        assert_eq!(c.union_parts(), 0b0011);
        assert_eq!(c.active_channel(), Some(0));
    }

    #[test]
    fn overlapping_ranges_layer() {
        let mut c = cfg();
        c.splits[2] = KeySplit { enabled: true, lo: 40, hi: 80, parts: 1 << 5, ..c.splits[2] };
        let mut rt = SplitRuntime::default();
        assert_eq!(acts(&rt.note_on(&c, 50, 100)), vec![(0b0011, 50, 100), (1 << 5, 50, 100)]);
    }

    #[test]
    fn latch_fifo_releases_oldest() {
        let mut c = cfg();
        c.splits[0].latch_hold = 2;
        let mut rt = SplitRuntime::default();
        rt.set_latch(&c, 0, Some(true));
        rt.note_on(&c, 40, 100);
        assert!(acts(&rt.note_off(&c, 40)).is_empty(), "latched: key release ignored");
        rt.note_on(&c, 41, 100);
        // third note: FIFO drops 40
        assert_eq!(acts(&rt.note_on(&c, 43, 100)), vec![(0b0011, 40, 0), (0b0011, 43, 100)]);
        // LATCH off releases what is held, oldest first
        assert_eq!(acts(&rt.set_latch(&c, 0, None)), vec![(0b0011, 41, 0), (0b0011, 43, 0)]);
    }

    #[test]
    fn latch_block_ignores_new_notes_and_hold_is_capped() {
        let mut c = cfg();
        c.splits[0].latch_mode = LatchMode::Block;
        c.splits[0].latch_hold = 9; // capped to 5
        let mut rt = SplitRuntime::default();
        rt.set_latch(&c, 0, Some(true));
        for n in 30..35 {
            rt.note_on(&c, n, 100);
        }
        assert!(acts(&rt.note_on(&c, 36, 100)).is_empty());
        assert_eq!(acts(&rt.release_all(&c)).len(), 5);
    }

    #[test]
    fn old_json_gets_latch_defaults() {
        let j = r#"{"enabled":true,"midi_in":2,"splits":[
            {"enabled":true,"lo":0,"hi":59,"parts":1},
            {"enabled":true,"lo":60,"hi":127,"parts":2},
            {"enabled":false,"lo":0,"hi":127,"parts":4}]}"#;
        let c: KeyboardSplit = serde_json::from_str(j).unwrap();
        assert_eq!((c.splits[0].latch_hold, c.splits[0].latch_cc, c.splits[0].latch), (1, NO_CC, false));
    }
}
