use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

pub const ZPLANE_STAGES: usize = 6; // 6 cascaded biquads = 12-pole morphable Z-Plane architecture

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
}

impl Default for FilterModel {
    fn default() -> Self {
        Self::Lp24Resonant
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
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
        }
    }

    pub fn reset(&mut self) {
        self.states = [StageState::default(); ZPLANE_STAGES];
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

    /// Processes one stereo sample pair lock-free with optional inter-stage Z-Plane saturation.
    #[inline]
    pub fn process_stereo(&mut self, mut l: f32, mut r: f32) -> (f32, f32) {
        if !self.enabled {
            return (l, r);
        }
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

            // Inter-stage nonlinear saturation on stages 0 and 2 (classic E-MU Z-Plane warmth)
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
