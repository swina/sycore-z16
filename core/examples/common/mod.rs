//! What the demo performances (`berlin_demo.rs`, `still_demo.rs`) share: sequences written as text,
//! bare sounds to start from, drum rows, and the measures.
#![allow(dead_code)]

use std::path::Path;
use std::sync::atomic::Ordering;
use z16_core::audio_engine::{AudioCommand, RenderConfig};
use z16_core::bank_manager::MultiSetup;
use z16_core::drum_machine::{DmPattern, DmStep, DrumConfig};
use z16_core::host::{HostInstance, HostRenderer};
use z16_core::modulation_matrix::{EnvParams, LfoParams, LfoSyncDiv, LfoWave, ModDest, ModMatrixSlot, ModSource};
use z16_core::performance::PerfSeq;
use z16_core::sequencer::{SeqPattern, SeqRate, SeqStep};
use z16_core::voice_engine::{ChannelProgram, InsertFxSlot, InsertFxType};
use z16_core::{drum_kit, performance_store, session};

/// A line as text: `C2 . Eb3+C4 G2! Bb1~4 D5?60`: `.` rest, `+` chord, `!` accent, `~n` held for n
/// steps, `?n` plays n times out of 100.
pub fn line(name: &str, rate: SeqRate, gate: u8, text: &str) -> PerfSeq {
    let steps: Vec<SeqStep> = text.split_whitespace().enumerate().map(|(i, w)| step(w, gate, i)).collect();
    let sequence = SeqPattern { length: steps.len() as u8, rate, steps, ..SeqPattern::default() };
    PerfSeq { name: name.into(), sequence }
}

pub fn step(word: &str, gate: u8, i: usize) -> SeqStep {
    if word == "." {
        return SeqStep::default();
    }
    let mut w = word.to_string();
    let mut s = SeqStep { active: true, gate, ..SeqStep::default() };
    if let Some((a, p)) = w.clone().split_once('?') {
        (w, s.probability) = (a.into(), p.parse().unwrap());
    }
    if let Some((a, n)) = w.clone().split_once('~') {
        (w, s.tie_steps) = (a.into(), n.parse().unwrap());
        s.tie = true;
    }
    if let Some(a) = w.strip_suffix('!') {
        (w, s.accent) = (a.into(), true);
    }
    // the beat leans, the 16ths between stay back: a machine that breathes
    s.velocity = [104, 74, 88, 78][i % 4];
    s.notes = w.split('+').map(note).collect();
    // P1 moves the cutoff: a wave over the sequence
    s.params[0] = (64.0 + 50.0 * (i as f32 * std::f32::consts::TAU / 16.0).sin()) as u8;
    s
}

/// `Eb3` -> 51 (C4 = 60)
pub fn note(n: &str) -> u8 {
    let (name, oct) = n.split_at(n.find(|c: char| c.is_ascii_digit()).unwrap_or_else(|| panic!("note {n}")));
    let pc = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"].iter().position(|x| *x == name).unwrap_or_else(|| panic!("note {n}"));
    (oct.parse::<i32>().unwrap() * 12 + 12 + pc as i32) as u8
}

pub fn with(mut s: PerfSeq, f: impl FnOnce(&mut SeqPattern)) -> PerfSeq {
    f(&mut s.sequence);
    s
}

pub fn env(attack_ms: f32, decay_ms: f32, sustain: f32, release_ms: f32) -> EnvParams {
    EnvParams { delay_ms: 0.0, attack_ms, hold_ms: 0.0, decay_ms, sustain, release_ms }
}

pub fn lfo(wave: LfoWave, rate_hz: f32) -> LfoParams {
    LfoParams { wave, rate_hz, sync_to_clock: false, sync_div: LfoSyncDiv::Div1_4, delay_ms: 0.0, key_sync: false }
}

pub fn fx(fx_type: InsertFxType, mix: f32, param1: f32, param2: f32, param3: f32) -> InsertFxSlot {
    InsertFxSlot { fx_type, enabled: true, mix, param1, param2, param3 }
}

pub fn sound(name: &str, category: &str, cords: &[(ModSource, f32, ModDest)]) -> ChannelProgram {
    let mut p = ChannelProgram { name: name.into(), category: category.into(), ..ChannelProgram::default() };
    p.synth.use_samples = false;
    p.zones.clear();
    p.mod_matrix = [ModMatrixSlot { source: ModSource::Off, amount: 0.0, dest: ModDest::Off }; 24];
    for (slot, &(source, amount, dest)) in p.mod_matrix.iter_mut().zip(cords) {
        *slot = ModMatrixSlot { source, amount, dest };
    }
    p.fx.slot1.enabled = false;
    p.fx.slot2.enabled = false;
    p.filter.enabled = true;
    p.filter.morph = -1.0;
    p.filter.drive = 0.0;
    p
}

/// Rows of 16: `x` hit, `X` accent, `o` soft, `g` ghost, `2` ratchet.
pub fn beat(name: &str, rows: &[(usize, &str)]) -> DmPattern {
    let mut p = DmPattern { name: name.into(), ..DmPattern::default() };
    for &(track, row) in rows {
        let row: Vec<char> = row.chars().filter(|c| *c != ' ').collect();
        p.lengths[track] = row.len() as u8;
        for (i, c) in row.iter().enumerate() {
            let vel = match c {
                'X' => 112,
                'x' | '2' => 98,
                'o' => 68,
                'g' => 42,
                _ => continue,
            };
            p.steps[track][i] = DmStep { on: true, vel, accent: *c == 'X', ratchet: if *c == '2' { 2 } else { 1 }, tie: 0 };
        }
    }
    p
}

pub const KICK: usize = 0;
pub const SNARE: usize = 1;
pub const CLAP: usize = 2;
pub const HAT: usize = 3;
pub const OPEN: usize = 4;
pub const LOW_TOM: usize = 5;
pub const HIGH_TOM: usize = 6;
pub const CYMBAL: usize = 7;
pub const RIM: usize = 8;
pub const SHAKER: usize = 10;

/// Composes with `compose(app folder, a scratch instance)`, saves in the app folder and measures the
/// `groups` (name, pads on, sequences each has) over `bars` bars.
pub fn run(name: &str, bars: usize, groups: &[(&str, &[u8], usize)], compose: impl FnOnce(&Path, &HostInstance) -> (MultiSetup, DrumConfig)) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--pack") {
        return pack(Path::new(args.get(1).expect("performance file")));
    }
    let app_dir = Path::new(args.first().expect("app folder"));
    let tmp = std::env::temp_dir().join(format!("z16_demo_{}", std::process::id()));
    let inst = HostInstance::new(&tmp.join("compose"));
    let (multi, drum) = compose(app_dir, &inst);
    drop(inst);
    performance_store::save(app_dir, name, multi.clone(), Default::default(), drum.clone()).expect("save");
    println!("saved: {}", app_dir.join("performances").join(format!("{name}.json")).display());
    println!("{:<22}{:>8}{:>8}{:>8}{:>8}{:>8}", "", "peak dB", "RMS dB", "<150 %", ">3k %", "voices");
    // every group has its own engine: they are measured together
    let reports: Vec<String> = std::thread::scope(|s| {
        let (multi, drum, tmp, wav) = (&multi, &drum, &tmp, args.get(1).map(Path::new));
        let jobs: Vec<_> = groups
            .iter()
            .map(|&(name, on, slots)| {
                s.spawn(move || {
                    let inst = HostInstance::new(&tmp.join(name));
                    (0..slots).map(|slot| report(&inst, multi, drum, name, on, slot, bars, wav)).collect::<String>()
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    print!("{}", reports.concat());
    let _ = std::fs::remove_dir_all(&tmp);
}

// ==================== MEASURES ====================

pub const SR: f32 = 48_000.0;

pub fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// Peak, RMS and share of the energy below 150 Hz / above 3 kHz of an interleaved stereo signal.
pub fn measure(x: &[f32]) -> (f32, f32, f32, f32) {
    let peak = x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let rms = (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt();
    let coef = |hz: f32| 1.0 - (-std::f32::consts::TAU * hz / SR).exp();
    let (mut lo, mut hi, mut el, mut eh, mut e) = ([0.0f32; 2], [0.0f32; 2], 0.0, 0.0, 1e-12);
    for f in x.chunks_exact(2) {
        let mono = 0.5 * (f[0] + f[1]);
        lo[0] += coef(150.0) * (mono - lo[0]);
        lo[1] += coef(150.0) * (lo[0] - lo[1]);
        hi[0] += coef(3000.0) * (mono - hi[0]);
        let h = mono - hi[0];
        (el, eh, e) = (el + lo[1] * lo[1], eh + h * h, e + mono * mono);
    }
    (db(peak), db(rms), 100.0 * el / e, 100.0 * eh / e)
}

/// The performance without anything of this computer: the kit's samples have a path from the app's
/// folder, and any other sample is refused.
pub fn pack(saved: &Path) {
    let mut file: performance_store::PerformanceFile = serde_json::from_str(&std::fs::read_to_string(saved).expect("read")).expect("a performance");
    for z in file.multi.channels.iter_mut().flat_map(|c| &mut c.program.zones) {
        let path = z.sample_path.replace('\\', "/");
        let at = path.find(&format!("kits/{}/", drum_kit::SYNTH_KIT_NAME)).unwrap_or_else(|| panic!("not a sample of the synth kit: {path}"));
        z.sample_path = path[at..].to_string();
        z.preview_peaks.clear();
    }
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../packs/{}.json", file.multi.name.replace(' ', "_")));
    std::fs::write(&out, serde_json::to_string(&file).unwrap()).expect("write");
    println!("packed: {}", out.display());
}

/// Some bars of some pads on their sequence `slot`: a line of measures, and the WAV of the whole.
pub fn report(inst: &HostInstance, multi: &MultiSetup, drum: &DrumConfig, name: &str, on: &[u8], slot: usize, bars: usize, wav: Option<&Path>) -> String {
    let core = &inst.core;
    let mut m = multi.clone();
    for pad in m.performance.as_mut().unwrap().pads.iter_mut().flatten() {
        pad.on = on.contains(&pad.part);
        if let Some(Some(q)) = pad.seqs.get(slot) {
            m.channels[pad.part as usize].program.sequence = q.sequence.clone();
        }
    }
    for c in &mut m.channels {
        c.program.sequence.normalize();
    }
    session::restore_multi_setup(core, m);
    session::apply_drum(core, drum);
    session::cue_drums(core, &DrumConfig { active: slot as u8, ..drum.clone() });
    let mut r = HostRenderer::new(core, RenderConfig { sample_rate: SR, channels: 2, dsp_threads: 1, thread_init: None }, 512);
    r.render(512);
    core.send(AudioCommand::SeqTransport { play: true });
    let (mut out, mut voices) = (Vec::new(), 0);
    while out.len() < (SR * 60.0 / multi.bpm * 4.0) as usize * bars * 2 {
        out.extend_from_slice(r.render(512));
        voices = voices.max(core.telemetry.active_voices.load(Ordering::Relaxed));
    }
    core.send(AudioCommand::SeqTransport { play: false });
    r.render(512);
    if let Some(dir) = wav.filter(|_| on.len() > 1) {
        let spec = hound::WavSpec { channels: 2, sample_rate: SR as u32, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(dir.join(format!("{}_{}.wav", multi.name.replace(' ', "_"), slot + 1)), spec).unwrap();
        out.iter().for_each(|s| w.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16).unwrap());
        w.finalize().unwrap();
    }
    let (p, rms, l, h) = measure(&out);
    format!("{:<22}{p:>8.1}{rms:>8.1}{l:>8.0}{h:>8.1}{voices:>8}\n", format!("{name} {}", slot + 1))
}
