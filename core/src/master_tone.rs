//! The sound of a master, before its limiter: a compressor in three bands, then an equalizer of six.
//! The same [`Chain`] makes the file and what is heard while the controls are moved; it doesn't
//! allocate, so that it may be in the audio callback.

use crate::mastering::{Biquad, Frame, POINTS};
use serde::{Deserialize, Serialize};
use std::f64::consts::{FRAC_1_SQRT_2, TAU};

pub const EQ_BANDS: usize = 6;
/// Where the bands of the compressor meet, Hz
const CROSS: [f64; 2] = [120.0, 2500.0];
/// Levels told apart: one to a dB, from -90 to +20
const LEVELS: usize = 110;
const LOWEST: f64 = -90.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EqKind {
    LowCut,
    LowShelf,
    Bell,
    HighShelf,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EqBand {
    pub kind: EqKind,
    pub on: bool,
    pub hz: f64,
    /// dB; not for the cut
    pub gain: f64,
    pub q: f64,
}

impl EqBand {
    fn new(kind: EqKind, hz: f64, q: f64) -> Self {
        Self { kind, on: kind != EqKind::LowCut, hz, gain: 0.0, q }
    }

    fn idle(&self) -> bool {
        !self.on || (self.kind != EqKind::LowCut && self.gain.abs() < 0.01)
    }

    /// The filters of the Audio EQ Cookbook.
    fn filter(&self, rate: f64) -> Biquad {
        let hz = self.hz.clamp(10.0, rate * 0.45);
        let a = 10f64.powf(self.gain.clamp(-12.0, 12.0) / 40.0);
        let (s, c) = (TAU * hz / rate).sin_cos();
        let alpha = s / (2.0 * self.q.clamp(0.3, 8.0));
        let r = 2.0 * a.sqrt() * alpha;
        let (b, a) = match self.kind {
            EqKind::LowCut => return pass(hz, rate, true),
            EqKind::Bell => ([1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a]),
            EqKind::LowShelf => (
                [a * (a + 1.0 - (a - 1.0) * c + r), 2.0 * a * (a - 1.0 - (a + 1.0) * c), a * (a + 1.0 - (a - 1.0) * c - r)],
                [a + 1.0 + (a - 1.0) * c + r, -2.0 * (a - 1.0 + (a + 1.0) * c), a + 1.0 + (a - 1.0) * c - r],
            ),
            EqKind::HighShelf => (
                [a * (a + 1.0 + (a - 1.0) * c + r), -2.0 * a * (a - 1.0 + (a + 1.0) * c), a * (a + 1.0 + (a - 1.0) * c - r)],
                [a + 1.0 - (a - 1.0) * c + r, 2.0 * (a - 1.0 - (a + 1.0) * c), a + 1.0 - (a - 1.0) * c - r],
            ),
        };
        Biquad::new(b, a)
    }
}

/// Second-order Butterworth.
fn pass(hz: f64, rate: f64, high: bool) -> Biquad {
    let (s, c) = (TAU * hz / rate).sin_cos();
    let alpha = s * FRAC_1_SQRT_2;
    let b = if high { [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0] } else { [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0] };
    Biquad::new(b, [1.0 + alpha, -2.0 * c, 1.0 - alpha])
}

/// What the user sets.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tone {
    pub eq: [EqBand; EQ_BANDS],
    /// Compression of lows, mids and highs, 0..=1
    pub comp: [f64; 3],
}

impl Default for Tone {
    fn default() -> Self {
        use EqKind::*;
        let b = EqBand::new;
        Self { eq: [b(LowCut, 25.0, 0.7), b(LowShelf, 80.0, 0.7), b(Bell, 250.0, 0.8), b(Bell, 1000.0, 0.8), b(Bell, 4000.0, 0.8), b(HighShelf, 10_000.0, 0.7)], comp: [0.0; 3] }
    }
}

// ==================== THREE BANDS ====================

/// Linkwitz-Riley, 24 dB to the octave: the bands together are the sound that came in, at every level.
#[derive(Clone, Copy)]
struct Split {
    low: [Biquad; 2],
    rest: [Biquad; 2],
    mid: [Biquad; 2],
    high: [Biquad; 2],
    /// The turn of phase that the second split gives to the others
    turn: Biquad,
}

impl Split {
    fn new(rate: f64) -> Self {
        let [a, b] = CROSS.map(|hz| hz.min(rate * 0.4));
        let (s, c) = (TAU * b / rate).sin_cos();
        let alpha = s * FRAC_1_SQRT_2;
        Self {
            low: [pass(a, rate, false); 2],
            rest: [pass(a, rate, true); 2],
            mid: [pass(b, rate, false); 2],
            high: [pass(b, rate, true); 2],
            turn: Biquad::new([1.0 - alpha, -2.0 * c, 1.0 + alpha], [1.0 + alpha, -2.0 * c, 1.0 - alpha]),
        }
    }

    fn run(&mut self, ch: usize, x: f64) -> [f64; 3] {
        let two = |f: &mut [Biquad; 2], x| {
            let y = f[0].run(ch, x);
            f[1].run(ch, y)
        };
        let low = two(&mut self.low, x);
        let rest = two(&mut self.rest, x);
        [self.turn.run(ch, low), two(&mut self.mid, rest), two(&mut self.high, rest)]
    }

    fn frame(&mut self, f: [f64; 2]) -> [[f64; 2]; 3] {
        let (l, r) = (self.run(0, f[0]), self.run(1, f[1]));
        std::array::from_fn(|b| [l[b], r[b]])
    }
}

fn level(energy: f64) -> f64 {
    10.0 * energy.max(1e-12).log10()
}

/// The peaks of each band: up at once, down in so many seconds, longer than a wave of the band.
#[derive(Clone, Copy)]
struct Follow {
    now: [f64; 3],
    down: [f64; 3],
}

const FALL: [f64; 3] = [0.04, 0.02, 0.01];

impl Follow {
    fn new(rate: f64) -> Self {
        Self { now: [0.0; 3], down: FALL.map(|s| (-1.0 / (s * rate)).exp()) }
    }

    /// dB
    fn push(&mut self, b: usize, [l, r]: [f64; 2]) -> f64 {
        self.now[b] = (l * l).max(r * r).max(self.now[b] * self.down[b]);
        level(self.now[b])
    }
}

/// How much sound each band has while its peaks are at each level: the compressor is set on it, so
/// that it works in the same way on a quiet recording and on a loud one.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Levels {
    /// (frames, energy)
    bands: [Vec<(u32, f64)>; 3],
}

pub struct LevelMeter {
    split: Split,
    follow: Follow,
    levels: Levels,
}

impl LevelMeter {
    pub fn new(rate: u32) -> Self {
        Self { split: Split::new(rate as f64), follow: Follow::new(rate as f64), levels: Levels { bands: std::array::from_fn(|_| vec![(0, 0.0); LEVELS]) } }
    }

    pub fn push(&mut self, f: Frame) {
        for (b, x) in self.split.frame(f.map(f64::from)).into_iter().enumerate() {
            let at = self.follow.push(b, x) - LOWEST;
            if at >= 0.0 {
                let (n, e) = &mut self.levels.bands[b][(at as usize).min(LEVELS - 1)];
                *n = n.saturating_add(1);
                *e += x[0] * x[0] + x[1] * x[1];
            }
        }
    }

    pub fn end(self) -> Levels {
        self.levels
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Comp {
    /// dB
    threshold: f64,
    /// dB taken away for each over the threshold; 0 = off
    slope: f64,
    make_up: f64,
}

const KNEE: f64 = 8.0;

impl Comp {
    /// `amount` 0..=1. The band is as loud after as before: what changes is the distance between
    /// its loud and quiet moments.
    fn new(amount: f64, band: &[(u32, f64)]) -> Self {
        let amount = amount.clamp(0.0, 1.0);
        let at = |i: usize| LOWEST + i as f64 + 0.5;
        // where the peaks are, on average
        let mean = |from: f64| {
            let (n, sum) = band.iter().enumerate().filter(|(i, _)| at(*i) > from).fold((0u64, 0.0), |(n, s), (i, b)| (n + b.0 as u64, s + b.0 as f64 * at(i)));
            (n > 0).then(|| sum / n as f64)
        };
        // the pauses don't count
        let Some(usual) = mean(-70.0).and_then(|m| mean(m - 15.0)).filter(|_| amount > 0.0) else { return Self::default() };
        let mut c = Self { threshold: usual + 4.0 - 6.0 * amount, slope: 1.0 - 1.0 / (1.0 + 2.5 * amount), make_up: 0.0 };
        let (before, after) = band.iter().enumerate().fold((0.0, 0.0), |(b, a), (i, (_, e))| {
            (b + e, a + e * 10f64.powf(-c.takes(at(i)) / 10.0))
        });
        c.make_up = level(before) - level(after);
        c
    }

    /// dB taken away at a level.
    fn takes(&self, level: f64) -> f64 {
        let over = level - self.threshold;
        self.slope * if over <= -KNEE / 2.0 { 0.0 } else if over < KNEE / 2.0 { (over + KNEE / 2.0).powi(2) / (2.0 * KNEE) } else { over }
    }
}

// ==================== THE CHAIN ====================

/// [`Tone`] on a certain recording.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    eq: [EqBand; EQ_BANDS],
    comp: [Comp; 3],
}

impl Shape {
    pub fn new(tone: &Tone, levels: &Levels) -> Self {
        Self { eq: tone.eq, comp: std::array::from_fn(|b| Comp::new(tone.comp[b], &levels.bands[b])) }
    }

    /// It changes nothing.
    pub fn idle(&self) -> bool {
        !self.compresses() && self.eq.iter().all(|b| b.idle())
    }

    fn compresses(&self) -> bool {
        self.comp.iter().any(|c| c.slope > 0.0)
    }
}

/// Attack and release of each band, seconds
const TIMES: [(f64, f64); 3] = [(0.004, 0.1), (0.002, 0.07), (0.001, 0.05)];

pub struct Chain {
    rate: f64,
    shape: Shape,
    eq: [Option<Biquad>; EQ_BANDS],
    split: Split,
    follow: Follow,
    /// dB taken away now
    down: [f64; 3],
    most: [f64; 3],
    times: [(f64, f64); 3],
}

impl Chain {
    pub fn new(rate: u32, shape: Shape) -> Self {
        let rate = rate as f64;
        let k = |s: f64| 1.0 - (-1.0 / (s * rate)).exp();
        let mut c = Self { rate, shape, eq: [None; EQ_BANDS], split: Split::new(rate), follow: Follow::new(rate), down: [0.0; 3], most: [0.0; 3], times: TIMES.map(|(a, r)| (k(a), k(r))) };
        c.set(shape);
        c
    }

    /// Other settings while it plays.
    pub fn set(&mut self, shape: Shape) {
        for (now, band) in self.eq.iter_mut().zip(&shape.eq) {
            *now = (!band.idle()).then(|| {
                let f = band.filter(self.rate);
                now.map_or(f, |old| f.going_on(&old))
            });
        }
        self.shape = shape;
    }

    pub fn push(&mut self, f: Frame) -> Frame {
        let mut x = f.map(|s| if s.is_finite() { s as f64 } else { 0.0 });
        if self.shape.compresses() {
            let bands = self.split.frame(x);
            x = [0.0; 2];
            for (b, [l, r]) in bands.into_iter().enumerate() {
                let c = &self.shape.comp[b];
                let peak = self.follow.push(b, [l, r]);
                let want = if c.slope > 0.0 { c.takes(peak) } else { 0.0 };
                let (attack, release) = self.times[b];
                self.down[b] += (want - self.down[b]) * if want > self.down[b] { attack } else { release };
                self.most[b] = self.most[b].max(self.down[b]);
                let g = 10f64.powf((c.make_up - self.down[b]) / 20.0);
                x[0] += l * g;
                x[1] += r * g;
            }
        }
        for f in self.eq.iter_mut().flatten() {
            x = [f.run(0, x[0]), f.run(1, x[1])];
        }
        x.map(|s| s as f32)
    }

    /// The most that each band was turned down, dB.
    pub fn reduction(&self) -> [f64; 3] {
        self.most
    }
}

// ==================== WHAT IS DRAWN, AND A PROPOSAL ====================

/// Hz of a point of a spectrum
fn point(i: usize) -> f64 {
    20.0 * 2f64.powf(i as f64 / 12.0)
}

#[derive(Debug, Clone, Serialize)]
pub struct Curve {
    /// dB of the equalizer at each point of the spectrum
    pub eq: Vec<f64>,
    /// How much louder it makes this spectrum, LU
    pub louder: f64,
}

pub fn curve(eq: &[EqBand; EQ_BANDS], spectrum: &[f64], rate: u32) -> Curve {
    let rate = rate as f64;
    let filters: Vec<Biquad> = eq.iter().filter(|b| !b.idle()).map(|b| b.filter(rate)).collect();
    let eq: Vec<f64> = (0..POINTS).map(|i| filters.iter().map(|f| f.db_at(point(i).min(rate * 0.49), rate)).sum()).collect();
    let k = crate::mastering::k_weighting(rate);
    let (before, after) = spectrum.iter().zip(&eq).enumerate().fold((1e-15, 1e-15), |(b, a), (i, (s, g))| {
        let heard = s + k.iter().map(|f| f.db_at(point(i).min(rate * 0.49), rate)).sum::<f64>();
        (b + 10f64.powf(heard / 10.0), a + 10f64.powf((heard + g) / 10.0))
    });
    Curve { louder: 10.0 * f64::log10(after / before), eq }
}

/// The most that [`suggest`] moves a band, dB
const GENTLE: f64 = 3.0;

/// An equalizer that brings a spectrum half the way to the balance of most finished music: a line
/// that goes down 1.5 dB to the octave (4.5 as the analyzers draw it). Never more than 3 dB.
pub fn suggest(spectrum: &[f64]) -> [EqBand; EQ_BANDS] {
    let mut eq = Tone::default().eq;
    eq[0].on = true;
    // how far from the line, on average between two frequencies; `None`: nearly nothing is there
    let far = |from: f64, to: f64| {
        let v: Vec<f64> = spectrum.iter().enumerate().filter(|(i, _)| (from..=to).contains(&point(*i))).map(|(i, s)| 10f64.powf((s + 1.5 * i as f64 / 12.0) / 10.0)).collect();
        (!v.is_empty()).then(|| level(v.iter().sum::<f64>() / v.len() as f64)).filter(|l| *l > -100.0)
    };
    let zones = [(35.0, 110.0), (160.0, 400.0), (600.0, 1600.0), (2500.0, 6500.0), (8000.0, 16_000.0)].map(|(a, b)| far(a, b));
    let there: Vec<f64> = zones.iter().flatten().copied().collect();
    if there.is_empty() {
        return eq;
    }
    // what is so far down isn't in the piece: there would be only noise to turn up
    let most = there.iter().copied().fold(f64::MIN, f64::max);
    let there: Vec<f64> = there.into_iter().filter(|z| most - z < 25.0).collect();
    let mean = there.iter().sum::<f64>() / there.len() as f64;
    for (band, zone) in eq[1..].iter_mut().zip(zones) {
        let Some(z) = zone.filter(|z| most - z < 25.0) else { continue };
        let gain = ((mean - z) * 0.5).clamp(-GENTLE, GENTLE);
        band.gain = if gain.abs() < 0.5 { 0.0 } else { (gain * 10.0).round() / 10.0 };
    }
    eq
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mastering::Spectrum;

    const RATE: u32 = 48_000;

    fn noise(n: usize) -> Vec<Frame> {
        let mut s = 1u32;
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                [((s >> 8) as f32 / 8_388_608.0 - 1.0) * 0.25; 2]
            })
            .collect()
    }

    fn levels(x: &[Frame]) -> Levels {
        let mut m = LevelMeter::new(RATE);
        x.iter().for_each(|f| m.push(*f));
        m.end()
    }

    fn spectrum(x: impl Iterator<Item = Frame>) -> Vec<f64> {
        let mut s = Spectrum::new(RATE);
        x.for_each(|f| s.push(f));
        s.end()
    }

    #[test]
    fn at_rest_nothing_is_touched() {
        let x = noise(5000);
        let shape = Shape::new(&Tone::default(), &levels(&x));
        assert!(shape.idle());
        let mut c = Chain::new(RATE, shape);
        assert!(x.iter().all(|f| c.push(*f) == *f));
    }

    /// The sound measured is the curve that was drawn.
    #[test]
    fn the_equalizer_does_what_it_draws() {
        let x = noise(RATE as usize * 2);
        let mut tone = Tone::default();
        for (b, g) in tone.eq.iter_mut().zip([0.0, 4.0, -3.0, 2.0, -5.0, 6.0]) {
            (b.on, b.gain) = (true, g);
        }
        let before = spectrum(x.iter().copied());
        let drawn = curve(&tone.eq, &before, RATE);
        assert!(drawn.eq[0] < -1.0 && (drawn.eq[120] - 6.0).abs() < 1.0, "{:?}", drawn.eq);
        let mut c = Chain::new(RATE, Shape::new(&tone, &levels(&x)));
        let after = spectrum(x.iter().map(|f| c.push(*f)));
        for i in 24..115 {
            assert!((after[i] - before[i] - drawn.eq[i]).abs() < 0.4, "{i}: {} {}", after[i] - before[i], drawn.eq[i]);
        }
        let loud = |x: &mut dyn Iterator<Item = Frame>| {
            let mut m = crate::mastering::Meter::new(RATE);
            x.for_each(|f| m.push(f));
            m.end().loudness.unwrap()
        };
        let mut c = Chain::new(RATE, Shape::new(&tone, &levels(&x)));
        // (noise goes on over the last point, where the spectrum ends)
        let louder = loud(&mut x.iter().map(|f| c.push(*f))) - loud(&mut x.iter().copied());
        assert!((louder - drawn.louder).abs() < 0.6, "{louder} {}", drawn.louder);
    }

    /// Bursts of noise over a quiet one: nearer to each other after, and the tone as it was.
    #[test]
    fn the_compressor_brings_levels_together_and_keeps_the_balance() {
        let x: Vec<Frame> = noise(RATE as usize * 4).into_iter().enumerate().map(|(i, f)| f.map(|s| if i % 24_000 < 12_000 { s } else { s * 0.1 })).collect();
        let l = levels(&x);
        let out = |amount: f64| -> Vec<Frame> {
            let mut c = Chain::new(RATE, Shape::new(&Tone { comp: [amount; 3], ..Default::default() }, &l));
            x.iter().map(|f| c.push(*f)).collect()
        };
        let part = |v: &[Frame], from: usize| level(v[RATE as usize..].chunks(24_000).flat_map(|c| &c[from..from + 5000]).map(|f| (f[0] * f[0]) as f64).sum::<f64>() / 30_000.0);
        let gap = |v: &[Frame]| part(v, 5000) - part(v, 18_000);
        let (none, half, full) = (gap(&x), gap(&out(0.5)), gap(&out(1.0)));
        assert!((none - 20.0).abs() < 0.5 && half < none - 0.5 && full < half - 1.0, "{none} {half} {full}");
        let (a, b) = (spectrum(x.iter().copied()), spectrum(out(1.0).into_iter()));
        for i in 40..115 {
            assert!((a[i] - b[i]).abs() < 1.5, "{i} {} {}", a[i], b[i]);
        }
        // a touch of it: the three bands put together are the whole
        let (a, b) = (spectrum(x.iter().copied()), spectrum(out(0.001).into_iter()));
        assert!((24..115).all(|i| (a[i] - b[i]).abs() < 0.1));
    }

    #[test]
    fn the_proposal_is_gentle_and_goes_the_right_way() {
        let line: Vec<f64> = (0..POINTS).map(|i| -30.0 - 1.5 * i as f64 / 12.0).collect();
        assert!(suggest(&line)[1..].iter().all(|b| b.gain == 0.0));
        // too much bass, and dull
        let dark: Vec<f64> = line.iter().enumerate().map(|(i, s)| s - i as f64 / 12.0 * 2.0).collect();
        let eq = suggest(&dark);
        assert!(eq[1].gain < -1.0 && eq[5].gain > 1.0 && eq.iter().all(|b| b.gain.abs() <= GENTLE), "{eq:?}");
        // a bass alone: no highs to turn up
        let bass: Vec<f64> = line.iter().enumerate().map(|(i, s)| if i > 40 { -90.0 } else { *s }).collect();
        assert!(suggest(&bass)[3..].iter().all(|b| b.gain == 0.0));
        assert!(suggest(&vec![-150.0; POINTS]).iter().all(|b| b.gain == 0.0));
    }
}
