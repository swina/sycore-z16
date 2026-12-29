use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

pub const ZPLANE_STAGES: usize = 6; // 6 cascaded biquads = 12-pole morphable morph filter architecture

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterModel {
    Lp24Resonant,
    Lp12Classic,
    Hp24Resonant,
    Bp12Vocal,
    FormantAh,
    FormantEe,
    FormantOo,
    PhaserNotch,
    CombMetallic,
    PeakTilt,
    /// Analog-style 4-pole transistor ladder (ZDF / TPT, tanh in the feedback loop, 2x
    /// oversampled): resonance compresses and blooms instead of whistling, self-oscillates at
    /// the top. POLES 6 = 2-pole tap (12 dB/oct). Morphs against any other frame by crossfade.
    Ladder,
}

impl FilterModel {
    #[inline]
    fn is_ladder(self) -> bool {
        matches!(self, FilterModel::Ladder)
    }
}

impl Default for FilterModel {
    fn default() -> Self {
        Self::Lp24Resonant
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct ZPlaneParams {
    pub enabled: bool,
    pub frame_a: FilterModel,
    pub frame_b: FilterModel,
    /// Continuous spectral morph between Frame A (-1.0) and Frame B (+1.0)
    pub morph: f32,
    /// Cutoff frequency in Hz (20.0 ..= 20000.0, logarithmic control)
    pub cutoff_hz: f32,
    /// Resonance (0.0 ..= 1.0)
    pub resonance: f32,
    /// Inter-stage nonlinear saturation drive (0.0 ..= 1.0)
    pub drive: f32,
    /// 6 poles (3 stages) or 12 poles (6 stages)
    pub poles: u8,
}

impl Default for ZPlaneParams {
    fn default() -> Self {
        Self {
            enabled: true,
            frame_a: FilterModel::Lp24Resonant,
            frame_b: FilterModel::FormantAh,
            morph: -1.0,
            cutoff_hz: 4200.0,
            resonance: 0.25,
            drive: 0.15,
            poles: 12,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct BiquadCoeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl BiquadCoeffs {
    #[inline]
    fn bypass() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }

    #[inline]
    fn lowpass(freq: f32, q: f32, sr: f32) -> Self {
        let f = freq.clamp(20.0, sr * 0.45);
        let q = q.clamp(0.35, 18.0);
        let w0 = 2.0 * PI * f / sr;
        let cos_w = w0.cos();
        let sin_w = w0.sin();
        let alpha = sin_w / (2.0 * q);
        let a0 = 1.0 + alpha;
        let inv = 1.0 / a0;
        Self {
            b0: ((1.0 - cos_w) * 0.5) * inv,
            b1: (1.0 - cos_w) * inv,
            b2: ((1.0 - cos_w) * 0.5) * inv,
            a1: (-2.0 * cos_w) * inv,
            a2: (1.0 - alpha) * inv,
        }
    }

    #[inline]
    fn highpass(freq: f32, q: f32, sr: f32) -> Self {
        let f = freq.clamp(20.0, sr * 0.45);
        let q = q.clamp(0.35, 18.0);
        let w0 = 2.0 * PI * f / sr;
        let cos_w = w0.cos();
        let sin_w = w0.sin();
        let alpha = sin_w / (2.0 * q);
        let a0 = 1.0 + alpha;
        let inv = 1.0 / a0;
        Self {
            b0: ((1.0 + cos_w) * 0.5) * inv,
            b1: -(1.0 + cos_w) * inv,
            b2: ((1.0 + cos_w) * 0.5) * inv,
            a1: (-2.0 * cos_w) * inv,
            a2: (1.0 - alpha) * inv,
        }
    }

    #[inline]
    fn bandpass(freq: f32, q: f32, sr: f32) -> Self {
        let f = freq.clamp(25.0, sr * 0.45);
        let q = q.clamp(0.4, 20.0);
        let w0 = 2.0 * PI * f / sr;
        let cos_w = w0.cos();
        let sin_w = w0.sin();
        let alpha = sin_w / (2.0 * q);
        let a0 = 1.0 + alpha;
        let inv = 1.0 / a0;
        Self {
            b0: alpha * inv,
            b1: 0.0,
            b2: -alpha * inv,
            a1: (-2.0 * cos_w) * inv,
            a2: (1.0 - alpha) * inv,
        }
    }

    #[inline]
    fn notch(freq: f32, q: f32, sr: f32) -> Self {
        let f = freq.clamp(30.0, sr * 0.45);
        let q = q.clamp(0.5, 18.0);
        let w0 = 2.0 * PI * f / sr;
        let cos_w = w0.cos();
        let sin_w = w0.sin();
        let alpha = sin_w / (2.0 * q);
        let a0 = 1.0 + alpha;
        let inv = 1.0 / a0;
        Self {
            b0: 1.0 * inv,
            b1: (-2.0 * cos_w) * inv,
            b2: 1.0 * inv,
            a1: (-2.0 * cos_w) * inv,
            a2: (1.0 - alpha) * inv,
        }
    }

    #[inline]
    fn peaking(freq: f32, q: f32, gain_db: f32, sr: f32) -> Self {
        let f = freq.clamp(25.0, sr * 0.45);
        let q = q.clamp(0.4, 22.0);
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * f / sr;
        let cos_w = w0.cos();
        let sin_w = w0.sin();
        let alpha = sin_w / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        let inv = 1.0 / a0;
        Self {
            b0: (1.0 + alpha * a) * inv,
            b1: (-2.0 * cos_w) * inv,
            b2: (1.0 - alpha * a) * inv,
            a1: (-2.0 * cos_w) * inv,
            a2: (1.0 - alpha / a) * inv,
        }
    }

    #[inline]
    fn lowshelf(freq: f32, gain_db: f32, sr: f32) -> Self {
        let f = freq.clamp(25.0, sr * 0.45);
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * f / sr;
        let cos_w = w0.cos();
        let sin_w = w0.sin();
        let alpha = sin_w * 0.5 * ((a + 1.0 / a) * (1.0 / 0.85 - 1.0) + 2.0).max(0.01).sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cos_w + two_sqrt_a_alpha;
        let inv = 1.0 / a0;
        Self {
            b0: (a * ((a + 1.0) - (a - 1.0) * cos_w + two_sqrt_a_alpha)) * inv,
            b1: (2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w)) * inv,
            b2: (a * ((a + 1.0) - (a - 1.0) * cos_w - two_sqrt_a_alpha)) * inv,
            a1: (-2.0 * ((a - 1.0) + (a + 1.0) * cos_w)) * inv,
            a2: ((a + 1.0) + (a - 1.0) * cos_w - two_sqrt_a_alpha) * inv,
        }
    }

    /// Interpolates two biquad sections while projecting poles strictly inside the Jury stability triangle.
    #[inline]
    fn morph_stable(a: Self, b: Self, t: f32) -> Self {
        let u = 1.0 - t;
        let a2 = (a.a2 * u + b.a2 * t).clamp(-0.992, 0.992);
        let max_a1 = (1.0 + a2 - 0.002).max(0.0);
        let a1 = (a.a1 * u + b.a1 * t).clamp(-max_a1, max_a1);
        Self {
            b0: a.b0 * u + b.b0 * t,
            b1: a.b1 * u + b.b1 * t,
            b2: a.b2 * u + b.b2 * t,
            a1,
            a2,
        }
    }
}

#[inline]
fn build_frame(model: FilterModel, cutoff: f32, res: f32, sr: f32) -> [BiquadCoeffs; ZPLANE_STAGES] {
    let q_main = 0.65 + res * res * 10.5;
    let q_mid = 0.707 + res * 4.5;
    let shift = (cutoff / 1600.0).clamp(0.18, 4.5);
    let mut s = [BiquadCoeffs::bypass(); ZPLANE_STAGES];

    match model {
        FilterModel::Lp24Resonant => {
            // One resonance, ladder-like: a single resonant pole pair, a flat second pole pair
            // and a gentle peak at the same frequency. (Three resonances at 0.96x / 1x / 1.03x
            // stacked up to ~+22 dB in a double hump: a ringing, metallic peak.)
            s[0] = BiquadCoeffs::lowpass(cutoff, q_main, sr);
            s[1] = BiquadCoeffs::lowpass(cutoff, 0.707, sr);
            s[2] = BiquadCoeffs::peaking(cutoff, 1.2 + res * 2.0, res * 3.0, sr);
            s[3] = BiquadCoeffs::lowpass((cutoff * 1.35).min(sr * 0.44), 0.707, sr);
            s[4] = BiquadCoeffs::lowshelf(140.0, res * 2.5, sr);
            s[5] = BiquadCoeffs::bypass();
        }
        FilterModel::Lp12Classic => {
            s[0] = BiquadCoeffs::lowpass(cutoff, q_main, sr);
            s[1] = BiquadCoeffs::lowshelf(180.0, 1.5 + res * 2.0, sr);
            s[2] = BiquadCoeffs::bypass();
            s[3] = BiquadCoeffs::bypass();
            s[4] = BiquadCoeffs::bypass();
            s[5] = BiquadCoeffs::bypass();
        }
        FilterModel::Hp24Resonant => {
            s[0] = BiquadCoeffs::highpass(cutoff, q_main, sr);
            s[1] = BiquadCoeffs::highpass(cutoff * 0.97, 0.75 + res * 1.6, sr);
            s[2] = BiquadCoeffs::peaking(cutoff * 1.06, 2.0 + res * 3.5, res * 6.5, sr);
            s[3] = BiquadCoeffs::highpass((cutoff * 0.72).max(24.0), 0.707, sr);
            s[4] = BiquadCoeffs::bypass();
            s[5] = BiquadCoeffs::bypass();
        }
        FilterModel::Bp12Vocal => {
            s[0] = BiquadCoeffs::bandpass(cutoff, 0.9 + res * 7.0, sr);
            s[1] = BiquadCoeffs::peaking(cutoff * 1.5, 2.5 + res * 4.0, 5.0 + res * 6.0, sr);
            s[2] = BiquadCoeffs::lowpass((cutoff * 3.2).min(sr * 0.44), 0.707, sr);
            s[3] = BiquadCoeffs::peaking((cutoff * 0.65).max(40.0), 1.8, 3.0 + res * 4.0, sr);
            s[4] = BiquadCoeffs::bypass();
            s[5] = BiquadCoeffs::bypass();
        }
        FilterModel::FormantAh => {
            let fq = 2.8 + res * 8.5;
            let g = 8.0 + res * 10.0;
            s[0] = BiquadCoeffs::peaking(730.0 * shift, fq, g, sr);
            s[1] = BiquadCoeffs::peaking(1090.0 * shift, fq * 1.15, g * 0.9, sr);
            s[2] = BiquadCoeffs::peaking(2440.0 * shift, fq * 1.3, g * 0.75, sr);
            s[3] = BiquadCoeffs::notch(1650.0 * shift, 2.2 + res * 3.0, sr);
            s[4] = BiquadCoeffs::lowpass((5600.0 * shift).min(sr * 0.44), 0.75, sr);
            s[5] = BiquadCoeffs::highpass(90.0, 0.707, sr);
        }
        FilterModel::FormantEe => {
            let fq = 3.0 + res * 9.0;
            let g = 8.0 + res * 10.0;
            s[0] = BiquadCoeffs::peaking(290.0 * shift, fq, g, sr);
            s[1] = BiquadCoeffs::peaking(2290.0 * shift, fq * 1.25, g * 0.95, sr);
            s[2] = BiquadCoeffs::peaking(3010.0 * shift, fq * 1.35, g * 0.8, sr);
            s[3] = BiquadCoeffs::notch(1120.0 * shift, 1.8 + res * 3.5, sr);
            s[4] = BiquadCoeffs::lowpass((6800.0 * shift).min(sr * 0.44), 0.75, sr);
            s[5] = BiquadCoeffs::highpass(80.0, 0.707, sr);
        }
        FilterModel::FormantOo => {
            let fq = 2.8 + res * 8.5;
            let g = 8.5 + res * 9.5;
            s[0] = BiquadCoeffs::peaking(320.0 * shift, fq, g, sr);
            s[1] = BiquadCoeffs::peaking(870.0 * shift, fq * 1.1, g * 0.9, sr);
            s[2] = BiquadCoeffs::peaking(2240.0 * shift, fq * 1.2, g * 0.55, sr);
            s[3] = BiquadCoeffs::notch(1480.0 * shift, 2.0 + res * 3.0, sr);
            s[4] = BiquadCoeffs::lowpass((3400.0 * shift).min(sr * 0.44), 0.8, sr);
            s[5] = BiquadCoeffs::highpass(70.0, 0.707, sr);
        }
        FilterModel::PhaserNotch => {
            let nq = 1.6 + res * 8.0;
            s[0] = BiquadCoeffs::notch((cutoff * 0.35).max(60.0), nq, sr);
            s[1] = BiquadCoeffs::notch(cutoff * 0.75, nq, sr);
            s[2] = BiquadCoeffs::notch(cutoff * 1.45, nq, sr);
            s[3] = BiquadCoeffs::peaking(cutoff * 0.52, q_mid, 4.5 + res * 7.0, sr);
            s[4] = BiquadCoeffs::peaking(cutoff * 1.1, q_mid, 4.5 + res * 7.0, sr);
            s[5] = BiquadCoeffs::notch((cutoff * 2.6).min(sr * 0.43), nq, sr);
        }
        FilterModel::CombMetallic => {
            let cq = 4.0 + res * 12.0;
            let g = 6.5 + res * 9.0;
            s[0] = BiquadCoeffs::peaking((cutoff * 0.5).max(50.0), cq, g, sr);
            s[1] = BiquadCoeffs::notch(cutoff * 0.75, cq * 0.6, sr);
            s[2] = BiquadCoeffs::peaking(cutoff * 1.0, cq, g, sr);
            s[3] = BiquadCoeffs::notch(cutoff * 1.38, cq * 0.6, sr);
            s[4] = BiquadCoeffs::peaking(cutoff * 1.85, cq, g * 0.85, sr);
            s[5] = BiquadCoeffs::peaking((cutoff * 2.75).min(sr * 0.43), cq, g * 0.7, sr);
        }
        // the ladder is not a biquad chain: see `Ladder`
        FilterModel::Ladder => {}
        FilterModel::PeakTilt => {
            s[0] = BiquadCoeffs::peaking(cutoff, 1.4 + res * 9.0, 8.0 + res * 10.0, sr);
            s[1] = BiquadCoeffs::lowshelf(cutoff * 0.5, 4.0 + res * 3.0, sr);
            s[2] = BiquadCoeffs::lowpass((cutoff * 2.4).min(sr * 0.44), 0.75 + res * 1.4, sr);
            s[3] = BiquadCoeffs::notch(cutoff * 1.6, 2.0 + res * 3.0, sr);
            s[4] = BiquadCoeffs::bypass();
            s[5] = BiquadCoeffs::bypass();
        }
    }
    s
}

#[derive(Debug, Clone, Copy, Default)]
struct StageState {
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
    /// ADAA saturation: previous driven input (x * gain), per side
    sat_u_l: f32,
    sat_u_r: f32,
}

#[derive(Debug, Clone)]
pub struct ZPlaneFilter {
    coeffs: [BiquadCoeffs; ZPLANE_STAGES],
    states: [StageState; ZPLANE_STAGES],
    active_stages: usize,
    drive_gain: f32,
    enabled: bool,
    ladder: Ladder,
    /// 0 = biquad chain only, 1 = ladder only, in between = crossfade (morph to / from LADDER)
    ladder_mix: f32,
}

impl Default for ZPlaneFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl ZPlaneFilter {
    pub fn new() -> Self {
        Self {
            coeffs: [BiquadCoeffs::bypass(); ZPLANE_STAGES],
            states: [StageState::default(); ZPLANE_STAGES],
            active_stages: ZPLANE_STAGES,
            drive_gain: 1.0,
            enabled: true,
            ladder: Ladder::default(),
            ladder_mix: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.states = [StageState::default(); ZPLANE_STAGES];
        self.ladder.reset();
    }

    /// Recomputes morphed 6/12-pole biquad coefficients at control rate (zero allocations).
    pub fn update(
        &mut self,
        params: &ZPlaneParams,
        cutoff_hz: f32,
        resonance: f32,
        morph: f32,
        drive: f32,
        sample_rate: f32,
    ) {
        self.enabled = params.enabled;
        if !self.enabled {
            return;
        }
        let cutoff = cutoff_hz.clamp(20.0, (sample_rate * 0.45).min(20000.0));
        let res = resonance.clamp(0.0, 0.98);
        let t = ((morph.clamp(-1.0, 1.0)) + 1.0) * 0.5;
        let drv = drive.clamp(0.0, 1.0);
        self.drive_gain = 1.0 + drv * 4.5;
        self.active_stages = if params.poles <= 6 { 3 } else { ZPLANE_STAGES };

        let (a_lad, b_lad) = (params.frame_a.is_ladder(), params.frame_b.is_ladder());
        self.ladder_mix = match (a_lad, b_lad) {
            (true, true) => 1.0,
            (true, false) => 1.0 - t,
            (false, true) => t,
            (false, false) => 0.0,
        };
        if a_lad || b_lad {
            self.ladder.update(cutoff, res, drv, params.poles <= 6, sample_rate);
            if a_lad != b_lad {
                // one ladder frame: the biquad chain plays the other frame, crossfaded by MORPH
                let other = if a_lad { params.frame_b } else { params.frame_a };
                self.coeffs = build_frame(other, cutoff, res, sample_rate);
            }
            return;
        }

        let fa = build_frame(params.frame_a, cutoff, res, sample_rate);
        if (t <= 0.0001) || (params.frame_a == params.frame_b) {
            self.coeffs = fa;
        } else if t >= 0.9999 {
            self.coeffs = build_frame(params.frame_b, cutoff, res, sample_rate);
        } else {
            let fb = build_frame(params.frame_b, cutoff, res, sample_rate);
            for i in 0..self.active_stages {
                self.coeffs[i] = BiquadCoeffs::morph_stable(fa[i], fb[i], t);
            }
        }
    }

    /// tanh saturation with first-order antiderivative anti-aliasing (ADAA):
    /// the output is the mean of tanh over the segment between the previous and the
    /// current driven input, which removes most of the aliasing a plain tanh folds back.
    #[inline]
    fn soft_saturate_adaa(x: f32, gain: f32, u_prev: &mut f32) -> f32 {
        let u = x * gain;
        let d = u - *u_prev;
        let y = if d.abs() < 1e-3 {
            (0.5 * (u + *u_prev)).tanh()
        } else {
            (ln_cosh(u) - ln_cosh(*u_prev)) / d
        };
        *u_prev = u;
        y / gain.sqrt()
    }

    /// Processes one stereo sample pair lock-free with optional inter-stage morph filter saturation.
    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.enabled {
            return (l, r);
        }
        let mix = self.ladder_mix;
        if mix >= 0.9999 {
            let (ll, lr) = self.ladder.process(l, r);
            return (ll.clamp(-4.0, 4.0), lr.clamp(-4.0, 4.0));
        }
        let (bl, br) = self.process_biquads(l, r);
        if mix > 0.0001 {
            let (ll, lr) = self.ladder.process(l, r);
            let u = 1.0 - mix;
            return ((bl * u + ll * mix).clamp(-4.0, 4.0), (br * u + lr * mix).clamp(-4.0, 4.0));
        }
        (bl, br)
    }

    #[inline]
    fn process_biquads(&mut self, mut l: f32, mut r: f32) -> (f32, f32) {
        let drive = self.drive_gain;
        let stages = self.active_stages;
        for i in 0..stages {
            let c = &self.coeffs[i];
            let st = &mut self.states[i];

            let out_l = c.b0 * l + st.z1_l;
            st.z1_l = c.b1 * l - c.a1 * out_l + st.z2_l;
            st.z2_l = c.b2 * l - c.a2 * out_l;

            let out_r = c.b0 * r + st.z1_r;
            st.z1_r = c.b1 * r - c.a1 * out_r + st.z2_r;
            st.z2_r = c.b2 * r - c.a2 * out_r;

            // Denormal guard
            if st.z1_l.abs() < 1e-24 { st.z1_l = 0.0; }
            if st.z2_l.abs() < 1e-24 { st.z2_l = 0.0; }
            if st.z1_r.abs() < 1e-24 { st.z1_r = 0.0; }
            if st.z2_r.abs() < 1e-24 { st.z2_r = 0.0; }

            // Inter-stage nonlinear saturation on stages 0 and 2 (vintage sampler warmth)
            if drive > 1.02 && (i == 0 || i == 2) {
                l = Self::soft_saturate_adaa(out_l, drive, &mut st.sat_u_l);
                r = Self::soft_saturate_adaa(out_r, drive, &mut st.sat_u_r);
            } else {
                // keep the ADAA history current, so engaging DRIVE doesn't click
                st.sat_u_l = out_l * drive;
                st.sat_u_r = out_r * drive;
                l = out_l;
                r = out_r;
            }
        }
        (l.clamp(-4.0, 4.0), r.clamp(-4.0, 4.0))
    }
}

// ---------------------------------------------------------------- ladder

/// Samples between two `update` calls (the voice's control rate): cutoff and resonance ramp
/// linearly across them, so sweeps are continuous instead of stepping every 32 samples.
const LADDER_RAMP: u32 = 32;
/// Part of the ladder's bass loss given back (0 = classic thin-at-high-resonance, 1 = none).
const LADDER_BASS_COMP: f32 = 0.5;

#[derive(Debug, Clone, Copy, Default)]
struct LadderChan {
    s: [f32; 4],
    x_prev: f32,
}

/// 4-pole transistor ladder, zero-delay feedback (TPT one-poles, Zavalishin). The feedback is
/// solved linearly for the instant, then saturated: resonance is compressed by the tanh as in
/// the analog circuit. Runs at 2x the sample rate (linear-interpolated in, averaged out).
#[derive(Debug, Clone, Copy, Default)]
struct Ladder {
    l: LadderChan,
    r: LadderChan,
    g: f32,
    g_step: f32,
    k: f32,
    k_step: f32,
    ramp: u32,
    g_target: f32,
    k_target: f32,
    drive_in: f32,
    two_pole: bool,
    primed: bool,
}

impl Ladder {
    fn reset(&mut self) {
        self.l = LadderChan::default();
        self.r = LadderChan::default();
        self.primed = false;
        self.ramp = 0;
    }

    fn update(&mut self, cutoff: f32, res: f32, drive: f32, two_pole: bool, sr: f32) {
        let fs = 2.0 * sr;
        let fc = cutoff.clamp(20.0, sr * 0.45);
        self.g_target = (PI * fc / fs).tan();
        // 4.0 = self-oscillation threshold of the linear ladder; the tanh keeps it bounded
        self.k_target = res.clamp(0.0, 1.0) * 4.15;
        self.drive_in = 1.0 + drive.clamp(0.0, 1.0) * 3.0;
        self.two_pole = two_pole;
        if !self.primed {
            self.primed = true;
            self.g = self.g_target;
            self.k = self.k_target;
            self.ramp = 0;
        } else {
            self.g_step = (self.g_target - self.g) / LADDER_RAMP as f32;
            self.k_step = (self.k_target - self.k) / LADDER_RAMP as f32;
            self.ramp = LADDER_RAMP;
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.ramp > 0 {
            self.ramp -= 1;
            if self.ramp == 0 {
                self.g = self.g_target;
                self.k = self.k_target;
            } else {
                self.g += self.g_step;
                self.k += self.k_step;
            }
        }
        let (g, k, d, two) = (self.g, self.k, self.drive_in, self.two_pole);
        let out_gain = 1.0 / d.sqrt();
        (
            Self::run_2x(&mut self.l, l, g, k, d, two) * out_gain,
            Self::run_2x(&mut self.r, r, g, k, d, two) * out_gain,
        )
    }

    #[inline]
    fn run_2x(c: &mut LadderChan, x: f32, g: f32, k: f32, d: f32, two: bool) -> f32 {
        let mid = 0.5 * (c.x_prev + x);
        c.x_prev = x;
        let a = Self::tick(&mut c.s, mid * d, g, k, two);
        let b = Self::tick(&mut c.s, x * d, g, k, two);
        0.5 * (a + b)
    }

    #[inline]
    fn tick(s: &mut [f32; 4], x: f32, g: f32, k: f32, two: bool) -> f32 {
        let gg = g / (1.0 + g); // TPT one-pole gain G
        let b = 1.0 / (1.0 + g);
        let g2 = gg * gg;
        let g4 = g2 * g2;
        // y4 = G^4 u + S  (S: the states' contribution through the 4 stages)
        let big_s = g2 * gg * b * s[0] + g2 * b * s[1] + gg * b * s[2] + b * s[3];
        // u = x - k (y4 - comp x), solved for the instant, then saturated
        let u = (x * (1.0 + k * LADDER_BASS_COMP) - k * big_s) / (1.0 + k * g4);
        let mut inp = tanh_fast(u);
        let mut y2 = 0.0;
        for (i, st) in s.iter_mut().enumerate() {
            let v = (inp - *st) * gg;
            let y = v + *st;
            *st = (y + v).clamp(-8.0, 8.0);
            if st.abs() < 1e-20 {
                *st = 0.0;
            }
            inp = y;
            if i == 1 {
                y2 = y;
            }
        }
        if two { y2 } else { inp }
    }
}

/// Rational tanh approximation (Pade 3/2): exact slope at 0, reaches +-1 at +-3 and clips there.
#[inline]
fn tanh_fast(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    let x2 = x * x;
    x * (27.0 + x2) / (27.0 + 9.0 * x2)
}

#[cfg(test)]
mod ladder_tests {
    use super::*;
    const SR: f32 = 48000.0;

    fn ladder(cutoff: f32, res: f32, poles: u8) -> ZPlaneFilter {
        let p = ZPlaneParams { frame_a: FilterModel::Ladder, frame_b: FilterModel::Ladder, poles, ..ZPlaneParams::default() };
        let mut f = ZPlaneFilter::new();
        f.update(&p, cutoff, res, -1.0, 0.0, SR);
        f
    }

    fn sine_rms(f: &mut ZPlaneFilter, hz: f32, amp: f32) -> f32 {
        let n = 48000;
        let mut acc = 0.0f64;
        for i in 0..n {
            let x = (2.0 * PI * hz * i as f32 / SR).sin() * amp;
            let (y, _) = f.process_stereo(x, x);
            if i >= n / 2 {
                acc += (y as f64) * (y as f64);
            }
        }
        ((acc / (n / 2) as f64).sqrt()) as f32
    }

    #[test]
    fn passes_lows_cuts_highs_24db() {
        let pass = sine_rms(&mut ladder(1000.0, 0.0, 12), 100.0, 0.1);
        let stop = sine_rms(&mut ladder(1000.0, 0.0, 12), 8000.0, 0.1);
        assert!(pass > 0.06, "pass {pass}");
        // 3 octaves above cutoff: ~-72 dB ideal, well past -40 dB
        assert!(stop < pass * 0.01, "pass {pass} stop {stop}");
    }

    #[test]
    fn two_pole_tap_is_gentler() {
        let s24 = sine_rms(&mut ladder(1000.0, 0.0, 12), 4000.0, 0.1);
        let s12 = sine_rms(&mut ladder(1000.0, 0.0, 6), 4000.0, 0.1);
        assert!(s12 > s24 * 4.0, "12 dB {s12} 24 dB {s24}");
    }

    #[test]
    fn resonance_peaks_at_cutoff() {
        let flat = sine_rms(&mut ladder(1000.0, 0.0, 12), 1000.0, 0.05);
        let res = sine_rms(&mut ladder(1000.0, 0.85, 12), 1000.0, 0.05);
        assert!(res > flat * 3.0, "flat {flat} res {res}");
    }

    #[test]
    fn self_oscillation_is_bounded() {
        let mut f = ladder(800.0, 0.98, 12);
        let (mut peak, mut late_peak) = (0.0f32, 0.0f32);
        for i in 0..96000 {
            let x = if i == 0 { 0.5 } else { 0.0 };
            let (y, r) = f.process_stereo(x, x);
            assert!(y.is_finite() && r.is_finite());
            peak = peak.max(y.abs());
            if i > 90000 {
                late_peak = late_peak.max(y.abs());
            }
        }
        assert!(peak < 1.5, "peak {peak}");
        assert!(late_peak > 0.05, "should keep ringing at the top, {late_peak}");
    }

    #[test]
    fn morph_crossfades_to_biquad_frame() {
        let p = ZPlaneParams { frame_a: FilterModel::Ladder, frame_b: FilterModel::Lp12Classic, ..ZPlaneParams::default() };
        let mut f = ZPlaneFilter::new();
        f.update(&p, 1000.0, 0.3, 0.0, 0.0, SR);
        assert!((f.ladder_mix - 0.5).abs() < 1e-4);
        let y = sine_rms(&mut f, 200.0, 0.1);
        assert!(y > 0.03 && y.is_finite());
    }
}

/// ln(cosh(x)), the antiderivative of tanh, without overflow for large |x|.
#[inline]
fn ln_cosh(x: f32) -> f32 {
    let a = x.abs();
    a + (-2.0 * a).exp().ln_1p() - std::f32::consts::LN_2
}

#[cfg(test)]
mod adaa_tests {
    use super::*;

    #[test]
    fn ln_cosh_matches_reference() {
        for &x in &[-12.0f32, -3.0, -0.5, 0.0, 0.25, 2.0, 15.0] {
            let reference = (x as f64).cosh().ln() as f32;
            assert!((ln_cosh(x) - reference).abs() < 1e-4, "x = {x}");
        }
    }

    #[test]
    fn adaa_follows_tanh_on_slow_signals() {
        let gain = 4.0;
        let mut u_prev = 0.0;
        let mut last = (0.0, 0.0);
        for n in 1..=400 {
            let x = (n as f32 / 400.0) * 0.8;
            let y = ZPlaneFilter::soft_saturate_adaa(x, gain, &mut u_prev);
            last = (y, (x * gain).tanh() / gain.sqrt());
        }
        assert!((last.0 - last.1).abs() < 0.01);
    }

    #[test]
    fn adaa_output_is_finite_and_bounded() {
        let gain = 5.5;
        let mut u_prev = 0.0;
        for n in 0..2000 {
            let x = if n % 2 == 0 { 3.0 } else { -3.0 }; // worst case: Nyquist square
            let y = ZPlaneFilter::soft_saturate_adaa(x, gain, &mut u_prev);
            assert!(y.is_finite() && y.abs() <= 1.0 / gain.sqrt() + 1e-4);
        }
    }
}
