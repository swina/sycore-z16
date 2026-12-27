//! A recording and its master listened to one against the other: both play, frame by frame at the
//! same point, and only one is heard. Without a master made with these settings, in its place there
//! is the recording through equalizer and compressor, as they are moved, and a limiter for the peaks that
//! they lift too high. The audio callback ([`Player`]) never waits, allocates or frees.

use crate::player::{Cue, Deck};
use crossbeam_channel::{bounded, Receiver, Sender};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use z16_core::master_tone::{Chain, Levels, Shape, Tone};
use z16_core::mastering::{Limiter, Spectrum, Speed};

/// From one to the other, and to begin and end without a click
const FADE_S: f32 = 0.01;

#[derive(Debug, Clone, Deserialize)]
pub struct Listen {
    pub original: PathBuf,
    /// `None`: not made yet, or with other settings
    pub made: Option<PathBuf>,
    pub seconds: f64,
    pub from: f64,
    /// The master is the one heard
    pub master: bool,
    /// dB, of the original and of the master; the preview may be turned up, it has a limiter
    pub levels: [f32; 2],
    pub tone: Tone,
    /// Of the original, as it was analyzed
    pub bands: Levels,
}

fn gains(levels: [f32; 2]) -> [f32; 2] {
    levels.map(|db| 10f32.powf(db.clamp(-90.0, 24.0) / 20.0))
}

struct Pair {
    original: Deck,
    master: Option<Deck>,
    /// In the place of the master
    chain: Chain,
    /// Of the chain, before its limiter
    gain: f32,
    limiter: Limiter,
    rate: u32,
}

/// dB
const CEILING: f64 = -0.1;

impl Pair {
    /// Both at the same frame, and what is heard of the second: if the disk is late with one, the other
    /// waits. `level`: of the preview, reached by `step`.
    fn frame(&mut self, level: f32, step: f32) -> [(f32, f32); 3] {
        if !self.original.ready() || !self.master.as_mut().is_none_or(|m| m.ready()) {
            return [(0.0, 0.0); 3];
        }
        let o = self.original.frame();
        if let Some(m) = &mut self.master {
            let m = m.frame();
            return [o, m, m];
        }
        let m = self.chain.push([o.0, o.1]);
        self.gain = if level > self.gain { (self.gain + step).min(level) } else { (self.gain - step).max(level) };
        // some ms late: nobody hears it, only one of the two is on
        let heard = self.limiter.push(m.map(|s| s * self.gain)).unwrap_or_default();
        [o, m.into(), heard.into()]
    }

    fn over(&self) -> bool {
        self.original.over() && self.master.as_ref().is_none_or(|m| m.over())
    }
}

enum Cmd {
    Play(Box<Pair>),
    Set(bool, [f32; 2], Shape),
    Stop,
}

/// Frames that a live spectrum is made of (0.17 s at 48 kHz), and those kept: while it is read, the
/// callback writes beyond them
const LIVE: usize = 8192;
const KEPT: usize = LIVE * 2;

struct Meter {
    on: AtomicBool,
    millis: AtomicU32,
    rate: AtomicU32,
    /// The last frames of original and master (four samples), before their levels; `at`: the next to write
    last: Vec<[AtomicU32; 4]>,
    at: AtomicUsize,
}

impl Default for Meter {
    fn default() -> Self {
        Self { on: Default::default(), millis: Default::default(), rate: Default::default(), last: (0..KEPT).map(|_| Default::default()).collect(), at: Default::default() }
    }
}

/// Lives in the audio callback.
pub struct Player {
    cmds: Receiver<Cmd>,
    trash: Sender<Box<Pair>>,
    meter: Arc<Meter>,
    pair: Option<Box<Pair>>,
    /// Waits for the silence of the one that plays
    next: Option<Box<Pair>>,
    stopping: bool,
    /// 0 silent, 1 playing
    run: f32,
    master: bool,
    levels: [f32; 2],
    /// Gain of each now: moves to its level, or to zero
    now: [f32; 2],
}

#[derive(Clone)]
pub struct Remote {
    cmds: Sender<Cmd>,
    trash: Receiver<Box<Pair>>,
    meter: Arc<Meter>,
}

pub fn player() -> (Player, Remote) {
    let (tx, cmds) = bounded(64);
    let (trash, bin) = bounded(128);
    let meter = Arc::new(Meter::default());
    let p = Player { cmds, trash, meter: Arc::clone(&meter), pair: None, next: None, stopping: false, run: 0.0, master: false, levels: [1.0; 2], now: [0.0; 2] };
    (p, Remote { cmds: tx, trash: bin, meter })
}

impl Remote {
    fn send(&self, c: Cmd) {
        // the ones that ended are freed here
        while self.trash.try_recv().is_ok() {}
        let _ = self.cmds.try_send(c);
    }

    /// Opens the files and waits for their first blocks.
    pub fn play(&self, l: &Listen, rate: u32) -> Result<(), String> {
        if rate == 0 {
            return Err("No audio device is open".to_string());
        }
        let cue = Cue { id: 0, seconds: l.seconds, from: l.from.max(0.0), volume: 1.0, play_after: None };
        let original = Deck::open(&l.original, rate, &cue)?;
        let master = l.made.as_ref().map(|p| Deck::open(p, rate, &cue)).transpose()?;
        let shape = Shape::new(&l.tone, &l.bands);
        self.send(Cmd::Set(l.master, gains(l.levels), shape));
        self.send(Cmd::Play(Box::new(Pair { original, master, chain: Chain::new(rate, shape), gain: gains(l.levels)[1], limiter: Limiter::new(rate, 0.0, CEILING, Speed::Clean), rate })));
        self.meter.on.store(true, Ordering::Release);
        Ok(())
    }

    pub fn set(&self, master: bool, levels: [f32; 2], tone: &Tone, bands: &Levels) {
        self.send(Cmd::Set(master, gains(levels), Shape::new(tone, bands)));
    }

    pub fn stop(&self) {
        self.send(Cmd::Stop);
    }

    /// Spectra of what original and master are playing now, the one not heard too.
    pub fn live(&self) -> Option<[Vec<f64>; 2]> {
        let m = &self.meter;
        let rate = m.rate.load(Ordering::Relaxed);
        if !m.on.load(Ordering::Acquire) || rate == 0 {
            return None;
        }
        let from = m.at.load(Ordering::Acquire) + KEPT - LIVE;
        Some([0, 2].map(|side| {
            let mut s = Spectrum::sized(rate, LIVE);
            for i in 0..LIVE {
                let f = &m.last[(from + i) % KEPT];
                s.push([0, 1].map(|c| f32::from_bits(f[side + c].load(Ordering::Relaxed))));
            }
            s.end()
        }))
    }

    pub fn at(&self) -> Option<f64> {
        while self.trash.try_recv().is_ok() {}
        self.meter.on.load(Ordering::Acquire).then(|| self.meter.millis.load(Ordering::Relaxed) as f64 / 1000.0)
    }
}

impl Player {
    fn throw(&self, p: Option<Box<Pair>>) {
        if let Some(p) = p {
            let _ = self.trash.try_send(p);
        }
    }

    /// Adds it to the first two outputs.
    pub fn mix(&mut self, out: &mut [f32], channels: usize, rate: f32) {
        while let Ok(c) = self.cmds.try_recv() {
            match c {
                Cmd::Play(p) => {
                    let old = self.next.replace(p);
                    self.throw(old);
                    self.stopping = false;
                }
                Cmd::Set(master, levels, shape) => {
                    (self.master, self.levels) = (master, levels);
                    if let Some(p) = &mut self.pair {
                        p.chain.set(shape);
                    }
                }
                Cmd::Stop => {
                    let old = self.next.take();
                    self.throw(old);
                    self.stopping = true;
                }
            }
        }
        // the device changed: these are at another sample rate
        if self.pair.as_ref().is_some_and(|p| p.rate as f32 != rate) {
            let old = self.pair.take();
            self.throw(old);
        }
        if self.pair.is_some() || self.next.is_some() {
            let step = 1.0 / (FADE_S * rate);
            for f in out.chunks_exact_mut(channels.max(1)) {
                let leaves = self.stopping || self.next.is_some();
                self.run = if leaves { (self.run - step).max(0.0) } else { (self.run + step).min(1.0) };
                let wanted: [f32; 2] = std::array::from_fn(|i| if (i == 1) != self.master {
                    0.0
                } else if i == 1 && self.next.as_ref().or(self.pair.as_ref()).is_some_and(|p| p.master.is_none()) {
                    1.0 // the level is before the limiter
                } else {
                    self.levels[i]
                });
                if self.pair.is_none() || (leaves && self.run == 0.0) || self.pair.as_ref().is_some_and(|p| p.over()) {
                    let old = std::mem::replace(&mut self.pair, self.next.take());
                    self.throw(old);
                    (self.run, self.now, self.stopping) = (0.0, wanted, false);
                }
                let Some(pair) = &mut self.pair else { break };
                for (now, to) in self.now.iter_mut().zip(wanted) {
                    *now = if to > *now { (*now + step).min(to) } else { (*now - step).max(to) };
                }
                let [o, m, heard] = pair.frame(self.levels[1], step);
                let at = self.meter.at.load(Ordering::Relaxed);
                for (kept, s) in self.meter.last[at].iter().zip([o.0, o.1, m.0, m.1]) {
                    kept.store(s.to_bits(), Ordering::Relaxed);
                }
                self.meter.at.store((at + 1) % KEPT, Ordering::Release);
                let [a, b] = self.now.map(|g| g * self.run);
                let (l, r) = (o.0 * a + heard.0 * b, o.1 * a + heard.1 * b);
                if let [x, y, ..] = f {
                    *x = (*x + l).clamp(-1.0, 1.0);
                    *y = (*y + r).clamp(-1.0, 1.0);
                } else {
                    f[0] = (f[0] + (l + r) * 0.5).clamp(-1.0, 1.0);
                }
            }
        }
        if self.pair.is_none() {
            self.stopping = false;
        }
        let at = self.pair.as_ref().map_or(0, |p| p.original.pos() * 1000 / p.rate.max(1) as u64);
        self.meter.millis.store(at as u32, Ordering::Relaxed);
        self.meter.rate.store(self.pair.as_ref().map_or(0, |p| p.rate), Ordering::Relaxed);
        self.meter.on.store(self.pair.is_some() || self.next.is_some(), Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::tests::{temp, wav};
    use z16_core::master_tone::LevelMeter;

    fn run(p: &mut Player, frames: usize) -> Vec<f32> {
        let mut all = Vec::new();
        for _ in 0..frames / 480 {
            let mut out = [0.0; 960];
            p.mix(&mut out, 2, 48_000.0);
            all.extend(out.chunks(2).map(|f| f[0]));
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
        all
    }

    #[test]
    fn live_spectra_are_those_of_the_two_now() {
        use std::f64::consts::TAU;
        let dir = temp("live");
        let (a, b) = (dir.join("a.wav"), dir.join("b.wav"));
        // half way the note of the original changes: 160 Hz, then 640; the master is at 2560
        wav(&a, 48_000, 2.0, |t| 0.5 * (TAU * if t < 1.0 { 160.0 } else { 640.0 } * t).sin());
        wav(&b, 48_000, 2.0, |t| 0.25 * (TAU * 2560.0 * t).sin());
        let (mut p, r) = player();
        assert!(r.live().is_none());
        r.play(&Listen { original: a, made: Some(b), seconds: 2.0, from: 0.0, master: false, levels: [0.0, 0.0], tone: Tone::default(), bands: LevelMeter::new(48_000).end() }, 48_000).unwrap();
        let top = |s: &[f64]| s.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(i, _)| i).unwrap() as i32;
        run(&mut p, 24_000);
        let [o, m] = r.live().unwrap();
        assert!((top(&o) - 36).abs() <= 1 && (top(&m) - 84).abs() <= 1, "{} {}", top(&o), top(&m));
        // right is half of left
        assert!((m[84] + 14.0).abs() < 0.5, "{}", m[84]);
        run(&mut p, 48_000);
        assert!((top(&r.live().unwrap()[0]) - 60).abs() <= 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// On a recording that has no room left, a band turned up is heard louder, and the rest stays.
    #[test]
    fn a_band_turned_up_is_louder_also_without_headroom() {
        use std::f64::consts::TAU;
        let dir = temp("headroom");
        let a = dir.join("a.wav");
        wav(&a, 48_000, 3.0, |t| 0.75 * (TAU * 200.0 * t).sin() + 0.2 * (TAU * 4000.0 * t).sin());
        let (mut p, r) = player();
        let (mut tone, bands) = (Tone::default(), LevelMeter::new(48_000).end());
        tone.eq[3].gain = 0.1; // not at rest
        r.play(&Listen { tone, bands: bands.clone(), original: a, made: None, seconds: 3.0, from: 0.0, master: true, levels: [0.0; 2] }, 48_000).unwrap();
        // how much there is of a note, dB
        let of = |x: &[f32], hz: f64| {
            let (s, c) = x.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, v)| {
                let w = TAU * hz * i as f64 / 48_000.0;
                (s + *v as f64 * w.sin(), c + *v as f64 * w.cos())
            });
            20.0 * (2.0 * s.hypot(c) / x.len() as f64).log10()
        };
        let before = run(&mut p, 24_000)[14_400..].to_vec();
        tone.eq[4].gain = 6.0;
        r.set(true, [0.0; 2], &tone, &bands);
        let after = run(&mut p, 48_000)[24_000..].to_vec();
        let (high, low) = (of(&after, 4000.0) - of(&before, 4000.0), of(&after, 200.0) - of(&before, 200.0));
        assert!(high > 4.0 && low > -2.0, "{high} {low}");
        assert!(after.iter().all(|x| x.abs() < 0.99));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Two ramps, one three times the other: what is heard says which one plays, and where.
    #[test]
    fn original_and_master_go_together_and_only_one_is_heard() {
        let dir = temp("compare");
        let (a, b) = (dir.join("a.wav"), dir.join("b.wav"));
        wav(&a, 48_000, 2.0, |t| t * 0.1);
        wav(&b, 48_000, 2.0, |t| t * 0.3);
        let (mut p, r) = player();
        let (mut tone, bands) = (Tone::default(), LevelMeter::new(48_000).end());
        let l = Listen { tone, bands: bands.clone(), original: a, made: Some(b), seconds: 2.0, from: 0.5, master: false, levels: [0.0, 0.0] };
        assert!(r.play(&l, 0).is_err());
        assert_eq!(r.at(), None);
        r.play(&l, 48_000).unwrap();
        let near = |x: f32, y: f32| (x - y).abs() < 5e-4;
        let out = run(&mut p, 9600);
        assert!(near(out[9599], 0.07) && near(out[4800], 0.06), "{} {}", out[4800], out[9599]);
        assert!((r.at().unwrap() - 0.7).abs() < 0.002);
        // the other one goes on from there
        r.set(true, [0.0, 0.0], &tone, &bands);
        let out = run(&mut p, 9600);
        assert!(near(out[9599], 0.27), "{}", out[9599]);
        // at the same loudness there is no difference left
        r.set(true, [0.0, -9.5424], &tone, &bands);
        let out = run(&mut p, 4800);
        assert!(near(out[4799], 0.1), "{}", out[4799]);
        // another point, then the end by itself
        r.play(&Listen { from: 1.9, ..l.clone() }, 48_000).unwrap();
        let out = run(&mut p, 9600);
        assert!(out.iter().all(|x| *x < 0.21) && out[9599] == 0.0 && r.at().is_none());
        // without a master yet, and STOP
        r.play(&Listen { made: None, ..l }, 48_000).unwrap();
        assert!(run(&mut p, 960)[959] > 0.04);
        // in its place the equalizer: a slow ramp is all bass
        tone.eq[1].gain = -6.0206;
        r.set(true, [0.0, 0.0], &tone, &bands);
        let out = run(&mut p, 9600);
        assert!((out[9599] - 0.036).abs() < 2e-3, "{}", out[9599]);
        r.stop();
        let out = run(&mut p, 1440);
        assert!(out[1439] == 0.0 && r.at().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
