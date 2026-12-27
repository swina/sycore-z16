//! Composes the experimental demo performance, saves it and measures its stages.
//!   cargo run --release --example experimental_demo -- <app folder> [folder for the WAV files]
//! Clocks that disagree: 5, 7, 11 and 13 steps over 16, triplets against 32nds, notes that may not come.
//! Most of the movement is in the steps themselves: P2 and P3 change pitch, metal and noise of each one.
//! C D Eb Gb G Ab B (Hungarian minor): two semitone clusters and a tritone, so any pad goes with any other.

mod common;

use common::*;
use std::path::Path;
use z16_core::modulation_matrix::{LfoWave, ModDest, ModSource, SeqPRoute};
use z16_core::perf_controls::PerfParam::{Cutoff, Decay, Delay, Density, Drive, Fm, Morph, Reverb};
use z16_core::performance::{PerfQuant, PerfSeq};
use z16_core::performance_store::PerformanceFile;
use z16_core::sequencer::{SeqDirection, SeqRate::*};
use z16_core::voice_engine::SynthWaveform::{Noise, Saw, Sine, Square};
use z16_core::voice_engine::{ChannelProgram, InsertFxType, SlideMode, VoiceMode};
use z16_core::zplane_filter::FilterModel::*;

const NAME: &str = "Broken Barometer";
const BPM: f32 = 92.0;
const STAGES: [&str; 8] = ["Power On", "Drift", "First Signal", "Insects", "The Machine Wakes", "Interference", "Collapse", "Afterimage"];

const ENV: ModSource = ModSource::Env2;
const VEL: ModSource = ModSource::Velocity;
const KEY: ModSource = ModSource::KeyTrack;
const WHEEL: ModSource = ModSource::ModWheel;
const L1: ModSource = ModSource::Lfo1;
const L2: ModSource = ModSource::Lfo2;
const CUT: ModDest = ModDest::FilterCutoff;

fn make_sound(name: &str, category: &str, cords: &[(ModSource, f32, ModDest)], f: impl FnOnce(&mut ChannelProgram)) -> ChannelProgram {
    let mut p = sound(name, category, cords);
    f(&mut p);
    p
}

fn mono(p: &mut ChannelProgram, slide: f32) {
    (p.synth.voice_mode, p.synth.slide_ms, p.synth.slide_mode) = (VoiceMode::Mono, slide, SlideMode::Always);
}

/// One of P2..P8 on the steps, from 0 (nothing) to 127 (the whole amount): the values go round on their own, whatever the length of the sequence.
fn moves(s: PerfSeq, p: usize, dest: ModDest, amount: f32, values: &[u8]) -> PerfSeq {
    with(s, |q| {
        q.p_routes[p - 1] = SeqPRoute { dest, amount };
        q.steps.iter_mut().zip(values.iter().cycle()).for_each(|(s, v)| s.params[p - 1] = *v);
    })
}

fn turn(s: PerfSeq, d: SeqDirection) -> PerfSeq {
    with(s, |q| q.direction = d)
}

fn wire() -> ChannelProgram {
    make_sound("Bowed Wire", "Pad", &[
        (L1, 0.16, CUT), (L2, 0.80, ModDest::FilterMorph), (L2, 0.10, ModDest::SynthFmRatio), (L1, 0.25, ModDest::SynthFmAmount), (L2, 0.35, ModDest::Pan), (WHEEL, 0.35, CUT),
    ], |p| {
        bell(p, 0.26, 1.41); // between the harmonics: metal, not a chord organ
        (p.synth.analog_drift, p.synth.stereo_width, p.synth.detune_cents) = (0.6, 1.0, 9.0);
        filt(p, Bp12Vocal, CombMetallic, -0.2, 900.0, 0.28, 6);
        (p.env1, p.env2) = (env(1400.0, 3000.0, 0.8, 3800.0), env(2000.0, 3000.0, 0.4, 3000.0));
        (p.lfo1, p.lfo2) = (lfo(LfoWave::Triangle, 0.11), lfo(LfoWave::Sine, 0.037));
        p.fx.slot1 = fx(InsertFxType::Flanger, 0.40, 0.03, 0.80, 0.70);
        sends(p, 0.60, 0.15);
    })
}

fn floor() -> ChannelProgram {
    make_sound("Loose Floor", "Bass", &[(ENV, 0.30, CUT), (VEL, 0.15, CUT), (L1, 0.10, CUT), (L2, 0.45, ModDest::FilterMorph), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Sine, Some(Saw), 0.45, 7.0, 0.2);
        p.synth.sub_level = 0.25;
        mono(p, 70.0);
        filt(p, Ladder, FormantOo, -0.7, 340.0, 0.35, 12);
        p.filter.drive = 0.35;
        (p.env1, p.env2) = (env(4.0, 700.0, 0.55, 260.0), env(2.0, 320.0, 0.0, 200.0));
        (p.lfo1, p.lfo2) = (lfo(LfoWave::SampleHold, 5.1), lfo(LfoWave::Triangle, 0.19));
        p.fx.slot1 = fx(InsertFxType::Drive, 0.45, 0.50, 0.45, 0.45);
        sends(p, 0.10, 0.04);
    })
}

fn insects() -> ChannelProgram {
    make_sound("Glass Insects", "Arp/Seq", &[(ENV, 0.25, CUT), (VEL, 0.30, ModDest::SynthFmAmount), (L1, 0.70, ModDest::Pan), (L2, 0.20, CUT)], |p| {
        bell(p, 0.34, 2.76);
        filt(p, Lp12Classic, PhaserNotch, -0.4, 5200.0, 0.20, 6);
        (p.env1, p.env2) = (env(1.0, 130.0, 0.0, 110.0), env(1.0, 80.0, 0.0, 60.0));
        (p.lfo1, p.lfo2) = (lfo(LfoWave::SampleHold, 9.7), lfo(LfoWave::Sine, 0.07));
        p.fx.slot1 = fx(InsertFxType::Bitcrush, 0.40, 0.50, 0.30, 0.85);
        p.fx.slot2 = echo(BPM, 0.4167, 0.34, 0.60, 0.55); // a fifth of the bar: never on the grid
        sends(p, 0.28, 0.22);
    })
}

fn shortwave() -> ChannelProgram {
    make_sound("Shortwave", "FX/Atmos", &[(KEY, 0.45, CUT), (L1, 0.16, CUT), (ENV, 0.12, CUT), (L2, 0.60, ModDest::Pan)], |p| {
        osc(p, Noise, None, 0.0, 0.0, 0.9);
        filt(p, Bp12Vocal, Hp24Resonant, -0.9, 1500.0, 0.72, 6); // so narrow that the noise has a pitch
        (p.env1, p.env2) = (env(12.0, 420.0, 0.25, 480.0), env(8.0, 260.0, 0.0, 200.0));
        (p.lfo1, p.lfo2) = (lfo(LfoWave::SampleHold, 7.3), lfo(LfoWave::Triangle, 0.23));
        p.fx.slot1 = echo(BPM, 0.625, 0.45, 0.70, 0.40);
        p.fx.slot2 = fx(InsertFxType::Phaser, 0.35, 0.06, 0.80, 0.75);
        sends(p, 0.45, 0.20);
    })
}

fn voices() -> Vec<ChannelProgram> {
    let voice = |name: &str, cat: &str, f: &dyn Fn(&mut ChannelProgram)| {
        make_sound(name, cat, &[(ENV, 0.16, CUT), (VEL, 0.22, CUT), (WHEEL, 0.30, CUT), (ModSource::Aftertouch, 0.25, ModDest::FilterMorph), (L1, 0.006, ModDest::Pitch)], |p| {
            osc(p, Saw, Some(Sine), 0.6, 8.0, 0.8);
            filt(p, Lp24Resonant, CombMetallic, -0.8, 1400.0, 0.15, 6);
            (p.env1, p.env2) = (env(20.0, 900.0, 0.7, 700.0), env(10.0, 700.0, 0.2, 500.0));
            p.lfo1 = lfo(LfoWave::Sine, 4.6);
            p.fx.slot1 = echo(BPM, 0.625, 0.30, 0.55, 0.5);
            sends(p, 0.42, 0.15);
            f(p);
        })
    };
    vec![
        voice("Theremin Ghost", "Lead", &|p| { osc(p, Sine, Some(Sine), 0.35, 0.0, 0.4); p.synth.osc_b_semi = 12.0; mono(p, 240.0); p.mod_matrix[4].amount = 0.030; p.env1 = env(120.0, 900.0, 0.85, 900.0); p.filter.cutoff_hz = 3200.0; }),
        voice("Torn Speaker", "Lead", &|p| { osc(p, Square, Some(Saw), 0.9, 22.0, 0.5); mono(p, 45.0); p.synth.pulse_width = 0.22; p.filter.frame_b = FormantEe; p.filter.morph = -0.2; p.filter.drive = 0.5; p.fx.slot2 = fx(InsertFxType::Bitcrush, 0.45, 0.62, 0.35, 0.55); }),
        voice("Prepared Piano", "Keys", &|p| { bell(p, 0.30, 1.73); p.filter.morph = 0.1; p.filter.cutoff_hz = 2200.0; p.env1 = env(1.0, 900.0, 0.0, 500.0); }),
        voice("Frozen Choir", "Pad", &|p| { osc(p, Saw, Some(Saw), 0.9, 18.0, 1.0); (p.filter.frame_a, p.filter.frame_b, p.filter.morph) = (FormantOo, FormantEe, -0.3); p.filter.cutoff_hz = 1500.0; p.env1 = env(900.0, 2000.0, 0.85, 3200.0); sends(p, 0.65, 0.1); }),
        voice("Glass Harp", "Bell", &|p| { bell(p, 0.14, 2.0); p.filter.cutoff_hz = 3600.0; p.env1 = env(160.0, 2600.0, 0.4, 2400.0); sends(p, 0.60, 0.25); }),
        voice("Dial Between Stations", "FX/Atmos", &|p| { osc(p, Noise, None, 0.0, 0.0, 0.9); p.mod_matrix[0].source = KEY; p.mod_matrix[0].amount = 0.45; filt(p, Bp12Vocal, CombMetallic, -0.8, 1500.0, 0.70, 6); p.env1 = env(60.0, 900.0, 0.7, 900.0); }),
    ]
}

fn barometer() -> Demo {
    use ModDest::{Env1Decay, Pitch, SynthFmAmount, SynthFmRatio};
    Demo {
        name: NAME, description: "Clocks that disagree: bowed metal, glass insects, a radio between stations and a floor that slides away.",
        style: "Electronic", key: "C", scale: "Hungarian Min", bpm: BPM, quant: PerfQuant::Bar,
        parts: [
            Part { sound: wire(), params: [Cutoff, Morph, Reverb], motion: 0.0, loud: -23.0, seqs: vec![
                held("Low Pressure", Div1_2, &[("C3+G3+D4+Gb4", 5), ("B2+G3+Eb4", 6)]),
                held("Isobars", Div1_2, &[("Ab2+Eb3+B3+D4", 3), ("C3+Gb3+B3+Eb4", 4), ("G2+D3+Ab3+C4", 4)]),
                held("Cluster", Div1_1, &[("Gb3+G3+Ab3", 3), (".", 1), ("B3+C4+D4", 2), (".", 1)]),
                hits("Struck Wire", Div1_8, 50, "X......x...", &["C3+Gb3+D4", "Ab2+G3+B3", "C3+Eb3+B3"]),
                held("Altitude", Div1_2, &[("G4+B4+D5+Gb5", 7), ("Ab4+C5+Eb5", 6)]),
                moves(hits("Needle Falls", Div1_4, 100, "x-x-x-x-x-....", &["C4+Eb4+Gb4"]), 2, Pitch, -0.25, &[0, 0, 32, 32, 64, 64, 96, 96, 127, 127, 0, 0, 0, 0]),
            ] },
            Part { sound: floor(), params: [Cutoff, Drive, Decay], motion: 0.22, loud: -20.0, seqs: vec![
                held("Ground", Div1_1, &[("C2", 3), ("B1", 1), ("C2", 2), ("Ab1", 1)]),
                line("Eleven Steps Down", Div1_16, 80, "C2! . . C2 . Gb2~2 . . C1 . Eb2"),
                moves(line("Trapdoor", Div1_8, 95, "C2!~3 . . . . G1~2 . . C2 . . Ab1~2 ."), 2, Pitch, -1.0, &[0, 0, 64, 0, 0, 0, 127]),
                turn(line("Stumble", Div1_16, 45, "C2! C2?70 . Gb1 . C2 . . B1?60 . C2 C3 . ."), SeqDirection::PingPong),
                moves(line("Bent Motor", Div1_16T, 70, "C2! C2 C2 C2 C2 B1 C2 C2 C2 Eb2 C2 C2 C2"), 2, Pitch, -0.12, &[0, 20, 60, 10, 90, 0, 40]),
                line("Heavy Air", Div1_4, 90, "C1+C2!~2 . . . . Gb1~2 . . ."),
            ] },
            Part { sound: insects(), params: [Cutoff, Fm, Density], motion: 0.20, loud: -25.0, seqs: vec![
                moves(line("Two Wings", Div1_32, 40, "C5! C5 . . . . . G5?60 . . . D5 D5 D5?70 . . . . . . . . ."), 2, SynthFmRatio, 0.35, &[0, 40, 0, 90, 127]),
                moves(turn(line("Swarm Mind", Div1_16, 35, "C5 Eb5?80 G5 B5?60 D5 Gb5?70 Ab5?50 C6?60 . . G5"), SeqDirection::Random), 2, SynthFmRatio, 0.5, &[0, 64, 20, 100, 0, 127, 40]),
                moves(line("Seven Legs", Div1_16, 40, "C5! . G5 Gb5 . D5 B4"), 3, Env1Decay, 0.5, &[0, 0, 0, 90, 0, 0, 40, 0, 127]),
                moves(line("Geiger", Div1_64, 25, "C6 . . . . . C6?50 . . . . . . . . . . C6?70 C6?70 . . . . . . . . . . C6?30 . . . . . . . . . . . C6 C6 C6 . . . . ."), 2, Pitch, 1.0, &[0, 30, 0, 100, 10, 0, 127, 50, 0, 80, 0]),
                moves(turn(line("Ladder to Nowhere", Div1_8T, 60, "C4 D4 Eb4 Gb4 G4 Ab4 B4 C5 D5 Eb5 Gb5"), SeqDirection::PingPong), 3, SynthFmAmount, 0.6, &[0, 30, 60, 90, 120]),
                moves(line("Corrupted File", Div1_32, 60, "C5! C5 C5 C5 G4 G4 . . . . Eb5 Eb5 Eb5 . . . . . . B4 B4 B4 B4 B4 B4 . . . . . ."), 2, Pitch, 0.66, &[0, 16, 32, 48, 64, 80, 96, 112]),
            ] },
            Part { sound: shortwave(), params: [Cutoff, Delay, Density], motion: 0.0, loud: -27.0, seqs: vec![
                line("Static", Div1_4, 80, "C5?70 . . G5?60 . . . D5?50 . . ."),
                line("Numbers Station", Div1_8, 35, "G5! G5 . B5 . . D5 D5 D5 . . . Gb5 . . . . . ."),
                moves(line("Wind Shear", Div1_2, 100, "C4~4 . . . . G4~3 . . ."), 2, ModDest::FilterCutoff, 0.4, &[20, 90, 50, 120, 64]),
                line("Morse from Nobody", Div1_16, 40, "C6 . C6 . C6 . . . C6~3 . . . C6~3 . . . C6 . . . . . . . . . . . ."),
                turn(line("Tuning In", Div1_16T, 50, "C4 Eb4 G4 B4 D5 Gb5 Ab5 C6 . . . . ."), SeqDirection::Reverse),
                line("Lost Carrier", Div1_1, 90, "G5 . . D5 ."),
            ] },
        ],
        kit: |p| {
            p.filter.enabled = true;
            filt(p, Lp12Classic, CombMetallic, -0.55, 9500.0, 0.10, 6);
            p.fx.slot1 = fx(InsertFxType::Bitcrush, 0.35, 0.55, 0.25, 0.75);
            sends(p, 0.20, 0.10);
        },
        // each track has its own length
        drums: on_off([
            beat("Loose Contact", &[(RIM, "x....g....."), (SHAKER, "g..g...")]),
            beat("Five over Seven", &[(KICK, "X...o......"), (RIM, "x..g."), (HAT, "o.g.o.g")]),
            beat("Limping", &[(KICK, "X.....x...x.."), (SNARE, "........X......."), (HAT, "x.o.x2o"), (LOW_TOM, "....o......")]),
            beat("Ratchets", &[(HAT, "2.x.2..x.2x"), (RIM, "..x..2.."), (KICK, "X.........o....")]),
            beat("Machine Room", &[(KICK, "X..x..X...x....."), (SNARE, "....X.......X..g"), (HAT, "xo2xo"), (RIM, "..g..x."), (HIGH_TOM, "......o....")]),
            beat("Rubble", &[(LOW_TOM, "X..o.x....."), (HIGH_TOM, "..x...g..x..."), (CLAP, ".........x....."), (SHAKER, "g.o.g")]),
            beat("Everything Falls", &[(KICK, "X.xX..x.X.."), (SNARE, "...X..2..X..g"), (HAT, "2x2x2"), (LOW_TOM, "..x....x."), (HIGH_TOM, "x....2."), (CYMBAL, "x...............")]),
            beat("Last Bolt", &[(RIM, "x.............."), (LOW_TOM, "......o.........")]),
        ], [0.90, 0.60, 0.45, 0.45, 0.35, 0.65, 0.55, 0.45, 0.60, 0.4, 0.45], 0.06),
        drums_loud: -22.0,
        voices: voices(),
        voices_loud: -22.0,
        reverb: (0.88, 0.35), feedback: 0.58,
        hours: [
            ([None, None, Some(3), Some(0), Some(0)], 4, 0.0),
            ([Some(0), None, None, Some(5), Some(7)], 0, 0.0),
            ([Some(0), Some(0), Some(0), Some(1), Some(0)], 0, 0.0),
            ([Some(1), Some(5), Some(2), None, Some(1)], 2, 0.03),
            ([Some(3), Some(1), Some(1), Some(3), Some(4)], 1, 0.04),
            ([Some(2), Some(3), Some(3), Some(4), Some(2)], 5, 0.05),
            ([Some(4), Some(4), Some(5), Some(2), Some(6)], 1, 0.10),
            ([Some(5), None, Some(4), Some(5), None], 3, -0.05),
        ],
        ceiling: -15.0,
    }
}

/// What the common part doesn't write: the names of the stages, and the category of the file.
fn finish(app_dir: &Path) {
    let path = app_dir.join("performances").join(format!("{NAME}.json"));
    let mut file: PerformanceFile = serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("a performance");
    let perf = file.multi.performance.as_mut().unwrap();
    perf.info.category = "Experimental".into();
    perf.stages.iter_mut().flatten().zip(STAGES).for_each(|(s, n)| s.name = n.into());
    std::fs::write(&path, serde_json::to_string(&file).unwrap()).expect("write");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let app_dir = Path::new(args.first().expect("app folder"));
    make_all(app_dir, args.get(1).map(Path::new), &[barometer]);
    finish(app_dir);
}
