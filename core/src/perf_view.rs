//! The pads of the PERFORMANCE as a controller with lights shows them: the same rules as the page
//! (`updatePerf` in `web/index.html`).

use crate::audio_engine::{EngineCore, SharedTelemetry};
use crate::lock_unpoisoned;
use crate::perf_controls;
use crate::performance::{PerfPad, StagePad, PERF_DRUMS, PERF_PADS, PERF_SLOTS, PERF_STAGES};
use crate::sequencer::{SeqPattern, SEQ_STEP_STOPPED};
use std::sync::atomic::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PadLook {
    #[default]
    Free,
    /// A sequence that is not in use
    Filled,
    /// A part whose pad is off
    Off,
    /// On, but still to start
    Ready,
    On,
    /// The sequence in loop, or the one that plays a single time
    Loop,
    Once,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PadView {
    pub look: PadLook,
    /// It changes at the next bar (or beat...): blinks
    pub waits: bool,
    /// The preset on it was changed and not saved: blinks slowly
    pub edited: bool,
    /// The take of the played part is on, and this is the pad it has on now: blinks, orange if it plays once (true), white in loop
    pub take: Option<bool>,
    /// The part whose sequences are on pads 9-16
    pub selected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PerfView {
    pub enabled: bool,
    pub playing: bool,
    /// 16ths since the start
    pub pos: u32,
    pub pads: [PadView; PERF_PADS + PERF_SLOTS],
    pub stages: [StageLook; PERF_STAGES],
    /// STORE is armed: the next stage pressed is written
    pub storing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StageLook {
    #[default]
    Empty,
    Stored,
    /// The pads will be like this at the next change
    Coming,
    /// The pads are like this
    Current,
    /// The last one recalled or stored, with a pad changed since
    Edited,
}

/// For a small display: the performance, the selected part, and its sequence or preset (or pattern).
pub fn titles(core: &EngineCore, patterns: impl Fn(usize) -> String) -> [String; 3] {
    let channels = lock_unpoisoned(&core.shadow_channels);
    let cfg = lock_unpoisoned(&core.shadow_perf);
    let name = if cfg.name.is_empty() { "Performance".to_string() } else { cfg.name.clone() };
    let Some(pad) = cfg.pads.get(cfg.selected as usize).and_then(|p| p.as_ref()) else { return [name, format!("Pad {}", cfg.selected + 1), String::new()] };
    if pad.part == PERF_DRUMS {
        return [name, "Drum Machine".into(), patterns(core.telemetry.dm_pattern.load(Ordering::Relaxed) as usize)];
    }
    let slot = pad.slot.map(|s| s as usize);
    let seq = slot.and_then(|s| pad.seqs.get(s)?.as_ref()).map(|q| q.name.clone());
    let part = channels.get(pad.part as usize).map(|c| c.program.name.clone()).unwrap_or_default();
    [name, part, seq.unwrap_or_default()]
}

/// A pad as it will be after the next change (as it is, if nothing waits).
pub(crate) fn pad_now(t: &SharedTelemetry, pad: &PerfPad) -> StagePad {
    let on = (t.perf_on.load(Ordering::Relaxed) ^ t.perf_pending.load(Ordering::Relaxed)) & (1 << pad.part) != 0;
    let slot = if pad.part == PERF_DRUMS {
        let next = t.perf_drum_next.load(Ordering::Relaxed);
        Some(if next == 255 { t.dm_pattern.load(Ordering::Relaxed) } else { next })
    } else {
        pad.slot
    };
    StagePad { part: pad.part, on, slot }
}

/// The part has the preset of its pad `k`: no other has been loaded since.
pub(crate) fn has_preset(pad: &PerfPad, k: u8, preset: &str, on_part: &str) -> bool {
    pad.slot == Some(k) && preset == on_part
}

/// The part still has this sequence: not changed since on the SEQ page or by another preset.
pub(crate) fn same_steps(a: &SeqPattern, b: &SeqPattern) -> bool {
    let n = a.length as usize;
    a.length == b.length && a.rate == b.rate && a.steps.get(..n) == b.steps.get(..n)
}

pub fn view(core: &EngineCore) -> PerfView {
    let t = &core.telemetry;
    let load = |a: &std::sync::atomic::AtomicU32| a.load(Ordering::Relaxed);
    let (on, pending, seq_pending) = (load(&t.perf_on), load(&t.perf_pending), load(&t.perf_seq_pending));
    let playing = t.perf_playing.load(Ordering::Relaxed);
    let has = |mask: u32, part: u8| mask & (1 << part) != 0;
    let drum_part = core.drum_part();
    let take = crate::takes::on_now(core, t.perf_stage.load(Ordering::Relaxed) as usize);
    // in this order, as in `session::perf_slot`
    let channels = lock_unpoisoned(&core.shadow_channels);
    let cfg = lock_unpoisoned(&core.shadow_perf);
    let mut v = PerfView { enabled: cfg.enabled, playing, pos: load(&t.perf_pos), ..PerfView::default() };

    for (i, pad) in cfg.pads.iter().enumerate().take(PERF_PADS) {
        let Some(pad) = pad else { continue };
        let is_on = has(on, pad.part);
        let to_start = channels.get(pad.part as usize).is_some_and(|c| c.mix.seq_enabled && t.seq_step[pad.part as usize].load(Ordering::Relaxed) == SEQ_STEP_STOPPED);
        let look = match is_on {
            false => PadLook::Off,
            true if !playing || to_start => PadLook::Ready,
            true => PadLook::On,
        };
        v.pads[i] = PadView { look, waits: has(pending, pad.part), edited: false, take: take.filter(|(part, _)| cfg.enabled && is_on && *part == pad.part && !pad.has_presets()).map(|(_, once)| once), selected: i == cfg.selected as usize };
    }

    v.storing = t.perf_store.load(Ordering::Relaxed);
    let next_stage = t.perf_stage_next.load(Ordering::Relaxed) as usize;
    let moving = cfg.pads.iter().flatten().any(|p| has(pending | seq_pending, p.part)) || t.perf_drum_next.load(Ordering::Relaxed) != 255;
    for (n, (look, stage)) in v.stages.iter_mut().zip(&cfg.stages).enumerate() {
        let Some(stage) = stage else { continue };
        let mut known = cfg.pads.iter().zip(&stage.pads).filter_map(|(p, s)| Some((p.as_ref()?, s.as_ref()?))).filter(|(p, s)| p.part == s.part).peekable();
        let same = known.peek().is_some() && known.all(|(p, s)| {
            let now = pad_now(t, p);
            // stored without one, it leaves what there is
            now.on == s.on && (!s.on || s.slot.is_none() || now.slot == s.slot)
        });
        *look = match (same, moving) {
            _ if n == next_stage => StageLook::Coming,
            (false, _) => StageLook::Stored,
            (true, true) => StageLook::Coming,
            (true, false) => StageLook::Current,
        };
    }
    // two stages can have the same pads, with other controls: the one on is the last recalled
    let last = t.perf_stage.load(Ordering::Relaxed) as usize;
    if v.stages.get(last) == Some(&StageLook::Current) {
        for (n, look) in v.stages.iter_mut().enumerate().filter(|(_, l)| **l == StageLook::Current) {
            *look = match n == last {
                false => StageLook::Stored,
                true if perf_controls::moved_since_stage(core, &*channels, &cfg, drum_part) => StageLook::Edited,
                true => StageLook::Current,
            };
        }
    }
    // unless the pads are now, or are about to be, like another one
    if !v.stages.iter().any(|s| matches!(s, StageLook::Coming | StageLook::Current | StageLook::Edited)) {
        if let Some(s @ StageLook::Stored) = v.stages.get_mut(t.perf_stage.load(Ordering::Relaxed) as usize) {
            *s = StageLook::Edited;
        }
    }

    let Some(pad) = cfg.pads.get(cfg.selected as usize).and_then(|p| p.as_ref()) else { return v };
    let once = t.perf_once[pad.part as usize].load(Ordering::Relaxed);
    let is_on = has(on, pad.part) || !cfg.enabled;
    let moves = has(pending, pad.part); // the part enters or leaves, and its sequence with it
    for k in 0..PERF_SLOTS as u8 {
        let (chosen, next) = if pad.part == PERF_DRUMS {
            (t.dm_pattern.load(Ordering::Relaxed) == k, t.perf_drum_next.load(Ordering::Relaxed) == k)
        } else if pad.has_presets() {
            let Some(q) = pad.presets.get(k as usize).and_then(|q| q.as_ref()) else { continue };
            (has_preset(pad, k, &q.name, channels.get(pad.part as usize).map_or("", |c| &c.program.name)), false)
        } else {
            let Some(q) = pad.seqs.get(k as usize).and_then(|q| q.as_ref()) else { continue };
            let chosen = pad.slot == Some(k) && channels.get(pad.part as usize).is_some_and(|c| same_steps(&q.sequence, &c.program.sequence));
            (chosen, has(seq_pending, pad.part) && if once == 255 { pad.slot == Some(k) } else { once == k })
        };
        let single = once == k;
        let lit = single || (chosen && (is_on || moves));
        let look = match (single, lit || next) {
            (true, _) => PadLook::Once,
            (_, true) => PadLook::Loop,
            _ => PadLook::Filled,
        };
        v.pads[PERF_PADS + k as usize] = PadView { look, waits: next || (lit && moves), edited: chosen && pad.has_presets() && has(load(&t.pads_unsaved), pad.part), take: take.filter(|(part, _)| cfg.enabled && chosen && is_on && *part == pad.part && pad.has_presets()).map(|(_, once)| once), selected: false };
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank_manager::BankManager;
    use crate::{factory, session};

    #[test]
    fn the_demo_as_a_controller_shows_it() {
        let dir = std::env::temp_dir().join("sycore_perf_view_test");
        let _ = std::fs::remove_dir_all(&dir);
        factory::install_demo(&dir);
        let bank = BankManager::new(dir.clone());
        let core = EngineCore::new(bank.build_initial_channels(), true);
        assert_eq!(view(&core), PerfView::default());
        factory::load_demo(&core, &dir, &bank).unwrap();

        use PadLook::*;
        let looks = |v: &PerfView| v.pads.map(|p| p.look);
        let v = view(&core);
        assert!(v.enabled && !v.playing && v.pads[2].selected);
        // on its stage 1: the strings and an arpeggio, and the lead for the keyboard
        assert_eq!(v.stages[0], StageLook::Current);
        assert_eq!(looks(&v), [Ready, Off, Ready, Ready, Free, Free, Free, Off, Loop, Filled, Filled, Filled, Filled, Filled, Free, Free]);
        // no stages, and every part on its first sequence, whatever the demo was saved with
        let mut cfg = core.performance();
        cfg.stages.fill(None);
        for p in cfg.pads.iter_mut().flatten() {
            p.on = true;
            if let Some(Some(q)) = p.seqs.first() {
                p.slot = Some(0);
                crate::lock_unpoisoned(&core.shadow_channels)[p.part as usize].program.sequence = q.sequence.clone();
            }
        }
        core.telemetry.dm_pattern.store(0, Ordering::Relaxed);
        core.set_performance(cfg, true);
        assert_eq!(looks(&view(&core)), [Ready, Ready, Ready, Ready, Free, Free, Free, Ready, Loop, Filled, Filled, Filled, Filled, Filled, Free, Free]);

        // the drums selected: the patterns; a part about to leave blinks with its sequence
        session::perf_select(&core, 7);
        core.telemetry.dm_pattern.store(2, Ordering::Relaxed);
        assert_eq!(looks(&view(&core))[8..], [Filled, Filled, Loop, Filled, Filled, Filled, Filled, Filled]);
        let t = &core.telemetry;
        t.perf_playing.store(true, Ordering::Relaxed);
        t.seq_step[1].store(4, Ordering::Relaxed);
        t.perf_pending.store(1 << 1, Ordering::Relaxed);
        session::perf_select(&core, 1);
        let v = view(&core);
        assert_eq!((v.pads[1], v.pads[8]), (PadView { look: On, waits: true, edited: false, take: None, selected: true }, PadView { look: Loop, waits: true, edited: false, take: None, selected: false }));
        // a single time, then the pad off
        t.perf_once[1].store(3, Ordering::Relaxed);
        assert_eq!(view(&core).pads[11].look, Once);
        t.perf_once[1].store(255, Ordering::Relaxed);
        t.perf_pending.store(0, Ordering::Relaxed);
        t.perf_on.fetch_and(!(1 << 1), Ordering::Relaxed);
        let v = view(&core);
        assert_eq!((v.pads[1].look, v.pads[8].look), (Off, Filled));

        // stages 1 and 2 stored, the second with a part more
        use crate::performance::{PA_STAGE, PA_STORE};
        t.perf_playing.store(false, Ordering::Relaxed);
        let store = |n: u8| [PA_STORE, PA_STAGE + n].map(|a| session::perf_press(&core, a));
        let stages = || view(&core).stages[..3].to_vec();
        store(0);
        assert_eq!(stages(), [StageLook::Current, StageLook::Empty, StageLook::Empty]);
        t.perf_on.fetch_xor(1 << 1, Ordering::Relaxed);
        assert_eq!(stages(), [StageLook::Edited, StageLook::Empty, StageLook::Empty]);
        store(1);
        assert_eq!(stages(), [StageLook::Stored, StageLook::Current, StageLook::Empty]);
        // a sequence changed: it is still seen where one was; back by hand to the first
        t.perf_on.fetch_xor(1 << 2, Ordering::Relaxed);
        assert_eq!(stages(), [StageLook::Stored, StageLook::Edited, StageLook::Empty]);
        t.perf_on.fetch_xor(1 << 1 | 1 << 2, Ordering::Relaxed);
        assert_eq!(stages(), [StageLook::Current, StageLook::Stored, StageLook::Empty]);
        factory::load_demo(&core, &dir, &bank).unwrap();
        assert_eq!(t.perf_stage.load(Ordering::Relaxed), 0, "of the performance before");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
