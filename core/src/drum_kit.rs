//! DRUM MACHINE sounds and files: the procedural kits (one-shot samples rendered here and in
//! `drum_voices`, written as WAV files, played as key zones of the drum part) and the MIDI file import.

use crate::drum_machine::{DmStep, DmSteps, DM_STEPS, DM_TRACKS, DM_TRACK_NAMES, DM_TRACK_NOTES, T_CHH, T_CYM, T_HTOM, T_KICK, T_LTOM, T_SNARE};
use crate::modulation_matrix::EnvParams;
use crate::drum_voices;
use crate::shared_file::write_atomic;
use crate::voice_engine::{ChannelProgram, KeyZone, SampleBuffer};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const KIT_SR: u32 = 48000;

/// The kits that the program makes by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Kit {
    /// Electronic, as the classic drum machines
    #[default]
    Synth,
    /// Acoustic
    Studio,
    /// Hand drums, shakers, wood and metal
    Percussion,
}

const PERCUSSION_NAMES: [&str; DM_TRACKS] = ["Surdo", "Cajon", "Conga Slap", "Shaker", "Cabasa", "Conga Low", "Conga High", "Triangle", "Claves", "Agogo", "Tambourine"];

/// What the page shows of a kit.
#[derive(Debug, Clone, Serialize)]
pub struct KitInfo {
    pub id: Kit,
    pub name: &'static str,
    pub tracks: [&'static str; DM_TRACKS],
}

impl Kit {
    pub const ALL: [Kit; 3] = [Kit::Synth, Kit::Studio, Kit::Percussion];

    pub fn name(self) -> &'static str {
        match self {
            Kit::Synth => "Z16 Synth Kit",
            Kit::Studio => "Z16 Studio Kit",
            Kit::Percussion => "Z16 Percussion Kit",
        }
    }

    /// The sounds, in the order of the tracks.
    pub fn tracks(self) -> [&'static str; DM_TRACKS] {
        match self {
            Kit::Percussion => PERCUSSION_NAMES,
            _ => DM_TRACK_NAMES,
        }
    }

    pub fn info(self) -> KitInfo {
        KitInfo { id: self, name: self.name(), tracks: self.tracks() }
    }

    /// Where its WAV files are, in the standalone app's folder.
    pub fn dir(self, app_dir: &Path) -> PathBuf {
        app_dir.join("kits").join(self.name())
    }

    /// The sound of a track as a mono one-shot.
    fn render(self, role: usize) -> Vec<f32> {
        let (mut out, level) = match self {
            Kit::Synth => (finish(synth_voice(role)), if role == T_CYM { 0.56 } else { 1.0 }),
            // as loud in a pattern as the ones of the Synth Kit
            Kit::Studio => (finish(drum_voices::studio(role)), [0.94, 0.74, 1.0, 1.0, 1.0, 0.74, 0.71, 0.42, 1.0, 1.0, 1.0][role.min(10)]),
            Kit::Percussion => (finish(drum_voices::percussion(role)), [0.74, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.45, 0.72, 0.9, 1.0][role.min(10)]),
        };
        out.iter_mut().for_each(|v| *v *= level);
        out
    }
}

pub(crate) struct Noise(pub(crate) u32);
impl Noise {
    pub(crate) fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// One-pole high-pass / low-pass helpers.
pub(crate) struct OnePole {
    a: f32,
    z: f32,
}
impl OnePole {
    pub(crate) fn new(hz: f32) -> Self {
        Self { a: (-TAU * hz / KIT_SR as f32).exp(), z: 0.0 }
    }
    fn lp(&mut self, x: f32) -> f32 {
        self.z = x + self.a * (self.z - x);
        self.z
    }
    pub(crate) fn hp(&mut self, x: f32) -> f32 {
        x - self.lp(x)
    }
}

/// A 2-pole band-pass (RBJ), for clap / cowbell / snare colour.
pub(crate) struct Bp {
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
    pub(crate) fn new(hz: f32, q: f32) -> Self {
        let w = TAU * hz / KIT_SR as f32;
        let alpha = w.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self { b0: alpha / a0, b2: -alpha / a0, a1: -2.0 * w.cos() / a0, a2: (1.0 - alpha) / a0, x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 }
    }
    pub(crate) fn run(&mut self, x: f32) -> f32 {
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

/// Track `role` (0..10, `DM_TRACK_NAMES` order) of the Synth Kit.
fn synth_voice(role: usize) -> Vec<f32> {
    let sr = KIT_SR as f32;
    let secs = [0.7, 0.45, 0.5, 0.12, 0.6, 0.6, 0.5, 1.2, 0.12, 0.45, 0.4][role.min(10)];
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
                // cymbal: metal + noise, longer than the open hat but out of the way of the next bar
                hp.hp(metal(t, 540.0) * 0.7 + rng.next() * 0.6) * (0.45 * env(t, 0.03) + 0.55 * env(t, 0.27)) * 0.7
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
    out
}

/// Short fade-out, peak normalize to -1 dBFS.
fn finish(mut out: Vec<f32>) -> Vec<f32> {
    let n = out.len();
    let fade = KIT_SR as usize / 100;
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

/// The other GM drum notes a kit answers to, for what plays it from outside (SY.CORE Rig has a tom on 41):
/// the note, the track whose sound it plays, and by how many semitones.
const GM_EXTRA_NOTES: [(u8, usize, i8); 9] = [
    (35, T_KICK, 0),
    (40, T_SNARE, 0),
    (41, T_LTOM, -4),
    (43, T_LTOM, -2),
    (44, T_CHH, 0),
    (47, T_LTOM, 2),
    (48, T_HTOM, -2),
    (51, T_CYM, 0),
    (57, T_CYM, 0),
];

/// Renders a kit into its folder (WAV files) and gives it as a preset, a zone per track note in `notes`
/// and one for each of `GM_EXTRA_NOTES` that no track has.
pub fn build_kit(kit: Kit, app_dir: &Path, notes: &[u8; DM_TRACKS]) -> Result<ChannelProgram, String> {
    let dir = kit.dir(app_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Kit folder: {}", e))?;
    let mut zones = Vec::with_capacity(DM_TRACKS);
    for (role, name) in kit.tracks().into_iter().enumerate() {
        let pcm: Vec<i16> = kit.render(role).iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
        let file = dir.join(format!("{:02}_{}.wav", role + 1, name.replace(' ', "_")));
        write_wav(&file, &pcm)?;
        // exactly what a saved session reads back from the file
        let data = pcm.iter().map(|&v| v as f32 / 32768.0).collect();
        let buf = Arc::new(SampleBuffer::from_pcm(
            name.to_string(),
            file.to_string_lossy().to_string(),
            KIT_SR as f32,
            data,
            Vec::new(),
        ));
        let n = notes[role].min(127);
        zones.push(KeyZone::from_sample(role as u32 + 1, buf, n, n, n));
    }
    for (note, role, semitones) in GM_EXTRA_NOTES {
        if let (false, Some(sample)) = (notes.contains(&note), zones[role].sample.clone()) {
            let root = (note as i8 - semitones) as u8;
            zones.push(KeyZone::from_sample(zones.len() as u32 + 1, sample, note, note, root));
        }
    }
    Ok(drum_program(kit.name(), zones))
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
    let song = crate::midi_file::read(bytes)?;
    let mut notes: Vec<_> = song.tracks.iter().flat_map(|t| &t.notes).map(|n| (n.start, n.note, n.vel)).collect();
    notes.sort_by_key(|n| n.0);
    Ok((song.ppq, notes))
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
        for kit in Kit::ALL {
            for r in 0..DM_TRACKS {
                let v = kit.render(r);
                let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                assert!(v.len() > 1000 && peak > 0.35 && peak < 0.9 && v.iter().all(|x| x.is_finite()), "{kit:?} {r}");
                // it begins at once, and has ended when the file does
                let loud = |s: &[f32]| s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                assert!(loud(&v[..KIT_SR as usize / 40]) > 0.4 * peak && loud(&v[v.len() - 1200..]) < 0.12 * peak, "{kit:?} {r}: {} {}", loud(&v[..1200]), loud(&v[v.len() - 1200..]));
            }
        }
    }

    /// Each sound where its instrument is: the low ones low, the metal high.
    #[test]
    fn the_kits_have_their_registers() {
        let middle = |v: &[f32]| {
            let mut s = crate::mastering::Spectrum::new(KIT_SR);
            v.iter().for_each(|x| s.push([*x; 2]));
            let e: Vec<f64> = s.end().iter().map(|d| 10f64.powf(d / 10.0)).collect();
            let half = e.iter().sum::<f64>() / 2.0;
            let mut sum = 0.0;
            let i = e.iter().position(|x| (sum += x, sum >= half).1).unwrap();
            20.0 * 2f64.powf(i as f64 / 12.0)
        };
        for kit in Kit::ALL {
            let hz: Vec<f64> = (0..DM_TRACKS).map(|r| middle(&kit.render(r))).collect();
            println!("{kit:?} {:?}", hz.iter().map(|h| h.round()).collect::<Vec<_>>());
            assert!(hz[0] < 90.0 && hz[5] < hz[6] && hz[6] < 300.0, "{kit:?} {hz:?}");
            assert!([3, 4, 7, 10].iter().all(|&r| hz[r] > 3000.0), "{kit:?} {hz:?}");
        }
    }

    /// The extra GM notes play the sound the MIDI import gives them, and never cover a track's note.
    #[test]
    fn a_kit_answers_to_the_other_gm_notes() {
        let dir = std::env::temp_dir().join(format!("z16_kit_gm_{}", std::process::id()));
        let on = |p: &ChannelProgram, n: u8| p.zones.iter().filter(|z| z.low_key <= n && n <= z.high_key).cloned().collect::<Vec<_>>();
        let kit = build_kit(Kit::Synth, &dir, &DM_TRACK_NOTES).unwrap();
        for (note, role, semitones) in GM_EXTRA_NOTES {
            let z = on(&kit, note);
            assert_eq!((z.len(), track_for_note(note, &DM_TRACK_NOTES)), (1, role), "{note}");
            assert_eq!((z[0].sample_path.as_str(), note as i8 - z[0].root_key as i8), (kit.zones[role].sample_path.as_str(), semitones), "{note}");
        }
        // a track moved to 41 has it alone
        let mut notes = DM_TRACK_NOTES;
        notes[T_HTOM] = 41;
        let moved = build_kit(Kit::Synth, &dir, &notes).unwrap();
        let z = on(&moved, 41);
        assert_eq!((z.len(), z[0].id, z[0].root_key), (1, T_HTOM as u32 + 1, 41));
        let _ = std::fs::remove_dir_all(&dir);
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
