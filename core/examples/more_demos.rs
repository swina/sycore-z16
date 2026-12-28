//! Twelve more demo performances: four Berlin School, four drum & bass, two EDM, two ambient.
//!   cargo run --release --example more_demos -- <app folder> [folder for the WAV files]
//! `--pack <app folder>` puts every demo saved there in `packs/Demo_Performances.zip`; `--templates <app folder>`
//! makes `packs/Templates.zip` from some of them.
//! The notes are written in C and moved to the key of each demo. Original notes, oscillators and the
//! synthesized kit only; bass and lines use few notes that fit every chord.

mod common;

use common::*;
use std::path::Path;
use z16_core::drum_machine::DmPattern;
use z16_core::modulation_matrix::{LfoWave, ModDest, ModSource};
use z16_core::perf_controls::PerfParam::{Cutoff, Delay, Density, Drive, Morph, Release, Resonance, Reverb};
use z16_core::performance::{PerfQuant, PerfSeq};
use z16_core::sequencer::{SeqDirection, SeqRate::*};
use z16_core::voice_engine::SynthWaveform::{Saw, Sine, Square};
use z16_core::voice_engine::{ChannelProgram, InsertFxType, SlideMode, VoiceMode};
use z16_core::zplane_filter::FilterModel::*;

const ENV: ModSource = ModSource::Env2;
const VEL: ModSource = ModSource::Velocity;
const WHEEL: ModSource = ModSource::ModWheel;
const L1: ModSource = ModSource::Lfo1;
const L2: ModSource = ModSource::Lfo2;
const CUT: ModDest = ModDest::FilterCutoff;

type Seqs = Vec<PerfSeq>;

fn make_sound(name: &str, category: &str, cords: &[(ModSource, f32, ModDest)], f: impl FnOnce(&mut ChannelProgram)) -> ChannelProgram {
    let mut p = sound(name, category, cords);
    f(&mut p);
    p
}

fn mono(p: &mut ChannelProgram, slide: f32) {
    (p.synth.voice_mode, p.synth.slide_ms, p.synth.slide_mode) = (VoiceMode::Mono, slide, SlideMode::Legato);
}

fn random(s: PerfSeq) -> PerfSeq {
    with(s, |q| q.direction = SeqDirection::Random)
}

/// What makes a demo different from the others of its style.
struct Song {
    name: &'static str,
    description: &'static str,
    bpm: f32,
    /// Semitones from C, and the name of the key
    key: (i32, &'static str),
    scale: &'static str,
    /// Chords, bass, line, extra
    seqs: [Seqs; 4],
    /// Names of the four sounds, then of the six voices
    sounds: [&'static str; 4],
    voices: [&'static str; 6],
    /// Changes the four sounds of the style
    tweak: fn(&mut [ChannelProgram; 4]),
    hours: [Hour; 8],
}

fn moved(mut seqs: Seqs, by: i32) -> Seqs {
    for n in seqs.iter_mut().flat_map(|q| &mut q.sequence.steps).flat_map(|s| &mut s.notes) {
        *n = (*n as i32 + by).clamp(12, 115) as u8;
    }
    seqs
}

/// The six voices of the played part: `f` gives the style, then each its own character.
fn six(names: [&'static str; 6], f: impl Fn(&mut ChannelProgram)) -> Vec<ChannelProgram> {
    let base = |name: &str, category: &str| make_sound(name, category, &[(ENV, 0.20, CUT), (VEL, 0.20, CUT), (WHEEL, 0.30, CUT), (ModSource::Aftertouch, 0.20, CUT)], &f);
    let [lead, keys, pluck, pad, reed, chime] = names;
    let mut v = vec![base(lead, "Lead"), base(keys, "Keys"), base(pluck, "Synth"), base(pad, "Pad"), base(reed, "Lead"), base(chime, "Bell")];
    mono(&mut v[0], 90.0);
    bell(&mut v[1], 0.20, 2.0);
    (v[1].env1, v[1].filter.cutoff_hz) = (env(3.0, 1700.0, 0.06, 450.0), 2000.0);
    v[2].env1 = env(1.0, 320.0, 0.0, 280.0);
    osc(&mut v[3], Saw, Some(Saw), 0.9, 15.0, 1.0);
    v[3].env1 = env(320.0, 1200.0, 0.85, 1500.0);
    osc(&mut v[4], Square, Some(Sine), 0.7, 6.0, 0.6);
    v[4].synth.pulse_width = 0.3;
    mono(&mut v[4], 70.0);
    bell(&mut v[5], 0.34, 3.5);
    (v[5].env1, v[5].filter.cutoff_hz) = (env(2.0, 1500.0, 0.0, 1500.0), 3800.0);
    // keys, pluck and bell with the name of a sound of `common/sounds.rs` are that one
    for p in &mut v {
        if let Some(own) = sounds::find(&p.name) {
            *p = own;
        }
    }
    v
}

fn build(song: Song, style: &'static str, sounds: [ChannelProgram; 4], params: [[z16_core::perf_controls::PerfParam; 3]; 4], motion: [f32; 4], loud: [f32; 4]) -> Demo {
    let Song { name, description, bpm, key, scale, seqs, sounds: names, voices, tweak, hours } = song;
    let mut sounds = sounds;
    tweak(&mut sounds);
    let mut parts = sounds.into_iter().zip(seqs).zip(names).enumerate().map(|(i, ((mut sound, seqs), n))| {
        sound.name = n.into();
        Part { sound, seqs: moved(seqs, key.0), params: params[i], motion: motion[i], loud: loud[i] }
    });
    let parts = std::array::from_fn(|_| parts.next().unwrap());
    Demo {
        name, description, style, key: key.1, scale, bpm, quant: PerfQuant::Bar, parts, hours,
        kit: |p| sends(p, 0.12, 0.0),
        drums: Default::default(),
        drums_loud: -18.0,
        voices: six(voices, |p| {
            osc(p, Saw, Some(Square), 0.6, 8.0, 0.7);
            filt(p, Ladder, FormantOo, -1.0, 1500.0, 0.20, 12);
            (p.env1, p.env2) = (env(12.0, 800.0, 0.75, 380.0), env(16.0, 700.0, 0.35, 340.0));
            p.fx.slot1 = echo(bpm, if bpm > 140.0 { 1.5 } else { 0.75 }, 0.28, 0.45, 0.55);
            sends(p, 0.36, 0.08);
        }),
        voices_loud: -17.5,
        reverb: (0.82, 0.45), feedback: 0.42, ceiling: -14.0,
    }
}

// ==================== BERLIN SCHOOL ====================

/// Sixteen steps, a filter that opens in minutes and an echo that fills the holes.
fn berlin(song: Song, drums: [DmPattern; 8], swing: f32) -> Demo {
    let bpm = song.bpm;
    let sounds = [
        make_sound("", "Pad", &[(ENV, 0.20, CUT), (L2, 0.16, CUT), (L2, 0.30, ModDest::FilterMorph), (WHEEL, 0.35, CUT)], |p| {
            osc(p, Saw, Some(Square), 0.6, 14.0, 1.0);
            (p.synth.analog_drift, p.synth.noise_level) = (0.4, 0.03);
            filt(p, Lp24Resonant, FormantAh, -0.75, 850.0, 0.10, 6);
            (p.env1, p.env2) = (env(700.0, 1600.0, 0.82, 1900.0), env(1300.0, 2600.0, 0.5, 1900.0));
            p.lfo2 = lfo(LfoWave::Sine, 0.06);
            p.fx.slot1 = fx(InsertFxType::Phaser, 0.45, 0.05, 0.65, 0.45);
            sends(p, 0.48, 0.10);
        }),
        make_sound("", "Bass", &[(ENV, 0.40, CUT), (VEL, 0.14, CUT), (L2, 0.10, CUT), (WHEEL, 0.30, CUT)], |p| {
            osc(p, Saw, Some(Saw), 0.7, 6.0, 0.25);
            p.synth.sub_level = 0.45;
            filt(p, Ladder, Lp24Resonant, -1.0, 210.0, 0.38, 12);
            p.filter.drive = 0.18;
            (p.env1, p.env2) = (env(2.0, 260.0, 0.50, 90.0), env(1.0, 190.0, 0.10, 120.0));
            p.lfo2 = lfo(LfoWave::Sine, 0.035);
            p.fx.comp_amount = 0.30;
            sends(p, 0.06, 0.0);
        }),
        make_sound("", "Arp/Seq", &[(ENV, 0.34, CUT), (L2, 0.18, CUT), (L1, 0.40, ModDest::SynthPulseWidth), (VEL, 0.16, CUT), (WHEEL, 0.30, CUT)], |p| {
            osc(p, Square, Some(Saw), 0.6, 9.0, 0.8);
            p.synth.pulse_width = 0.38;
            filt(p, Ladder, PhaserNotch, -1.0, 1000.0, 0.36, 12);
            (p.env1, p.env2) = (env(2.0, 260.0, 0.28, 190.0), env(1.0, 210.0, 0.08, 160.0));
            (p.lfo1, p.lfo2) = (lfo(LfoWave::Triangle, 0.29), lfo(LfoWave::Sine, 0.043));
            p.fx.slot1 = echo(bpm, 0.75, 0.36, 0.52, 0.55);
            sends(p, 0.30, 0.0);
        }),
        make_sound("", "Arp/Seq", &[(ENV, 0.26, CUT), (VEL, 0.20, CUT), (L2, 0.50, ModDest::Pan)], |p| {
            bell(p, 0.26, 2.0);
            filt(p, Lp12Classic, PeakTilt, -1.0, 2300.0, 0.10, 6);
            (p.env1, p.env2) = (env(2.0, 420.0, 0.05, 420.0), env(1.0, 260.0, 0.0, 240.0));
            p.lfo2 = lfo(LfoWave::Triangle, 0.12);
            p.fx.slot1 = echo(bpm, 0.5, 0.36, 0.55, 0.60);
            sends(p, 0.42, 0.0);
        }),
    ];
    let d = build(song, "Berlin School", sounds, [[Cutoff, Morph, Reverb], [Cutoff, Resonance, Density], [Cutoff, Resonance, Density], [Cutoff, Reverb, Density]], [0.0, 0.16, 0.14, 0.0], [-20.5, -18.5, -23.0, -26.5]);
    Demo {
        kit: |p| { sends(p, 0.16, 0.0); p.fx.comp_amount = 0.35; },
        drums: on_off(drums, [0.86, 0.60, 0.48, 0.44, 0.38, 0.56, 0.52, 0.42, 0.46, 0.36, 0.40], swing),
        drums_loud: -19.0, reverb: (0.86, 0.42), ceiling: -14.5, ..d
    }
}

fn radio_telescope() -> Demo {
    berlin(Song {
        name: "Radio Telescope", description: "Listening to the dark: long climbs over a patient pulse, signals that come back changed.",
        bpm: 100.0, key: (2, "D"), scale: "Minor",
        sounds: ["Dish Array", "Patient Motor", "Hydrogen Line", "Answering Star"],
        voices: ["Deep Space Lead", "Ballad Eighty-Seven", "Coin Slot", "Milky Strings", "Night Shift Reed", "Digital Frost"],
        tweak: |s| { s[2].filter.cutoff_hz = 850.0; s[0].filter.cutoff_hz = 760.0; },
        seqs: [
            vec![
                held("Zenith", Div1_4, &[("Eb3+G3+Bb3+D4", 8), ("C3+G3+Bb3+Eb4", 8)]),
                held("Azimuth", Div1_2, &[("Ab2+Eb3+G3+C4", 4), ("Bb2+F3+C4+D4", 4), ("C3+G3+Bb3+Eb4", 8)]),
                held("Declination", Div1_1, &[("C3+Eb3+G3+D4", 2), ("F3+Ab3+C4+G4", 2), ("Ab2+Eb3+G3+C4", 2), ("G2+D3+Bb3+C4", 2)]),
                held("Right Ascension", Div1_4, &[("G3+C4+Eb4", 6), ("F3+Bb3+D4", 6), ("Eb3+Ab3+C4", 4)]),
                held("Open Sky", Div1_1, &[("C3+G3+D4+G4", 6), (".", 1)]),
                held("Two Dishes", Div1_2, &[("Eb3+Bb3+D4+F4", 5), ("C3+Bb3+Eb4+G4", 5)]),
            ],
            vec![
                line("Patient Pulse", Div1_16, 50, "C2! C2 G2 C2 C3 C2 Bb2 C2  C2! C2 G2 C2 Eb3 C2 F2 G2"),
                line("Slow Slew", Div1_8, 65, "C2! . C2 G2 . C2 Bb1 ."),
                line("Declining", Div1_16, 48, "C3! Bb2 G2 C2 Bb2 G2 F2 C2 G2 F2 Eb2 C2 F2 Eb2 Bb1 C2"),
                line("Ten Metre Band", Div1_16, 48, "C2! C3 G2 C2 Bb2 C2 Eb3 C2 G2 F2"),
                held("Carrier Wave", Div1_1, &[("C2", 6), ("Bb1", 2)]),
                line("Gearbox", Div1_16, 44, "C2! . C2 C3 . C2 G2 .  C2! . Bb1 Bb2 . C2 Eb2 ."),
            ],
            vec![
                line("First Contact", Div1_16, 42, "C4! G4 Eb4 G4 Bb4 G4 D5 G4  C4! G4 F4 G4 C5 Bb4 G4 F4"),
                line("Long Ladder", Div1_16, 42, "C4! D4 Eb4 G4 D4 Eb4 G4 Bb4 Eb4 G4 Bb4 C5 G4 Bb4 C5 D5 Bb4! C5 D5 Eb5 C5 D5 Eb5 G5 Eb5 D5 C5 Bb4 D5 C5 Bb4 G4"),
                line("Eleven", Div1_16, 42, "G4! C5 Bb4 G4 Eb5 D5 G4 C5 Bb4 F4 G4"),
                line("Half Asleep", Div1_8, 50, "C4! G4 Bb4 Eb5 D5 Bb4 G4 F4"),
                line("Bright Noise", Div1_16, 36, "C5! . G4 C5 . Eb5 . G4 Bb4 . D5 G4 . F5 Eb5 ."),
                random(line("Drift Scan", Div1_16, 42, "C4 Eb4 G4?80 Bb4 C5 D5?70 G4 F4")),
            ],
            vec![
                line("Pulsar", Div1_8D, 40, "G5! . C5 . Bb5 . . D5 . ."),
                line("Echo of an Echo", Div1_4, 60, "Eb5 . . D5 . . . G5 . . ."),
                line("Beacon", Div1_16, 30, "C6! . . . . . C6?60 . . . . . . . . . G5?70 . . ."),
                line("Meteor Shower", Div1_16T, 30, "Eb6?50 D6?50 C6?50 Bb5?50 G5?50 F5?50 . . . . . . . . . . . . . . . . . ."),
                line("Counting", Div1_8, 40, "C5 . D5 . Eb5 . G5 . . . . . . . . ."),
                line("Far Voice", Div1_2, 80, "G5 . . Eb5 . . D5 . ."),
            ],
        ],
        hours: [
            ([Some(4), None, None, Some(5), None], 3, -0.06), ([Some(4), Some(4), None, Some(0), None], 0, -0.02),
            ([Some(0), Some(1), Some(3), None, Some(6)], 0, 0.0), ([Some(0), Some(0), Some(0), None, Some(0)], 0, 0.03),
            ([Some(1), Some(0), Some(1), Some(2), Some(1)], 4, 0.06), ([Some(2), Some(2), Some(2), Some(3), Some(2)], 2, 0.10),
            ([Some(3), Some(5), Some(4), Some(4), Some(7)], 0, 0.12), ([Some(5), Some(4), Some(5), Some(1), None], 1, -0.03),
        ],
    }, [
        beat("Slow Turn", &[(KICK, "X.......x......."), (HAT, "....o.......o..."), (SHAKER, "g.g.g.g.g.g.g.g.")]),
        beat("Tracking", &[(KICK, "X...x...x...x..."), (HAT, "..o...o...o...o."), (RIM, "......o......o..")]),
        beat("Lock", &[(KICK, "X...x...x...x..."), (SNARE, "....x.......x..."), (HAT, "o.oxo.oxo.oxo.ox")]),
        beat("Tom Field", &[(LOW_TOM, "X..o..x...o.x..."), (HIGH_TOM, "....o....x....o."), (SHAKER, "o.o.o.o.o.o.o.o.")]),
        beat("Relay", &[(RIM, "x..o..x..o..x.o."), (HAT, "..o...o...o...o.")]),
        beat("Half Moon", &[(KICK, "X.........x....."), (SNARE, "........x......."), (HAT, "o.o.o.o.o.o.o.o.")]),
        beat("Only a Tick", &[(HAT, "o...o...o...o..."), (KICK, "X...............")]),
        beat("Full Dish", &[(KICK, "X...x...x..xx..."), (SNARE, "....X.......X.g."), (HAT, "xoxoxoxoxoxoxoxo"), (OPEN, "..o...o...o...o."), (CYMBAL, "x...............")]),
    ], 0.0)
}

fn autumn_motorway() -> Demo {
    berlin(Song {
        name: "Autumn Motorway", description: "A straight road at dusk: driving octaves, a hopeful tune in the mirror, rain now and then.",
        bpm: 124.0, key: (-3, "A"), scale: "Minor",
        sounds: ["Dusk Horizon", "Diesel Octaves", "Dashboard Lights", "Rain on the Roof"],
        voices: ["Overtaking Lead", "Suitcase Tines", "Nylon Evening", "Evening Strings", "Tunnel Reed", "Cathedral Toll"],
        tweak: |s| { s[1].filter.cutoff_hz = 260.0; s[1].filter.drive = 0.28; s[0].env1 = env(300.0, 1200.0, 0.8, 1200.0); s[2].filter.cutoff_hz = 1300.0; },
        seqs: [
            vec![
                held("Horizon", Div1_1, &[("C3+G3+Eb4+G4", 2), ("Ab2+Eb3+C4+G4", 2), ("Bb2+F3+D4+F4", 2), ("C3+G3+Eb4+Bb4", 2)]),
                held("Long Bend", Div1_1, &[("Eb3+Bb3+D4+G4", 1), ("F3+C4+Eb4+Ab4", 1), ("G3+Bb3+D4+F4", 1), ("C3+G3+C4+Eb4", 1)]),
                hits("Lane Markings", Div1_16, 50, "x...x...x...x...", &["C3+Eb3+G3", "Ab2+C3+Eb3", "Eb3+G3+Bb3", "Bb2+D3+F3"]),
                held("Bridge", Div1_2, &[("F3+Ab3+C4+Eb4", 3), ("G3+Bb3+C4+F4", 3), ("Ab3+C4+Eb4+G4", 2)]),
                hits("Overpass", Div1_16, 70, "X--.x--.x--.x.x.", &["C4+Eb4+G4", "Bb3+D4+G4"]),
                held("Fog Bank", Div1_1, &[("C3+D3+G3", 5), (".", 1)]),
            ],
            vec![
                line("Fifth Gear", Div1_16, 45, "C2! C3 C2 C3 C2 C3 C2 C3  C2! C3 C2 C3 Bb1 Bb2 G1 G2"),
                line("Cruise Control", Div1_16, 48, "C2! C2 C3 C2 C2 C2 C3 G2  C2! C2 C3 C2 Eb2 F2 G2 Bb2"),
                line("Rumble Strip", Div1_16, 40, "C2! . C2 C2 . C2 C2 .  C2 C2 . C2 Bb1 . Bb1 G1"),
                line("Downhill", Div1_8, 60, "C2! G2 C3 G2 Bb2 G2 F2 Eb2"),
                line("Gear Change", Div1_16, 44, "C2! C3 G2 C3 Eb2 Eb3 Bb2 Eb3 F2 F3 C3 F3 G2 G3 F2 F3"),
                held("Coasting", Div1_1, &[("C2", 3), ("G1", 1)]),
            ],
            vec![
                line("Dashboard", Div1_16, 42, "C4! Eb4 G4 C5 Eb5 C5 G4 Eb4  C4! F4 G4 C5 D5 C5 G4 F4"),
                line("Passing Lights", Div1_16, 40, "G4! . C5 . Eb5 . D5 C5 . G4 . Bb4 C5 . G4 ."),
                line("The Tune", Div1_8, 75, "G4! . Eb5 D5 . C5 . Bb4  C5! . . G4 . F4 G4 .  Eb5! . D5 C5 . Bb4 . G4  F4 . G4 . C5 . . ."),
                line("Wipers", Div1_16, 40, "C5! G4 C5 G4 D5 G4 Eb5 G4"),
                line("Milestones", Div1_16, 42, "C4! G4 C5 D5 Eb5 G5 F5"),
                random(line("Reflections", Div1_16, 40, "C5 G4 Eb5?80 Bb4 D5?70 F4 G5?50 C4")),
            ],
            vec![
                line("Rain", Div1_16, 30, "G5?70 . Eb5?50 . . C6?50 . . D5?60 . . G5?50 . . Bb5?40 ."),
                line("Road Signs", Div1_4, 60, "C6 . . G5 . . Bb5 ."),
                line("Kilometre", Div1_16, 35, "C5! . . C5 . . C5 . . . . . . . . ."),
                line("Radio", Div1_8, 55, "Eb5 F5 G5 . . . . . Bb5 G5 F5 . . . . ."),
                line("Exit", Div1_8T, 40, "G5 Eb5 C5 F5 D5 Bb4 . . . . . ."),
                line("Last Light", Div1_2, 80, "G5 . Bb5 . . . D5 ."),
            ],
        ],
        hours: [
            ([Some(5), None, None, Some(0), None], 3, -0.05), ([Some(0), Some(5), Some(3), None, Some(0)], 1, 0.0),
            ([Some(0), Some(0), Some(0), None, Some(1)], 0, 0.02), ([Some(1), Some(1), Some(2), Some(1), Some(2)], 1, 0.05),
            ([Some(3), Some(3), Some(1), Some(4), Some(4)], 4, 0.03), ([Some(2), Some(4), Some(4), Some(3), Some(5)], 0, 0.09),
            ([Some(4), Some(2), Some(0), Some(2), Some(7)], 2, 0.12), ([Some(0), Some(5), Some(5), Some(5), Some(6)], 3, 0.0),
        ],
    }, [
        beat("Pulling Out", &[(KICK, "X...x...x...x...")]),
        beat("Steady", &[(KICK, "X...x...x...x..."), (SNARE, "....x.......x..."), (HAT, "..x...x...x...x.")]),
        beat("Fast Lane", &[(KICK, "X...x...x...x..o"), (SNARE, "....X.......X..."), (HAT, "xoxoxoxoxoxoxoxo")]),
        beat("Tyres", &[(HAT, "xoo.xoo.xoo.xoo."), (KICK, "X.....x.x.....x."), (RIM, "....o.......o...")]),
        beat("Under the Bridge", &[(LOW_TOM, "X..x..x..x..x.x."), (HAT, "o.o.o.o.o.o.o.o.")]),
        beat("Night Traffic", &[(KICK, "X...x...x...x..."), (CLAP, "....x.......x..."), (HAT, "o.oxo.oxo.oxo.ox"), (SHAKER, "x.x.x.x.x.x.x.x.")]),
        beat("Hazard Lights", &[(RIM, "x...o...x...o..."), (SHAKER, "o.g.o.g.o.g.o.g.")]),
        beat("Open Road", &[(KICK, "X...x...x...x.x."), (SNARE, "....X..g....X.g2"), (HAT, "xoxoxoxoxoxoxoxo"), (OPEN, "..x...x...x...x."), (CYMBAL, "X...............")]),
    ], 0.0)
}

fn crystal_observatory() -> Demo {
    berlin(Song {
        name: "Crystal Observatory", description: "Everything turns in threes: glass sequences, a slow choir, light bent by a prism.",
        bpm: 92.0, key: (6, "F#"), scale: "Dorian",
        sounds: ["Prism Choir", "Lens Grinder", "Refraction", "Ice Dial"],
        voices: ["Spectrum Lead", "Toy Box", "Thumb Kalimba", "White Choir", "Copper Reed", "Rim of the Glass"],
        tweak: |s| {
            bell(&mut s[2], 0.30, 1.0 + 1.0);
            (s[2].filter.frame_a, s[2].filter.cutoff_hz) = (Lp12Classic, 1700.0);
            (s[0].filter.morph, s[0].env1) = (-0.35, env(1100.0, 2000.0, 0.85, 2400.0));
            bell(&mut s[3], 0.36, 3.5);
        },
        seqs: [
            vec![
                held("Prism", Div1_1, &[("C3+G3+Bb3+Eb4", 2), ("F3+A3+C4+Eb4", 2)]),
                held("Aperture", Div1_1, &[("Eb3+G3+Bb3+D4", 2), ("F3+A3+C4+G4", 2), ("C3+G3+D4+Eb4", 4)]),
                held("Focal Plane", Div1_2, &[("G3+Bb3+D4+F4", 3), ("F3+A3+C4+Eb4", 3), ("Eb3+G3+Bb3+C4", 3)]),
                held("Dome", Div1_1, &[("C3+Eb3+G3+Bb3", 5), (".", 1)]),
                held("Morning Star", Div1_1, &[("Bb3+D4+F4+A4", 2), ("C4+Eb4+G4", 2), ("A3+C4+F4+G4", 2)]),
                held("Dust", Div1_1, &[("C3+G3", 4), ("Bb2+F3", 4)]),
            ],
            vec![
                line("Threes", Div1_8T, 55, "C2! C2 G2 C2 Bb2 G2 C2! C2 G2 C2 Eb2 F2"),
                line("Slow Lathe", Div1_4T, 70, "C2! . G2 C2 . Bb1"),
                line("Polishing", Div1_16T, 48, "C2! . C3 C2 . G2 C2 . Bb2 G2 . F2"),
                line("Nine", Div1_8T, 55, "C2! G2 C3 Bb2 G2 F2 G2 Eb2 Bb1"),
                held("Mount", Div1_1, &[("C2", 4), ("F1", 2), ("Bb1", 2)]),
                line("Balance Wheel", Div1_8T, 60, "C2! . . C3 . . G2 . . Bb2 . G2"),
            ],
            vec![
                line("Facets", Div1_8T, 45, "C5! Eb5 G5 Bb4 D5 F5 G4 C5 Eb5 F4 A4 C5"),
                line("Triplet Rain", Div1_16T, 40, "C5! G4 Eb5 G4 D5 G4 F5 G4 Eb5 G4 D5 G4"),
                line("Slow Prism", Div1_4T, 60, "C5! G4 D5 Eb5 Bb4 F4"),
                line("Seven Mirrors", Div1_8T, 45, "C5! D5 G5 F5 Eb5 Bb4 G4"),
                line("Sparkle", Div1_16T, 34, "G5! . D5 . . C5 G4 . . F5 . Eb5"),
                random(line("Caustics", Div1_8T, 45, "C5 Eb5 G5?80 A4 D5?80 F5?60")),
            ],
            vec![
                line("Dial", Div1_4, 55, "C6 . . G5 . . D6 . ."),
                line("Ice", Div1_8T, 35, "G5?70 . . D6?50 . . Bb5?60 . . . . . F5?60 . . . . ."),
                line("Orrery", Div1_2, 70, "C6 . G5 F5 . Bb5"),
                line("Splinters", Div1_16T, 28, "C6?40 D6?40 G6?40 . . . . . . Eb6?40 C6?40 . . . . . . . . . . . . ."),
                line("Compass", Div1_4T, 50, "C5 . G5 . D5 . F5 . . . . ."),
                line("Last Reading", Div1_1, 90, "G5 . D6 ."),
            ],
        ],
        hours: [
            ([Some(5), None, None, Some(5), None], 5, -0.04), ([Some(3), None, Some(2), Some(0), None], 1, 0.0),
            ([Some(0), Some(4), Some(2), Some(0), Some(6)], 0, 0.0), ([Some(0), Some(0), Some(0), None, Some(0)], 0, 0.03),
            ([Some(1), Some(1), Some(1), Some(2), Some(1)], 4, 0.05), ([Some(2), Some(3), Some(3), Some(1), Some(2)], 2, 0.08),
            ([Some(4), Some(5), Some(4), Some(3), Some(7)], 0, 0.10), ([Some(3), Some(4), Some(5), Some(4), None], 3, -0.02),
        ],
    }, [
        beat("Three Lights", &[(KICK, "X.....x....."), (HAT, "..o..o..o..o")]),
        beat("Waltz of Lenses", &[(KICK, "X.....x....."), (RIM, "...x.....x.."), (HAT, "o.oo.oo.oo.o")]),
        beat("Turning", &[(KICK, "X.....x..x.."), (SNARE, "......X....."), (HAT, "xooxooxooxoo")]),
        beat("Glass Toms", &[(LOW_TOM, "X..o..x....."), (HIGH_TOM, "...o....x..o"), (SHAKER, "o.oo.oo.oo.o")]),
        beat("Twelve", &[(SHAKER, "xogxogxogxog"), (RIM, "....o....o..")]),
        beat("Six Against", &[(KICK, "X..x..X..x.."), (CLAP, "......x....."), (HAT, "o.o.o.o.o.o.")]),
        beat("Dust", &[(SHAKER, "g..g..g..g..")]),
        beat("Full Spectrum", &[(KICK, "X..o..x..x.."), (SNARE, "......X...g."), (HAT, "xooxooxooxoo"), (OPEN, "..x..x..x..x"), (CYMBAL, "x...........")]),
    ], 0.0)
}

fn phase_garden() -> Demo {
    berlin(Song {
        name: "Phase Garden", description: "Loops of 5, 7, 9 and 11 steps that grow into each other: the bar is only a suggestion.",
        bpm: 116.0, key: (4, "E"), scale: "Minor",
        sounds: ["Green Light", "Root System", "Climbing Vine", "Seed Rattle"],
        voices: ["Tendril Lead", "Attic Upright", "Silk Koto", "Moss Strings", "Bamboo Reed", "Carillon Square"],
        tweak: |s| {
            osc(&mut s[2], Saw, Some(Sine), 0.8, 7.0, 0.8);
            s[2].filter.cutoff_hz = 900.0;
            s[1].env1 = env(2.0, 200.0, 0.35, 80.0);
            s[3].env1 = env(1.0, 180.0, 0.0, 200.0);
        },
        seqs: [
            vec![
                held("Soil", Div1_1, &[("C3+G3+Bb3+D4", 3), ("Ab2+Eb3+G3+C4", 3), ("Bb2+F3+G3+D4", 3)]),
                held("Greenhouse", Div1_4, &[("Eb3+G3+C4+D4", 7), ("F3+Bb3+C4+Eb4", 9)]),
                hits("Leaves", Div1_16, 45, "x..x..x..x.", &["G3+C4+D4", "G3+Bb3+Eb4"]),
                held("Shade", Div1_1, &[("C3+Eb3+G3", 3), (".", 2)]),
                held("Photosynthesis", Div1_2, &[("Ab3+C4+Eb4+G4", 5), ("Bb3+D4+F4+G4", 5), ("C4+Eb4+G4", 3)]),
                held("Roots", Div1_1, &[("C3+G3+D4", 7)]),
            ],
            vec![
                line("Five", Div1_16, 48, "C2! C3 G2 Bb2 G2"),
                line("Seven", Div1_16, 48, "C2! C2 G2 C3 C2 Eb3 Bb2"),
                line("Nine", Div1_16, 46, "C2! G2 C2 C3 G2 Bb2 C2 F2 G2"),
                line("Eleven", Div1_16, 46, "C2! C2 C3 C2 G2 C2 Bb2 C2 F2 Eb2 C2"),
                line("Sixteen After All", Div1_16, 46, "C2! C2 C3 C2 G2 C2 Bb2 G2 C2! C2 C3 Eb3 F2 G2 Bb2 G2"),
                line("Slow Thirteen", Div1_8, 60, "C2! . G2 . C2 . Bb1 . C2 G1 . Bb1 ."),
            ],
            vec![
                line("Vine", Div1_16, 42, "C4! Eb4 G4 D5 C5"),
                line("Vine and a Half", Div1_16, 42, "G4! C5 D5 G4 Eb5 C5 Bb4"),
                line("Bramble", Div1_16, 40, "C4! G4 Eb4 Bb4 G4 D5 Bb4 F5 D5"),
                line("Ivy", Div1_16, 40, "C5! . G4 Bb4 . Eb5 D5 . G4 F4 ."),
                line("Trellis", Div1_16, 42, "C4! D4 G4 C5 Bb4 G4 F4 D4 Eb4 G4 Bb4 D5 C5"),
                random(line("Wild Corner", Div1_16, 40, "C4 G4 D5?80 Eb5?80 Bb4 F4 C5?60")),
            ],
            vec![
                line("Seeds", Div1_16, 25, "G5 . . C6 . . . D6?70 . ."),
                line("Crickets", Div1_16, 22, "C6?60 C6?60 . . . G5?60 . . . . . . ."),
                line("Water", Div1_16, 28, "Eb6?60 . D6?50 . . C6?50 . . . G5?60 . . . . . . ."),
                line("Gate", Div1_8, 40, "C5! . . G5 . . . . . . ."),
                line("Pollen", Div1_16T, 25, "G5?50 C6?50 . D6?50 . . F6?40 . . . . . ."),
                line("Dusk", Div1_4, 60, "Bb5 . . . D5 . . G5 . . . . ."),
            ],
        ],
        hours: [
            ([Some(5), None, None, Some(5), None], 3, -0.05), ([Some(3), None, Some(0), Some(0), Some(6)], 1, 0.0),
            ([Some(0), Some(0), Some(0), None, Some(0)], 0, 0.02), ([Some(0), Some(1), Some(1), Some(0), Some(1)], 0, 0.05),
            ([Some(1), Some(2), Some(2), Some(1), Some(3)], 2, 0.07), ([Some(2), Some(3), Some(3), Some(4), Some(4)], 4, 0.10),
            ([Some(4), Some(4), Some(4), Some(2), Some(7)], 0, 0.12), ([Some(3), Some(5), Some(5), Some(3), None], 5, -0.02),
        ],
    }, [
        beat("Germ", &[(KICK, "X...x...x...x..."), (RIM, "o..o.")]),
        beat("Odd Rows", &[(KICK, "X...x...x...x..."), (HAT, "x.o.x.o"), (RIM, "..o..")]),
        beat("Hedge", &[(KICK, "X...x...x...x..."), (SNARE, "....x.......x..."), (HAT, "xoxxoxo"), (SHAKER, "o.o.o")]),
        beat("Woodpecker", &[(RIM, "x..x..x.x.."), (LOW_TOM, "X......"), (SHAKER, "o.g.o.g.o.g.o.g.")]),
        beat("Beehive", &[(HAT, "xo.xo.xo.xo"), (KICK, "X.....x.."), (HIGH_TOM, "....o........")]),
        beat("Path", &[(KICK, "X...x...x...x..."), (CLAP, "....x.......x..."), (HAT, "..x...x...x...x.")]),
        beat("Rain Barrel", &[(LOW_TOM, "x....o..o...."), (SHAKER, "g.g.g")]),
        beat("Full Bloom", &[(KICK, "X...x...x...x.x."), (SNARE, "....X.......X.g."), (HAT, "xoxxoxo"), (OPEN, "..x...x...x...x."), (RIM, "x..x.x.x..x"), (CYMBAL, "x...............")]),
    ], 0.0)
}

// ==================== DRUM & BASS ====================

fn dnb(song: Song, drums: [DmPattern; 8], loud_bass: f32) -> Demo {
    let bpm = song.bpm;
    let sounds = [
        make_sound("", "Pad", &[(ENV, 0.20, CUT), (L2, 0.16, CUT), (WHEEL, 0.35, CUT)], |p| {
            osc(p, Saw, Some(Saw), 0.9, 16.0, 1.0);
            filt(p, Lp24Resonant, PhaserNotch, -0.7, 1100.0, 0.08, 6);
            (p.env1, p.env2) = (env(90.0, 1500.0, 0.75, 1000.0), env(220.0, 1500.0, 0.4, 900.0));
            p.lfo2 = lfo(LfoWave::Sine, 0.08);
            p.fx.slot1 = fx(InsertFxType::Chorus, 0.40, 0.20, 0.55, 0.60);
            sends(p, 0.42, 0.08);
        }),
        make_sound("", "Bass", &[(ENV, 0.20, CUT), (L1, 0.18, CUT), (VEL, 0.10, CUT), (WHEEL, 0.35, CUT)], |p| {
            osc(p, Saw, Some(Saw), 1.0, 22.0, 0.25);
            p.synth.sub_level = 0.60;
            filt(p, Ladder, PhaserNotch, -0.85, 280.0, 0.20, 12);
            p.filter.drive = 0.35;
            (p.env1, p.env2) = (env(3.0, 420.0, 0.85, 90.0), env(4.0, 260.0, 0.25, 120.0));
            p.lfo1 = lfo(LfoWave::Sine, 1.4);
            p.fx.slot1 = fx(InsertFxType::Drive, 0.35, 0.30, 0.45, 0.50);
            p.fx.comp_amount = 0.40;
            mono(p, 55.0);
            sends(p, 0.03, 0.0);
        }),
        make_sound("", "Arp/Seq", &[(ENV, 0.32, CUT), (VEL, 0.18, CUT), (L2, 0.14, CUT)], |p| {
            osc(p, Square, Some(Saw), 0.5, 8.0, 0.9);
            p.synth.pulse_width = 0.32;
            filt(p, Lp24Resonant, Bp12Vocal, -1.0, 1300.0, 0.22, 6);
            (p.env1, p.env2) = (env(1.0, 200.0, 0.08, 180.0), env(1.0, 160.0, 0.0, 130.0));
            p.lfo2 = lfo(LfoWave::Sine, 0.07);
            p.fx.slot1 = echo(bpm, 0.75, 0.34, 0.50, 0.55);
            sends(p, 0.30, 0.0);
        }),
        make_sound("", "Synth", &[(ENV, 0.26, CUT), (VEL, 0.15, CUT)], |p| {
            osc(p, Saw, Some(Square), 0.8, 12.0, 0.9);
            filt(p, Lp24Resonant, FormantAh, -0.6, 1400.0, 0.16, 6);
            (p.env1, p.env2) = (env(2.0, 360.0, 0.0, 280.0), env(1.0, 260.0, 0.0, 220.0));
            p.fx.slot1 = echo(bpm, 1.5, 0.36, 0.52, 0.50);
            sends(p, 0.40, 0.12);
        }),
    ];
    let d = build(song, "Drum & Bass", sounds, [[Cutoff, Morph, Reverb], [Cutoff, Drive, Density], [Cutoff, Resonance, Density], [Cutoff, Reverb, Density]], [0.0, 0.16, 0.14, 0.0], [-20.5, loud_bass, -24.5, -25.5]);
    Demo {
        quant: PerfQuant::Bars2,
        kit: |p| {
            for z in &mut p.zones { if [38, 39, 42, 46].contains(&z.root_key) { z.tune_semitones += 2; } }
            p.fx.slot1 = fx(InsertFxType::Drive, 0.28, 0.25, 0.80, 0.55);
            p.fx.comp_amount = 0.45;
            sends(p, 0.09, 0.0);
        },
        drums: on_off(drums, [0.90, 0.80, 0.50, 0.42, 0.36, 0.52, 0.50, 0.40, 0.46, 0.38, 0.44], 0.0),
        drums_loud: -16.0, reverb: (0.74, 0.50), ceiling: -12.5, ..d
    }
}

fn glass_elevator() -> Demo {
    dnb(Song {
        name: "Glass Elevator", description: "Liquid: warm chords and a round bass, the city getting smaller below.",
        bpm: 172.0, key: (-3, "A"), scale: "Minor",
        sounds: ["Atrium", "Counterweight", "Floor Numbers", "Lobby Keys"],
        voices: ["Penthouse Lead", "Diner Reeds", "Harp by the Window", "Skylight Strings", "Doorman Reed", "Celesta Cabinet"],
        tweak: |s| {
            osc(&mut s[1], Sine, Some(Saw), 0.30, 6.0, 0.2);
            (s[1].synth.sub_level, s[1].filter.cutoff_hz, s[1].fx.slot1.mix) = (0.35, 420.0, 0.15);
            bell(&mut s[3], 0.18, 2.0);
            (s[3].env1, s[3].filter.cutoff_hz) = (env(3.0, 1100.0, 0.05, 420.0), 1900.0);
        },
        seqs: [
            vec![
                held("Going Up", Div1_1, &[("Ab2+Eb3+G3+C4", 2), ("Bb2+F3+D4+G4", 2), ("C3+G3+Bb3+Eb4", 2), ("Eb3+G3+Bb3+D4", 2)]),
                held("Mezzanine", Div1_1, &[("F3+Ab3+C4+G4", 2), ("G3+Bb3+D4+F4", 2), ("C3+Eb3+Bb3+D4", 4)]),
                hits("Between Floors", Div1_16, 55, "X..x......x.....", &["C3+Eb3+G3+Bb3", "Ab2+C3+Eb3+G3"]),
                held("View", Div1_1, &[("C4+Eb4+G4+Bb4", 3), ("Bb3+D4+F4+Ab4", 3), ("Ab3+C4+Eb4+G4", 2)]),
                held("Waiting", Div1_1, &[("C3+G3+D4+Eb4", 6), (".", 2)]),
                hits("Doors", Div1_8, 60, "x..x..x.", &["Eb3+G3+C4+D4", "F3+Ab3+C4+Eb4"]),
            ],
            vec![
                line("Smooth", Div1_16, 90, "C2!~4 . . . . . C2~2 . . . Eb2~2 . F2~2 . G2 .  C2!~4 . . . . . Bb1~2 . . . G1~2 . Ab1~2 . Bb1 ."),
                held("Round", Div1_2, &[("C2", 3), ("G1", 1), ("Ab1", 3), ("Bb1", 1)]),
                line("Skipping", Div1_16, 65, "C2! . . C2 . . G2 . . . C2 . Eb2 . F2 ."),
                line("Two Floors", Div1_8, 90, "C2!~3 . . G1 . Bb1~2 . C2  Ab1!~3 . . Eb2 . F2~2 . G2"),
                line("Call Button", Div1_16, 70, "C2! . C3 . . C2 . . Bb1 . Bb2 . . G1 . ."),
                held("Cable", Div1_1, &[("C2", 2), ("Ab1", 1), ("Bb1", 1)]),
            ],
            vec![
                line("Numbers", Div1_16, 45, "C5! G4 Eb5 D5 . G4 Bb4 . C5 G4 . Eb5 D5 Bb4 G4 ."),
                line("Reflection", Div1_8, 55, "G4! D5 C5 G4 Eb5 D5 Bb4 G4"),
                line("Upward", Div1_16, 42, "C4! Eb4 G4 Bb4 D5 G4 Bb4 D5 F5 Bb4 D5 F5 G5 F5 D5 Bb4"),
                line("Quiet Floor", Div1_8, 60, "Eb5! . . D5 . . C5 . . G4 . . Bb4 . . ."),
                line("Seven Stops", Div1_16, 42, "C5! Eb5 G5 D5 Bb4 G4 F4"),
                random(line("Lights", Div1_16, 40, "C5 G4?80 Eb5 Bb4 D5?70 G5?50 F4 G4")),
            ],
            vec![
                line("Lobby", Div1_8, 70, "G4+C5+Eb5! . . . . . F4+Bb4+D5 .  . . Eb4+G4+C5 . . . . ."),
                line("Small Talk", Div1_8, 60, "Eb5! D5 C5 . G4 . . .  . . Bb4 C5 . D5 . ."),
                line("Muzak", Div1_4, 70, "Eb5+G5 . D5+F5 . C5+Eb5 . . ."),
                line("Stairs", Div1_16, 50, "C5 . D5 . Eb5 . G5 . . . . . . . . . . . . . . . . . . . . . . . . ."),
                line("Mirror", Div1_8D, 60, "G5! . D5 . . Bb4 . ."),
                line("Ding", Div1_1, 80, "G5+C6 . . ."),
            ],
        ],
        hours: [
            ([Some(4), None, None, Some(5), None], 1, -0.05), ([Some(0), None, Some(1), Some(0), Some(4)], 1, 0.0),
            ([Some(0), Some(1), Some(1), None, Some(0)], 0, 0.0), ([Some(0), Some(0), Some(0), Some(1), Some(1)], 0, 0.03),
            ([Some(3), Some(5), None, Some(2), Some(3)], 3, 0.02), ([Some(1), Some(3), Some(2), Some(4), Some(2)], 4, 0.06),
            ([Some(2), Some(2), Some(4), Some(1), Some(7)], 0, 0.08), ([Some(4), Some(1), Some(3), Some(0), Some(6)], 5, -0.03),
        ],
    }, [
        beat("Light Step", &[(KICK, "X.........x....."), (SNARE, "....x.......x..."), (HAT, "o.o.o.o.o.o.o.o.")]),
        beat("Silk", &[(KICK, "X.........x....."), (SNARE, "....X.......X..g"), (HAT, "x.oxx.oxx.oxx.ox"), (SHAKER, "o.o.o.o.o.o.o.o.")]),
        beat("Ghosts", &[(KICK, "X.....o...x....."), (SNARE, "....X..g.g..X.g."), (HAT, "xoxoxoxoxoxoxoxo")]),
        beat("Half Floor", &[(KICK, "X.....x........."), (SNARE, "........X......."), (HAT, "x.o.x.o.x.o.x.o."), (RIM, "...o......o.....")]),
        beat("Brushes", &[(SHAKER, "xogoxogoxogoxogo"), (RIM, "....o.......o...")]),
        beat("Ride Home", &[(KICK, "X.........x....."), (SNARE, "....X.......X..."), (CYMBAL, "o...o...o...o...") , (HAT, "..x...x...x...x.")]),
        beat("Hall", &[(RIM, "x.....x...x....."), (SHAKER, "o.g.o.g.o.g.o.g.")]),
        beat("Top Floor", &[(KICK, "X..o......xx...."), (SNARE, "....X.g..g..X..g"), (HAT, "xoxoxoxoxoxoxox2"), (OPEN, "..x.......x....."), (CYMBAL, "X...............")]),
    ], -17.5)
}

fn iron_swarm() -> Demo {
    dnb(Song {
        name: "Iron Swarm", description: "Hard and mechanical: a bass that snarls and changes shape, drums like hail on a hangar.",
        bpm: 176.0, key: (4, "E"), scale: "Minor",
        sounds: ["Hangar Air", "Swarm Core", "Servo", "Alarm Horn"],
        voices: ["Drill Lead", "Backbeat Clav", "Porch Banjo", "Turbine Pad", "Klaxon Reed", "Orchestra Tubes"],
        tweak: |s| {
            let b = &mut s[1];
            osc(b, Saw, Some(Square), 1.0, 34.0, 0.3);
            (b.synth.sub_level, b.filter.frame_b, b.filter.morph, b.filter.resonance, b.filter.drive) = (0.50, FormantEe, -0.35, 0.40, 0.65);
            b.lfo1 = lfo(LfoWave::Triangle, 5.87);
            b.fx.slot1 = fx(InsertFxType::Drive, 0.70, 0.65, 0.60, 0.45);
            b.fx.slot2 = fx(InsertFxType::Phaser, 0.40, 0.30, 0.80, 0.60);
            s[0].filter.frame_b = CombMetallic;
            s[2].fx.slot2 = fx(InsertFxType::Bitcrush, 0.45, 0.45, 0.35, 0.70);
        },
        seqs: [
            vec![
                held("Hangar", Div1_1, &[("C3+G3+C4+D4", 4), ("Bb2+F3+C4+Eb4", 4)]),
                held("Approach", Div1_1, &[("C3+Eb3+G3+D4", 2), ("Ab2+Eb3+G3+C4", 2), ("F3+G3+C4", 2), ("Eb3+F3+Bb3", 2)]),
                hits("Impact", Div1_16, 40, "X...............", &["C3+Eb3+G3+C4", "C3+Eb3+G3+Bb3"]),
                held("Pressure", Div1_1, &[("C3+Eb3+F3", 8)]),
                hits("Sirens", Div1_16, 60, "x-----..x-----..", &["C4+Eb4+G4", "D4+F4+Ab4"]),
                held("Vacuum", Div1_1, &[("C3+G3", 2), (".", 2)]),
            ],
            vec![
                line("Swarm", Div1_16, 80, "C1! . C1 C2 . C1~2 . Eb1  . C1 . C1 G1~2 . F1 .  C1! . C1 C2 . C1~2 . Bb0  . C1 . C1 Eb1 F1 G1 ."),
                line("Snarl", Div1_16, 90, "C1!~3 . . Eb1~3 . . C1~2 .  F1~3 . . C1~2 . G1 F1 Eb1"),
                line("Bite", Div1_16, 45, "C1! C1 . C2 . C1 C1 . Eb1 . C1 . C2 . F1 ."),
                line("Talk Back", Div1_8, 90, "C1!~2 . . C2 . G1 Eb1 .  . C1 . C1 Bb0~2 . . ."),
                line("Thirteen Teeth", Div1_16, 60, "C1! . C1 . Eb1 . C1 C2 . G1 . F1 ."),
                held("Engine", Div1_1, &[("C1", 3), ("Eb1", 1)]),
            ],
            vec![
                line("Servo", Div1_16, 35, "C4! C4 G4 C4 Eb4 C4 F4 C4 C4! C4 Bb4 C4 G4 C4 D5 C4"),
                line("Scanner", Div1_16, 35, "C5! . D5 . Eb5 . G5 . F5 . D5 . C5 . Bb4 ."),
                line("Fault", Div1_32, 40, "C5! C5?70 . . G4?60 . . . C5 . . . Eb5?60 Eb5?60 . . . . . . . . . . . . . . . . . ."),
                line("Conveyor", Div1_16, 35, "C4! G4 C5 G4 D5 G4 Eb5"),
                line("Hammer Drill", Div1_16, 28, "C5! C5 C5 . . . C5 C5 . . G4 G4 . . . ."),
                random(line("Swarm Logic", Div1_16, 35, "C4 Eb4 G4 C5?80 D5?60 F4 Bb4?70")),
            ],
            vec![
                line("Horn", Div1_16, 85, "C4+G4!~4 . . . . . . . . . . . . . . .  . . . . . . . . Eb4+Bb4~3 . . . . . . ."),
                line("Alarm", Div1_8, 45, "C5! Eb5 C5 Eb5 . . . . . . . . . . . ."),
                line("Stabs", Div1_16, 40, "C4+Eb4+G4! . . C4+Eb4+G4 . . . . . . D4+F4+Ab4 . . . . ."),
                line("Warning", Div1_4, 60, "G5! . . . F5 . . ."),
                line("Echo Shot", Div1_2, 30, "C5+D5+G5! . . . . . . ."),
                line("Pulse", Div1_16, 35, "C5 . . C5 . . C5 . . C5 . . C5 . C5 ."),
            ],
        ],
        hours: [
            ([Some(5), None, None, Some(3), None], 3, -0.05), ([Some(0), None, Some(0), Some(4), Some(4)], 3, 0.0),
            ([Some(3), Some(5), Some(0), Some(1), Some(0)], 0, 0.0), ([Some(2), Some(0), None, None, Some(1)], 0, 0.04),
            ([Some(2), Some(1), Some(2), Some(2), Some(2)], 0, 0.06), ([Some(0), None, Some(1), Some(0), Some(5)], 1, 0.05),
            ([Some(4), Some(3), Some(4), Some(5), Some(7)], 4, 0.10), ([Some(1), Some(4), Some(5), Some(3), Some(3)], 0, 0.02),
        ],
    }, [
        beat("March", &[(KICK, "X.........x....."), (SNARE, "....X.......X..."), (HAT, "x...x...x...x...")]),
        beat("Hail", &[(KICK, "X.x.......x..x.."), (SNARE, "....X.......X..."), (HAT, "xxoxxxoxxxoxxxo2")]),
        beat("Stampede", &[(KICK, "X..x..x...x..x.."), (SNARE, "....X..o....X.o."), (HAT, "x.x.x.x.x.x.x.x."), (9, "..x..x....x..x..")]),
        beat("Slow Machine", &[(KICK, "X......x..x....."), (SNARE, "........X......."), (HAT, "xoxoxoxoxoxoxoxo"), (LOW_TOM, "...x.......x....")]),
        beat("Rotor", &[(HAT, "x2xox2xox2xox2xo"), (RIM, "...x..x....x..x.")]),
        beat("Debris", &[(LOW_TOM, "X..x.....x..x..."), (HIGH_TOM, ".....x.x......xx"), (HAT, "o.o.o.o.o.o.o.o.")]),
        beat("Fuse", &[(SNARE, "g.g.g.g.o.o.x.x2"), (KICK, "X...............")]),
        beat("Total", &[(KICK, "X.xx......xx..x."), (SNARE, "....X..g.g..X.2g"), (HAT, "xoxoxoxoxoxoxox2"), (OPEN, "..x...x...x...x."), (9, "x..x..x...x..x.."), (CYMBAL, "X...............")]),
    ], -17.0)
}

fn jungle_paper() -> Demo {
    dnb(Song {
        name: "Jungle Paper", description: "Chopped breaks and deep sub, pads from another room, a bit of dub in the corners.",
        bpm: 166.0, key: (-5, "G"), scale: "Minor",
        sounds: ["Other Room", "Concrete Sub", "Paper Cuts", "Dub Corner"],
        voices: ["Alley Lead", "Worn Tape Keys", "Rosewood Bars", "Smoke Strings", "Melodic Reed", "Bronze Gong"],
        tweak: |s| {
            osc(&mut s[1], Sine, Some(Sine), 0.5, 3.0, 0.1);
            (s[1].synth.sub_level, s[1].filter.cutoff_hz, s[1].env1) = (0.2, 600.0, env(4.0, 900.0, 0.8, 120.0));
            (s[3].fx.slot1.mix, s[3].fx.slot1.param2, s[3].filter.cutoff_hz) = (0.50, 0.68, 900.0);
            (s[0].synth.noise_level, s[0].filter.cutoff_hz) = (0.08, 800.0);
        },
        seqs: [
            vec![
                held("Smoke", Div1_1, &[("C3+Eb3+G3+Bb3", 2), ("Ab2+C3+Eb3+G3", 2)]),
                held("Upstairs Window", Div1_1, &[("Eb3+G3+Bb3+D4", 2), ("F3+Ab3+C4+Eb4", 2), ("C3+G3+Bb3+D4", 4)]),
                hits("Hoover", Div1_16, 80, "X--.x-----......", &["C4+Eb4+G4+Bb4", "Bb3+D4+F4+Ab4"]),
                held("Fire Escape", Div1_2, &[("G3+Bb3+D4+F4", 3), ("Ab3+C4+Eb4", 3), ("F3+Ab3+C4+Eb4", 2)]),
                hits("Rave Cut", Div1_16, 30, "x..x..x..x..x.x.", &["C4+Eb4+G4", "C4+Eb4+G4", "Ab3+C4+Eb4", "Bb3+D4+F4"]),
                held("Fog", Div1_1, &[("C3+Bb3", 3), (".", 1)]),
            ],
            vec![
                line("Concrete", Div1_8, 95, "C2!~3 . . . Bb1~2 . G1 .  C2!~3 . . Eb2 . . F1~2 ."),
                line("Bounce", Div1_16, 90, "C2!~2 . . . . . C2 . . . G1~2 . . . Bb1 ."),
                line("Dub Plate", Div1_8, 90, "C2! . . C2 . . G1~2 .  . . Ab1 . Bb1 . . ."),
                line("Rolling Sub", Div1_16, 85, "C2! . C2 . . C2 . Eb2~2 . . C2 . . Bb1 . ."),
                held("Whale", Div1_1, &[("C2", 1), ("Ab1", 1), ("F1", 1), ("G1", 1)]),
                line("Question", Div1_4, 90, "C2!~2 . Eb2 . . . F2 G2"),
            ],
            vec![
                line("Snippets", Div1_16, 35, "G4! . . C5 . Bb4 . . Eb5 . . D5 . . C5 ."),
                line("Scissors", Div1_16, 30, "C5! C5 . G4 . . Bb4 Bb4 . F4 . . G4 . . ."),
                line("Paper Plane", Div1_8, 60, "C5 D5 Eb5 G5 F5 Eb5 D5 Bb4"),
                line("Torn", Div1_16T, 35, "G4! C5 . Eb5 . C5 G4 . Bb4 . D5 ."),
                line("Alphabet", Div1_16, 40, "C4 G4 C5 Eb4 Bb4 Eb5 F4 C5 F5 G4 D5"),
                random(line("Confetti", Div1_16, 35, "G4?80 C5 Eb5?70 Bb4 . F5?50 D5 .")),
            ],
            vec![
                line("Dub Stab", Div1_4, 30, ". C4+Eb4+G4! . . . . . ."),
                line("Skank", Div1_8, 30, ". . C4+Eb4+G4 . . . C4+Eb4+G4 ."),
                line("Horn Line", Div1_8, 80, "G4!~2 . Bb4 C5~2 . . . . . . . Eb5 D5 C5 ."),
                line("Corner", Div1_16, 35, "C5+Eb5! . . . . . . . . . . . . . . . . . . . . . Bb4+D5 . . . . . . . . ."),
                line("Whisper", Div1_2, 60, "G5 . . Eb5 . . . ."),
                line("Siren", Div1_4, 95, "C5!~2 . D5~2 . C5~2 . . ."),
            ],
        ],
        hours: [
            ([Some(5), None, None, Some(0), Some(4)], 1, -0.05), ([Some(0), None, Some(0), Some(0), Some(0)], 1, 0.0),
            ([Some(0), Some(0), None, Some(1), Some(1)], 0, 0.0), ([Some(1), Some(1), Some(0), Some(3), Some(2)], 0, 0.03),
            ([Some(3), Some(4), Some(2), Some(2), Some(6)], 4, 0.03), ([Some(2), Some(3), Some(1), None, Some(5)], 0, 0.07),
            ([Some(4), Some(2), Some(3), Some(5), Some(7)], 2, 0.08), ([Some(1), Some(4), Some(5), Some(4), Some(3)], 3, 0.0),
        ],
    }, [
        beat("Old Break", &[(KICK, "X.x.......x....."), (SNARE, "....X..g.g..X..g"), (HAT, "x.x.x.x.x.x.x.x.")]),
        beat("Chop One", &[(KICK, "X.x.......xx...."), (SNARE, "....X..o.o....X."), (HAT, "x.x.x.x.x.x.x.x.")]),
        beat("Chop Two", &[(KICK, "X..x....x.x....."), (SNARE, "..X...X.....X.go"), (HAT, "xoxoxoxoxoxoxoxo")]),
        beat("Stumble", &[(KICK, "X.....x..x......"), (SNARE, "...X....g.X...X."), (OPEN, "......x........."), (HAT, "x.xx.x.xx.xx.x.x")]),
        beat("Crackle", &[(SHAKER, "o.ogo.ogo.ogo.og"), (RIM, "...o......o..o..")]),
        beat("Roll Call", &[(SNARE, "X..x..x..x..x2x2"), (KICK, "X.....x.....x...") , (HAT, "x.x.x.x.x.x.x.x.")]),
        beat("Dub Steps", &[(KICK, "X..............."), (SNARE, "........X......."), (RIM, "...x..x....x..x."), (SHAKER, "o.o.o.o.o.o.o.o.")]),
        beat("Everything", &[(KICK, "X.x...x...xx...."), (SNARE, "....X..g.gX.X.2g"), (HAT, "xoxoxoxoxoxoxoxo"), (OPEN, "..x.......x....."), (HIGH_TOM, "..............xx"), (CYMBAL, "X...............")]),
    ], -18.0)
}

fn midnight_ferry() -> Demo {
    dnb(Song {
        name: "Midnight Ferry", description: "Deep and sparse: half-time weight, long shadows, a foghorn and the water below.",
        bpm: 170.0, key: (0, "C"), scale: "Minor",
        sounds: ["Black Water", "Engine Room Hum", "Harbour Lights", "Foghorn Stab"],
        voices: ["Captain's Lead", "Two Manuals", "Pizzicato Section", "Night Strings", "Gangway Reed", "Night Telephone"],
        tweak: |s| {
            (s[1].filter.cutoff_hz, s[1].synth.detune_cents, s[1].lfo1) = (200.0, 14.0, lfo(LfoWave::Sine, 0.71));
            (s[0].filter.cutoff_hz, s[0].env1) = (650.0, env(600.0, 2000.0, 0.8, 1800.0));
            (s[3].env1, s[3].filter.cutoff_hz) = (env(20.0, 1200.0, 0.4, 700.0), 700.0);
            sends(&mut s[2], 0.50, 0.0);
        },
        seqs: [
            vec![
                held("Black Water", Div1_1, &[("C3+G3+Bb3+D4", 4), ("Ab2+Eb3+G3+Bb3", 4)]),
                held("Other Shore", Div1_1, &[("F2+C3+Ab3+Eb4", 4), ("G2+D3+Bb3+F4", 4)]),
                held("Wake", Div1_1, &[("C3+Eb3+G3+D4", 3), (".", 1), ("Bb2+D3+F3+C4", 3), (".", 1)]),
                hits("Hull Knock", Div1_16, 40, "x.....x.........", &["C3+Eb3+Bb3", "C3+Eb3+Ab3"]),
                held("Stars", Div1_1, &[("G3+C4+D4+G4", 5), ("F3+Bb3+D4+F4", 3)]),
                held("Nothing", Div1_1, &[("C3+G3", 7), (".", 1)]),
            ],
            moved(vec![
                held("Hum", Div1_1, &[("C1", 2), ("Eb1", 1), ("Bb0", 1)]),
                line("Slow Screw", Div1_8, 95, "C1!~6 . . . . . Eb1~2 .  C1!~5 . . . . G1 F1~2 ."),
                line("Knock", Div1_16, 80, "C1!~2 . . . . . . . . . C1~2 . . . Eb1 .  F1!~2 . . . . . . . . . Eb1~2 . Bb0~2 . . ."),
                line("Depth", Div1_4, 95, "C1!~3 . . G1 F1~3 . . Eb1"),
                line("Pistons", Div1_16, 55, "C1! . . C1 . . C1 . . . . . C1 . Eb1 ."),
                line("Turning Round", Div1_8, 90, "C1!~2 . Eb1 . F1~2 . G1 .  Bb1~2 . G1 . F1 Eb1 C1 ."),
            ], 12),
            vec![
                line("Buoys", Div1_4, 50, "G4! . . D5 . . C5 ."),
                line("Harbour", Div1_8, 45, "C5 . G4 . . Bb4 . . D5 . . G4 . . . ."),
                line("Radar", Div1_16, 35, "C5! . . . . . G5 . . . . . D5 . . ."),
                line("Ripples", Div1_16, 38, "G4 C5 D5 G5 D5 C5 G4 . . . . ."),
                line("Morse Lamp", Div1_16, 30, "C5 . C5 . C5 . . . G5 . . . G5 . . . C5 . . . . . . ."),
                random(line("Plankton", Div1_16, 32, "G4?60 . D5?60 . C5?70 Eb5?40 . G5?40")),
            ],
            vec![
                line("Foghorn", Div1_1, 70, "C3+G3! . . ."),
                line("Answer", Div1_2, 60, ". . G3+C4 . . . F3+Bb3 ."),
                line("Chain", Div1_16, 35, "C4+G4! . . . . . . . . . Bb3+F4 . . . . ."),
                line("Low Bell", Div1_4, 70, "C4! . . . . . . ."),
                line("Two Ships", Div1_2, 80, "Eb4+G4! . D4+F4 . . . . ."),
                line("Gulls", Div1_8, 40, "G5?60 F5?60 . . . . . . . . Eb5?50 G5?50 . . . ."),
            ],
        ],
        hours: [
            ([Some(5), None, None, Some(0), None], 3, -0.05), ([Some(0), Some(0), None, Some(3), Some(4)], 1, -0.02),
            ([Some(0), Some(1), Some(0), None, Some(0)], 0, 0.0), ([Some(1), Some(2), Some(2), Some(2), Some(1)], 0, 0.03),
            ([Some(4), None, Some(1), Some(5), Some(6)], 5, 0.03), ([Some(2), Some(4), Some(3), Some(4), Some(2)], 4, 0.05),
            ([Some(3), Some(5), Some(4), Some(1), Some(7)], 0, 0.07), ([Some(5), Some(3), Some(5), Some(0), Some(3)], 3, -0.03),
        ],
    }, [
        beat("Half Time", &[(KICK, "X.........o....."), (SNARE, "........X......."), (HAT, "o...o...o...o...")]),
        beat("Weight", &[(KICK, "X.....x........."), (SNARE, "........X......."), (HAT, "x.o.x.o.x.o.x.oo"), (RIM, "...o......o..o..")]),
        beat("Below Deck", &[(KICK, "X..x......x....."), (SNARE, "........X.....g."), (LOW_TOM, "......o......o.."), (SHAKER, "o.o.o.o.o.o.o.o.")]),
        beat("Two Step Out", &[(KICK, "X.........x....."), (SNARE, "....X.......X..."), (HAT, "o.o.o.o.o.o.o.o.")]),
        beat("Rigging", &[(RIM, "x..o..x..o....o."), (SHAKER, "g.g.g.g.g.g.g.g.")]),
        beat("Wash", &[(CYMBAL, "x..............."), (SHAKER, "o.gog.o.o.gog.o.")]),
        beat("Pulse", &[(KICK, "X...............")]),
        beat("Open Sea", &[(KICK, "X.....x...x....."), (SNARE, "........X....g.g"), (HAT, "xoxoxoxoxoxoxox2"), (OPEN, "....x.......x..."), (LOW_TOM, "..............xx"), (CYMBAL, "X...............")]),
    ], -17.0)
}

// ==================== EDM ====================

fn edm(song: Song, drums: [DmPattern; 8], pumping: f32) -> Demo {
    let bpm = song.bpm;
    let mut chords = make_sound("", "Synth", &[(ENV, 0.18, CUT), (WHEEL, 0.35, CUT)], |p| {
        osc(p, Saw, Some(Saw), 1.0, 20.0, 1.0);
        filt(p, Lp24Resonant, PeakTilt, -1.0, 2300.0, 0.10, 6);
        (p.env1, p.env2) = (env(6.0, 900.0, 0.80, 260.0), env(4.0, 600.0, 0.4, 240.0));
        p.fx.slot1 = fx(InsertFxType::Chorus, 0.35, 0.22, 0.50, 0.75);
        p.fx.comp_amount = 0.30;
        sends(p, 0.30, 0.06);
    });
    pump(&mut chords, pumping);
    let sounds = [
        chords,
        make_sound("", "Bass", &[(ENV, 0.30, CUT), (VEL, 0.10, CUT), (WHEEL, 0.35, CUT)], |p| {
            osc(p, Saw, Some(Square), 0.6, 8.0, 0.2);
            p.synth.sub_level = 0.55;
            filt(p, Ladder, Lp24Resonant, -1.0, 320.0, 0.26, 12);
            p.filter.drive = 0.28;
            (p.env1, p.env2) = (env(2.0, 240.0, 0.60, 70.0), env(1.0, 160.0, 0.10, 90.0));
            p.fx.comp_amount = 0.45;
            sends(p, 0.02, 0.0);
        }),
        make_sound("", "Arp/Seq", &[(ENV, 0.36, CUT), (VEL, 0.16, CUT)], |p| {
            osc(p, Saw, Some(Square), 0.6, 11.0, 0.9);
            filt(p, Lp24Resonant, PeakTilt, -1.0, 1300.0, 0.22, 6);
            (p.env1, p.env2) = (env(1.0, 230.0, 0.0, 210.0), env(1.0, 180.0, 0.0, 160.0));
            p.fx.slot1 = echo(bpm, 0.75, 0.34, 0.46, 0.62);
            sends(p, 0.32, 0.0);
        }),
        make_sound("", "Lead", &[(ENV, 0.16, CUT), (WHEEL, 0.30, CUT)], |p| {
            osc(p, Saw, Some(Saw), 1.0, 17.0, 0.9);
            filt(p, Lp24Resonant, PeakTilt, -1.0, 3300.0, 0.12, 6);
            (p.env1, p.env2) = (env(4.0, 500.0, 0.75, 180.0), env(3.0, 400.0, 0.4, 160.0));
            p.fx.slot1 = echo(bpm, 0.75, 0.24, 0.40, 0.60);
            sends(p, 0.28, 0.0);
        }),
    ];
    let d = build(song, "EDM", sounds, [[Cutoff, Resonance, Reverb], [Cutoff, Resonance, Density], [Cutoff, Delay, Density], [Cutoff, Reverb, Density]], [0.0, 0.10, 0.18, 0.0], [-18.5, -18.0, -22.5, -21.5]);
    Demo {
        kit: |p| { p.fx.comp_amount = 0.40; p.fx.slot1 = fx(InsertFxType::Drive, 0.25, 0.20, 0.90, 0.55); sends(p, 0.08, 0.0); },
        drums: on_off(drums, [0.98, 0.55, 0.62, 0.38, 0.42, 0.5, 0.5, 0.45, 0.42, 0.4, 0.40], 0.0),
        drums_loud: -15.5, reverb: (0.74, 0.42), feedback: 0.40, ceiling: -12.0, ..d
    }
}

fn neon_parade() -> Demo {
    edm(Song {
        name: "Neon Parade", description: "Festival size: brass-like stacks, a jumping bass and a tune for many voices.",
        bpm: 126.0, key: (5, "F"), scale: "Minor",
        sounds: ["Parade Stack", "Float Engine", "Ribbon Arp", "Crowd Lead"],
        voices: ["Fireworks Lead", "Warehouse Piano", "Sunrise Supersaw", "Lantern Pad", "Marching Reed", "Herd at Dusk"],
        tweak: |s| { s[0].synth.detune_cents = 26.0; s[0].filter.cutoff_hz = 2900.0; s[1].filter.resonance = 0.34; },
        seqs: [
            vec![
                held("Parade", Div1_4, &[("Ab2+Eb3+G3+C4", 4), ("Bb2+F3+Bb3+D4", 4), ("C3+G3+C4+Eb4", 4), ("Eb3+G3+Bb3+D4", 4)]),
                hits("Brass", Div1_16, 65, "X..x..x.....x.x.", &["C3+Eb3+G3+C4", "Ab2+Eb3+Ab3+C4", "Eb3+G3+Bb3+Eb4", "Bb2+F3+Bb3+D4"]),
                held("Night Street", Div1_1, &[("C3+G3+Bb3+Eb4", 2), ("Ab2+Eb3+G3+C4", 2)]),
                hits("Balcony", Div1_16, 55, "..x..x....x..x..", &["C4+Eb4+G4", "C4+Eb4+Ab4", "Bb3+Eb4+G4", "Bb3+D4+F4"]),
                held("Slow Float", Div1_1, &[("F3+Ab3+C4+Eb4", 1), ("G3+Bb3+D4+F4", 1), ("Ab3+C4+Eb4+G4", 1), ("Bb3+D4+F4+Ab4", 1)]),
                hits("Eighths", Div1_16, 60, "x.x.x.x.x.x.x.x.", &["C4+Eb4+G4", "Bb3+D4+G4", "Ab3+C4+G4", "Bb3+D4+F4"]),
            ],
            vec![
                line("Jump", Div1_16, 60, "C2! . . C2 . . C3 . . C2 . . C3 . Bb1 ."),
                line("Offbeats", Div1_16, 65, ". . C2! . . . C2! . . . C2! . . . C2! C3"),
                line("Drums on Wheels", Div1_16, 50, "C2! C2 . C2 C3 . C2 . C2 C2 . C2 Eb2 . F2 G2"),
                held("Held", Div1_4, &[("C2", 4), ("Ab1", 4), ("Eb2", 4), ("Bb1", 4)]),
                line("Octave Dance", Div1_8, 55, "C2! C3 C2 C3 C2 C3 Bb1 Bb2"),
                line("Syncopated", Div1_16, 60, "C2! . . Eb2 . . F2 . . . G2 . F2 . Eb2 ."),
            ],
            vec![
                line("Ribbons", Div1_16, 45, "C5! G4 Eb5 G4 D5 G4 C5 G4 Bb4 G4 C5 G4 D5 G4 Eb5 G5"),
                line("Ticker Tape", Div1_16, 40, "G5! . Eb5 . C5 G5 . Eb5 . C5 G5 . F5 . D5 ."),
                line("Climb", Div1_16, 45, "C4 Eb4 G4 C5 Eb4 G4 C5 Eb5 G4 C5 Eb5 G5 C5 Eb5 G5 C6"),
                line("Wave", Div1_8, 55, "C5 D5 Eb5 G5 Eb5 D5 C5 Bb4"),
                line("Threes", Div1_16, 45, "C5! Eb5 G5 C5 Eb5 G5 C5 Eb5 G5 D5 F5 G5 D5 F5 G5 F5"),
                random(line("Sparkler", Div1_16, 38, "C5 Eb5 G5?80 C6?60 D5 F5?70 Bb4 G5?60")),
            ],
            vec![
                line("Everybody", Div1_8, 85, "G4! C5 Eb5~2 . D5 C5 . Bb4  C5!~2 . G4 . . . G4 Bb4  C5! C5 Eb5~2 . F5 Eb5 . D5  C5!~3 . . . . . . ."),
                line("Marching Tune", Div1_16, 60, "C5! . C5 C5 Eb5 . D5 . C5 . Bb4 . G4 . . .  Ab4! . Ab4 Ab4 C5 . Bb4 . G4 . F4 . G4 . . ."),
                line("Call", Div1_8, 85, "G5!~2 . F5 Eb5 . C5 . .  . . . . . . . ."),
                line("Long Notes", Div1_2, 95, "Eb5! D5 C5 G5 Eb5 D5 Bb4 C5"),
                line("Rise", Div1_16, 40, "C5 C5 C5 C5 D5 D5 D5 D5 Eb5 Eb5 Eb5 Eb5 G5 G5 Bb5 C6!"),
                line("Shout", Div1_4, 40, "C5+G5! . . . . . Bb4+F5 ."),
            ],
        ],
        hours: [
            ([Some(2), None, Some(3), None, Some(0)], 1, -0.18), ([Some(2), Some(1), Some(1), None, Some(1)], 1, -0.10),
            ([Some(3), Some(0), Some(0), Some(2), Some(2)], 0, -0.04), ([Some(4), None, Some(3), Some(3), Some(3)], 3, -0.08),
            ([Some(5), None, Some(2), Some(4), Some(5)], 0, 0.0), ([Some(1), Some(0), Some(0), Some(0), Some(6)], 0, 0.04),
            ([Some(0), Some(2), Some(4), Some(1), Some(7)], 4, 0.03), ([Some(4), Some(3), Some(5), Some(5), None], 5, -0.12),
        ],
    }, [
        beat("Kick Only", &[(KICK, "X...X...X...X...")]),
        beat("Clap Along", &[(KICK, "X...X...X...X..."), (CLAP, "....X.......X..."), (HAT, "..x...x...x...x.")]),
        beat("Procession", &[(KICK, "X...X...X...X..."), (CLAP, "....X.......X..."), (OPEN, "..x...x...x...x."), (SHAKER, "xoxoxoxoxoxoxoxo")]),
        beat("Snare Line", &[(SNARE, "x.xgx.xgx.xgx2x2"), (CLAP, "....x.......x...")]),
        beat("Stomps", &[(KICK, "X.....X.X.....X."), (CLAP, "....X.......X..."), (LOW_TOM, "..x.......x...x.")]),
        beat("Fuse", &[(SNARE, "xxxxxxxxxxxx2222"), (KICK, "X...X...X.X.XXXX")]),
        beat("Main Street", &[(KICK, "X...X...X...X..."), (CLAP, "....X.......X.x."), (SNARE, "....X.......X..."), (OPEN, "..X...X...X...X."), (HAT, "xoxoxoxoxoxoxoxo"), (CYMBAL, "X...............")]),
        beat("Drumline", &[(KICK, "X...X...X...X..."), (SNARE, "..x.X.xx..x.X.xx"), (HIGH_TOM, "......x.......x."), (OPEN, "..x...x...x...x.")]),
    ], 0.62)
}

fn afterglow_avenue() -> Demo {
    edm(Song {
        name: "Afterglow Avenue", description: "Progressive and warm: deep chords, a patient groove, a melody that takes its time.",
        bpm: 122.0, key: (2, "D"), scale: "Minor",
        sounds: ["Sunset Chords", "Kerb Bass", "Street Lamps", "Slow Horizon"],
        voices: ["Late Lead", "Chapel Drawbars", "Hammered Strings", "Amber Strings", "Corner Reed", "Bells Backwards"],
        tweak: |s| {
            osc(&mut s[0], Saw, Some(Square), 0.7, 12.0, 1.0);
            (s[0].filter.cutoff_hz, s[0].env1) = (1200.0, env(10.0, 700.0, 0.55, 420.0));
            sends(&mut s[0], 0.40, 0.12);
            osc(&mut s[1], Sine, Some(Saw), 0.4, 5.0, 0.15);
            s[1].filter.cutoff_hz = 480.0;
            (s[3].filter.cutoff_hz, s[3].env1) = (1900.0, env(60.0, 900.0, 0.8, 500.0));
            sends(&mut s[3], 0.42, 0.10);
        },
        seqs: [
            vec![
                hits("Deep", Div1_16, 60, "X..x......x.....", &["C3+Eb3+G3+Bb3", "C3+Eb3+G3+Bb3", "Ab2+C3+Eb3+G3", "Bb2+D3+F3+A3"]),
                held("Glow", Div1_1, &[("C3+G3+Bb3+D4", 2), ("Ab2+Eb3+G3+C4", 2), ("F3+Ab3+C4+Eb4", 2), ("G3+Bb3+C4+F4", 2)]),
                hits("Offbeat Glow", Div1_16, 45, "..x...x...x..x..", &["Eb3+G3+Bb3+D4", "F3+Ab3+C4+Eb4"]),
                held("Avenue", Div1_2, &[("Eb3+Bb3+D4+G4", 3), ("C3+Bb3+Eb4+G4", 3), ("Ab2+G3+C4+Eb4", 2)]),
                hits("Two Chords", Div1_16, 80, "x-----x---------", &["C3+G3+Bb3+Eb4", "Bb2+F3+Ab3+D4"]),
                held("Empty Street", Div1_1, &[("C3+G3+D4", 6), (".", 2)]),
            ],
            vec![
                line("Groove", Div1_16, 65, "C2! . . C2 . . . C2 . . Eb2 . . F2 . G2"),
                line("Pavement", Div1_16, 60, ". . C2! . . . C2 . . . C2! . . Bb1 C2 ."),
                line("Low Stride", Div1_8, 75, "C2!~2 . . G1 . Bb1 C2 ."),
                held("Under", Div1_1, &[("C2", 2), ("Ab1", 1), ("Bb1", 1)]),
                line("Steps", Div1_16, 55, "C2! . C3 . . C2 . C2 . Bb2 . C2 . G2 . F2"),
                line("Late Bus", Div1_8, 70, "C2! . . C2 Eb2 . F2 . C2! . . Bb1 G1 . Bb1 ."),
            ],
            vec![
                line("Lamps", Div1_16, 45, "C5! . G4 . . D5 . . C5 . G4 . Eb5 . D5 ."),
                line("Windows", Div1_16, 42, "G4! Bb4 D5 G4 Bb4 D5 F5 Bb4 D5 G4 C5 Eb5 G4 C5 Eb5 G5"),
                line("Slow Blink", Div1_8, 50, "D5! . . G4 . . C5 ."),
                line("Long Row", Div1_16, 45, "C5 D5 G4 C5 D5 Eb5 G4 C5 D5 F5"),
                line("Traffic", Div1_16, 38, "G5! . . D5 . . C5 . . G4 . . Bb4 . C5 ."),
                random(line("Puddles", Div1_16, 40, "C5 G4 D5?80 Eb5?70 G5?50 Bb4 F4 C5?80")),
            ],
            vec![
                line("Takes Its Time", Div1_4, 95, "G4!~3 . . Bb4 D5~3 . . C5  Bb4!~2 . G4 . F4~2 . G4 ."),
                line("Evening", Div1_8, 85, "D5!~3 . . C5 Bb4~2 . G4 .  . . . . F4 G4 Bb4 C5"),
                line("High Road", Div1_2, 95, "G5! F5 D5 Eb5 D5 C5 Bb4 C5"),
                line("Two Words", Div1_8, 70, "C5!~2 . Eb5 . . . . . . . . . . . . ."),
                line("Second Voice", Div1_4, 90, "Eb5~2 . D5 . C5~2 . Bb4 . G4~3 . . . F4 G4 Bb4 ."),
                line("Farewell", Div1_1, 95, "G4 . D5 . C5 . G4 ."),
            ],
        ],
        hours: [
            ([Some(5), None, Some(2), None, Some(0)], 3, -0.10), ([Some(0), None, Some(0), None, Some(1)], 1, -0.06),
            ([Some(0), Some(0), Some(0), None, Some(2)], 1, 0.0), ([Some(1), Some(1), Some(1), Some(3), Some(3)], 0, 0.04),
            ([Some(3), None, Some(4), Some(0), Some(6)], 3, 0.0), ([Some(4), None, Some(3), Some(5), Some(5)], 3, 0.06),
            ([Some(1), Some(4), Some(1), Some(1), Some(7)], 0, 0.08), ([Some(2), Some(3), Some(5), Some(4), Some(4)], 5, -0.03),
        ],
    }, [
        beat("Soft Kick", &[(KICK, "X...X...X...X..."), (SHAKER, "g.g.g.g.g.g.g.g.")]),
        beat("Hats In", &[(KICK, "X...X...X...X..."), (OPEN, "..o...o...o...o."), (SHAKER, "o.o.o.o.o.o.o.o.")]),
        beat("Stroll", &[(KICK, "X...X...X...X..."), (CLAP, "....x.......x..."), (OPEN, "..x...x...x...x."), (RIM, "...o..o....o..o.")]),
        beat("Late Groove", &[(KICK, "X...X...X...X..."), (CLAP, "....X.......X..g"), (HAT, "xo.oxo.oxo.oxo.o"), (OPEN, "..x...x...x...x."), (SHAKER, "o.x.o.x.o.x.o.x.")]),
        beat("Home", &[(KICK, "X.......x......."), (SHAKER, "o.g.o.g.o.g.o.g."), (RIM, "......o.......o.")]),
        beat("Rising", &[(SNARE, "g.g.g.g.o.o.x.xx"), (KICK, "X...X...X...X...") , (SHAKER, "xoxoxoxoxoxoxoxo")]),
        beat("Break", &[(RIM, "x..x..x...x..x.."), (SHAKER, "o.o.o.o.o.o.o.o.")]),
        beat("Full Avenue", &[(KICK, "X...X...X...X..."), (CLAP, "....X.......X..."), (HAT, "xoxoxoxoxoxoxoxo"), (OPEN, "..x...x...x...x."), (RIM, "...x..x....x..x."), (CYMBAL, "X...............")]),
    ], 0.45)
}

// ==================== AMBIENT ====================

fn ambient(song: Song, drums: [DmPattern; 8]) -> Demo {
    let bpm = song.bpm;
    let sounds = [
        make_sound("", "Pad", &[(ENV, 0.16, CUT), (L1, 0.10, CUT), (L2, 0.40, ModDest::FilterMorph), (WHEEL, 0.35, CUT)], |p| {
            osc(p, Saw, Some(Sine), 0.8, 12.0, 1.0);
            (p.synth.noise_level, p.synth.analog_drift) = (0.05, 0.5);
            filt(p, Lp24Resonant, FormantOo, -0.6, 700.0, 0.06, 6);
            (p.env1, p.env2) = (env(2400.0, 2800.0, 0.85, 4200.0), env(3400.0, 4500.0, 0.5, 4000.0));
            (p.lfo1, p.lfo2) = (lfo(LfoWave::Sine, 0.06), lfo(LfoWave::Triangle, 0.04));
            p.fx.slot1 = fx(InsertFxType::Chorus, 0.45, 0.11, 0.60, 0.45);
            sends(p, 0.60, 0.12);
        }),
        make_sound("", "Bass", &[(L1, 0.10, CUT), (L2, 0.08, ModDest::AmpLevel), (WHEEL, 0.30, CUT)], |p| {
            osc(p, Sine, Some(Saw), 0.35, 5.0, 0.4);
            p.synth.sub_level = 0.20;
            filt(p, Ladder, Lp24Resonant, -1.0, 270.0, 0.10, 12);
            p.env1 = env(1200.0, 2200.0, 0.85, 3000.0);
            (p.lfo1, p.lfo2) = (lfo(LfoWave::Sine, 0.045), lfo(LfoWave::Sine, 0.07));
            sends(p, 0.20, 0.0);
        }),
        make_sound("", "Keys", &[(VEL, 0.22, CUT), (ENV, 0.20, CUT), (L1, 0.002, ModDest::Pitch), (L2, 0.30, ModDest::Pan)], |p| {
            bell(p, 0.16, 2.0);
            filt(p, Lp12Classic, PeakTilt, -1.0, 1200.0, 0.05, 6);
            (p.env1, p.env2) = (env(8.0, 3200.0, 0.0, 2400.0), env(2.0, 900.0, 0.0, 800.0));
            (p.lfo1, p.lfo2) = (lfo(LfoWave::Sine, 0.6), lfo(LfoWave::Triangle, 0.05));
            p.fx.slot1 = echo(bpm, 0.75, 0.36, 0.56, 0.42);
            sends(p, 0.50, 0.25);
        }),
        make_sound("", "Bell", &[(VEL, 0.20, CUT), (L2, 0.55, ModDest::Pan)], |p| {
            bell(p, 0.28, 3.5);
            filt(p, Lp12Classic, PeakTilt, -1.0, 3000.0, 0.05, 6);
            p.env1 = env(18.0, 3600.0, 0.0, 3600.0);
            p.lfo2 = lfo(LfoWave::Triangle, 0.10);
            p.fx.slot1 = echo(bpm, 0.5, 0.38, 0.60, 0.62);
            sends(p, 0.70, 0.30);
        }),
    ];
    let mut d = build(song, "Ambient", sounds, [[Cutoff, Morph, Reverb], [Cutoff, Release, Reverb], [Cutoff, Delay, Density], [Cutoff, Delay, Density]], [0.0; 4], [-21.0, -21.5, -24.0, -28.0]);
    for v in &mut d.voices {
        v.env1.attack_ms = v.env1.attack_ms * 6.0 + 4.0;
        v.env1.release_ms *= 3.0;
        sends(v, 0.58, 0.18);
    }
    Demo {
        kit: |p| { filt(p, Lp12Classic, PeakTilt, -1.0, 3000.0, 0.0, 6); p.filter.enabled = true; sends(p, 0.52, 0.12); },
        drums: on_off(drums, [0.80, 0.4, 0.4, 0.45, 0.35, 0.62, 0.55, 0.75, 0.56, 0.40, 0.85], 0.0),
        drums_loud: -26.0, voices_loud: -22.0, reverb: (0.94, 0.50), feedback: 0.52, ceiling: -17.0, ..d
    }
}

fn snow_on_antennas() -> Demo {
    ambient(Song {
        name: "Snow on Antennas", description: "White and very still: a distant station fading in and out, notes like flakes that miss the ground.",
        bpm: 60.0, key: (4, "E"), scale: "Major",
        sounds: ["White Field", "Frozen Lake", "Glove on the Keys", "Flakes"],
        voices: ["Far Station", "Cold Piano", "Icicle", "Breath in the Air", "Wooden Pipe", "Sleigh Dust"],
        tweak: |s| { s[0].synth.noise_level = 0.10; s[0].filter.cutoff_hz = 900.0; },
        seqs: [
            vec![
                held("White", Div1_2, &[("C3+G3+D4+E4", 7), ("A2+E3+B3+C4", 6)]),
                held("Drift", Div1_2, &[("E3+G3+B3+D4", 5), ("D3+G3+A3+E4", 5), ("C3+G3+B3+E4", 7)]),
                held("Station", Div1_2, &[("G3+D4+E4+A4", 6), (".", 3)]),
                held("Long Winter", Div1_1, &[("C3+G3+E4", 5), ("G2+D3+B3+E4", 4)]),
                held("Low Sun", Div1_2, &[("A3+C4+E4+G4", 4), ("G3+B3+D4+E4", 4), ("E3+G3+D4", 5)]),
                held("Static", Div1_1, &[("D4+E4+G4", 3), (".", 2)]),
            ],
            vec![
                held("Lake", Div1_1, &[("C2", 6), ("G1", 5)]),
                held("Crack in the Ice", Div1_1, &[("C2", 3), (".", 2), ("A1", 3), (".", 1)]),
                held("Power Line", Div1_1, &[("C2+G2", 7), (".", 1)]),
                held("Slow Steps", Div1_2, &[("C2", 3), ("E2", 2), ("D2", 3), ("A1", 3)]),
                held("Deep Snow", Div1_1, &[("C1+C2", 5), (".", 3)]),
                held("Thaw", Div1_1, &[("A1", 3), ("G1", 3), ("C2", 5)]),
            ],
            vec![
                line("Footprints", Div1_4, 90, "E4 . . G4 . . . . D5 . . . . B4?70 . . . . ."),
                line("Window Seat", Div1_4, 90, "G4 . A4 . . . . E5 . . . D5?80 . . . . . . . . . . ."),
                line("Thirteen", Div1_4, 90, "D5 . . . G4 . . E4 . . . . ."),
                line("Old Tune", Div1_4, 90, "E4 . G4 A4 . . . G4 . E4 . . D4 . . . . C4?80 . . . . . . . . . . ."),
                line("Two Hands", Div1_4, 90, "C4+G4 . . . . D5 . . . B4 . . . . . . ."),
                random(line("Shuffled", Div1_4, 90, "C4?70 . E4 . . G4?80 . . D5?60 . A4 . . . B4?50 . .")),
            ],
            vec![
                line("Flakes", Div1_8, 80, "G5?50 . . . D6?40 . . . . E6?35 . . . . . A5?50 . . . . . . ."),
                line("Aerial", Div1_2, 90, "E6 . . . . D6?70 . . . . ."),
                line("Gust", Div1_16, 60, "G5?50 A5?50 D6?50 E6?50 G6?40 . . . . . . . . . . . . . . . . . . . . . . . . . . . . . . . . . . ."),
                line("Sleigh", Div1_4T, 60, "E6?50 . E6?50 . . . . . D6?50 . . . . . . . ."),
                line("One Star", Div1_1, 90, "G6 . . . . . ."),
                line("Radio Tower", Div1_4, 50, "C6 . C6 . . . . . . . . . . . . . ."),
            ],
        ],
        hours: [
            ([Some(3), None, None, Some(4), None], 3, -0.03), ([Some(0), Some(0), None, Some(0), None], 0, 0.0),
            ([Some(0), Some(0), Some(0), None, Some(0)], 1, 0.0), ([Some(1), Some(1), Some(1), Some(1), Some(1)], 1, 0.03),
            ([Some(4), Some(3), Some(3), Some(5), Some(3)], 4, 0.06), ([Some(2), Some(2), Some(4), Some(2), Some(4)], 2, 0.05),
            ([Some(1), Some(5), Some(5), Some(3), Some(7)], 0, 0.07), ([Some(5), Some(4), Some(2), Some(4), None], 5, -0.05),
        ],
    }, [
        beat("Heartbeat", &[(KICK, "x..o............")]),
        beat("Snow Shovel", &[(SHAKER, "x.....o.........")]),
        beat("Dripping", &[(RIM, "o......g..o"), (HIGH_TOM, "....g........")]),
        beat("Walk Home", &[(KICK, "x.......o......."), (SHAKER, "..o...o...o...o.")]),
        beat("Wires", &[(CYMBAL, "x..............."), (RIM, ".......o.....")]),
        beat("Woodstove", &[(LOW_TOM, "x....o...."), (SHAKER, "g..g..g..g..g..g")]),
        beat("Clock", &[(HAT, "o...g...o...g...")]),
        beat("Thaw", &[(KICK, "x.....o...x....."), (RIM, "....o.......o..g"), (SHAKER, "o.g.o.g.o.g.o.g."), (LOW_TOM, "..........o.....")]),
    ])
}

fn deep_greenhouse() -> Demo {
    ambient(Song {
        name: "Deep Greenhouse", description: "Warm, humid, alive: slow breathing chords, wooden drops, something growing in the dark.",
        bpm: 66.0, key: (-5, "G"), scale: "Dorian",
        sounds: ["Humid Air", "Dark Soil", "Marimba Drops", "Glass Roof"],
        voices: ["Orchid Lead", "Bamboo Keys", "Seed Pluck", "Fern Strings", "Clay Reed", "Dew Drop"],
        tweak: |s| {
            osc(&mut s[0], Saw, Some(Square), 0.6, 13.0, 1.0);
            s[0].filter.frame_b = FormantAh;
            (s[2].env1, s[2].filter.cutoff_hz, s[2].synth.fm_ratio) = (env(2.0, 900.0, 0.0, 800.0), 1600.0, 4.0);
            s[1].env1 = env(300.0, 1800.0, 0.8, 1600.0);
        },
        seqs: [
            vec![
                held("Breathing In", Div1_2, &[("C3+G3+Bb3+Eb4", 5), ("F3+A3+C4+G4", 5)]),
                held("Canopy", Div1_1, &[("Eb3+Bb3+D4+G4", 3), ("C3+G3+A3+Eb4", 3), ("F3+C4+D4+G4", 3)]),
                held("Condensation", Div1_2, &[("G3+Bb3+D4", 4), (".", 1), ("A3+C4+Eb4", 4), (".", 2)]),
                held("Warm Pipes", Div1_1, &[("C3+Eb3+G3+A3", 7)]),
                held("Skylight", Div1_2, &[("Bb3+D4+F4+A4", 6), ("G3+C4+Eb4+G4", 7)]),
                held("Night", Div1_1, &[("C3+G3", 4), ("F2+C3+A3", 4), (".", 1)]),
            ],
            vec![
                held("Soil", Div1_1, &[("C2", 4), ("F1", 3)]),
                line("Water Pump", Div1_8, 90, "C2~3 . . . . . . . G1~2 . . . ."),
                held("Roots", Div1_2, &[("C2", 5), ("Bb1", 3), ("F1", 5)]),
                line("Worm", Div1_4, 90, "C2~2 . Eb2 . F2~2 . . G1 . . Bb1"),
                held("Boiler", Div1_1, &[("C1+C2", 5), (".", 2)]),
                line("Slow Tap", Div1_4, 70, "C2 . . . . G2?70 . . . . ."),
            ],
            vec![
                line("Drops", Div1_8, 60, "C5 . . G4 . . . D5 . . . . Bb4?70 . . . ."),
                line("Marimba Vine", Div1_8, 55, "C4 G4 . D5 . Bb4 . . G4 . F4 . ."),
                line("Pots", Div1_16, 45, "G4 . . C5 . . . . A4 . . . . . D5?70 . . . . . . . ."),
                line("Climbing Bean", Div1_8, 60, "C4 . Eb4 . G4 . A4 . C5 . D5 . . . G5?60 . . . . . . . ."),
                line("Rain Pipe", Div1_16, 40, "D5 C5 G4 . . . . . . . . Eb5?60 D5?60 A4?60 . . . . . . . . . . . . . . ."),
                random(line("Insects", Div1_8, 45, "C5?70 . G4 . . D5?60 A4 . . Eb5?50 . Bb4 .")),
            ],
            vec![
                line("Panes", Div1_4, 80, "G5 . . . . . C6?60 . . . . D6?50 . ."),
                line("Sunbeam", Div1_2, 90, "D6 . . . A5 . . . ."),
                line("Mist", Div1_8, 60, "C6?40 . . . . G5?40 . . . . . F5?40 . . . . . . ."),
                line("Two Birds", Div1_16, 35, "G6?50 F6?50 . . . . . . . . . . . . . . . . D6?50 G6?50 . . . . . . . . . . . . . . ."),
                line("Ladder", Div1_4, 70, "C5 D5 G5 A5 . . . . . . . . ."),
                line("Last Drop", Div1_1, 90, "G5 . . . D6 . ."),
            ],
        ],
        hours: [
            ([Some(5), None, None, Some(5), None], 3, -0.04), ([Some(3), Some(4), Some(0), None, None], 1, 0.0),
            ([Some(0), Some(0), Some(0), Some(0), Some(0)], 1, 0.0), ([Some(1), Some(2), Some(1), None, Some(2)], 0, 0.03),
            ([Some(2), Some(1), Some(2), Some(3), Some(3)], 5, 0.04), ([Some(4), Some(3), Some(3), Some(1), Some(5)], 4, 0.07),
            ([Some(1), Some(5), Some(4), Some(2), Some(7)], 2, 0.08), ([Some(5), Some(4), Some(5), Some(5), Some(6)], 3, -0.04),
        ],
    }, [
        beat("Drip", &[(RIM, "o.....g....")]),
        beat("Wooden Pulse", &[(LOW_TOM, "x.......o......."), (RIM, "....g.......g...")]),
        beat("Rustle", &[(SHAKER, "x.o..o.x.o...o.."), (KICK, "x...............")]),
        beat("Pots and Pans", &[(HIGH_TOM, "x....o...o."), (LOW_TOM, "..o....x....."), (RIM, "g...g..")]),
        beat("Boots", &[(KICK, "x.......x......."), (SHAKER, "..o...o...o...o.")]),
        beat("Humid Beat", &[(KICK, "X.....o...x....."), (RIM, "....x.......x..."), (SHAKER, "o.o.o.o.o.o.o.o.")]),
        beat("Night Insects", &[(HAT, "g.g..g.g..g"), (SHAKER, "o....o...")]),
        beat("Growth", &[(KICK, "X..o..o...x....."), (LOW_TOM, "......x.......o."), (RIM, "....x..o....x..o"), (HAT, "o.o.o.o.o.o.o.o."), (SHAKER, "..x...x...x...x.")]),
    ])
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--pack") {
        return pack_all(Path::new(args.get(1).expect("app folder")));
    }
    if args.first().is_some_and(|a| a == "--templates") {
        return pack_templates(Path::new(args.get(1).expect("app folder")));
    }
    let app_dir = Path::new(args.first().expect("app folder"));
    let demos: [fn() -> Demo; 12] = [
        radio_telescope, autumn_motorway, crystal_observatory, phase_garden, glass_elevator, iron_swarm, jungle_paper, midnight_ferry,
        neon_parade, afterglow_avenue, snow_on_antennas, deep_greenhouse,
    ];
    make_all(app_dir, args.get(1).map(Path::new), &demos);
}
