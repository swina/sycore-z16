//! DRUM MACHINE sounds and files: the procedural "Z16 Synth Kit" (one-shot samples rendered
//! here, written as WAV files, played as key zones of the drum part) and the MIDI file import.

use crate::drum_machine::{DmStep, DmSteps, DM_STEPS, DM_TRACKS, DM_TRACK_NOTES, DM_TRACK_NAMES};
use crate::modulation_matrix::EnvParams;
use crate::shared_file::write_atomic;
use crate::voice_engine::{ChannelProgram, KeyZone, SampleBuffer};
use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const KIT_SR: u32 = 48000;
pub const SYNTH_KIT_NAME: &str = "Z16 Synth Kit";

struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// One-pole high-pass / low-pass helpers.
struct OnePole {
    a: f32,
    z: f32,
}
impl OnePole {
    fn new(hz: f32) -> Self {
        Self { a: (-TAU * hz / KIT_SR as f32).exp(), z: 0.0 }
    }
    fn lp(&mut self, x: f32) -> f32 {
        self.z = x + self.a * (self.z - x);
        self.z
    }
    fn hp(&mut self, x: f32) -> f32 {
        x - self.lp(x)
    }
}

/// A 2-pole band-pass (RBJ), for clap / cowbell / snare colour.
struct Bp {
    b0: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}
impl Bp {
    fn new(hz: f32, q: f32) -> Self {
        let w = TAU * hz / KIT_SR as f32;
        let alpha = w.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self { b0: alpha / a0, b2: -alpha / a0, a1: -2.0 * w.cos() / a0, a2: (1.0 - alpha) / a0, x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

fn env(t: f32, decay: f32) -> f32 {
    (-t / decay.max(1e-4)).exp()
}

/// Metallic tone: 6 inharmonic square waves (classic hi-hat / cymbal source).
fn metal(t: f32, base: f32) -> f32 {
    const R: [f32; 6] = [1.0, 1.304, 1.466, 1.787, 1.932, 2.536];
    R.iter().map(|r| if (t * base * r).fract() < 0.5 { 1.0 } else { -1.0 }).sum::<f32>() / 6.0
}

/// Renders track `role` (0..10, `DM_TRACK_NAMES` order) as a mono one-shot.
pub fn render_voice(role: usize) -> Vec<f32> {
    let sr = KIT_SR as f32;
    let secs = [0.7, 0.45, 0.5, 0.12, 0.6, 0.6, 0.5, 2.2, 0.12, 0.45, 0.4][role.min(10)];
    let n = (secs * sr) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = Noise(0x1234_5678 ^ (role as u32 + 1).wrapping_mul(0x9E37_79B9));
    let mut hp = OnePole::new(match role {
        3 | 4 | 7 | 10 => 6000.0,
        2 => 700.0,
        _ => 1800.0,
    });
    let mut bp = Bp::new(
        match role {
            1 => 3800.0,
            2 => 1150.0,
            9 => 750.0,
            8 => 1700.0,
            _ => 1000.0,
        },
        match role {
            2 => 1.6,
            9 => 4.0,
            8 => 3.0,
            _ => 0.9,
        },
    );
    let mut phase = 0.0f32;
    for (i, o) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        *o = match role {
            0 => {
                // kick: sine sweep 150 -> 45 Hz + click
                let f = 45.0 + 105.0 * env(t, 0.035);
                phase += f / sr;
                let body = (phase * TAU).sin() * env(t, 0.32);
                let click = rng.next() * env(t, 0.003) * 0.35;
                (body + click) * 0.95
            }
            1 => {
                // snare: two tones + band-passed noise
                let tone = ((t * 185.0 * TAU).sin() + 0.5 * (t * 330.0 * TAU).sin()) * env(t, 0.06) * 0.5;
                let nz = bp.run(rng.next()) * 2.2 * env(t, 0.13) + hp.hp(rng.next()) * 0.35 * env(t, 0.09);
                (tone + nz) * 0.8
            }
            2 => {
                // clap: 3 quick bursts, then the tail
                let burst = |b: f32| if t >= b { env(t - b, 0.008) } else { 0.0 };
                let shape = burst(0.0).max(burst(0.011)).max(burst(0.022)) + if t > 0.03 { 0.6 * env(t - 0.03, 0.12) } else { 0.0 };
                bp.run(rng.next()) * 2.6 * shape
            }
            3 => hp.hp(metal(t, 410.0) * 0.6 + rng.next() * 0.5) * env(t, 0.032) * 1.1,
            4 => hp.hp(metal(t, 410.0) * 0.6 + rng.next() * 0.5) * env(t, 0.22) * 0.9,
            5 | 6 => {
                // toms: sine sweep down
                let (hi, lo, d) = if role == 5 { (120.0, 82.0, 0.26) } else { (210.0, 150.0, 0.2) };
                let f = lo + (hi - lo) * env(t, 0.05);
                phase += f / sr;
                ((phase * TAU).sin() * env(t, d) + rng.next() * env(t, 0.006) * 0.2) * 0.9
            }
            7 => {
                // cymbal: metal + noise, long
                hp.hp(metal(t, 540.0) * 0.7 + rng.next() * 0.6) * (0.25 * env(t, 0.02) + 0.75 * env(t, 0.75)) * 0.7
            }
            8 => {
                // rim shot: high click + short tone
                let tone = (t * 1700.0 * TAU).sin() * env(t, 0.012) + (t * 480.0 * TAU).sin() * env(t, 0.02) * 0.6;
                (tone + bp.run(rng.next()) * env(t, 0.006)) * 0.75
            }
            9 => {
                // cowbell: two squares through a band-pass
                let sq = |f: f32| if (t * f).fract() < 0.5 { 1.0 } else { -1.0 };
                bp.run((sq(540.0) + sq(800.0)) * 0.5) * 2.4 * (0.4 * env(t, 0.01) + 0.6 * env(t, 0.16))
            }
            _ => {
                // tambourine: jingles in bursts
                let shake = env(t, 0.06) + if t > 0.05 { 0.5 * env(t - 0.05, 0.08) } else { 0.0 };
                hp.hp(metal(t, 1250.0) * 0.5 + rng.next() * 0.7) * shake * 0.8
            }
        };
    }
    // short fade-out, peak normalize to -1 dBFS
    let fade = (0.01 * sr) as usize;
    for k in 0..fade.min(n) {
        out[n - 1 - k] *= k as f32 / fade as f32;
    }
    let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if peak > 1e-6 {
        let g = 0.89 / peak;
        out.iter_mut().for_each(|v| *v *= g);
    }
    out
}

/// Where the kit's WAV files are, in the standalone app's folder.
pub fn synth_kit_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("kits").join(SYNTH_KIT_NAME)
}

/// Writes the file only if it changes: other instances may be reading it.
fn write_wav(path: &Path, data: &[i16]) -> Result<(), String> {
    let spec = hound::WavSpec { channels: 1, sample_rate: KIT_SR, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut wav = std::io::Cursor::new(Vec::new());
    let mut w = hound::WavWriter::new(&mut wav, spec).map_err(|e| e.to_string())?;
    for &v in data {
        w.write_sample(v).map_err(|e| e.to_string())?;
    }
    w.finalize().map_err(|e| e.to_string())?;
    let wav = wav.into_inner();
    if std::fs::read(path).is_ok_and(|old| old == wav) {
        return Ok(());
    }
    write_atomic(path, wav).map_err(|e| format!("WAV '{}': {}", path.display(), e))
}

/// A drum-part preset: the key zones only play their note, the amp envelope lets one-shots ring
/// out, the filter is open.
pub fn drum_program(name: &str, zones: Vec<KeyZone>) -> ChannelProgram {
    let mut p = ChannelProgram::default();
    p.name = name.to_string();
    p.category = "Drum/Perc".to_string();
    p.source = "wav".to_string();
    p.synth.use_samples = true;
    p.synth.analog_drift = 0.0;
    p.filter.enabled = false;
    p.env1 = EnvParams { delay_ms: 0.0, attack_ms: 0.5, hold_ms: 0.0, decay_ms: 100.0, sustain: 1.0, release_ms: 1800.0 };
    p.zones = zones;
    p
}

/// Renders the Z16 Synth Kit into `dir` (WAV files) and returns its zones, one per track
/// note in `notes`.
pub fn build_synth_kit(dir: &Path, notes: &[u8; DM_TRACKS]) -> Result<Vec<KeyZone>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Kit folder: {}", e))?;
    let mut zones = Vec::with_capacity(DM_TRACKS);
    for role in 0..DM_TRACKS {
        let pcm: Vec<i16> = render_voice(role).iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
        let file = dir.join(format!("{:02}_{}.wav", role + 1, DM_TRACK_NAMES[role].replace(' ', "_")));
        write_wav(&file, &pcm)?;
        // exactly what a saved session reads back from the file
        let data = pcm.iter().map(|&v| v as f32 / 32768.0).collect();
        let buf = Arc::new(SampleBuffer::from_pcm(
            DM_TRACK_NAMES[role].to_string(),
            file.to_string_lossy().to_string(),
            KIT_SR as f32,
            data,
            Vec::new(),
        ));
        let n = notes[role].min(127);
        zones.push(KeyZone::from_sample(role as u32 + 1, buf, n, n, n));
    }
    Ok(zones)
}

/// Puts `sample` on `note` in `program`: zones covering only that note are replaced.
pub fn set_note_zone(program: &mut ChannelProgram, note: u8, sample: Arc<SampleBuffer>) {
    program.zones.retain(|z| !(z.low_key == note && z.high_key == note));
    let id = program.zones.iter().map(|z| z.id).max().unwrap_or(0) + 1;
    program.zones.push(KeyZone::from_sample(id, sample, note, note, note));
    program.synth.use_samples = true;
}

// ---------------------------------------------------------------- MIDI file import

/// Notes of a Standard MIDI File: (tick, note, velocity) of every note on, and the PPQ.
pub fn parse_smf(bytes: &[u8]) -> Result<(u16, Vec<(u64, u8, u8)>), String> {
    let rd32 = |b: &[u8], i: usize| -> u32 { u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) };
    if bytes.len() < 14 || &bytes[0..4] != b"MThd" {
        return Err("Not a MIDI file (no MThd)".to_string());
    }
    let hlen = rd32(bytes, 4) as usize;
    let ntrk = u16::from_be_bytes([bytes[10], bytes[11]]);
    let division = u16::from_be_bytes([bytes[12], bytes[13]]);
    if division & 0x8000 != 0 {
        return Err("SMPTE-timed MIDI files are not supported".to_string());
    }
    let ppq = division.max(1);
    let mut pos = 8 + hlen;
    let mut notes = Vec::new();
    for _ in 0..ntrk {
        if pos + 8 > bytes.len() {
            break;
        }
        let len = rd32(bytes, pos + 4) as usize;
        let is_trk = &bytes[pos..pos + 4] == b"MTrk";
        let start = pos + 8;
        let end = (start + len).min(bytes.len());
        pos = end;
        if !is_trk {
            continue;
        }
        let mut i = start;
        let mut tick = 0u64;
        let mut running = 0u8;
        let vlq = |i: &mut usize| -> u64 {
            let mut v = 0u64;
            while *i < end {
                let b = bytes[*i];
                *i += 1;
                v = (v << 7) | (b & 0x7F) as u64;
                if b & 0x80 == 0 {
                    break;
                }
            }
            v
        };
        while i < end {
            tick += vlq(&mut i);
            if i >= end {
                break;
            }
            let mut status = bytes[i];
            if status < 0x80 {
                status = running; // running status: the byte is data
            } else {
                i += 1;
            }
            match status {
                0xFF => {
                    i += 1; // meta type
                    let l = vlq(&mut i) as usize;
                    i += l;
                }
                0xF0 | 0xF7 => {
                    let l = vlq(&mut i) as usize;
                    i += l;
                }
                s if s >= 0x80 => {
                    running = s;
                    let kind = s & 0xF0;
                    let data_len = if kind == 0xC0 || kind == 0xD0 { 1 } else { 2 };
                    if i + data_len > end {
                        break;
                    }
                    if kind == 0x90 && bytes[i + 1] > 0 {
                        notes.push((tick, bytes[i] & 0x7F, bytes[i + 1] & 0x7F));
                    }
                    i += data_len;
                }
                _ => break,
            }
        }
    }
    notes.sort_by_key(|n| n.0);
    Ok((ppq, notes))
}

/// The track a MIDI note plays: the track with that note, or the nearest drum family (GM).
pub fn track_for_note(note: u8, track_notes: &[u8; DM_TRACKS]) -> usize {
    if let Some(t) = track_notes.iter().position(|&n| n == note) {
        return t;
    }
    match note {
        35 | 36 => 0,
        38 | 40 => 1,
        39 => 2,
        42 | 44 => 3,
        46 => 4,
        41 | 43 | 45 | 47 => 5,
        48 | 50 => 6,
        49 | 51 | 52 | 53 | 55 | 57 | 59 => 7,
        37 => 8,
        56 => 9,
        54 | 58 | 69 | 70 | 82 => 10,
        _ => DM_TRACK_NOTES.iter().enumerate().min_by_key(|(_, &n)| (n as i16 - note as i16).abs()).map_or(0, |(t, _)| t),
    }
}

/// Quantizes MIDI notes to 16ths: up to `max_bars` one-bar patterns (4/4).
pub fn notes_to_patterns(ppq: u16, notes: &[(u64, u8, u8)], track_notes: &[u8; DM_TRACKS], max_bars: usize) -> Vec<DmSteps> {
    let per_step = ppq as f64 / 4.0;
    let mut bars: Vec<DmSteps> = Vec::new();
    for &(tick, note, vel) in notes {
        let step = (tick as f64 / per_step).round() as usize;
        let bar = step / DM_STEPS;
        if bar >= max_bars {
            break;
        }
        while bars.len() <= bar {
            bars.push([[DmStep::default(); DM_STEPS]; DM_TRACKS]);
        }
        let t = track_for_note(note, track_notes);
        let s = &mut bars[bar][t][step % DM_STEPS];
        if !s.on || vel > s.vel {
            *s = DmStep::hit(vel.max(1));
        }
    }
    bars
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_voice_renders_and_is_normalized() {
        for r in 0..DM_TRACKS {
            let v = render_voice(r);
            let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(v.len() > 1000 && peak > 0.8 && peak < 0.9 && v.iter().all(|x| x.is_finite()), "voice {r}");
        }
    }

    #[test]
    fn smf_import_quantizes_to_steps() {
        // format 0, 1 track, ppq 96: kick at 0, snare at beat 2 (tick 96), hat at an 8th (48)
        let mut trk = vec![];
        let ev = |d: u8, st: u8, a: u8, b: u8| vec![d, st, a, b];
        trk.extend(ev(0, 0x99, 36, 110));
        trk.extend(ev(48, 0x99, 42, 80));
        trk.extend(ev(48, 0x99, 38, 100));
        trk.extend([0, 0xFF, 0x2F, 0]);
        let mut f = b"MThd".to_vec();
        f.extend(6u32.to_be_bytes());
        f.extend([0, 0, 0, 1, 0, 96]);
        f.extend(b"MTrk");
        f.extend((trk.len() as u32).to_be_bytes());
        f.extend(trk);
        let (ppq, notes) = parse_smf(&f).unwrap();
        assert_eq!((ppq, notes.len()), (96, 3));
        let bars = notes_to_patterns(ppq, &notes, &DM_TRACK_NOTES, 8);
        assert_eq!(bars.len(), 1);
        assert!(bars[0][0][0].on && bars[0][3][2].on && bars[0][1][4].on);
        assert_eq!(track_for_note(40, &DM_TRACK_NOTES), 1);
    }
}
