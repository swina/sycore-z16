//! Sound analyzer: renders one note of a program offline (oscillator / samples + morph filter
//! filter + envelopes, before insert FX) and reports its spectrum and harmonics.
//! Indicative, not a measuring instrument: one Hann-windowed FFT in the sustained part.

use crate::voice_engine::{
    BlockRenderCtx, ChannelCtrl, ChannelMix, ChannelProgram, VoicePool, NUM_CHANNELS,
};
use crate::modulation_matrix::NUM_MACROS;
use serde::Serialize;
use std::sync::Arc;

const SR: f32 = 48_000.0;
const FFT_N: usize = 8192;
const BLOCK: usize = 512;
/// Spectrum bands, log-spaced 20 Hz .. 20 kHz
pub const BANDS: usize = 96;
pub const HARMONICS: usize = 32;

#[derive(Debug, Clone, Serialize)]
pub struct SoundAnalysis {
    pub note: u8,
    pub f0_hz: f32,
    /// Peak level per band, dB relative to the loudest band (0 = loudest, floor -90)
    pub bands_db: Vec<f32>,
    pub band_lo_hz: f32,
    pub band_hi_hz: f32,
    /// Harmonics 1..=HARMONICS, dB relative to the loudest one (floor -90)
    pub harmonics_db: Vec<f32>,
    /// Spectral centroid (brightness), Hz
    pub centroid_hz: f32,
    /// Harmonics within 40 dB of the loudest
    pub strong_harmonics: u32,
    /// Odd vs even harmonic energy (dB, > 0 = odd dominate: hollow / square-like)
    pub odd_even_db: f32,
    /// Energy not on harmonics (noise, inharmonic / metallic partials), % of the total
    pub inharmonic_pct: f32,
    /// Where the analysis window starts, ms after note on
    pub at_ms: f32,
    /// Output level of the window, dBFS (peak)
    pub peak_dbfs: f32,
}

/// Renders `frames` stereo frames of `note` (velocity 100) of `program`, from note on.
pub fn render_note(program: &ChannelProgram, note: u8, frames: usize) -> Vec<(f32, f32)> {
    let mut prog = program.clone();
    prog.sequence = Default::default();
    let prog = Arc::new(prog);
    let programs: [Arc<ChannelProgram>; NUM_CHANNELS] = std::array::from_fn(|_| Arc::clone(&prog));

    let ctrl = ChannelCtrl {
        pitch_bend: 0.0,
        mod_wheel: 0.0,
        aftertouch: 0.0,
        mix: ChannelMix::default(),
        seq_params: [0.5; 8],
        porta_ms: -1.0,
        porta_on: false,
        macros: [0.0; NUM_MACROS],
    };
    let macros = [0.0f32; NUM_MACROS];
    let (gc_tx, _gc_rx) = crossbeam_channel::unbounded();
    let mut pool = VoicePool::new(gc_tx, 1);
    pool.note_on(0, note, 100, &prog, &ctrl, false, &macros, SR);

    let ctx = BlockRenderCtx {
        frames: BLOCK,
        bpm: 120.0,
        sample_rate: SR,
        ch_ctrl: [ctrl; NUM_CHANNELS],
    };
    let mut out = Vec::with_capacity(frames + BLOCK);
    while out.len() < frames {
        let Some(shard) = pool.shard_mut(0) else { break };
        shard.render_chunk(&programs, &ctx);
        let rendered = shard.active_ch_mask & 1 != 0;
        for i in 0..BLOCK {
            out.push(if rendered { shard.ch_buf[i] } else { (0.0, 0.0) });
        }
    }
    out.truncate(frames);
    out
}

/// The preset's output stage on a rendered note: insert FX 1 -> 2, COMPRESSOR, AMP, LIMITER.
fn apply_preset_fx(program: &ChannelProgram, st: &mut [(f32, f32)]) {
    let fx = &program.fx;
    let mut fx1 = crate::audio_engine::InsertFxProcessor::new(SR);
    let mut fx2 = crate::audio_engine::InsertFxProcessor::new(SR);
    let mut comp = crate::audio_engine::Compressor::new();
    let [amount, attack, release] = [fx.comp_amount, fx.comp_attack, fx.comp_release].map(|v| v.clamp(0.0, 1.0));
    let mut lim = crate::voice_engine::PresetLimiter::new(SR);
    let amp = crate::voice_engine::db_to_gain(fx.amp_gain_db.clamp(-24.0, 12.0));
    let ceiling = crate::voice_engine::db_to_gain(fx.limiter_ceiling_db.clamp(-24.0, 0.0));
    for s in st.iter_mut() {
        let (mut l, mut r) = fx1.process(s.0, s.1, &fx.slot1, 0.0, 0.0, SR);
        (l, r) = fx2.process(l, r, &fx.slot2, 0.0, 0.0, SR);
        let g = if amount > 0.0 { comp.gain(l.abs().max(r.abs()), amount, attack, release, SR) } else { 1.0 };
        l *= amp * g;
        r *= amp * g;
        if fx.limiter {
            (l, r) = lim.process(l, r, ceiling);
        }
        *s = (l, r);
    }
}

/// Renders `note` (velocity 100) of `program` and analyses the sustained part; with
/// `with_fx` through the preset's insert FX, AMP and LIMITER (what the part plays).
#[cfg(test)]
pub fn analyze_program(program: &ChannelProgram, note: u8) -> SoundAnalysis {
    analyze_program_ex(program, note, false)
}

/// Like `analyze_program_ex`, but the harmonic series is measured against `ref_note`
/// (tuning checks: the right reference gives the least inharmonic energy).
#[cfg(test)]
pub fn analyze_against(program: &ChannelProgram, note: u8, ref_note: u8) -> SoundAnalysis {
    let e = &program.env1;
    let start_ms = (e.delay_ms + e.attack_ms + e.hold_ms + e.decay_ms * 0.35 + 40.0).clamp(150.0, 2500.0);
    let start = (start_ms * 0.001 * SR) as usize;
    let st = render_note(program, note, start + FFT_N);
    let left: Vec<f32> = st[start..].iter().map(|&(l, _)| l).collect();
    let right: Vec<f32> = st[start..].iter().map(|&(_, r)| r).collect();
    analyze_window(&left, &right, ref_note, start_ms)
}

pub fn analyze_program_ex(program: &ChannelProgram, note: u8, with_fx: bool) -> SoundAnalysis {
    // Window start: in the sustained part (after attack + hold + some decay), 150 ms .. 2.5 s
    let e = &program.env1;
    let start_ms = (e.delay_ms + e.attack_ms + e.hold_ms + e.decay_ms * 0.35 + 40.0).clamp(150.0, 2500.0);
    let start = (start_ms * 0.001 * SR) as usize;
    let mut st = render_note(program, note, start + FFT_N);
    if with_fx {
        apply_preset_fx(program, &mut st);
    }
    // left and right analysed apart and their power added: a mono sum would show the beating
    // of detuned oscillators (A mostly left, B mostly right) as notches that aren't heard
    let left: Vec<f32> = st[start..].iter().map(|&(l, _)| l).collect();
    let right: Vec<f32> = st[start..].iter().map(|&(_, r)| r).collect();
    analyze_window(&left, &right, note, start_ms)
}

fn power_spectrum(x: &[f32]) -> Vec<f32> {
    let n = FFT_N.min(x.len());
    let mut re = vec![0.0f32; FFT_N];
    let mut im = vec![0.0f32; FFT_N];
    for i in 0..n {
        let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (n as f32 - 1.0)).cos();
        re[i] = x[i] * w;
    }
    fft(&mut re, &mut im);
    (0..FFT_N / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}

fn analyze_window(left: &[f32], right: &[f32], note: u8, at_ms: f32) -> SoundAnalysis {
    let peak = left.iter().chain(right.iter()).fold(0.0f32, |m, v| m.max(v.abs()));
    let pl = power_spectrum(left);
    let pr = power_spectrum(right);
    let half = FFT_N / 2;
    let bin_hz = SR / FFT_N as f32;
    let power: Vec<f32> = (0..half).map(|k| pl[k] + pr[k]).collect();

    // log bands
    let (lo, hi) = (20.0f32, 20_000.0f32);
    let ratio = (hi / lo).ln();
    let mut bands = vec![0.0f32; BANDS];
    for (k, &p) in power.iter().enumerate().skip(1) {
        let f = k as f32 * bin_hz;
        if f < lo || f >= hi {
            continue;
        }
        let b = (((f / lo).ln() / ratio) * BANDS as f32) as usize;
        let b = b.min(BANDS - 1);
        bands[b] = bands[b].max(p);
    }
    // fill bands narrower than one bin (low end) from their neighbours' bins
    for b in 0..BANDS {
        if bands[b] == 0.0 {
            let fc = lo * ((b as f32 + 0.5) / BANDS as f32 * ratio).exp();
            let k = ((fc / bin_hz).round() as usize).clamp(1, half - 1);
            bands[b] = power[k];
        }
    }

    // harmonics: the strongest bin within +-3 % of k * f0 (detune / glide tolerant)
    let f0 = 440.0 * 2.0f32.powf((note as f32 - 69.0) / 12.0);
    let mut harm = vec![0.0f32; HARMONICS];
    let mut harm_energy = 0.0f32;
    let mut taken = vec![false; half];
    for h in 0..HARMONICS {
        let fh = f0 * (h + 1) as f32;
        if fh >= SR * 0.5 - bin_hz * 4.0 {
            break;
        }
        let k0 = ((fh * 0.97) / bin_hz).floor().max(1.0) as usize;
        let k1 = (((fh * 1.03) / bin_hz).ceil() as usize).min(half - 1);
        let mut best = 0.0f32;
        let mut best_k = k0;
        for k in k0..=k1 {
            if power[k] > best {
                best = power[k];
                best_k = k;
            }
        }
        harm[h] = best;
        // the main lobe of a Hann window is 4 bins wide
        for k in best_k.saturating_sub(2)..=(best_k + 2).min(half - 1) {
            if !taken[k] {
                taken[k] = true;
                harm_energy += power[k];
            }
        }
    }
    // the SUB oscillator (an octave below) is part of the note, not an inharmonic partial
    let ks = ((f0 * 0.5) / bin_hz).round() as usize;
    for k in ks.saturating_sub(3)..=(ks + 3).min(half - 1) {
        if !taken[k] {
            taken[k] = true;
            harm_energy += power[k];
        }
    }
    let total_energy: f32 = power.iter().skip(1).sum();
    let centroid = {
        let (mut num, mut den) = (0.0f64, 0.0f64);
        for (k, &p) in power.iter().enumerate().skip(1) {
            num += k as f64 * bin_hz as f64 * p as f64;
            den += p as f64;
        }
        if den > 0.0 { (num / den) as f32 } else { 0.0 }
    };
    let (mut odd, mut even) = (0.0f32, 0.0f32);
    for (h, &p) in harm.iter().enumerate().skip(1) {
        // skip the fundamental: odd/even among the overtones (3,5,7 vs 2,4,6)
        if (h + 1) % 2 == 1 { odd += p } else { even += p }
    }

    let to_db = |p: f32, ref_p: f32| -> f32 {
        if p <= 0.0 || ref_p <= 0.0 { -90.0 } else { (10.0 * (p / ref_p).log10()).max(-90.0) }
    };
    let band_ref = bands.iter().cloned().fold(0.0f32, f32::max);
    let harm_ref = harm.iter().cloned().fold(0.0f32, f32::max);
    let harmonics_db: Vec<f32> = harm.iter().map(|&p| to_db(p, harm_ref)).collect();
    SoundAnalysis {
        note,
        f0_hz: f0,
        bands_db: bands.iter().map(|&p| to_db(p, band_ref)).collect(),
        band_lo_hz: lo,
        band_hi_hz: hi,
        strong_harmonics: harmonics_db.iter().filter(|&&d| d > -40.0).count() as u32,
        harmonics_db,
        centroid_hz: centroid,
        odd_even_db: if odd > 0.0 && even > 0.0 { 10.0 * (odd / even).log10() } else { 0.0 },
        inharmonic_pct: if total_energy > 0.0 {
            ((1.0 - harm_energy / total_energy) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        },
        at_ms,
        peak_dbfs: if peak > 0.0 { 20.0 * peak.log10() } else { -120.0 },
    }
}

/// In-place radix-2 FFT (n a power of two).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f64, 0.0f64);
            for k in 0..len / 2 {
                let a = start + k;
                let b = a + len / 2;
                let tr = re[b] as f64 * cr - im[b] as f64 * ci;
                let ti = re[b] as f64 * ci + im[b] as f64 * cr;
                re[b] = (re[a] as f64 - tr) as f32;
                im[b] = (im[a] as f64 - ti) as f32;
                re[a] = (re[a] as f64 + tr) as f32;
                im[a] = (im[a] as f64 + ti) as f32;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice_engine::SynthWaveform;

    fn synth(wave: SynthWaveform) -> ChannelProgram {
        let mut p = ChannelProgram::default();
        p.synth.use_samples = false;
        p.synth.waveform = wave;
        p.synth.sub_level = 0.0;
        p.synth.noise_level = 0.0;
        p.synth.detune_cents = 0.0;
        p.filter.enabled = false;
        p.filter.drive = 0.0;
        p.mod_matrix = Default::default();
        p
    }

    #[test]
    fn sine_has_one_harmonic() {
        let a = analyze_program(&synth(SynthWaveform::Sine), 57);
        assert!((a.harmonics_db[0]).abs() < 0.01);
        assert!(a.harmonics_db[1] < -40.0, "2nd harmonic {}", a.harmonics_db[1]);
        assert_eq!(a.strong_harmonics, 1);
        assert!(a.inharmonic_pct < 5.0);
    }

    #[test]
    fn saw_has_all_harmonics_square_mostly_odd() {
        let saw = analyze_program(&synth(SynthWaveform::Saw), 45);
        // a saw's k-th harmonic is ~ -20 log10(k) dB: h2 ~ -6 dB, h3 ~ -9.5 dB (at DETUNE 0
        // both oscillators start in phase, nothing cancels)
        assert!((saw.harmonics_db[1] + 6.0).abs() < 1.5, "saw h2 {}", saw.harmonics_db[1]);
        assert!((saw.harmonics_db[2] + 9.5).abs() < 1.5, "saw h3 {}", saw.harmonics_db[2]);
        assert!(saw.strong_harmonics > 20, "saw strong {}", saw.strong_harmonics);
        let sq = analyze_program(&synth(SynthWaveform::Square), 45);
        assert!(sq.odd_even_db > 6.0, "square odd/even {}", sq.odd_even_db);
    }

    /// Max / min of the 20 ms RMS of the left channel over 2 s, in dB (the "wobble").
    fn wobble_db(p: &ChannelProgram, note: u8) -> f32 {
        let st = render_note(p, note, (SR * 2.5) as usize);
        let win = (SR * 0.02) as usize;
        let rms: Vec<f32> = st[(SR * 0.3) as usize..]
            .chunks(win)
            .filter(|c| c.len() == win)
            .map(|c| (c.iter().map(|&(l, _)| l * l).sum::<f32>() / win as f32).sqrt())
            .collect();
        let mx = rms.iter().cloned().fold(0.0f32, f32::max);
        let mn = rms.iter().cloned().fold(f32::MAX, f32::min);
        20.0 * (mx / mn.max(1e-9)).log10()
    }

    #[test]
    fn detune_does_not_tremolo_each_channel() {
        for wave in [SynthWaveform::Saw, SynthWaveform::Square, SynthWaveform::Sine] {
            let mut p = synth(wave);
            p.synth.detune_cents = 10.0;
            p.synth.stereo_width = 1.0; // the split is what keeps each channel steady
            let w = wobble_db(&p, 48);
            assert!(w < 3.5, "{wave:?}: {w} dB of beating on one channel");
        }
    }

    /// `cargo test report_detune_wobble -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn report_detune_wobble() {
        for wave in [SynthWaveform::Saw, SynthWaveform::Square, SynthWaveform::Sine] {
            for cents in [0.0f32, 2.0, 5.0, 10.0, 20.0] {
                let mut p = synth(wave);
                p.synth.detune_cents = cents;
                let a = analyze_program(&p, 48);
                println!("{:?} detune {:>4} ct: wobble L {:5.1} dB, h2 {:6.1} dB", wave, cents, wobble_db(&p, 48), a.harmonics_db[1]);
            }
        }
    }

    /// `cargo test report_brass_case -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn report_brass_case() {
        use crate::voice_engine::InsertFxType;
        use crate::modulation_matrix::{ModDest, ModSource};
        let mut p = synth(SynthWaveform::Square);
        p.synth.detune_cents = 13.0;
        p.synth.sub_level = 0.22;
        p.filter.enabled = true;
        p.filter.cutoff_hz = 128.0;
        p.filter.resonance = 0.15;
        p.filter.drive = 0.1;
        p.mod_matrix[2].source = ModSource::Env2; p.mod_matrix[2].dest = ModDest::FilterCutoff; p.mod_matrix[2].amount = 0.4;
        p.mod_matrix[3].source = ModSource::Velocity; p.mod_matrix[3].dest = ModDest::FilterCutoff; p.mod_matrix[3].amount = 0.2;
        for (name, wave) in [("square", SynthWaveform::Square), ("saw", SynthWaveform::Saw)] {
            p.synth.waveform = wave;
            for fx in [InsertFxType::Off, InsertFxType::Chorus, InsertFxType::Flanger, InsertFxType::Phaser] {
                p.fx.slot1.fx_type = fx;
                p.fx.slot1.enabled = fx != InsertFxType::Off;
                p.fx.slot1.mix = 0.5;
                let a = analyze_program_ex(&p, 72, true);
                let h: Vec<String> = a.harmonics_db.iter().take(8).map(|d| format!("{:5.0}", d)).collect();
                println!("{name:6} {fx:?}: inharm {:4.1}%  odd/even {:5.1}  centroid {:5.0}  h1-8 {}", a.inharmonic_pct, a.odd_even_db, a.centroid_hz, h.join(""));
            }
        }
        for res in [0.15f32, 0.4, 0.6, 0.8] {
            p.synth.waveform = SynthWaveform::Saw;
            p.fx.slot1.fx_type = InsertFxType::Off; p.fx.slot1.enabled = false;
            p.filter.resonance = res;
            p.filter.cutoff_hz = 900.0;
            p.mod_matrix[2].amount = 0.0; p.mod_matrix[3].amount = 0.0;
            let a = analyze_program_ex(&p, 48, true);
            let peak = a.bands_db.iter().enumerate().max_by(|x, y| x.1.partial_cmp(y.1).unwrap()).unwrap().0;
            let h: Vec<String> = a.harmonics_db.iter().take(12).map(|d| format!("{:4.0}", d)).collect();
            println!("LP24 res {res}: loudest band {peak}, h1-12 {}", h.join(""));
        }
    }
}
