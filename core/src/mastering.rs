//! What makes a master of a recording: loudness and true peak as ITU-R BS.1770-4 and EBU R 128
//! measure them, a true-peak limiter that looks ahead, and the dither of the 16-bit files.
//!
//! It works on a file, a frame after the other: nothing here is for the audio callback.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub type Frame = [f32; 2];

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-9).log10()
}

// ==================== TRUE PEAK ====================

/// Samples around a point of the wave between two of them
const TAPS: usize = 128;
/// Those of the quick look
const FEW: usize = 32;
/// Frames that come in before the peak of one is known
const AHEAD: usize = TAPS / 2;

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..20 {
        term *= (x / 2.0 / k as f64).powi(2);
        sum += term;
    }
    sum
}

/// The wave `p` of the way (0..1) from the middle sample to the next, out of `N` of them.
fn between<const N: usize>(p: f64) -> [f32; N] {
    let half = N as f64 / 2.0;
    let h: [f64; N] = std::array::from_fn(|i| {
        let x = i as f64 - (half - 1.0) - p;
        let a = std::f64::consts::PI * x;
        a.sin() / a * bessel_i0(3.0 * (1.0 - (x / half).powi(2)).max(0.0).sqrt())
    });
    let sum: f64 = h.iter().sum();
    h.map(|v| (v / sum) as f32)
}

fn dot(x: &[f32], h: &[f32]) -> f32 {
    let mut sum = [0.0f32; 8];
    for (x, h) in x.chunks_exact(8).zip(h.chunks_exact(8)) {
        for i in 0..8 {
            sum[i] += x[i] * h[i];
        }
    }
    sum.iter().sum()
}

/// The level of the wave between a sample and the next: a quick look at four times the sample rate,
/// and where it matters a good one at eight, that sees also the peaks made by the highest notes.
struct TruePeak {
    quick: [[f32; FEW]; 3],
    good: [[f32; TAPS]; 7],
    /// Each channel written twice, so that the last `TAPS` are always in a row
    ring: [[f32; TAPS * 2]; 2],
    at: usize,
}

impl TruePeak {
    fn new() -> Self {
        Self {
            quick: std::array::from_fn(|i| between((i + 1) as f64 / 4.0)),
            good: std::array::from_fn(|i| between((i + 1) as f64 / 8.0)),
            ring: [[0.0; TAPS * 2]; 2],
            at: 0,
        }
    }

    /// The peak from the frame that came in `AHEAD` frames ago to the one after it; well measured
    /// if it may be over `level`, otherwise only about right.
    fn push(&mut self, f: Frame, level: f32) -> f32 {
        let mut peak = 0.0f32;
        for (ring, x) in self.ring.iter_mut().zip(f) {
            ring[self.at] = x;
            ring[self.at + TAPS] = x;
            let last = &ring[self.at + 1..self.at + 1 + TAPS];
            let middle = &last[AHEAD - FEW / 2..AHEAD + FEW / 2];
            let mut p = last[AHEAD - 1].abs().max(last[AHEAD].abs());
            for h in &self.quick {
                p = p.max(dot(middle, h).abs());
            }
            if p > level * 0.7 {
                for h in &self.good {
                    p = p.max(dot(last, h).abs());
                }
            }
            peak = peak.max(p);
        }
        self.at = (self.at + 1) % TAPS;
        peak
    }
}

// ==================== LOUDNESS ====================

#[derive(Clone, Copy, Default)]
pub(crate) struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}

impl Biquad {
    pub fn new(b: [f64; 3], a: [f64; 3]) -> Self {
        Self { b: b.map(|v| v / a[0]), a: [a[1] / a[0], a[2] / a[0]], z: [[0.0; 2]; 2] }
    }

    /// In the place of another one, that was playing.
    pub fn going_on(self, old: &Self) -> Self {
        Self { z: old.z, ..self }
    }

    pub fn db_at(&self, hz: f64, rate: f64) -> f64 {
        let (s, c) = (std::f64::consts::TAU * hz / rate).sin_cos();
        let (s2, c2) = (2.0 * s * c, c * c - s * s);
        let size = |p: [f64; 3]| (p[0] + p[1] * c + p[2] * c2).powi(2) + (p[1] * s + p[2] * s2).powi(2);
        10.0 * (size(self.b).max(1e-30) / size([1.0, self.a[0], self.a[1]])).log10()
    }

    pub fn run(&mut self, ch: usize, x: f64) -> f64 {
        let z = &mut self.z[ch];
        let y = self.b[0] * x + z[0];
        z[0] = self.b[1] * x - self.a[0] * y + z[1];
        z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The two filters of the K weighting, at any sample rate.
pub(crate) fn k_weighting(rate: f64) -> [Biquad; 2] {
    let (q, k) = (0.7071752369554196, (std::f64::consts::PI * 1681.974450955533 / rate).tan());
    let vh = 10f64.powf(3.999843853973347 / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        ..Default::default()
    };
    let (q, k) = (0.5003270373238773, (std::f64::consts::PI * 38.13547087602444 / rate).tan());
    let a0 = 1.0 + k / q + k * k;
    let high = Biquad { b: [1.0, -2.0, 1.0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0], ..Default::default() };
    [shelf, high]
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Measures {
    /// Integrated, LUFS; `None`: silence, or less than 0.4 s
    pub loudness: Option<f64>,
    /// dBTP
    pub true_peak: f64,
    /// Loudness range, LU: between the quiet parts and the loud ones
    pub range: f64,
}

pub struct Meter {
    filters: [Biquad; 2],
    peak: TruePeak,
    top: f32,
    /// Frames in 100 ms
    hop: usize,
    n: usize,
    sum: f64,
    /// Mean energy of each 100 ms
    hops: Vec<f64>,
}

impl Meter {
    pub fn new(rate: u32) -> Self {
        Self { filters: k_weighting(rate as f64), peak: TruePeak::new(), top: 0.0, hop: (rate as usize / 10).max(1), n: 0, sum: 0.0, hops: Vec::new() }
    }

    pub fn push(&mut self, f: Frame) {
        self.top = self.top.max(self.peak.push(f, self.top));
        for (ch, x) in f.into_iter().enumerate() {
            let [shelf, high] = &mut self.filters;
            let y = high.run(ch, shelf.run(ch, x as f64));
            self.sum += y * y;
        }
        self.n += 1;
        if self.n == self.hop {
            self.hops.push(self.sum / self.hop as f64);
            (self.n, self.sum) = (0, 0.0);
        }
    }

    pub fn end(mut self) -> Measures {
        for _ in 0..AHEAD {
            self.top = self.top.max(self.peak.push([0.0; 2], self.top));
        }
        let lufs = |e: f64| -0.691 + 10.0 * e.max(1e-12).log10();
        // the blocks of so many hops over -70 LUFS, and then over their mean less `under` LU
        let gated = |hops: usize, under: f64| -> Vec<f64> {
            let mut e: Vec<f64> = self.hops.windows(hops).map(|w| w.iter().sum::<f64>() / hops as f64).filter(|e| lufs(*e) > -70.0).collect();
            let gate = lufs(e.iter().sum::<f64>() / e.len().max(1) as f64) - under;
            e.retain(|e| lufs(*e) > gate);
            e
        };
        let blocks = gated(4, 10.0);
        let mut short = gated(30, 20.0);
        short.sort_by(f64::total_cmp);
        let at = |p: f64| short.get(((short.len().max(1) - 1) as f64 * p).round() as usize).map_or(0.0, |e| lufs(*e));
        Measures {
            loudness: (!blocks.is_empty()).then(|| lufs(blocks.iter().sum::<f64>() / blocks.len() as f64)),
            true_peak: db(self.top as f64),
            range: at(0.95) - at(0.10),
        }
    }
}

// ==================== LIMITER ====================

/// Mean of the last `len` values.
struct Mean {
    last: VecDeque<f64>,
    sum: f64,
}

impl Mean {
    fn new(len: usize) -> Self {
        Self { last: vec![1.0; len].into(), sum: len as f64 }
    }

    fn push(&mut self, x: f64) -> f64 {
        self.last.push_back(x);
        self.sum += x - self.last.pop_front().unwrap_or(x);
        self.sum / self.last.len() as f64
    }
}

/// How quick the limiter is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Speed {
    /// It doesn't touch the bass, but round each peak the sound goes down with it
    Clean,
    /// Only the peak goes down, so that much more loudness is possible; a loud bass is a little distorted
    Loud,
}

impl Speed {
    /// Seconds: how far ahead it looks, and back after a peak on its own
    fn times(self) -> (f64, f64) {
        match self {
            Speed::Clean => (0.005, 0.03),
            Speed::Loud => (0.0025, 0.01),
        }
    }
}

/// While it is loud all the time: quicker, it would follow the wave of the bass and distort it
const SLOW_S: f64 = 0.2;

/// Gain, then a limiter on the true peak: the gain goes down in the few ms before a peak, in a smooth
/// curve that has arrived when the peak does. It comes back quickly to the gain of the last moments,
/// and slowly from there: a drum doesn't pull down what follows. Both channels together.
pub struct Limiter {
    gain: f32,
    ceiling: f32,
    peak: TruePeak,
    look: usize,
    n: u64,
    /// The lowest gain wanted in the last `look` + 1 frames is the first: (frame, gain), rising
    lows: VecDeque<(u64, f64)>,
    held: f64,
    /// The gain wanted in the last moments
    usual: f64,
    quick: f64,
    slow: f64,
    smooth: [Mean; 2],
    delay: VecDeque<Frame>,
    lowest: f64,
}

impl Limiter {
    pub fn new(rate: u32, gain_db: f64, ceiling_db: f64, speed: Speed) -> Self {
        let (ahead, back) = speed.times();
        let look = ((ahead * rate as f64) as usize).max(4);
        Self {
            gain: 10f64.powf(gain_db / 20.0) as f32,
            ceiling: 10f64.powf(ceiling_db / 20.0) as f32,
            peak: TruePeak::new(),
            look,
            n: 0,
            // room for all they will hold: it may be in the audio callback
            lows: VecDeque::with_capacity(look + 2),
            held: 1.0,
            usual: 1.0,
            quick: 1.0 - (-1.0 / (back * rate as f64)).exp(),
            slow: 1.0 - (-1.0 / (SLOW_S * rate as f64)).exp(),
            smooth: [Mean::new(look / 2), Mean::new(look - look / 2 + 1)],
            delay: VecDeque::with_capacity(AHEAD + look + 1),
            lowest: 1.0,
        }
    }

    fn late(&self) -> usize {
        AHEAD + self.look - 1
    }

    /// A frame in, and out the one of some milliseconds ago (`None`: not there yet).
    pub fn push(&mut self, f: Frame) -> Option<Frame> {
        let f = f.map(|s| if s.is_finite() { s * self.gain } else { 0.0 });
        let peak = self.peak.push(f, self.ceiling);
        let want = if peak > self.ceiling { (self.ceiling / peak) as f64 } else { 1.0 };
        while self.lows.back().is_some_and(|l| l.1 >= want) {
            self.lows.pop_back();
        }
        self.lows.push_back((self.n, want));
        while self.lows.front().is_some_and(|l| l.0 + (self.look as u64) < self.n) {
            self.lows.pop_front();
        }
        self.n += 1;
        let low = self.lows.front().map_or(1.0, |l| l.1);
        self.usual += (low - self.usual) * self.slow;
        let back = if self.held < self.usual { self.quick } else { self.slow };
        self.held = low.min(self.held + (1.0 - self.held) * back);
        let [a, b] = &mut self.smooth;
        let g = b.push(a.push(self.held));
        self.lowest = self.lowest.min(g);
        self.delay.push_back(f);
        if self.delay.len() <= self.late() {
            return None;
        }
        let c = self.ceiling;
        self.delay.pop_front().map(|f| f.map(|s| (s * g as f32).clamp(-c, c)))
    }

    /// The frames still inside; with them, as many came out as went in.
    pub fn end(&mut self) -> Vec<Frame> {
        let left = self.delay.len();
        let mut out = Vec::with_capacity(left);
        while out.len() < left {
            out.extend(self.push([0.0; 2]));
        }
        out
    }

    /// The most that it took away, dB (>= 0).
    pub fn reduction(&self) -> f64 {
        -db(self.lowest)
    }
}

// ==================== SPECTRUM ====================

const FFT: usize = 16_384;
/// Points of a spectrum: twelve to the octave, from 20 Hz to 20.5 kHz
pub const POINTS: usize = 121;
/// What there is not, dB
const NOTHING: f64 = -150.0;

/// The mean spectrum of a piece, both channels together.
pub struct Spectrum {
    /// Frames in a block, a power of two
    size: usize,
    rate: f64,
    window: Vec<f64>,
    turns: Vec<[f64; 2]>,
    last: Vec<Frame>,
    z: Vec<[f64; 2]>,
    power: Vec<f64>,
    blocks: u64,
}

impl Spectrum {
    pub fn new(rate: u32) -> Self {
        Self::sized(rate, FFT)
    }

    /// A short block follows the music, a long one tells the low notes apart.
    pub fn sized(rate: u32, size: usize) -> Self {
        let size = size.next_power_of_two();
        let turn = |i: usize| std::f64::consts::TAU * i as f64 / size as f64;
        Self {
            size,
            rate: rate as f64,
            window: (0..size).map(|i| 0.5 - 0.5 * turn(i).cos()).collect(),
            turns: (0..size / 2).map(|i| [turn(i).cos(), -turn(i).sin()]).collect(),
            last: Vec::with_capacity(size),
            z: vec![[0.0; 2]; size],
            power: vec![0.0; size / 2 + 1],
            blocks: 0,
        }
    }

    pub fn push(&mut self, f: Frame) {
        self.last.push(f);
        if self.last.len() == self.size {
            self.block();
            self.last.drain(..self.size / 2);
        }
    }

    /// Left and right as real and imaginary part: a single self.size has both.
    fn block(&mut self) {
        let bits = self.size.trailing_zeros();
        for (i, (f, w)) in self.last.iter().zip(&self.window).enumerate() {
            self.z[(i as u32).reverse_bits() as usize >> (32 - bits)] = [f[0] as f64 * w, f[1] as f64 * w];
        }
        let mut half = 1;
        while half < self.size {
            for pair in self.z.chunks_exact_mut(half * 2) {
                let (a, b) = pair.split_at_mut(half);
                for ((a, b), [c, s]) in a.iter_mut().zip(b).zip(self.turns.iter().step_by(self.size / 2 / half)) {
                    let t = [b[0] * c - b[1] * s, b[0] * s + b[1] * c];
                    *b = [a[0] - t[0], a[1] - t[1]];
                    *a = [a[0] + t[0], a[1] + t[1]];
                }
            }
            half *= 2;
        }
        let of = |z: [f64; 2]| z[0] * z[0] + z[1] * z[1];
        for (k, p) in self.power.iter_mut().enumerate() {
            *p += of(self.z[k]) + of(self.z[(self.size - k) % self.size]);
        }
        self.blocks += 1;
    }

    /// Level of a sixth of an octave around each of the points, dB: point `i` is at 20 * 2^(i/12) Hz.
    pub fn end(mut self) -> Vec<f64> {
        if self.blocks == 0 {
            self.last.resize(self.size, [0.0; 2]);
            self.block();
        }
        let scale = 1.0 / (self.blocks as f64 * self.size as f64 * self.window.iter().map(|w| w * w).sum::<f64>());
        let bin = self.rate / self.size as f64;
        (0..POINTS)
            .map(|i| {
                let f = 20.0 * 2f64.powf(i as f64 / 12.0);
                let (from, to) = (f * 2f64.powf(-1.0 / 12.0) / bin, f * 2f64.powf(1.0 / 12.0) / bin);
                if to > (self.size / 2) as f64 {
                    return NOTHING;
                }
                // each bin goes half a bin to the sides: of the first and the last, the part inside
                let sum: f64 = (from.round() as usize..=to.round() as usize)
                    .filter_map(|k| Some(self.power.get(k)? * ((k as f64 + 0.5).min(to) - (k as f64 - 0.5).max(from)).max(0.0)))
                    .sum();
                (10.0 * (sum * scale).max(1e-30).log10()).max(NOTHING)
            })
            .collect()
    }
}

// ==================== DITHER ====================

/// Noise of a 16-bit step, triangular: what is lower than the last bit fades in it instead of
/// becoming distortion.
pub struct Dither(u32);

impl Default for Dither {
    fn default() -> Self {
        Self(0x9E37_79B9)
    }
}

impl Dither {
    fn half(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0 - 0.5
    }

    pub fn add(&mut self, s: f32) -> f32 {
        s + (self.half() + self.half()) / 32_767.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn measure(rate: u32, frames: impl Iterator<Item = Frame>) -> Measures {
        let mut m = Meter::new(rate);
        frames.for_each(|f| m.push(f));
        m.end()
    }

    fn sine(rate: u32, hz: f64, level_db: f64, seconds: f64) -> impl Iterator<Item = Frame> {
        let a = 10f64.powf(level_db / 20.0);
        (0..(seconds * rate as f64) as usize).map(move |i| [(a * (TAU * hz * i as f64 / rate as f64).sin()) as f32; 2])
    }

    /// The test signals of EBU Tech 3341 and 3342, shorter.
    #[test]
    fn loudness_is_the_one_of_ebu() {
        for rate in [44_100, 48_000, 96_000] {
            for level in [-23.0, -33.0] {
                let m = measure(rate, sine(rate, 1000.0, level, 4.0));
                assert!((m.loudness.unwrap() - level).abs() < 0.1, "{rate} {level} {m:?}");
                assert!((m.true_peak - level).abs() < 0.1 && m.range < 0.1, "{m:?}");
            }
        }
        // the quiet parts are left out: case 3, and case 4 with the silence
        let parts = |p: &[(f64, f64)]| measure(16_000, p.to_vec().into_iter().flat_map(|(db, s)| sine(16_000, 1000.0, db, s)));
        for p in [&[(-36.0, 3.0), (-23.0, 18.0), (-36.0, 3.0)][..], &[(-72.0, 3.0), (-36.0, 3.0), (-23.0, 18.0), (-36.0, 3.0), (-72.0, 3.0)]] {
            assert!((parts(p).loudness.unwrap() + 23.0).abs() < 0.1, "{:?}", parts(p));
        }
        assert!((parts(&[(-20.0, 10.0), (-30.0, 10.0)]).range - 10.0).abs() < 1.0);
        assert_eq!(measure(48_000, std::iter::repeat_n([0.0; 2], 96_000)).loudness, None);
    }

    /// A sine at a quarter of the sample rate, sampled away from its tops.
    #[test]
    fn true_peak_is_seen_between_the_samples() {
        let m = measure(48_000, (0..48_000).map(|i| [(0.5 * (TAU * (i as f64 / 4.0 + 0.125)).sin()) as f32, 0.0]));
        assert!((m.true_peak + 6.02).abs() < 0.2, "{m:?}");
    }

    /// The case that a short filter reads 0.6 dB low: loud notes close to half the sample rate.
    #[test]
    fn true_peak_is_right_also_for_the_highest_notes() {
        for hz in [15_100.0, 19_000.0, 20_500.0] {
            let m = measure(48_000, sine(48_000, hz, 0.0, 0.5).enumerate().map(|(i, f)| f.map(|x| x * 0.5 * (i.min(24_000 - i) as f32 / 4000.0).min(1.0))));
            assert!((m.true_peak + 6.02).abs() < 0.15, "{hz} {m:?}");
        }
    }

    #[test]
    fn spectrum_has_the_notes_where_and_as_loud_as_they_are() {
        for rate in [44_100, 48_000] {
            let mut s = Spectrum::new(rate);
            // 40 Hz at -6 dB, 1280 Hz at -20 dB, on both sides
            sine(rate, 40.0, -6.0, 2.0).zip(sine(rate, 1280.0, -20.0, 2.0)).for_each(|(a, b)| s.push([a[0] + b[0], a[1] + b[1]]));
            let v = s.end();
            assert_eq!(v.len(), POINTS);
            assert!((v[12] + 6.0).abs() < 1.5 && (v[72] + 20.0).abs() < 0.2, "{} {}", v[12], v[72]);
            assert!(v[42] < -60.0 && v[110] < -80.0, "{} {}", v[42], v[110]);
        }
    }

    #[test]
    fn limiter_keeps_the_ceiling_and_the_length() {
        // bursts of notes, 12 dB too loud
        let input: Vec<Frame> = (0..96_000)
            .map(|i| {
                let t = i as f64 / 48_000.0;
                let e = (-(t * 4.0).fract() * 6.0).exp();
                [(4.0 * e * (TAU * 55.0 * t).sin()) as f32, (3.0 * e * (TAU * 7001.0 * t).sin()) as f32]
            })
            .collect();
        let limited = |speed| {
            let mut lim = Limiter::new(48_000, 0.0, -1.0, speed);
            let mut out: Vec<Frame> = input.iter().filter_map(|f| lim.push(*f)).collect();
            out.extend(lim.end());
            (out, lim)
        };
        let (quick, _) = limited(Speed::Loud);
        let quick = measure(48_000, quick.into_iter());
        let (out, lim) = limited(Speed::Clean);
        assert_eq!(out.len(), input.len());
        let m = measure(48_000, out.iter().copied());
        assert!(m.true_peak < -0.9 && m.true_peak > -1.5, "{m:?}");
        assert!(quick.true_peak < -0.9 && quick.loudness > m.loudness, "{quick:?} {m:?}");
        assert!(lim.reduction() > 11.0, "{}", lim.reduction());
        // it is gain, not clipping: from a frame to the next it hardly moves
        let gains: Vec<f32> = input.iter().zip(&out).filter(|(i, _)| i[0].abs() > 0.5).map(|(i, o)| o[0] / i[0]).collect();
        let (min, max) = gains.iter().fold((9.0f32, 0.0f32), |(a, b), g| (a.min(*g), b.max(*g)));
        // (a burst begins with a step: between the samples the wave goes over its 4.0)
        assert!(min > 0.18 && max < 1.0001, "{min} {max}");
    }

    #[test]
    fn what_is_under_the_ceiling_is_only_delayed_and_put_back_in_place() {
        let input: Vec<Frame> = sine(44_100, 440.0, -6.0, 0.5).collect();
        let mut lim = Limiter::new(44_100, 3.0, -1.0, Speed::Clean);
        let mut out: Vec<Frame> = input.iter().filter_map(|f| lim.push(*f)).collect();
        out.extend(lim.end());
        let g = 10f32.powf(3.0 / 20.0);
        assert_eq!(out.len(), input.len());
        assert!(input.iter().zip(&out).all(|(i, o)| (i[0] * g - o[0]).abs() < 1e-6));
        assert!(lim.reduction() < 1e-6);
    }

    #[test]
    fn dither_is_small_and_centred() {
        let mut d = Dither::default();
        let v: Vec<f32> = (0..100_000).map(|_| d.add(0.0) * 32_767.0).collect();
        assert!(v.iter().all(|x| x.abs() <= 1.0) && (v.iter().sum::<f32>() / 1e5).abs() < 0.01);
    }
}
