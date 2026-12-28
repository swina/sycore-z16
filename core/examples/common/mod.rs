//! What the demo performances (`berlin_demo.rs`, `still_demo.rs`) share: sequences written as text,
//! bare sounds to start from, drum rows, and the measures.
#![allow(dead_code)]

pub mod sounds;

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
    assert!(text.split_whitespace().count() <= 64, "{name}: too long");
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

/// The order of the pads that every performance has, the number of the pad being that of the part: solo, bass,
/// chords, two of arpeggios and sequences, and the drums on pad 8. The demos are composed with the chords
/// first, on part 4, and the line on part 3. Done once: a performance in order stays as it is.
pub fn arrange(m: &mut MultiSetup) {
    let perf = m.performance.as_mut().expect("a performance");
    if perf.pads[0].as_ref().is_some_and(|p| p.part == 0) {
        return;
    }
    // where a part goes: its pad, and the part it becomes
    let to = |part: u8| match part {
        0 | 1 | 4 => (part as usize, part),
        3 => (2, 2),
        2 => (3, 3),
        PERF_DRUMS => (7, PERF_DRUMS),
        _ => panic!("part {part} has no place"),
    };
    let from: Vec<Option<usize>> = perf.pads.iter().map(|p| p.as_ref().map(|p| to(p.part).0)).collect();
    perf.selected = from[perf.selected as usize].unwrap_or(0) as u8;
    let mut pads = vec![None; PERF_PADS];
    for mut p in perf.pads.drain(..).flatten() {
        let (pad, part) = to(p.part);
        p.part = part;
        pads[pad] = Some(p);
    }
    perf.pads = pads;
    for stage in perf.stages.iter_mut().flatten() {
        let (mut pads, mut values) = (vec![None; PERF_PADS], vec![Vec::new(); PERF_PADS]);
        for (i, at) in from.iter().enumerate() {
            let Some(at) = *at else { continue };
            pads[at] = stage.pads.get(i).copied().flatten().map(|p| StagePad { part: to(p.part).1, ..p });
            values[at] = stage.values.get_mut(i).map(std::mem::take).unwrap_or_default();
        }
        (stage.pads, stage.values) = (pads, values);
    }
    m.channels.swap(2, 3);
}

/// Composes with `compose(app folder, a scratch instance)`, saves in the app folder and measures the
/// `groups` (name, pads on, sequences each has) over `bars` bars.
pub fn run(name: &str, bars: usize, groups: &[(&str, &[u8], usize)], compose: impl FnOnce(&Path, &HostInstance) -> (MultiSetup, DrumConfig)) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let app_dir = Path::new(args.first().expect("app folder"));
    let tmp = std::env::temp_dir().join(format!("z16_demo_{}", std::process::id()));
    let inst = HostInstance::new(&tmp.join("compose"));
    let (multi, drum) = compose(app_dir, &inst);
    drop(inst);
    let mut saved = multi.clone();
    arrange(&mut saved);
    performance_store::save(app_dir, name, saved, Default::default(), drum.clone()).expect("save");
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

pub fn info(category: &str, key: &str, scale: &str, description: &str) -> PerfInfo {
    PerfInfo { category: category.into(), key: key.into(), scale: scale.into(), description: description.into() }
}

/// The performance without anything of this computer: the samples of a kit have a path from the app's
/// folder, and any other sample is refused.
pub fn pack(saved: &Path, out: &Path) {
    let mut file = read(saved);
    arrange(&mut file.multi);
    write_packed(file, out);
}

fn read(saved: &Path) -> performance_store::PerformanceFile {
    serde_json::from_str(&std::fs::read_to_string(saved).expect("read")).expect("a performance")
}

fn write_packed(mut file: performance_store::PerformanceFile, out: &Path) {
    for z in file.multi.channels.iter_mut().flat_map(|c| &mut c.program.zones) {
        let path = z.sample_path.replace('\\', "/");
        let at = drum_kit::Kit::ALL.iter().find_map(|k| path.find(&format!("kits/{}/", k.name()))).unwrap_or_else(|| panic!("not a sample of a kit: {path}"));
        z.sample_path = path[at..].to_string();
        z.preview_peaks.clear();
    }
    std::fs::write(out, serde_json::to_string(&file).unwrap()).expect("write");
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

// ==================== A WHOLE DEMO FROM ITS PARTS ====================
// Four parts with sequences, the drums, and a part to play with six sounds; eight stages. The gains are
// set by measuring: every fader is at the same place and every part at the loudness asked for.

use z16_core::audio_engine::BusMatrixConfig;
use z16_core::bank_manager::PerfPresetSound;
use z16_core::drum_machine::DM_TRACK_NOTES;
use z16_core::modulation_matrix::SeqPRoute;
use z16_core::perf_controls::{self, PerfParam};
use z16_core::performance::{PerfConfig, PerfInfo, PerfPad, PerfPreset, PerfQuant, PerfStage, StagePad, PERF_DRUMS, PERF_PADS};
use z16_core::sequencer::SeqTriggerMode;
use z16_core::voice_engine::SynthWaveform;
use z16_core::zplane_filter::FilterModel;

pub struct Part {
    pub sound: ChannelProgram,
    pub seqs: Vec<PerfSeq>,
    pub params: [PerfParam; 3],
    /// How much P1 moves the cutoff along its sequences
    pub motion: f32,
    /// Loudness (RMS dB) of the part alone
    pub loud: f32,
}

/// Chords, bass, line, extra, drum pattern (`None`: out), the voice, and how much the filters open.
pub type Hour = ([Option<u8>; 5], u8, f32);

pub struct Demo {
    pub name: &'static str,
    pub description: &'static str,
    pub style: &'static str,
    pub key: &'static str,
    pub scale: &'static str,
    pub bpm: f32,
    pub quant: PerfQuant,
    /// Chords, bass, line, extra
    pub parts: [Part; 4],
    pub kit: fn(&mut ChannelProgram),
    pub drums: DrumConfig,
    pub drums_loud: f32,
    pub voices: Vec<ChannelProgram>,
    pub voices_loud: f32,
    pub reverb: (f32, f32),
    pub feedback: f32,
    pub hours: [Hour; 8],
    /// The loudest stage is not above this (RMS dB)
    pub ceiling: f32,
}

const CH_VOICE: usize = 0;
const CH_DRUMS: usize = 9;
/// Parts of chords, bass, line, extra
const CH: [usize; 4] = [3, 1, 2, 4];

pub fn on_off(patterns: [DmPattern; 8], volumes: [f32; 11], swing: f32) -> DrumConfig {
    let mut d = DrumConfig { patterns, master: 0.85, swing, ..DrumConfig::default() };
    d.tracks.iter_mut().zip(volumes).for_each(|(t, v)| t.volume = v);
    d
}

/// Chords, each held for some steps (`.`: silence).
pub fn held(name: &str, rate: SeqRate, chords: &[(&str, usize)]) -> PerfSeq {
    let text: Vec<String> = chords.iter().map(|(c, n)| if *c == "." { ". ".repeat(*n) } else { format!("{c}~{n} {}", ". ".repeat(n - 1)) }).collect();
    line(name, rate, 95, &text.concat())
}

/// Every chord played once with a rhythm: `X` accent, `x` hit, `-` holds the one before, `.` rest.
pub fn hits(name: &str, rate: SeqRate, gate: u8, rhythm: &str, chords: &[&str]) -> PerfSeq {
    let r: Vec<char> = rhythm.chars().filter(|c| *c != ' ').collect();
    let mut text = String::new();
    for chord in chords {
        for (i, c) in r.iter().enumerate() {
            let held = r[i + 1..].iter().take_while(|c| **c == '-').count();
            let tie = if held > 0 { format!("~{}", held + 1) } else { String::new() };
            text += &match c {
                'X' => format!("{chord}!{tie} "),
                'x' => format!("{chord}{tie} "),
                _ => ". ".to_string(),
            };
        }
    }
    line(name, rate, gate, &text)
}

pub fn osc(p: &mut ChannelProgram, a: SynthWaveform, b: Option<SynthWaveform>, b_level: f32, detune: f32, width: f32) {
    let s = &mut p.synth;
    (s.waveform, s.osc_b_waveform, s.osc_b_level, s.detune_cents, s.stereo_width) = (a, b, b_level, detune, width);
    (s.sub_level, s.noise_level, s.analog_drift) = (0.0, 0.0, 0.2);
}

pub fn bell(p: &mut ChannelProgram, amount: f32, ratio: f32) {
    osc(p, SynthWaveform::FmBell, None, 1.0, 4.0, 0.7);
    (p.synth.fm_amount, p.synth.fm_ratio) = (amount, ratio);
}

pub fn filt(p: &mut ChannelProgram, a: FilterModel, b: FilterModel, morph: f32, cutoff: f32, resonance: f32, poles: u32) {
    let f = &mut p.filter;
    (f.frame_a, f.frame_b, f.morph, f.cutoff_hz, f.resonance) = (a, b, morph, cutoff, resonance);
    f.poles = poles as _;
}

/// Echo time in `beats` for the insert delay.
pub fn echo(bpm: f32, beats: f32, mix: f32, feedback: f32, tone: f32) -> InsertFxSlot {
    fx(InsertFxType::Delay, mix, ((60_000.0 / bpm * beats - 40.0) / 740.0).clamp(0.0, 1.0), feedback, tone)
}

pub fn sends(p: &mut ChannelProgram, reverb: f32, delay: f32) {
    (p.fx.master_fx1_send, p.fx.master_fx2_send) = (reverb, delay);
}

/// Goes down on every beat and comes back, as under a kick.
pub fn pump(p: &mut ChannelProgram, amount: f32) {
    p.lfo1 = LfoParams { wave: LfoWave::Saw, rate_hz: 2.0, sync_to_clock: true, sync_div: LfoSyncDiv::Div1_4, delay_ms: 0.0, key_sync: true };
    let slot = p.mod_matrix.iter_mut().find(|s| s.source == ModSource::Off).unwrap();
    *slot = ModMatrixSlot { source: ModSource::Lfo1, amount: -amount, dest: ModDest::AmpLevel }; // the saw falls
}

struct Bench<'a> {
    inst: &'a HostInstance,
    multi: MultiSetup,
    drum: DrumConfig,
}

impl Bench<'_> {
    /// `bars` bars with these pads on (sequence of each, by pad), or notes on the played part.
    fn render(&self, slots: [Option<u8>; 5], stage: Option<&PerfStage>, notes: &[u8], bars: usize) -> Vec<f32> {
        let core = &self.inst.core;
        let mut m = self.multi.clone();
        let perf = m.performance.as_mut().unwrap();
        for (i, pad) in perf.pads.iter_mut().flatten().enumerate() {
            pad.on = i == 5 || slots[i].is_some();
            if let (true, Some(Some(slot))) = (i < 4, slots.get(i)) {
                m.channels[pad.part as usize].program.sequence.steps = pad.seqs[*slot as usize].as_ref().unwrap().sequence.steps.clone();
                let q = &pad.seqs[*slot as usize].as_ref().unwrap().sequence;
                let s = &mut m.channels[pad.part as usize].program.sequence;
                (s.length, s.rate, s.direction, s.p_routes) = (q.length, q.rate, q.direction, q.p_routes);
            }
        }
        let cfg = perf.clone();
        m.channels.iter_mut().for_each(|c| c.program.sequence.normalize());
        session::restore_multi_setup(core, m);
        session::apply_drum(core, &self.drum);
        session::cue_drums(core, &DrumConfig { active: slots[4].unwrap_or(0), ..self.drum.clone() });
        if let Some(stage) = stage {
            (0..5).for_each(|i| perf_controls::recall(core, &cfg, i, &stage.values[i]));
        }
        let mut r = HostRenderer::new(core, RenderConfig { sample_rate: SR, channels: 2, dsp_threads: 1, thread_init: None }, 512);
        r.render(512);
        core.send(AudioCommand::SeqTransport { play: true });
        let frames = (SR * 60.0 / self.multi.bpm * 4.0) as usize * bars;
        let mut out = Vec::new();
        let mut sent = 0;
        while out.len() < frames * 2 {
            // the notes one after the other, each held for its share
            if !notes.is_empty() && out.len() / 2 >= sent * frames / notes.len() && sent < notes.len() {
                if sent > 0 {
                    core.send(AudioCommand::NoteOff { channel: CH_VOICE, note: notes[sent - 1] });
                }
                core.send(AudioCommand::NoteOn { channel: CH_VOICE, note: notes[sent], velocity: 96 });
                sent += 1;
            }
            out.extend_from_slice(r.render(512));
        }
        core.send(AudioCommand::SeqTransport { play: false });
        r.render(512);
        out
    }
}

fn power(x: &[f32]) -> f32 {
    x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32
}

/// Every demo of a new installation, in `packs/Demo_Performances.zip`.
const PACKED: [&str; 26] = [
    "Berlin Night Train", "Radio Telescope", "Autumn Motorway", "Crystal Observatory", "Phase Garden",
    "Concrete Rain", "Glass Elevator", "Iron Swarm", "Jungle Paper", "Midnight Ferry",
    "Skyline Lift", "Neon Parade", "Afterglow Avenue",
    "Still Water Hours", "Cloud Harbour", "Snow on Antennas", "Deep Greenhouse",
    "Rust Cathedral", "Soft Circuits", "Tunnel Nine", "Broken Barometer",
    "Gasoline Sunset", "Postcard Summer", "Corner Pocket", "Sunday Dub",
    "Night Running",
];

/// Makes the pack from the performances saved in an app folder.
pub fn pack_all(app_dir: &Path) {
    zip_all("Demo_Performances.zip", &PACKED, |name, file| pack(&app_dir.join("performances").join(format!("{name}.json")), file));
}

fn zip_all(pack: &str, names: &[&str], write: impl Fn(&str, &Path)) {
    let tmp = std::env::temp_dir().join(format!("z16_demo_pack_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let items: Vec<_> = names
        .iter()
        .map(|name| {
            let file = tmp.join(format!("{name}.json"));
            write(name, &file);
            (format!("{name}.json"), file)
        })
        .collect();
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packs").join(pack);
    z16_core::zip_writer::write_zip(&out, &items).expect("zip");
    println!("packed: {} ({} bytes)", out.display(), std::fs::metadata(&out).unwrap().len());
    let _ = std::fs::remove_dir_all(&tmp);
}

/// How the generator of the page writes the first sequence of a part of a template: style, steps, rate,
/// octave, how many octaves more, notes %, and whether they are chords.
type Recipe = (&'static str, u8, SeqRate, u8, u8, u8, bool);

struct Template {
    name: &'static str,
    description: &'static str,
    /// The demo that has its sounds
    from: &'static str,
    /// The pattern of the drums to begin with
    drums: u8,
    /// Bass, chords, and the two of arpeggios and sequences
    recipes: [Recipe; 4],
}

use SeqRate::{Div1_1, Div1_16, Div1_2, Div1_8};
const TEMPLATES: [Template; 5] = [
    Template { name: "Berlin School", description: "Rolling bass, climbing arpeggios, slow strings", from: "Radio Telescope", drums: 1, recipes: [
        ("Berlin School", 16, Div1_16, 2, 0, 100, false), ("Ambient", 16, Div1_2, 3, 0, 100, true), ("Arpeggio", 16, Div1_16, 4, 1, 100, false), ("Ambient", 16, Div1_8, 5, 0, 25, false)] },
    Template { name: "Ambient", description: "Wide chords, an anchor below, few notes far away", from: "Cloud Harbour", drums: 0, recipes: [
        ("Ambient", 8, Div1_1, 2, 0, 50, false), ("Ambient", 16, Div1_1, 3, 0, 100, true), ("Ambient", 16, Div1_8, 4, 1, 45, false), ("Ambient", 32, Div1_8, 5, 0, 20, false)] },
    Template { name: "Drum & Bass", description: "Rough bass and broken beats under wide chords", from: "Concrete Rain", drums: 0, recipes: [
        ("Drum&Bass", 16, Div1_16, 1, 0, 45, false), ("Ambient", 16, Div1_1, 3, 0, 100, true), ("Arpeggio", 16, Div1_16, 4, 1, 100, false), ("Drum&Bass", 32, Div1_8, 4, 1, 15, false)] },
    Template { name: "EDM", description: "Chords that breathe with the kick, offbeat bass, a hook", from: "Skyline Lift", drums: 2, recipes: [
        ("Offbeat", 16, Div1_16, 1, 0, 100, false), ("EDM", 16, Div1_2, 3, 0, 100, true), ("Arpeggio", 16, Div1_16, 4, 1, 100, false), ("EDM", 32, Div1_16, 4, 1, 35, false)] },
    Template { name: "Techno", description: "A floor that rumbles, chord stabs, an acid line", from: "Tunnel Nine", drums: 2, recipes: [
        ("Offbeat", 16, Div1_16, 1, 0, 100, false), ("Minimal", 64, Div1_16, 3, 0, 19, true), ("Acid", 16, Div1_16, 2, 1, 75, false), ("Minimal", 16, Div1_16, 5, 0, 25, false)] },
];

/// Makes `packs/Templates.zip` from the demos saved in an app folder: sounds, mix, drums and encoders, the
/// sounds of the solo; no sequences and no stages. The page writes the sequences, new each time.
pub fn pack_templates(app_dir: &Path) {
    zip_all("Templates.zip", &TEMPLATES.map(|t| t.name), |name, out| {
        let t = TEMPLATES.iter().find(|t| t.name == name).unwrap();
        let mut file = read(&app_dir.join("performances").join(format!("{}.json", t.from)));
        arrange(&mut file.multi);
        let m = &mut file.multi;
        m.name = String::new();
        let perf = m.performance.as_mut().unwrap();
        (perf.name, perf.selected, perf.stages) = (String::new(), 0, Vec::new());
        (perf.info.category, perf.info.description) = (t.name.into(), t.description.into());
        for (part, (style, length, rate, octave, more, density, chords)) in (1..).zip(t.recipes) {
            let pad = perf.pads[part].as_mut().expect("a part is missing");
            (pad.on, pad.slot, pad.seqs) = (false, None, Vec::new());
            let e = &mut m.channels[part];
            e.mix.seq_enabled = false;
            let q = &mut e.program.sequence;
            (q.length, q.rate, q.steps) = (length, rate, Vec::new());
            q.gen = serde_json::json!({
                "style": style, "key": perf.info.key, "scale": perf.info.scale, "octave": octave, "octaveRange": more, "density": density,
                "chords": if chords { "chords" } else { "off" }, "arpMode": "updown",
            });
            q.normalize();
        }
        let drums = perf.pads[7].as_mut().expect("the drums are missing");
        (drums.on, drums.slot) = (false, None);
        (file.drum.active, file.drum.preset_name, file.drum.style) = (t.drums, String::new(), t.name.replace(" & ", "&"));
        write_packed(file, out);
    });
}

/// Makes several demos together and prints their reports.
pub fn make_all(app_dir: &Path, wav: Option<&Path>, demos: &[fn() -> Demo]) {
    make_all_with(app_dir, wav, &demos.iter().map(|d| (drum_kit::Kit::Synth, *d)).collect::<Vec<_>>());
}

/// The same, each with its drum kit.
pub fn make_all_with(app_dir: &Path, wav: Option<&Path>, demos: &[(drum_kit::Kit, fn() -> Demo)]) {
    // the files of the kits first
    for (kit, _) in demos {
        drum_kit::build_kit(*kit, app_dir, &DM_TRACK_NOTES).expect("kit");
    }
    std::thread::scope(|s| {
        let jobs: Vec<_> = demos.iter().map(|(kit, d)| s.spawn(move || make(app_dir, wav, *kit, d()))).collect();
        jobs.into_iter().for_each(|j| println!("{}", j.join().unwrap()));
    });
}

/// Composes, balances, saves and measures a demo. The text is its report.
pub fn make(app_dir: &Path, wav: Option<&Path>, kit: drum_kit::Kit, demo: Demo) -> String {
    let tmp = std::env::temp_dir().join(format!("z16_demo_{}_{}", std::process::id(), demo.name.replace(' ', "_")));
    let inst = HostInstance::new(&tmp);
    let mut m = session::current_setup(&inst.core, demo.name);
    (m.name, m.bpm) = (demo.name.into(), demo.bpm);
    let beat = 60_000.0 / demo.bpm;
    let dotted = if beat * 0.75 < 260.0 { beat * 1.5 } else { beat * 0.75 };
    m.bus_config = BusMatrixConfig { dly_time_ms: dotted, dly_feedback: demo.feedback, rev_size: demo.reverb.0, rev_damp: demo.reverb.1, ..BusMatrixConfig::default() };
    let mut kit = drum_kit::build_kit(kit, app_dir, &DM_TRACK_NOTES).expect("kit");
    (demo.kit)(&mut kit);

    let gen = serde_json::json!({ "style": demo.style, "key": demo.key, "scale": demo.scale, "octave": 3, "octaveRange": 1, "density": 70 });
    let mut louds = Vec::new();
    let mut pads = Vec::new();
    let put = |m: &mut MultiSetup, ch: usize, p: ChannelProgram, seq: bool| {
        let e = &mut m.channels[ch];
        (e.mix.level, e.mix.pan, e.mix.seq_enabled, e.mix.aux_a_send, e.mix.aux_b_send) = (0.75, 0.0, seq, p.fx.master_fx1_send, p.fx.master_fx2_send);
        e.program = p;
    };
    for (part, ch) in demo.parts.into_iter().zip(CH) {
        let Part { mut sound, mut seqs, params, motion, loud } = part;
        assert_eq!(seqs.len(), 6, "{}", sound.name);
        for q in &mut seqs {
            q.sequence.gen = gen.clone();
            if motion != 0.0 {
                q.sequence.p_routes[0] = SeqPRoute { dest: ModDest::FilterCutoff, amount: motion };
            }
        }
        sound.sequence = seqs[0].sequence.clone();
        sound.sequence.trigger_mode = SeqTriggerMode::Transport;
        put(&mut m, ch, sound, true);
        louds.push(loud);
        pads.push(Some(PerfPad { part: ch as u8, on: true, slot: Some(0), seqs: seqs.into_iter().map(Some).collect(), presets: Vec::new(), params }));
    }
    put(&mut m, CH_DRUMS, kit, false);
    put(&mut m, CH_VOICE, demo.voices[0].clone(), false);
    use PerfParam::*;
    pads.push(Some(PerfPad { part: PERF_DRUMS, on: true, slot: None, seqs: Vec::new(), presets: Vec::new(), params: [Cutoff, Reverb, Density] }));
    let presets = demo.voices.iter().enumerate().map(|(i, p)| Some(PerfPreset { id: i as u32 + 1, name: p.name.clone(), category: p.category.clone() })).collect();
    pads.push(Some(PerfPad { part: CH_VOICE as u8, on: true, slot: Some(0), seqs: Vec::new(), presets, params: [Cutoff, Reverb, Delay] }));
    m.performance = Some(PerfConfig { name: demo.name.into(), info: info(demo.style, demo.key, demo.scale, demo.description), enabled: true, quant: demo.quant, pads, ..PerfConfig::default() }.sanitize());
    let mut drums = demo.drums;
    (drums.style, drums.preset_name) = (demo.style.into(), demo.name.into());
    let mut b = Bench { inst: &inst, multi: m, drum: drums };

    // the gains: twice, compressors and drives are not linear
    let mut voices = demo.voices;
    let only = |i: usize, k: u8| std::array::from_fn(|j| (i == j).then_some(k));
    for ch in CH.into_iter().chain([CH_DRUMS]) {
        b.multi.channels[ch].program.fx.amp_gain_db = -9.0;
    }
    voices.iter_mut().for_each(|v| v.fx.amp_gain_db = -9.0);
    for _ in 0..2 {
        for i in 0..5 {
            let (ch, n, want) = if i < 4 { (CH[i], 6, louds[i]) } else { (CH_DRUMS, 8, demo.drums_loud) };
            let p = (0..n).map(|k| power(&b.render(only(i, k), None, &[], 4))).sum::<f32>() / n as f32;
            let e = &mut b.multi.channels[ch];
            let g = &mut e.program.fx.amp_gain_db;
            let need = *g + want - 10.0 * p.max(1e-9).log10();
            *g = need.clamp(-24.0, 12.0);
            // what the gain can't give comes from the fader
            e.mix.level = (e.mix.level * 10f32.powf((need - *g).max(0.0) / 20.0)).min(1.3);
        }
        for v in &mut voices {
            b.multi.channels[CH_VOICE].program = v.clone();
            let x = b.render([None; 5], None, &[60, 67, 63, 72], 4);
            // a pluck is quiet on the average: there the peak decides, or it would jump out
            let peak = db(x.iter().fold(0.0f32, |m, s| m.max(s.abs())));
            let need = (demo.voices_loud - 10.0 * power(&x).max(1e-9).log10()).min(demo.voices_loud + 11.0 - peak);
            v.fx.amp_gain_db = (v.fx.amp_gain_db + need).clamp(-24.0, 12.0);
        }
    }
    voices.iter_mut().for_each(|v| v.fx.amp_gain_db = (v.fx.amp_gain_db + sounds::louder(&v.name)).min(12.0));
    let first = voices[0].clone();
    let e = &mut b.multi.channels[CH_VOICE];
    (e.mix.aux_a_send, e.mix.aux_b_send) = (first.fx.master_fx1_send, first.fx.master_fx2_send);
    e.program = first;

    let mut text = format!("\n{}\n{:<12}{:>8}{:>8}{:>8}{:>8}\n", demo.name, "", "peak dB", "RMS dB", "<150 %", ">3k %");
    for ch in CH.into_iter().chain([CH_DRUMS]) {
        text += &format!("   gain {:<22}{:+.1} dB\n", b.multi.channels[ch].program.name, b.multi.channels[ch].program.fx.amp_gain_db);
    }
    voices.iter().for_each(|v| text += &format!("   gain {:<22}{:+.1} dB\n", v.name, v.fx.amp_gain_db));

    // the stages, with the encoders where they are now; then all down if they are too loud together
    let mut stages: Vec<PerfStage> = Vec::new();
    let mut lines = Vec::new();
    for pass in 0..2 {
        session::restore_multi_setup(&inst.core, b.multi.clone());
        let values = perf_controls::snapshot(&inst.core);
        let perf = b.multi.performance.as_ref().unwrap();
        stages = demo.hours.iter().map(|(slots, voice, open)| {
            let mut pads: Vec<Option<StagePad>> = perf.pads.iter().zip(slots).map(|(p, &slot)| p.as_ref().map(|p| StagePad { part: p.part, on: slot.is_some(), slot })).collect();
            pads.push(Some(StagePad { part: CH_VOICE as u8, on: true, slot: Some(*voice) }));
            let mut values = values.clone();
            values[5].retain(|v| v.param.is_none()); // each voice has its own filter and echo
            values[..4].iter_mut().flatten().filter(|v| v.param == Some(Cutoff)).for_each(|v| v.value = (v.value + open).clamp(0.0, 1.0));
            PerfStage { pads, values, ..PerfStage::default() }
        }).collect();
        lines.clear();
        let mut loudest = -99.0f32;
        for (n, (slots, ..)) in demo.hours.iter().enumerate() {
            let x = b.render(*slots, Some(&stages[n]), &[], 8);
            let (p, rms, l, h) = measure(&x);
            loudest = loudest.max(rms);
            lines.push(format!("STAGE {:<6}{p:>8.1}{rms:>8.1}{l:>8.0}{h:>8.1}\n", n + 1));
            if let Some(dir) = wav.filter(|_| pass == 1) {
                let spec = hound::WavSpec { channels: 2, sample_rate: SR as u32, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
                let mut w = hound::WavWriter::create(dir.join(format!("{}_{}.wav", demo.name.replace(' ', "_"), n + 1)), spec).unwrap();
                x.iter().for_each(|s| w.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16).unwrap());
                w.finalize().unwrap();
            }
        }
        if pass == 0 {
            let down = (demo.ceiling - loudest).clamp(-12.0, 6.0);
            for ch in CH.into_iter().chain([CH_DRUMS, CH_VOICE]) {
                let g = &mut b.multi.channels[ch].program.fx.amp_gain_db;
                *g = (*g + down).clamp(-24.0, 12.0);
            }
            voices.iter_mut().for_each(|v| v.fx.amp_gain_db = (v.fx.amp_gain_db + down).clamp(-24.0, 12.0));
            text += &format!("   all {down:+.1} dB\n");
        }
    }
    text += &lines.concat();
    let mut m = b.multi;
    m.performance.as_mut().unwrap().stages = stages.into_iter().map(Some).collect();
    m.perf_presets = voices.into_iter().enumerate().map(|(i, program)| PerfPresetSound { id: i as u32 + 1, program }).collect();
    arrange(&mut m);
    performance_store::save(app_dir, demo.name, m, Default::default(), b.drum).expect("save");
    drop(inst);
    let _ = std::fs::remove_dir_all(&tmp);
    text
}
