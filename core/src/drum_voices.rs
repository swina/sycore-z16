//! The voices of the kits that sound like real instruments: struck skins, metal and wood as the
//! sum of their modes (each a sine that dies away by itself), and noise for sticks, wires and seeds.

use crate::drum_kit::{Bp, Noise, OnePole, KIT_SR};
use std::f32::consts::TAU;

/// Frequency, level, and time to fall to about a third
type Mode = (f32, f32, f32);

struct Voice {
    out: Vec<f32>,
    rng: Noise,
}

fn time(i: usize) -> f32 {
    i as f32 / KIT_SR as f32
}

fn fall(t: f32, decay: f32) -> f32 {
    (-t / decay).exp()
}

impl Voice {
    fn new(seconds: f32, seed: u32) -> Self {
        Self { out: vec![0.0; (seconds * KIT_SR as f32) as usize], rng: Noise(seed.wrapping_mul(0x9E37_79B9) | 1) }
    }

    /// Modes that begin `bend` higher (0.1 = 10 %) and come down in `settle` seconds, as a skin does.
    fn modes(mut self, bend: f32, settle: f32, modes: &[Mode]) -> Self {
        for &(hz, level, decay) in modes {
            let mut phase = 0.0f32;
            for (i, o) in self.out.iter_mut().enumerate() {
                let t = time(i);
                phase = (phase + hz * (1.0 + bend * fall(t, settle)) / KIT_SR as f32).fract();
                *o += (phase * TAU).sin() * level * fall(t, decay);
            }
        }
        self
    }

    /// Noise around `hz` (`q`: how narrow) with the envelope `shape(t)`.
    fn noise(mut self, hz: f32, q: f32, level: f32, shape: impl Fn(f32) -> f32) -> Self {
        let (mut bp, rng) = (Bp::new(hz, q), &mut self.rng);
        for (i, o) in self.out.iter_mut().enumerate() {
            // the level is about the same whatever the width
            *o += bp.run(rng.next()) * level * (q * 9000.0 / hz).sqrt().clamp(0.6, 5.0) * shape(time(i));
        }
        self
    }

    /// Noise over `hz`: air, wires, sizzle.
    fn air(mut self, hz: f32, level: f32, shape: impl Fn(f32) -> f32) -> Self {
        let (mut a, mut b, rng) = (OnePole::new(hz), OnePole::new(hz), &mut self.rng);
        for (i, o) in self.out.iter_mut().enumerate() {
            let x = a.hp(rng.next());
            *o += b.hp(x) * level * shape(time(i));
        }
        self
    }

    /// Metal: `n` modes at random between two frequencies, the high ones shorter.
    fn metal(mut self, n: usize, from: f32, to: f32, level: f32, long: f32, shape: impl Fn(f32) -> f32) -> Self {
        let mut own = vec![0.0f32; self.out.len()];
        for k in 0..n {
            let x = (k as f32 + 0.5 + self.rng.next() * 0.45) / n as f32;
            let hz = (from * (to / from).powf(x)).min(KIT_SR as f32 * 0.45);
            let (start, decay) = (self.rng.next(), long * (from / hz).powf(0.35));
            for (i, o) in own.iter_mut().enumerate() {
                *o += ((time(i) * hz + start) * TAU).sin() * fall(time(i), decay);
            }
        }
        let level = level / (n as f32).sqrt();
        for (i, (o, m)) in self.out.iter_mut().zip(own).enumerate() {
            *o += m * level * shape(time(i));
        }
        self
    }

    /// The warmth of a skin hit hard.
    fn drive(mut self, much: f32) -> Self {
        self.out.iter_mut().for_each(|o| *o = (*o * much).tanh());
        self
    }
}

/// Up in `attack` seconds, then down.
fn swell(attack: f32, decay: f32) -> impl Fn(f32) -> f32 {
    move |t| if t < attack { t / attack } else { fall(t - attack, decay) }
}

fn tambourine(seed: u32) -> Voice {
    // the jingles touch each other three times
    let hits = |t: f32| [(0.0, 1.0, 0.05), (0.028, 0.45, 0.05), (0.062, 0.3, 0.09)].iter().map(|&(at, a, d)| if t >= at { a * fall(t - at, d) } else { 0.0 }).sum::<f32>();
    Voice::new(0.45, seed).metal(18, 4800.0, 13_000.0, 0.8, 0.12, hits).air(7000.0, 0.5, hits)
}

/// Acoustic drums; `role` as `drum_machine::DM_TRACK_NAMES`.
pub(crate) fn studio(role: usize) -> Vec<f32> {
    let v = |s: f32| Voice::new(s, 101 + role as u32);
    let tom = |hz: f32, s: f32| {
        v(s).modes(0.14, 0.05, &[(hz, 1.0, s * 0.3), (hz * 1.59, 0.42, s * 0.16), (hz * 2.14, 0.24, s * 0.1), (hz * 2.65, 0.13, s * 0.07)]).noise(2600.0, 0.8, 0.5, |t| fall(t, 0.005)).drive(1.3)
    };
    let hat = |s: f32, long: f32| v(s).metal(26, 4400.0, 16_000.0, 0.6, long, |_| 1.0).air(7500.0, 0.55, move |t| 0.6 * fall(t, 0.012) + 0.7 * fall(t, long * 0.8)).noise(4200.0, 1.0, 0.25, |t| fall(t, 0.006));
    match role {
        0 => v(0.55).modes(0.75, 0.014, &[(54.0, 1.0, 0.15), (96.0, 0.35, 0.06), (170.0, 0.12, 0.03)]).noise(3300.0, 0.9, 0.45, |t| fall(t, 0.005)).noise(420.0, 0.7, 0.3, |t| fall(t, 0.016)).drive(1.6),
        1 => v(0.5)
            .modes(0.1, 0.02, &[(188.0, 0.55, 0.075), (283.0, 0.36, 0.05), (372.0, 0.22, 0.04), (521.0, 0.15, 0.03), (707.0, 0.1, 0.02)])
            .noise(4300.0, 0.5, 0.66, |t| 0.5 * fall(t, 0.015) + 0.75 * fall(t, 0.11))
            .air(2600.0, 0.4, |t| fall(t, 0.12))
            .noise(2300.0, 1.2, 0.4, |t| fall(t, 0.005))
            .drive(1.25),
        // some people, never quite together
        2 => [(0.0, 1250.0), (0.004, 1600.0), (0.0095, 1050.0), (0.013, 1900.0), (0.019, 1400.0)].iter().fold(v(0.4), |v, &(at, hz)| v.noise(hz, 1.3, 0.6, move |t| if t >= at { fall(t - at, 0.007) } else { 0.0 })).noise(1500.0, 0.6, 0.28, |t| if t > 0.02 { fall(t - 0.02, 0.07) } else { 0.0 }),
        3 => hat(0.22, 0.035),
        4 => hat(1.0, 0.3),
        5 => tom(88.0, 1.0),
        6 => tom(146.0, 0.8),
        7 => v(1.2).metal(70, 1500.0, 16_500.0, 0.8, 0.32, |t| 0.35 + 0.65 * swell(0.012, 0.3)(t)).air(5000.0, 0.45, |t| 0.6 * fall(t, 0.05) + 0.4 * fall(t, 0.2)),
        8 => v(0.16).modes(0.0, 1.0, &[(415.0, 0.3, 0.022), (1240.0, 1.0, 0.016), (2470.0, 0.55, 0.011), (3890.0, 0.3, 0.007)]).noise(3000.0, 1.0, 0.4, |t| fall(t, 0.003)),
        9 => v(0.5).modes(0.0, 1.0, &[(587.0, 0.9, 0.11), (845.0, 0.8, 0.1), (1395.0, 0.4, 0.06), (2140.0, 0.3, 0.045), (3310.0, 0.2, 0.03)]).noise(3500.0, 1.0, 0.3, |t| fall(t, 0.003)),
        _ => tambourine(77),
    }
    .out
}

/// Percussion, each on the track that has the same part in a rhythm (`PERCUSSION_NAMES`).
pub(crate) fn percussion(role: usize) -> Vec<f32> {
    let v = |s: f32| Voice::new(s, 301 + role as u32);
    let conga = |hz: f32, s: f32| {
        v(s).modes(0.05, 0.03, &[(hz, 1.0, s * 0.27), (hz * 1.52, 0.22, s * 0.1), (hz * 2.02, 0.3, s * 0.12), (hz * 2.98, 0.14, s * 0.06), (hz * 4.1, 0.08, s * 0.04)]).noise(1500.0, 0.8, 0.35, |t| fall(t, 0.006))
    };
    match role {
        // surdo
        0 => v(1.1).modes(0.22, 0.035, &[(68.0, 1.0, 0.3), (108.0, 0.3, 0.13), (156.0, 0.12, 0.07)]).noise(300.0, 0.7, 0.35, |t| fall(t, 0.02)).drive(1.3),
        // cajon, near the edge: wood, and the strings behind it
        1 => v(0.4).modes(0.06, 0.02, &[(205.0, 0.7, 0.05), (418.0, 0.4, 0.035), (765.0, 0.25, 0.022)]).noise(2700.0, 0.6, 0.5, |t| fall(t, 0.022)).air(4000.0, 0.3, |t| fall(t, 0.065)),
        // conga, slap
        2 => v(0.3).modes(0.03, 0.02, &[(318.0, 0.5, 0.05), (640.0, 0.6, 0.035), (948.0, 0.5, 0.028), (1290.0, 0.35, 0.02), (1820.0, 0.2, 0.014)]).noise(2300.0, 0.8, 0.6, |t| fall(t, 0.009)),
        // shaker
        3 => v(0.17).air(5200.0, 0.8, swell(0.014, 0.026)).noise(6800.0, 1.2, 0.4, swell(0.014, 0.022)),
        // cabasa: the beads go round
        4 => v(0.42).air(5600.0, 0.9, |t| {
            let grain = (t * (105.0 - 120.0 * t.min(0.3))).fract();
            (0.35 + 0.65 * fall(grain, 0.3)) * swell(0.03, 0.1)(t)
        }),
        5 => conga(172.0, 0.85),
        6 => conga(246.0, 0.65),
        // triangle
        7 => v(2.6).modes(0.0, 1.0, &[(1630.0, 0.25, 0.9), (3920.0, 0.7, 0.85), (5440.0, 1.0, 0.7), (7360.0, 0.6, 0.5), (9870.0, 0.5, 0.38), (12_900.0, 0.3, 0.22)]).air(8000.0, 0.3, |t| fall(t, 0.004)),
        // claves
        8 => v(0.18).modes(0.0, 1.0, &[(2480.0, 1.0, 0.03), (2530.0, 0.35, 0.022), (6300.0, 0.2, 0.007)]).noise(4000.0, 1.0, 0.15, |t| fall(t, 0.002)),
        // agogo
        9 => v(0.7).modes(0.0, 1.0, &[(918.0, 1.0, 0.17), (1486.0, 0.35, 0.12), (2532.0, 0.5, 0.09), (4060.0, 0.25, 0.06), (5920.0, 0.15, 0.035)]).noise(5000.0, 1.0, 0.25, |t| fall(t, 0.003)),
        _ => tambourine(78),
    }
    .out
}
