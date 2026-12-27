//! Composes five demo performances as songs: rock, pop, funk, reggae, techno. Saves them and measures
//! their stages.
//!   cargo run --release --example song_demos -- <app folder> [folder for the WAV files]
//! Here the pads with the same number belong together: chords, bass, line and extra of a section go round
//! the same chords. Original notes, oscillators and the synthesized kits only.

mod common;

use common::*;
use std::path::Path;
use z16_core::drum_kit::Kit;
use z16_core::modulation_matrix::{LfoWave, ModDest, ModSource};
use z16_core::perf_controls::PerfParam::{Cutoff, Delay, Density, Drive, Release, Resonance, Reverb};
use z16_core::performance::{PerfQuant, PerfSeq};
use z16_core::performance_store::PerformanceFile;
use z16_core::sequencer::SeqRate::{self, *};
use z16_core::voice_engine::SynthWaveform::{Noise, Saw, Sine, Square};
use z16_core::voice_engine::{ChannelProgram, InsertFxType, SlideMode, VoiceMode};
use z16_core::zplane_filter::FilterModel::*;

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
    (p.synth.voice_mode, p.synth.slide_ms, p.synth.slide_mode) = (VoiceMode::Mono, slide, SlideMode::Legato);
}

fn named(name: &str) -> ChannelProgram {
    sounds::find(name).unwrap_or_else(|| panic!("{name}"))
}

/// Bars of 16 steps, counted. `[E]` is a chord of `chords`.
fn bars(name: &str, gate: u8, chords: &[(&str, &str)], text: &[&str]) -> PerfSeq {
    at(name, Div1_16, 16, gate, chords, text)
}

fn at(name: &str, rate: SeqRate, steps: usize, gate: u8, chords: &[(&str, &str)], text: &[&str]) -> PerfSeq {
    let text: Vec<String> = text
        .iter()
        .map(|bar| {
            assert_eq!(bar.split_whitespace().count(), steps, "{name}: {bar}");
            chords.iter().fold(bar.to_string(), |t, (k, v)| t.replace(&format!("[{k}]"), v))
        })
        .collect();
    line(name, rate, gate, &text.join(" "))
}

/// A rhythm on each chord: as [`hits`], with their names.
fn strum(name: &str, gate: u8, rhythm: &str, chords: &[(&str, &str)], order: &[&str]) -> PerfSeq {
    let list: Vec<&str> = order.iter().map(|k| chords.iter().find(|(n, _)| n == k).unwrap_or_else(|| panic!("{name}: {k}")).1).collect();
    hits(name, Div1_16, gate, rhythm, &list)
}

// ==================== ROCK ====================

/// E minor, 132: two guitars, a bass that pushes, an organ behind.
fn rock() -> Demo {
    const BPM: f32 = 132.0;
    let pw: &[(&str, &str)] = &[("E", "E2+B2+E3"), ("G", "G2+D3+G3"), ("A", "A2+E3+A3"), ("C", "C3+G3+C4"), ("D", "D3+A3+D4"), ("B", "B2+Gb3+B3")];
    let org: &[(&str, &str)] = &[("E", "E3+B3+E4+G4"), ("G", "G3+B3+D4+G4"), ("A", "A3+E4+A4"), ("C", "G3+C4+E4+G4"), ("D", "Gb3+A3+D4+Gb4")];
    // the strings go into the amplifier together: the drive of the insert, and a speaker after it
    let guitar = make_sound("Garage Stack", "Guitar", &[(ENV, 0.16, CUT), (VEL, 0.12, CUT), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.55, 6.0, 0.35);
        (p.synth.pulse_width, p.synth.analog_drift) = (0.32, 0.35);
        filt(p, Lp12Classic, PeakTilt, -0.6, 3300.0, 0.12, 6);
        p.filter.drive = 0.35;
        (p.env1, p.env2) = (env(1.0, 2600.0, 0.55, 70.0), env(1.0, 260.0, 0.35, 90.0));
        p.fx.slot1 = fx(InsertFxType::Drive, 0.90, 0.85, 0.42, 0.40);
        p.fx.slot2 = fx(InsertFxType::EqTilt, 1.0, 0.42, 0.44, 0.66);
        p.fx.comp_amount = 0.35;
        sends(p, 0.12, 0.0);
    });
    let bass = make_sound("Roadcase Bass", "Bass", &[(ENV, 0.26, CUT), (VEL, 0.16, CUT), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.5, 4.0, 0.1);
        p.synth.sub_level = 0.35;
        filt(p, Ladder, PeakTilt, -0.8, 620.0, 0.12, 12);
        p.filter.drive = 0.35;
        (p.env1, p.env2) = (env(1.0, 1300.0, 0.55, 80.0), env(1.0, 200.0, 0.15, 90.0));
        p.fx.slot1 = fx(InsertFxType::Drive, 0.35, 0.45, 0.50, 0.50);
        p.fx.comp_amount = 0.45;
        sends(p, 0.03, 0.0);
    });
    let lead = || make_sound("Burning Lead", "Guitar", &[(ENV, 0.14, CUT), (L1, 0.007, ModDest::Pitch), (WHEEL, 0.02, ModDest::Pitch), (VEL, 0.12, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.5, 5.0, 0.3);
        mono(p, 38.0);
        filt(p, Lp24Resonant, FormantAh, -0.65, 2700.0, 0.18, 6);
        p.filter.drive = 0.5;
        (p.env1, p.env2) = (env(3.0, 1800.0, 0.75, 160.0), env(2.0, 300.0, 0.4, 150.0));
        (p.lfo1, p.lfo1.delay_ms) = (lfo(LfoWave::Sine, 5.4), 260.0);
        p.fx.slot1 = fx(InsertFxType::Drive, 0.85, 0.75, 0.50, 0.40);
        p.fx.slot2 = echo(BPM, 0.75, 0.26, 0.38, 0.5);
        sends(p, 0.26, 0.0);
    });
    let organ = || {
        let mut p = named("Two Manuals");
        p.name = "Back Row Organ".into();
        p
    };
    let clean = make_sound("Clean Channel", "Guitar", &[(ENV, 0.26, CUT), (VEL, 0.20, CUT), (KEY, 0.25, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.4, 4.0, 0.6);
        filt(p, Lp12Classic, PeakTilt, -0.8, 1300.0, 0.10, 6);
        (p.env1, p.env2) = (env(1.0, 1500.0, 0.0, 260.0), env(0.5, 300.0, 0.1, 200.0));
        p.fx.slot1 = fx(InsertFxType::Chorus, 0.35, 0.18, 0.5, 0.7);
        sends(p, 0.30, 0.12);
    });
    Demo {
        name: "Gasoline Sunset", description: "Two loud guitars, a bass that pushes and an organ in the back row. Riff, verse, chorus, solo.", style: "Rock", key: "E", scale: "Minor", bpm: BPM, quant: PerfQuant::Bar,
        parts: [
            Part { sound: guitar, params: [Cutoff, Drive, Reverb], motion: 0.0, loud: -18.5, seqs: vec![
                bars("Main Riff", 55, pw, &["[E]!~3 . . E2 E2 . [G]!~3 . . E2 E2 . [A]~2 . E2 E2", "[E]!~3 . . E2 E2 . [D]!~3 . . [A]~3 . . [G]~2 . E2 E2"]),
                bars("Chorus", 90, pw, &["[E]!~6 . . . . . [E]~2 . [E]~4 . . . [E]~4 . . .", "[C]!~6 . . . . . [C]~2 . [C]~4 . . . [C]~4 . . .", "[G]!~6 . . . . . [G]~2 . [G]~4 . . . [G]~4 . . .", "[D]!~6 . . . . . [D]~2 . [D]~4 . . . [D]~2 . [D]~2 ."]),
                bars("Verse Mutes", 35, pw, &["E2! . E2 . E2 . E2 . E2 . E2 . [G]~2 . E2 .", "E2! . E2 . E2 . E2 . [A]~2 . E2 . [G]~2 . E2 ."]),
                strum("Let It Ring", 98, "X---------------", pw, &["E", "C", "G", "D"]),
                bars("Stop and Go", 60, pw, &["[E]! . . [E]! . . [G]! . . . . . . . . .", "[A]! . . [A]! . . [D]! . . [E]! . . . . . ."]),
                strum("Half Time", 95, "X-------x---x---", pw, &["E", "G", "A", "C"]),
            ] },
            Part { sound: bass, params: [Cutoff, Drive, Density], motion: 0.0, loud: -18.5, seqs: vec![
                bars("Riff Below", 80, &[], &["E1!~3 . . E1 E1 . G1!~3 . . E1 E1 . A1~2 . E1 E1", "E1!~3 . . E1 E1 . D2!~3 . . A1~3 . . G1~2 . E1 E1"]),
                bars("Chorus Eighths", 85, &[], &["E1! . E1 . E1 . E1 . E1 . E1 . E1 . G1 .", "C2! . C2 . C2 . C2 . C2 . C2 . B1 . A1 .", "G1! . G1 . G1 . G1 . G1 . G1 . A1 . B1 .", "D2! . D2 . D2 . D2 . D2 . C2 . B1 . G1 ."]),
                bars("Verse Pedal", 70, &[], &["E1! . E1 . E1 . E1 . E1 . E1 . G1 . E1 .", "E1! . E1 . E1 . E1 . A1 . E1 . G1 . E1 ."]),
                bars("Roots", 98, &[], &["E1!~16 . . . . . . . . . . . . . . .", "C2~16 . . . . . . . . . . . . . . .", "G1~16 . . . . . . . . . . . . . . .", "D2~16 . . . . . . . . . . . . . . ."]),
                bars("Stops", 60, &[], &["E1! . . E1! . . G1! . . . . . . . E1 G1", "A1! . . A1! . . D2! . . E2! . . . . . ."]),
                bars("Heavy Steps", 90, &[], &["E1!~7 . . . . . . E1 E1~4 . . . E1~4 . . .", "G1!~7 . . . . . . G1 G1~4 . . . G1~4 . . .", "A1!~7 . . . . . . A1 A1~4 . . . A1~4 . . .", "C2!~7 . . . . . . C2 C2~4 . . . B1~4 . . ."]),
            ] },
            Part { sound: lead(), params: [Cutoff, Delay, Reverb], motion: 0.0, loud: -22.5, seqs: vec![
                bars("Answer", 85, &[], &[". . . . . . . . . . . . B4 D5 E5~2 .", ". . . . . . . . . . . . D5 B4 A4 G4"]),
                bars("Chorus Tune", 92, &[], &["B4!~6 . . . . . G4~2 . A4~4 . . . B4~4 . . .", "C5!~6 . . . . . B4~2 . A4~4 . . . G4~4 . . .", "B4!~6 . . . . . D5~2 . B4~4 . . . G4~4 . . .", "A4!~8 . . . . . . . D5~4 . . . Gb5~4 . . ."]),
                bars("Low Hook", 60, &[], &["E4! . G4 . A4 . G4 . . . . . . . . .", "E4! . G4 . A4 . B4 . A4 . G4 . . . . ."]),
                bars("Long Bends", 96, &[], &["E5!~12 . . . . . . . . . . . D5~4 . . .", "C5~12 . . . . . . . . . . . B4~4 . . .", "D5~16 . . . . . . . . . . . . . . .", "A4~8 . . . . . . . B4~8 . . . . . . ."]),
                bars("Fast Licks", 70, &[], &["E5! D5 B4 A4 B4 D5 E5 G5 E5! D5 B4 D5 A4 B4 G4 A4", "E5! D5 B4 A4 G4 A4 B4 D5 E5~4 . . . G5~4 . . ."]),
                bars("Solo", 90, &[], &["E5!~3 . . G5~3 . . A5~2 . B5~6 . . . . . A5 G5", "D5!~3 . . E5~3 . . G5~2 . D5~4 . . . B4~4 . . .", "A5!~4 . . . G5 E5 G5~2 . E5 D5 E5~2 . D5 B4 A4 .", "G5!~6 . . . . . E5~2 . D5~4 . . . B4~4 . . ."]),
            ] },
            Part { sound: organ(), params: [Cutoff, Reverb, Release], motion: 0.0, loud: -25.0, seqs: vec![
                strum("Pedal Chord", 98, "X---------------", org, &["E", "E"]),
                strum("Chorus Organ", 98, "X-----------x---", org, &["E", "C", "G", "D"]),
                strum("Chops", 50, "....x..x....x...", org, &["E", "A"]),
                strum("Long Organ", 98, "X---------------", org, &["E", "C", "G", "D"]),
                bars("Stop Organ", 60, org, &["[E]! . . [E]! . . [G]! . . . . . . . . .", "[A]! . . [A]! . . [D]! . . [E]! . . . . . ."]),
                strum("Half Time Organ", 98, "X-------x-------", org, &["E", "G", "A", "C"]),
            ] },
        ],
        kit: |p| { p.filter.enabled = false; p.fx.comp_amount = 0.40; p.fx.slot1 = fx(InsertFxType::Drive, 0.22, 0.25, 0.75, 0.55); sends(p, 0.16, 0.0); },
        drums: on_off([
            beat("Straight Rock", &[(KICK, "X.....x.X.x....."), (SNARE, "....X.......X..."), (HAT, "X.x.X.x.X.x.X.x.")]),
            beat("Chorus Ride", &[(KICK, "X.....x.X.x...x."), (SNARE, "....X.......X..."), (OPEN, "X...X...X...X..."), (CYMBAL, "X...............")]),
            beat("Verse", &[(KICK, "X.......X.x....."), (SNARE, "....X.......X..."), (HAT, "x.o.x.o.x.o.x.o.")]),
            beat("Sticks", &[(HAT, "x...x...x...x..."), (KICK, "x...............")]),
            beat("Stops", &[(KICK, "X..X..X........."), (SNARE, "X..X..X.......xx"), (CYMBAL, "X..............."), (HAT, "........x.x.x...")]),
            beat("Half Time", &[(KICK, "X......xX.x....."), (SNARE, "........X......."), (OPEN, "X...X...X...X...")]),
            beat("Tom Tom", &[(HAT, "x...x...x...x.x."), (KICK, "X...X...X...X..."), (LOW_TOM, "X.xxX.xxX.xx...."), (HIGH_TOM, "............X.xx"), (SNARE, "....X.......X...")]),
            beat("Flat Out", &[(KICK, "X.x...x.X.x...x."), (SNARE, "..x...x...x...xx"), (OPEN, "X...X...X...X..."), (CYMBAL, "X.......X.......")]),
        ], [0.95, 0.85, 0.4, 0.42, 0.40, 0.70, 0.65, 0.42, 0.5, 0.4, 0.4], 0.0),
        drums_loud: -15.5,
        voices: vec![lead(), clean, organ(), named("Warehouse Piano"), named("Attic Upright"), named("Diner Reeds")],
        voices_loud: -19.5,
        reverb: (0.62, 0.45), feedback: 0.35,
        hours: [
            ([Some(3), None, None, Some(3), Some(3)], 1, -0.06),
            ([Some(0), Some(0), None, None, Some(0)], 0, 0.0),
            ([Some(2), Some(2), Some(2), None, Some(2)], 0, -0.04),
            ([Some(1), Some(1), Some(1), Some(1), Some(1)], 0, 0.04),
            ([Some(4), Some(4), None, Some(4), Some(4)], 2, 0.0),
            ([Some(5), Some(5), Some(5), Some(5), Some(5)], 0, 0.04),
            ([Some(1), Some(1), Some(3), Some(1), Some(7)], 0, 0.06),
            ([Some(0), Some(0), Some(0), Some(0), Some(6)], 0, 0.02),
        ],
        ceiling: -13.5,
    }
}

// ==================== POP ====================

/// C major, 104: C G Am F, and a tune to whistle.
fn pop() -> Demo {
    const BPM: f32 = 104.0;
    let ch: &[(&str, &str)] = &[("C", "C3+G3+C4+E4"), ("G", "B2+G3+B3+D4"), ("Am", "A2+E3+C4+E4"), ("F", "F2+F3+A3+C4"), ("Dm", "D3+F3+A3+D4")];
    let high: &[(&str, &str)] = &[("C", "E4+G4+C5"), ("G", "D4+G4+B4"), ("Am", "E4+A4+C5"), ("F", "F4+A4+C5"), ("Dm", "D4+F4+A4")];
    let piano = {
        let mut p = named("Ballad Eighty-Seven");
        p.name = "Living Room Keys".into();
        p.synth.stereo_width = 0.8;
        p
    };
    let bass = make_sound("Rubber Sole", "Bass", &[(ENV, 0.24, CUT), (VEL, 0.12, CUT), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Saw, Some(Sine), 0.8, 4.0, 0.1);
        p.synth.sub_level = 0.45;
        filt(p, Ladder, Lp24Resonant, -1.0, 420.0, 0.12, 12);
        (p.env1, p.env2) = (env(2.0, 700.0, 0.60, 80.0), env(1.0, 180.0, 0.1, 90.0));
        p.fx.comp_amount = 0.40;
        sends(p, 0.02, 0.0);
    });
    let pluck = make_sound("Postcard Pluck", "Pluck", &[(ENV, 0.34, CUT), (VEL, 0.18, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.5, 9.0, 0.9);
        filt(p, Lp24Resonant, PeakTilt, -1.0, 1300.0, 0.16, 6);
        (p.env1, p.env2) = (env(1.0, 260.0, 0.0, 220.0), env(1.0, 180.0, 0.0, 160.0));
        p.fx.slot1 = echo(BPM, 0.75, 0.28, 0.42, 0.6);
        sends(p, 0.28, 0.0);
    });
    let choir = make_sound("Summer Voices", "Pad", &[(ENV, 0.12, CUT), (L1, 0.004, ModDest::Pitch), (L2, 0.25, ModDest::FilterMorph), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Saw, Some(Saw), 1.0, 15.0, 1.0);
        filt(p, FormantOo, FormantAh, 0.1, 1500.0, 0.10, 6);
        (p.env1, p.env2) = (env(60.0, 1200.0, 0.85, 600.0), env(80.0, 900.0, 0.5, 500.0));
        (p.lfo1, p.lfo2) = (lfo(LfoWave::Sine, 4.8), lfo(LfoWave::Triangle, 0.15));
        p.fx.slot1 = fx(InsertFxType::Chorus, 0.40, 0.2, 0.55, 0.75);
        sends(p, 0.42, 0.06);
    });
    let whistle = make_sound("Front Porch Whistle", "Lead", &[(L1, 0.008, ModDest::Pitch), (VEL, 0.15, CUT)], |p| {
        osc(p, Sine, Some(Sine), 0.25, 0.0, 0.3);
        (p.synth.osc_b_semi, p.synth.noise_level) = (12.0, 0.04);
        mono(p, 45.0);
        filt(p, Lp12Classic, PeakTilt, -1.0, 4200.0, 0.05, 6);
        p.env1 = env(18.0, 400.0, 0.85, 200.0);
        (p.lfo1, p.lfo1.delay_ms) = (lfo(LfoWave::Sine, 5.2), 220.0);
        p.fx.slot1 = echo(BPM, 0.5, 0.20, 0.30, 0.6);
        sends(p, 0.34, 0.0);
    });
    Demo {
        name: "Postcard Summer", description: "Piano, a rubber bass and a tune to whistle: verse, build and a chorus with everybody.", style: "Pop", key: "C", scale: "Major", bpm: BPM, quant: PerfQuant::Bar,
        parts: [
            Part { sound: piano, params: [Cutoff, Reverb, Release], motion: 0.0, loud: -20.0, seqs: vec![
                strum("Verse Chords", 95, "X-------x-----x-", ch, &["C", "G", "Am", "F"]),
                strum("Chorus Push", 80, "X--x--x---x-x---", ch, &["C", "G", "Am", "F"]),
                strum("Walking Quarters", 70, "X---x---x---x---", ch, &["Am", "F", "C", "G"]),
                strum("Bridge", 98, "X---------------", ch, &["F", "G", "Am", "Dm"]),
                strum("Off the Beat", 45, "..x...x...x...x.", ch, &["C", "G", "Am", "F"]),
                strum("Two Chords", 95, "X-----x-x-------", ch, &["F", "C"]),
            ] },
            Part { sound: bass, params: [Cutoff, Resonance, Density], motion: 0.0, loud: -19.0, seqs: vec![
                bars("Verse Roots", 90, &[], &["C2!~6 . . . . . C2~2 . C2~4 . . . G1~4 . . .", "G1!~6 . . . . . G1~2 . G1~4 . . . B1~4 . . .", "A1!~6 . . . . . A1~2 . A1~4 . . . E1~4 . . .", "F1!~6 . . . . . F1~2 . F1~4 . . . G1~4 . . ."]),
                bars("Chorus Bounce", 65, &[], &["C2! . . C2 . . C2 . . . C2 . G1 . A1 .", "G1! . . G1 . . G1 . . . G1 . D2 . B1 .", "A1! . . A1 . . A1 . . . A1 . E2 . C2 .", "F1! . . F1 . . F1 . . . F1 . A1 . G1 ."]),
                bars("Quarters", 70, &[], &["A1! . . . A1 . . . A1 . . . C2 . . .", "F1! . . . F1 . . . F1 . . . A1 . . .", "C2! . . . C2 . . . C2 . . . B1 . . .", "G1! . . . G1 . . . G1 . . . G1 . B1 ."]),
                bars("Bridge Low", 98, &[], &["F1!~16 . . . . . . . . . . . . . . .", "G1~16 . . . . . . . . . . . . . . .", "A1~16 . . . . . . . . . . . . . . .", "D2~8 . . . . . . . G1~8 . . . . . . ."]),
                bars("Octaves", 55, &[], &["C2! . C3 . C2 . C3 . C2 . C3 . C2 . C3 .", "G1! . G2 . G1 . G2 . G1 . G2 . G1 . G2 .", "A1! . A2 . A1 . A2 . A1 . A2 . A1 . A2 .", "F1! . F2 . F1 . F2 . F1 . F2 . G1 . G2 ."]),
                bars("Two Roots", 90, &[], &["F1!~6 . . . . . F1~2 . F1~8 . . . . . . .", "C2!~6 . . . . . C2~2 . C2~8 . . . . . . ."]),
            ] },
            Part { sound: pluck, params: [Cutoff, Delay, Density], motion: 0.12, loud: -24.0, seqs: vec![
                bars("Little Steps", 50, &[], &["E4! . G4 . C5 . G4 . E4 . G4 . C5 . D5 .", "D4! . G4 . B4 . G4 . D4 . G4 . B4 . D5 .", "E4! . A4 . C5 . A4 . E4 . A4 . C5 . E5 .", "F4! . A4 . C5 . A4 . F4 . A4 . C5 . D5 ."]),
                bars("Chorus Sparkle", 42, &[], &["C5! E5 G5 E5 C5 E5 G5 E5 C5! E5 G5 E5 C5 E5 G5 A5", "B4! D5 G5 D5 B4 D5 G5 D5 B4! D5 G5 D5 B4 D5 G5 A5", "C5! E5 A5 E5 C5 E5 A5 E5 C5! E5 A5 E5 C5 E5 A5 G5", "C5! F5 A5 F5 C5 F5 A5 F5 C5! F5 A5 F5 D5 E5 F5 G5"]),
                bars("Taps", 40, &[], &["A4! . . A4 . . C5 . . . E5 . . . C5 .", "A4! . . A4 . . C5 . . . F5 . . . C5 .", "G4! . . G4 . . C5 . . . E5 . . . C5 .", "G4! . . G4 . . B4 . . . D5 . . . B4 ."]),
                bars("Rising", 60, &[], &["F4 . A4 . C5 . F5 . . . . . . . . .", "G4 . B4 . D5 . G5 . . . . . . . . .", "A4 . C5 . E5 . A5 . . . . . . . . .", "D5 . F5 . A5 . F5 . D5 . B4 . G4 . B4 ."]),
                bars("Morse of Love", 38, &[], &["G5! G5 . G5 . G5 . . G5 . E5 . . . . .", "G5! G5 . G5 . G5 . . G5 . D5 . . . . .", "A5! A5 . A5 . A5 . . A5 . E5 . . . . .", "A5! A5 . A5 . A5 . . G5 . F5 . E5 . D5 ."]),
                bars("Two Drops", 60, &[], &["A5 . . F5 . . C5 . . . . . . . . .", "G5 . . E5 . . C5 . . . . . . . . ."]),
            ] },
            Part { sound: choir, params: [Cutoff, Resonance, Reverb], motion: 0.0, loud: -24.5, seqs: vec![
                strum("Humming", 98, "X---------------", high, &["C", "G", "Am", "F"]),
                strum("Everybody", 92, "X-----x-----x---", high, &["C", "G", "Am", "F"]),
                strum("Behind", 98, "X---------------", high, &["Am", "F", "C", "G"]),
                strum("Bridge Voices", 98, "X-------x-------", high, &["F", "G", "Am", "Dm"]),
                bars("Tune", 90, &[], &["G4!~4 . . . E4~2 . G4~2 . C5~6 . . . . . B4~2 .", "D5!~4 . . . B4~2 . D5~2 . G4~8 . . . . . . .", "C5!~4 . . . A4~2 . C5~2 . E5~6 . . . . . D5~2 .", "C5!~4 . . . A4~4 . . . F4~4 . . . G4~4 . . ."]),
                strum("Two Clouds", 98, "X---------------", high, &["F", "C"]),
            ] },
        ],
        kit: |p| { p.filter.enabled = false; p.fx.comp_amount = 0.35; sends(p, 0.12, 0.0); },
        drums: on_off([
            beat("Verse Beat", &[(KICK, "X.......X.x....."), (RIM, "....x.......x..."), (HAT, "x.o.x.o.x.o.x.o.")]),
            beat("Chorus Beat", &[(KICK, "X..x..x.X..x..x."), (SNARE, "....X.......X..."), (CLAP, "....x.......x..."), (HAT, "x.x.x.x.x.x.x.x."), (SHAKER, "o.o.X.o.o.o.X.o.")]),
            beat("Four on Paper", &[(KICK, "X...X...X...X..."), (CLAP, "....x.......x..."), (SHAKER, "o.o.o.o.o.o.o.o.")]),
            beat("Bridge Brush", &[(SHAKER, "o.g.o.g.o.g.o.g."), (KICK, "x...............")]),
            beat("Party", &[(KICK, "X...X...X...X..."), (SNARE, "....X.......X..."), (OPEN, "..x...x...x...x."), (SHAKER, "oo.ooo.ooo.ooo.o"), (CYMBAL, "X...............")]),
            beat("Clap Along", &[(CLAP, "....X.......X.x."), (KICK, "X.......X......."), (RIM, "..........x.....")]),
            beat("Build", &[(SNARE, "x...x...x.x.xxxx"), (KICK, "X...X...X...X...")]),
            beat("Last Chorus", &[(KICK, "X..x..x.X..x..xx"), (SNARE, "....X.......X..x"), (CLAP, "....x.......x..."), (OPEN, "..x...x...x...x."), (HAT, "x.x.x.x.x.x.x.x."), (CYMBAL, "X.......X.......")]),
        ], [0.92, 0.70, 0.55, 0.38, 0.34, 0.55, 0.5, 0.38, 0.50, 0.4, 0.42], 0.08),
        drums_loud: -17.5,
        voices: vec![whistle, named("Sunrise Supersaw"), named("Celesta Cabinet"), named("Suitcase Tines"), named("Nylon Evening"), named("Thumb Kalimba")],
        voices_loud: -20.0,
        reverb: (0.70, 0.45), feedback: 0.38,
        hours: [
            ([Some(0), None, None, None, Some(3)], 0, -0.06),
            ([Some(0), Some(0), Some(0), None, Some(0)], 0, 0.0),
            ([Some(2), Some(2), Some(2), Some(2), Some(2)], 0, 0.02),
            ([Some(1), Some(1), Some(1), Some(1), Some(1)], 0, 0.04),
            ([Some(3), Some(3), Some(3), Some(3), Some(5)], 4, -0.02),
            ([Some(4), Some(4), Some(4), Some(4), Some(4)], 1, 0.05),
            ([Some(1), Some(4), Some(1), Some(4), Some(7)], 1, 0.07),
            ([Some(5), Some(5), Some(5), Some(5), None], 2, -0.05),
        ],
        ceiling: -14.0,
    }
}

// ==================== FUNK ====================

/// D dorian, 106: a clavinet, a slapped bass, brass that answers. Almost all on one chord.
fn funk() -> Demo {
    const BPM: f32 = 106.0;
    let br: &[(&str, &str)] = &[("Dm", "F4+A4+C5+E5"), ("G", "F4+B4+D5"), ("Em", "G4+B4+D5"), ("F", "A4+C5+E5"), ("A", "G4+Db5+E5")];
    let clav = {
        let mut p = named("Backbeat Clav");
        p.name = "Pocket Clav".into();
        p
    };
    let bass = make_sound("Thumb and Pop", "Bass", &[(ENV, 0.42, CUT), (VEL, 0.26, CUT), (ModSource::Env3, 0.05, ModDest::Pitch), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.6, 3.0, 0.1);
        (p.synth.sub_level, p.synth.pulse_width) = (0.40, 0.35);
        mono(p, 30.0);
        filt(p, Ladder, PeakTilt, -0.7, 430.0, 0.30, 6);
        p.filter.drive = 0.25;
        (p.env1, p.env2, p.env3) = (env(1.0, 420.0, 0.35, 60.0), env(0.5, 95.0, 0.05, 60.0), env(0.5, 18.0, 0.0, 10.0));
        p.fx.comp_amount = 0.50;
        sends(p, 0.03, 0.0);
    });
    let wah = make_sound("Quack Guitar", "Guitar", &[(ENV, 0.30, CUT), (L1, 0.22, CUT), (VEL, 0.20, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.5, 3.0, 0.3);
        p.synth.pulse_width = 0.25;
        filt(p, Bp12Vocal, FormantAh, -0.6, 1100.0, 0.45, 6);
        (p.env1, p.env2) = (env(1.0, 140.0, 0.0, 60.0), env(6.0, 90.0, 0.0, 60.0));
        p.lfo1 = lfo(LfoWave::Triangle, 0.9);
        p.fx.slot1 = fx(InsertFxType::Phaser, 0.30, 0.10, 0.5, 0.3);
        sends(p, 0.14, 0.0);
    });
    let brass = |name: &str, cat: &str| make_sound(name, cat, &[(ENV, 0.36, CUT), (VEL, 0.20, CUT), (ModSource::Env3, -0.06, ModDest::Pitch), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Saw, Some(Saw), 0.9, 11.0, 0.8);
        p.synth.analog_drift = 0.4;
        filt(p, Lp24Resonant, PeakTilt, -0.8, 900.0, 0.10, 6);
        (p.env1, p.env2, p.env3) = (env(9.0, 400.0, 0.80, 80.0), env(16.0, 180.0, 0.55, 90.0), env(0.5, 40.0, 0.0, 20.0));
        p.fx.comp_amount = 0.30;
        sends(p, 0.24, 0.0);
    });
    Demo {
        name: "Corner Pocket", description: "Clavinet, a slapped bass and brass that answers: one chord, and everything is in the sixteenths.", style: "Funk", key: "D", scale: "Dorian", bpm: BPM, quant: PerfQuant::Bar,
        parts: [
            Part { sound: clav, params: [Cutoff, Resonance, Density], motion: 0.10, loud: -21.5, seqs: vec![
                bars("Main Clav", 45, &[], &["D3! . D4+F4 D3 . C4+E4 . D3 . D4+F4 . D3 C4+E4 . A3 C4", "D3! . D4+F4 D3 . C4+E4 . D3 . F4+A4 . D3 D4+F4 . C4 A3"]),
                bars("Scratch", 25, &[], &["D4+F4! D4 . D4+F4 . D4 D4+F4 . D4+F4! D4 . D4+F4 . D4 C4+E4 D4", "D4+F4! D4 . D4+F4 . D4 D4+F4 . F4+A4! D4 . F4+A4 . D4 C4+E4 D4"]),
                bars("Turnaround", 50, &[], &["D3! . D4+F4 D3 . C4+E4 . D3 . D4+F4 . D3 . . . .", "G3! . F4+B4 G3 . F4+A4 . G3 . F4+B4 . G3 . . . .", "E3! . D4+G4 E3 . D4+G4 . E3 . D4+G4 . E3 . . . .", "A3! . Db4+G4 A3 . Db4+G4 . A3 . E4+G4 . Db4+G4 . E4 . ."]),
                bars("Bridge", 60, &[], &["F3! . . A3+C4 . . E4 . F3 . A3+C4 . . . G3 .", "E3! . . G3+B3 . . D4 . E3 . G3+B3 . . . F3 .", "D3! . . F3+A3 . . C4 . D3 . F3+A3 . . . C3 .", "G3! . . B3+D4 . . F4 . A3! . . Db4+G4 . . E4 ."]),
                bars("One Hit", 40, &[], &["D3+D4+F4! . . . . . . . . . . . . . C4 D4"]),
                bars("Low Growl", 55, &[], &["D2! . . D2 F2 . G2 . . A2 . C3 . D3 . .", "D2! . . D2 F2 . G2 . Ab2 . G2 . F2 . C2 ."]),
            ] },
            Part { sound: bass, params: [Cutoff, Resonance, Density], motion: 0.0, loud: -18.5, seqs: vec![
                bars("On the One", 60, &[], &["D1! . . D2 . . C2 D2 . . A1 . C2 . D1 .", "D1! . . D2 . . F2 . . D2 . C2 . A1 C2 ."]),
                bars("Popping", 45, &[], &["D1! . D2 . D1 D1 . D2 . D1 . C2 D2 . A1 C2", "D1! . D2 . D1 D1 . D2 . F1 . F2 G1 . G2 A1"]),
                bars("Turnaround Low", 60, &[], &["D1! . . D2 . . C2 . D1 . . . A1 . C2 .", "G1! . . G2 . . F2 . G1 . . . D2 . F2 .", "E1! . . E2 . . D2 . E1 . . . B1 . D2 .", "A1! . . A2 . . G2 . A1 . . . E2 . Db2 ."]),
                bars("Bridge Walk", 75, &[], &["F1! . . F1 . . C2 . F1 . . . A1 . G1 .", "E1! . . E1 . . B1 . E1 . . . G1 . F1 .", "D1! . . D1 . . A1 . D1 . . . F1 . Gb1 .", "G1! . . G1 . . D2 . A1! . . A1 . . Db2 ."]),
                bars("Drop Out", 60, &[], &["D1! . . . . . . . . . . . . . A1 C2"]),
                bars("Unison", 60, &[], &["D1! . . D1 F1 . G1 . . A1 . C2 . D2 . .", "D1! . . D1 F1 . G1 . Ab1 . G1 . F1 . C1 ."]),
            ] },
            Part { sound: wah, params: [Cutoff, Resonance, Delay], motion: 0.20, loud: -25.0, seqs: vec![
                bars("Chicken", 40, &[], &["D4+A4! . D4 D4+A4 . D4 D4+A4 . . D4 D4+A4 . D4 D4+A4 . D4"]),
                bars("Chop on Two", 30, br, &[". . . . [Dm]! . . [Dm] . . . . [Dm]! . [Dm] ."]),
                bars("Single Notes", 45, &[], &["D4! . F4 . G4 . . A4 . . G4 . F4 . D4 .", "G4! . B4 . D5 . . B4 . . A4 . G4 . F4 .", "E4! . G4 . B4 . . G4 . . B4 . A4 . G4 .", "A4! . G4 . E4 . . Db4 . . E4 . G4 . A4 ."]),
                bars("Slow Quack", 80, &[], &["A4!~6 . . . . . G4~2 . A4~8 . . . . . . .", "G4!~6 . . . . . F4~2 . E4~8 . . . . . . .", "F4!~6 . . . . . E4~2 . D4~8 . . . . . . .", "D4!~8 . . . . . . . E4~8 . . . . . . ."]),
                bars("Scratching Only", 14, &[], &["D4! D4 D4 D4 D4! D4 D4 D4 D4! D4 D4 D4 D4! D4 D4 D4"]),
                bars("Unison High", 50, &[], &["D4! . . D4 F4 . G4 . . A4 . C5 . D5 . .", "D4! . . D4 F4 . G4 . Ab4 . G4 . F4 . C4 ."]),
            ] },
            Part { sound: brass("Alley Brass", "Brass"), params: [Cutoff, Reverb, Density], motion: 0.0, loud: -23.0, seqs: vec![
                bars("Answer", 55, br, &[". . . . . . . . . . . . . . . .", ". . . . . . . . . . [Dm]! . [Dm] . . ."]),
                bars("Stabs", 45, br, &["[Dm]! . . [Dm] . . . . . . . . . . . .", "[Dm]! . . [Dm] . . [G]!~4 . . . . . . . . ."]),
                bars("Turnaround Horns", 60, br, &["[Dm]!~6 . . . . . . . . . . . . . [Dm] .", "[G]!~6 . . . . . . . . . . . . . [G] .", "[Em]!~6 . . . . . . . . . . . . . [Em] .", "[A]!~6 . . . . . . . [A] . [A] . [A]! . . ."]),
                strum("Long Horns", 95, "X-----------x---", br, &["F", "Em", "Dm", "G"]),
                bars("Shout", 40, br, &["[Dm]! . . . . . . . . . . . . . . ."]),
                bars("Unison Horns", 55, &[], &["D4+D5! . . D4+D5 F4+F5 . G4+G5 . . A4+A5 . C5 . D5 . .", "D4+D5! . . D4+D5 F4+F5 . G4+G5 . Ab4+Ab5 . G4+G5 . F4+F5 . C4+C5 ."]),
            ] },
        ],
        kit: |p| { p.filter.enabled = false; p.fx.comp_amount = 0.45; sends(p, 0.07, 0.0); },
        drums: on_off([
            beat("Pocket", &[(KICK, "X.x....x..x....."), (SNARE, "....X..g.g..X..g"), (HAT, "xoxoxoxoxoxoxoxo")]),
            beat("Greasy", &[(KICK, "X..x..x...x..x.."), (SNARE, "....X..g.g.gX..g"), (HAT, "x.xox.xox.xox.x."), (OPEN, "..............x.")]),
            beat("Cowbell", &[(KICK, "X.x....x..x....."), (SNARE, "....X.......X..."), (HAT, "xoxoxoxoxoxoxoxo"), (9, "x...x..x..x.x...")]),
            beat("Bridge Ride", &[(KICK, "X.....x.X......."), (SNARE, "....X..g....X..g"), (CYMBAL, "x...o...x...o..."), (HAT, "....x.......x...")]),
            beat("Break", &[(KICK, "X.X.......XX...."), (SNARE, "....X..X.X..X..X"), (HAT, "x.x.x.x.x.x.x.x.")]),
            beat("Unison Hits", &[(KICK, "X..xx.x..x.x.x.."), (SNARE, "....X.......X..."), (HAT, "x...x...x...x...")]),
            beat("Hat Only", &[(HAT, "XoxoXoxoXoxoXox2"), (RIM, "....x.......x...")]),
            beat("Street Party", &[(KICK, "X.x....x..x..x.."), (SNARE, "....X..g.g..X.gg"), (HAT, "xoxoxoxoxoxoxoxo"), (OPEN, "..x.......x....."), (9, "x..x..x...x.x..."), (SHAKER, "o.o.X.o.o.o.X.o.")]),
        ], [0.90, 0.80, 0.5, 0.42, 0.36, 0.55, 0.5, 0.34, 0.50, 0.32, 0.40], 0.14),
        drums_loud: -16.5,
        voices: vec![brass("Solo Trumpet", "Brass").tap(|p| mono(p, 40.0)), named("Backbeat Clav"), named("Suitcase Tines"), named("Two Manuals"), named("Diner Reeds"), brass("Section Swell", "Brass").tap(|p| p.env1 = env(160.0, 700.0, 0.9, 200.0))],
        voices_loud: -19.5,
        reverb: (0.50, 0.50), feedback: 0.30,
        hours: [
            ([None, None, Some(4), None, Some(6)], 2, -0.04),
            ([Some(0), Some(0), Some(0), None, Some(0)], 2, 0.0),
            ([Some(1), Some(1), Some(1), Some(1), Some(1)], 0, 0.02),
            ([Some(2), Some(2), Some(2), Some(2), Some(2)], 0, 0.02),
            ([Some(3), Some(3), Some(3), Some(3), Some(3)], 2, 0.0),
            ([Some(4), Some(4), None, Some(4), Some(4)], 1, 0.0),
            ([Some(5), Some(5), Some(5), Some(5), Some(5)], 0, 0.05),
            ([Some(0), Some(1), Some(0), Some(0), Some(7)], 0, 0.05),
        ],
        ceiling: -14.0,
    }
}

trait Tap: Sized {
    fn tap(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}
impl Tap for ChannelProgram {}

// ==================== REGGAE ====================

/// A minor, 76: the guitar on the off beats, the organ bubbles, the bass says everything, the echo the rest.
fn reggae() -> Demo {
    const BPM: f32 = 76.0;
    let sk: &[(&str, &str)] = &[("Am", "A3+C4+E4"), ("Dm", "A3+D4+F4"), ("G", "G3+B3+D4"), ("F", "A3+C4+F4"), ("Em", "G3+B3+E4"), ("C", "G3+C4+E4")];
    let skank = make_sound("Upstroke", "Guitar", &[(ENV, 0.18, CUT), (VEL, 0.16, CUT), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.5, 5.0, 0.4);
        p.synth.pulse_width = 0.3;
        filt(p, Hp24Resonant, Lp12Classic, 0.55, 2300.0, 0.10, 6);
        (p.env1, p.env2) = (env(1.0, 110.0, 0.0, 70.0), env(0.5, 80.0, 0.0, 50.0));
        p.fx.slot1 = fx(InsertFxType::EqTilt, 1.0, 0.30, 0.56, 0.60);
        sends(p, 0.26, 0.10);
    });
    let bass = make_sound("Island Weight", "Bass", &[(ENV, 0.10, CUT), (VEL, 0.10, CUT), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Sine, Some(Saw), 0.22, 2.0, 0.0);
        p.synth.sub_level = 0.50;
        mono(p, 35.0);
        filt(p, Ladder, Lp24Resonant, -1.0, 260.0, 0.08, 12);
        (p.env1, p.env2) = (env(4.0, 1200.0, 0.65, 110.0), env(2.0, 220.0, 0.1, 120.0));
        p.fx.comp_amount = 0.40;
        sends(p, 0.0, 0.0);
    });
    let bubble = {
        let mut p = named("Chapel Drawbars");
        p.name = "Bubble Organ".into();
        p.env1 = env(3.0, 200.0, 0.55, 50.0);
        sends(&mut p, 0.20, 0.06);
        p
    };
    let melodica = |name: &str| make_sound(name, "Lead", &[(ENV, 0.12, CUT), (L1, 0.006, ModDest::Pitch), (L1, 0.08, ModDest::AmpLevel), (VEL, 0.16, CUT)], |p| {
        osc(p, Square, Some(Saw), 0.4, 6.0, 0.3);
        (p.synth.pulse_width, p.synth.noise_level) = (0.28, 0.03);
        filt(p, Bp12Vocal, Lp12Classic, 0.35, 1900.0, 0.12, 6);
        (p.env1, p.env2) = (env(35.0, 500.0, 0.8, 160.0), env(40.0, 400.0, 0.5, 200.0));
        (p.lfo1, p.lfo1.delay_ms) = (lfo(LfoWave::Sine, 5.0), 250.0);
        p.fx.slot1 = echo(BPM, 0.75, 0.40, 0.62, 0.40);
        sends(p, 0.36, 0.12);
    });
    let siren = make_sound("Dub Siren", "FX/Atmos", &[(L1, 0.42, ModDest::Pitch), (WHEEL, 0.4, ModDest::Lfo1Rate)], |p| {
        osc(p, Square, None, 0.0, 0.0, 0.2);
        filt(p, Lp24Resonant, PeakTilt, -1.0, 1600.0, 0.20, 6);
        p.env1 = env(5.0, 500.0, 0.8, 120.0);
        p.lfo1 = lfo(LfoWave::Triangle, 3.2);
        p.fx.slot1 = echo(BPM, 0.75, 0.50, 0.72, 0.35);
        sends(p, 0.45, 0.2);
    });
    Demo {
        name: "Sunday Dub", description: "Guitar on the off beats, an organ that bubbles and a bass that says everything. Then the echo takes over.", style: "Reggae", key: "A", scale: "Minor", bpm: BPM, quant: PerfQuant::Bar,
        parts: [
            Part { sound: skank, params: [Cutoff, Delay, Reverb], motion: 0.0, loud: -23.0, seqs: vec![
                strum("Skank", 45, "..X...X...X...X.", sk, &["Am", "Am", "Dm", "G"]),
                strum("Chorus Skank", 45, "..X...X...X...X.", sk, &["F", "G", "Am", "Am"]),
                strum("Double Chop", 35, "..Xx..Xx..Xx..Xx", sk, &["Am", "G"]),
                strum("Thrown Away", 40, "..X.............", sk, &["Am", "Dm"]),
                strum("Bridge Skank", 45, "..X...X...X...X.", sk, &["Dm", "Em", "F", "G"]),
                strum("Only Two", 45, "......X.......X.", sk, &["Am", "Am", "Dm", "G"]),
            ] },
            Part { sound: bass, params: [Cutoff, Release, Density], motion: 0.0, loud: -17.5, seqs: vec![
                bars("Heavy Verse", 85, &[], &[". . A1! . A1 . C2 . E2~3 . . D2 C2 . A1 .", ". . A1! . A1 . C2 . D2~3 . . C2 A1 . G1 .", ". . D2! . D2 . F2 . A1~3 . . D2 F2 . D2 .", "G1!~3 . . G1 B1 . D2 . G1~3 . . B1 G1 . Ab1 ."]),
                bars("Chorus Line", 85, &[], &["F1!~3 . . F1 A1 . C2 . F1~3 . . A1 C2 . A1 .", "G1!~3 . . G1 B1 . D2 . G1~3 . . B1 D2 . B1 .", "A1!~3 . . A1 C2 . E2 . A1~3 . . C2 E2 . C2 .", "A1!~3 . . E1 A1 . . . . . E1 . G1 . Ab1 ."]),
                bars("Steppers Bass", 75, &[], &["A1! . . A1 . . A1 . C2 . . C2 D2 . E2 .", "G1! . . G1 . . G1 . B1 . . B1 D2 . B1 ."]),
                bars("Two Drops", 90, &[], &["A1!~4 . . . . . . . . . E1 . G1 . A1 .", "D2!~4 . . . . . . . . . A1 . C2 . D2 ."]),
                bars("Bridge Line", 85, &[], &["D2!~3 . . D2 F2 . A2 . D2~3 . . F2 A2 . F2 .", "E2!~3 . . E2 G2 . B2 . E2~3 . . G2 B1 . E2 .", "F2!~3 . . F2 A2 . C3 . F2~3 . . C2 A1 . F1 .", "G1!~3 . . G1 B1 . D2 . G2~3 . . F2 D2 . B1 ."]),
                bars("Mostly Silence", 90, &[], &["A1!~3 . . . . . . . . . . . . . . .", ". . . . . . . . . . E1 . G1 . A1 .", "D2!~3 . . . . . . . . . . . . . . .", "G1!~3 . . . . . . . . . . . . . Ab1 ."]),
            ] },
            Part { sound: bubble, params: [Cutoff, Reverb, Delay], motion: 0.0, loud: -25.5, seqs: vec![
                strum("Bubble", 50, "..xx..xx..xx..xx", sk, &["Am", "Am", "Dm", "G"]),
                strum("Chorus Bubble", 50, "..xx..xx..xx..xx", sk, &["F", "G", "Am", "Am"]),
                strum("Shuffle", 45, "x.xx..x.x.xx..x.", sk, &["Am", "G"]),
                strum("Long Organ", 98, "X---------------", sk, &["Am", "Dm"]),
                strum("Bridge Bubble", 50, "..xx..xx..xx..xx", sk, &["Dm", "Em", "F", "G"]),
                strum("Wash", 98, "X---------------", sk, &["Am", "Am", "Dm", "G"]),
            ] },
            Part { sound: melodica("Yard Melodica"), params: [Cutoff, Delay, Reverb], motion: 0.0, loud: -24.0, seqs: vec![
                bars("Yard Tune", 88, &[], &["E5!~4 . . . D5~2 . C5~2 . A4~6 . . . . . . .", ". . . . . . C5~2 . D5~2 . C5~2 . A4~4 . . .", "F5!~4 . . . E5~2 . D5~2 . A4~6 . . . . . . .", "D5!~3 . . B4~3 . . G4~8 . . . . . . . . ."]),
                bars("Chorus Tune", 88, &[], &["C5!~4 . . . A4~2 . C5~2 . F5~6 . . . . . E5~2 .", "D5!~4 . . . B4~2 . D5~2 . G5~6 . . . . . . .", "E5!~8 . . . . . . . C5~4 . . . D5~4 . . .", "A4!~8 . . . . . . . . . . . . . . ."]),
                bars("Calls", 60, &[], &["A4! . C5 . D5 . . . . . . . . . . .", ". . . . . . . . D5! . B4 . G4 . . ."]),
                bars("One Shot", 50, &[], &["E5! . . . . . . . . . . . . . . .", ". . . . . . . . . . . . . . . ."]),
                bars("Bridge Tune", 88, &[], &["A4!~4 . . . D5~4 . . . F5~6 . . . . . . .", "G4!~4 . . . B4~4 . . . E5~6 . . . . . . .", "A4!~4 . . . C5~4 . . . F5~4 . . . A5~4 . . .", "G5!~8 . . . . . . . D5~4 . . . B4~4 . . ."]),
                bars("Far Away", 70, &[], &[". . . . . . . . E5! . D5 . C5 . A4 .", ". . . . . . . . . . . . . . . .", ". . . . . . . . F5! . E5 . D5 . A4 .", ". . . . . . . . . . . . . . . ."]),
            ] },
        ],
        kit: |p| { p.filter.enabled = false; p.fx.comp_amount = 0.30; sends(p, 0.16, 0.08); },
        drums: on_off([
            beat("One Drop", &[(KICK, "....X.......X..."), (RIM, "....X.......X.g."), (HAT, "x.o.x.o.x.o.x.oo")]),
            beat("Rockers", &[(KICK, "X...X...X...X..."), (RIM, "....X..g....X..."), (HAT, "x.oox.oox.oox.oo")]),
            beat("Steppers", &[(KICK, "X...X...X...X..."), (SNARE, "....X.......X..."), (HAT, "o.x.o.x.o.x.o.x."), (OPEN, "......x.......x.")]),
            beat("Dub Drop", &[(KICK, "....X.......X..."), (RIM, "....X..........g")]),
            beat("Bridge Drop", &[(KICK, "....X.......X..."), (SNARE, "....X.......X..."), (HAT, "x.o.x.o.x.o.x.o."), (SHAKER, "..o...o...o...o.")]),
            beat("Empty Yard", &[(RIM, "....x..........."), (SHAKER, "o...o...o...o...")]),
            beat("Tom Fill", &[(HIGH_TOM, "X.xX.x.........."), (LOW_TOM, "......X.xX.x...."), (KICK, "............X..."), (CYMBAL, "............X...")]),
            beat("Nyabinghi", &[(LOW_TOM, "X..X....X..X...."), (HIGH_TOM, "......x.o.....xo"), (SHAKER, "o.o.o.o.o.o.o.o.")]),
        ], [0.95, 0.62, 0.5, 0.36, 0.34, 0.60, 0.55, 0.38, 0.72, 0.4, 0.36], 0.12),
        drums_loud: -18.0,
        voices: vec![melodica("Melodica, Close"), named("Chapel Drawbars"), named("Diner Reeds"), siren, named("Rosewood Bars"), named("Suitcase Tines")],
        voices_loud: -20.0,
        reverb: (0.78, 0.35), feedback: 0.58,
        hours: [
            ([Some(3), None, None, Some(3), Some(5)], 0, -0.04),
            ([Some(0), Some(0), None, None, Some(0)], 0, 0.0),
            ([Some(0), Some(0), Some(0), Some(0), Some(0)], 0, 0.0),
            ([Some(1), Some(1), Some(1), Some(1), Some(1)], 0, 0.03),
            ([Some(4), Some(4), Some(4), Some(4), Some(4)], 1, 0.0),
            ([Some(2), Some(2), Some(2), Some(2), Some(2)], 0, 0.04),
            ([Some(3), Some(3), None, Some(5), Some(3)], 3, 0.02),
            ([Some(5), Some(5), Some(5), Some(3), Some(7)], 4, -0.04),
        ],
        ceiling: -14.0,
    }
}

// ==================== TECHNO ====================

/// F minor, 133: a kick, the rumble under it, one chord with its echo and a filter that opens.
fn techno() -> Demo {
    const BPM: f32 = 133.0;
    let stab = make_sound("Tunnel Chord", "Synth", &[(ENV, 0.34, CUT), (L2, 0.16, CUT), (WHEEL, 0.40, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.6, 9.0, 0.7);
        filt(p, Lp24Resonant, Bp12Vocal, -0.5, 800.0, 0.30, 6);
        (p.env1, p.env2) = (env(1.0, 240.0, 0.0, 180.0), env(1.0, 160.0, 0.0, 140.0));
        p.lfo2 = lfo(LfoWave::Triangle, 0.06);
        p.fx.slot1 = echo(BPM, 0.75, 0.46, 0.68, 0.35);
        p.fx.slot2 = fx(InsertFxType::Phaser, 0.30, 0.04, 0.6, 0.5);
        sends(p, 0.42, 0.0);
    });
    let rumble = make_sound("Under the Floor", "Bass", &[(ENV, 0.22, CUT), (VEL, 0.16, CUT), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Sine, Some(Saw), 0.25, 3.0, 0.0);
        (p.synth.sub_level, p.synth.noise_level) = (0.45, 0.03);
        mono(p, 0.0);
        filt(p, Ladder, Lp24Resonant, -1.0, 210.0, 0.22, 12);
        p.filter.drive = 0.5;
        (p.env1, p.env2) = (env(6.0, 170.0, 0.35, 60.0), env(2.0, 110.0, 0.0, 70.0));
        p.fx.slot1 = fx(InsertFxType::Drive, 0.50, 0.55, 0.30, 0.50);
        p.fx.comp_amount = 0.55;
        sends(p, 0.05, 0.0);
        pump(p, 0.75);
    });
    let acid = || make_sound("Silver Worm", "Bass", &[(ENV, 0.40, CUT), (VEL, 0.25, CUT), (L2, 0.18, CUT), (WHEEL, 0.40, CUT)], |p| {
        osc(p, Saw, None, 0.0, 0.0, 0.0);
        mono(p, 60.0);
        filt(p, Ladder, Lp24Resonant, -1.0, 520.0, 0.78, 12);
        p.filter.drive = 0.4;
        (p.env1, p.env2) = (env(1.0, 400.0, 0.5, 40.0), env(1.0, 180.0, 0.0, 80.0));
        p.lfo2 = lfo(LfoWave::Sine, 0.045);
        p.fx.slot1 = fx(InsertFxType::Drive, 0.55, 0.60, 0.60, 0.42);
        p.fx.slot2 = echo(BPM, 0.75, 0.20, 0.40, 0.5);
        sends(p, 0.16, 0.0);
    });
    let metal = make_sound("Sheet Metal", "FX/Atmos", &[(ENV, 0.20, CUT), (VEL, 0.25, ModDest::SynthFmAmount), (L1, 0.45, ModDest::Pan), (L2, 0.12, ModDest::SynthFmRatio)], |p| {
        bell(p, 0.42, 3.37);
        filt(p, Bp12Vocal, CombMetallic, -0.1, 2600.0, 0.25, 6);
        (p.env1, p.env2) = (env(1.0, 180.0, 0.0, 160.0), env(1.0, 120.0, 0.0, 100.0));
        (p.lfo1, p.lfo2) = (lfo(LfoWave::SampleHold, 6.6), lfo(LfoWave::Triangle, 0.05));
        p.fx.slot1 = echo(BPM, 0.5, 0.36, 0.55, 0.5);
        sends(p, 0.44, 0.0);
    });
    let sweep = make_sound("Extractor Fan", "FX/Atmos", &[(WHEEL, 0.60, CUT), (L2, 0.40, CUT), (KEY, 0.40, CUT)], |p| {
        osc(p, Noise, None, 0.0, 0.0, 1.0);
        filt(p, Bp12Vocal, Hp24Resonant, -0.4, 900.0, 0.45, 6);
        p.env1 = env(900.0, 1500.0, 0.9, 1800.0);
        p.lfo2 = lfo(LfoWave::Sine, 0.11);
        p.fx.slot1 = fx(InsertFxType::Flanger, 0.45, 0.04, 0.8, 0.6);
        sends(p, 0.50, 0.0);
    });
    Demo {
        name: "Tunnel Nine", description: "A kick, the rumble under it, one chord and its echo. The acid line does the rest, with your hand on the cutoff.", style: "Techno", key: "F", scale: "Minor", bpm: BPM, quant: PerfQuant::Bar,
        parts: [
            Part { sound: stab, params: [Cutoff, Resonance, Delay], motion: 0.16, loud: -22.0, seqs: vec![
                bars("One Chord", 40, &[("F", "F3+Ab3+C4+Eb4")], &[". . . [F]! . . . . . . [F] . . . . ."]),
                bars("Two Against Three", 40, &[("F", "F3+Ab3+C4+Eb4")], &["[F]! . . [F] . . [F] . . [F] . . [F] . . ."]),
                bars("Slide Down", 45, &[("F", "F3+Ab3+C4+Eb4"), ("E", "Eb3+Gb3+Bb3+Db4")], &["[F]! . . . . . [F] . . . . . . . . .", ". . . . . . [E]! . . . . . [F] . . ."]),
                bars("Every Off", 30, &[("F", "F3+C4+Eb4+G4")], &[". . [F] . . . [F] . . . [F] . . . [F] ."]),
                held("Tunnel Air", Div1_1, &[("F3+C4+Eb4+Ab4", 2), ("F3+Bb3+Db4+Ab4", 2)]),
                line("Eleven", Div1_16, 40, "F3+Ab3+C4+Eb4! . . . F3+Ab3+C4 . . F3+Ab3+C4+Eb4 . . ."),
            ] },
            Part { sound: rumble, params: [Cutoff, Drive, Density], motion: 0.0, loud: -18.0, seqs: vec![
                bars("Rumble", 85, &[], &[". F1 F1 F1 . F1 F1 F1 . F1 F1 F1 . F1 F1 F1"]),
                bars("Off Beat", 70, &[], &[". . F1! . . . F1! . . . F1! . . . F1! ."]),
                bars("Gallop", 70, &[], &[". . F1! F1 . . F1! F1 . . F1! F1 . . F1! Ab1"]),
                bars("Low Step", 80, &[], &[". F1 . F1 . F1 F1 . . F1 . F1 . Ab1 . Eb1", ". F1 . F1 . F1 F1 . . F1 . F1 . Gb1 . F1"]),
                held("Drone", Div1_1, &[("F1", 4)]),
                bars("Sixteen", 60, &[], &["F1 F1 F1! F1 F1 F1 F1! F1 F1 F1 F1! F1 F1 F1 Ab1! F1"]),
            ] },
            Part { sound: acid(), params: [Cutoff, Resonance, Density], motion: 0.26, loud: -22.5, seqs: vec![
                bars("Worm", 60, &[], &["F2! F2 F3 F2 Ab2~2 . F2 C3 F2! F2 Eb3~2 . F2 Gb2 F2 C2"]),
                bars("Climber", 60, &[], &["F2! . F2 Ab2~2 . F2 C3 . F2! . Eb3 F3~2 . Eb3 C3 .", "F2! . F2 Ab2~2 . F2 C3 . Gb3! . F3 Eb3~2 . C3 Ab2 ."]),
                bars("Two Notes", 45, &[], &["F2! . F2 F3 . F2 . F2 F3! . F2 . F2 F3 . F2"]),
                line("Thirteen", Div1_16, 55, "F2! F2 . F3 F2 . Ab2 F2 . C3~2 . Eb3 F2"),
                bars("Squelch", 50, &[], &["F3! . . F3 . . F3 . . . Eb3~2 . F3 . . ."]),
                random_line("Lost Worm", "F2 F3?70 Ab2 F2 C3?60 F2 Eb3?50 F2 Gb3?40 F2 F3 ."),
            ] },
            Part { sound: metal, params: [Cutoff, Delay, Density], motion: 0.0, loud: -27.0, seqs: vec![
                bars("Pipes", 35, &[], &[". . . . . C5 . . . . . . . Eb5?60 . ."]),
                line("Seven", Div1_16, 30, "F5! . . C5 . Ab5?60 ."),
                bars("Rails", 22, &[], &["C6 . C6 C6 . C6 . C6 C6 . C6 . C6 C6 . C6"]),
                bars("Alarm", 60, &[], &["F5! . Gb5 . F5 . Gb5 . F5 . Gb5 . F5 . Gb5 ."]),
                at("Far Door", Div1_4, 4, 80, &[], &["F4! . . .", ". . . .", ". . C4 .", ". . . ."]),
                line("Five", Div1_16, 30, "Eb5! . Ab5 . ."),
            ] },
        ],
        kit: |p| { p.filter.enabled = false; p.fx.comp_amount = 0.45; p.fx.slot1 = fx(InsertFxType::Drive, 0.35, 0.40, 0.75, 0.50); sends(p, 0.08, 0.0); },
        drums: on_off([
            beat("Kick", &[(KICK, "X...X...X...X...")]),
            beat("Kick and Hat", &[(KICK, "X...X...X...X..."), (OPEN, "..x...x...x...x.")]),
            beat("Warehouse", &[(KICK, "X...X...X...X..."), (OPEN, "..x...x...x...x."), (CLAP, "....x.......x..."), (HAT, "ogogogogogogogog")]),
            beat("No Kick", &[(HAT, "xoxoxoxoxoxoxoxo"), (RIM, "...x..x....x..x."), (SHAKER, "o.o.o.o.o.o.o.o.")]),
            beat("Rides", &[(KICK, "X...X...X...X..."), (CYMBAL, "..x...x...x...x."), (CLAP, "....X.......X..."), (HAT, "x.xox.xox.xox.xo")]),
            beat("Broken", &[(KICK, "X..x..X...x.X..."), (RIM, "..x..x.x..x..x.x"), (OPEN, "..x...x...x...x.")]),
            beat("Roll", &[(KICK, "X...X...X...X..."), (SNARE, "ggggoooooxxxxx22")]),
            beat("Full Tunnel", &[(KICK, "X...X...X...X..x"), (OPEN, "..X...X...X...X."), (CLAP, "....X.......X..."), (HAT, "xoxoxoxoxoxoxoxo"), (RIM, "...x..x....x..x."), (LOW_TOM, ".......x.....x..")]),
        ], [1.0, 0.50, 0.52, 0.36, 0.42, 0.5, 0.5, 0.34, 0.42, 0.4, 0.34], 0.0),
        drums_loud: -14.5,
        voices: vec![acid().tap(|p| p.name = "Worm in Hand".into()), sweep, named("Sunrise Supersaw"), named("Warehouse Piano"), named("Digital Frost"), named("Bronze Gong")],
        voices_loud: -20.0,
        reverb: (0.80, 0.40), feedback: 0.50,
        hours: [
            ([None, None, None, Some(0), Some(0)], 1, -0.04),
            ([None, Some(0), None, Some(1), Some(1)], 1, -0.02),
            ([Some(0), Some(0), None, Some(2), Some(2)], 0, 0.0),
            ([Some(0), Some(1), Some(2), None, Some(2)], 0, -0.03),
            ([Some(1), Some(2), Some(0), Some(1), Some(4)], 0, 0.04),
            ([Some(4), None, Some(5), Some(4), Some(3)], 1, -0.08),
            ([Some(3), Some(5), Some(1), Some(2), Some(7)], 2, 0.10),
            ([Some(2), Some(3), None, Some(5), Some(5)], 0, 0.0),
        ],
        ceiling: -12.5,
    }
}

fn random_line(name: &str, text: &str) -> PerfSeq {
    with(line(name, Div1_16, 55, text), |q| q.direction = z16_core::sequencer::SeqDirection::Random)
}

const STAGES: [(&str, [&str; 8]); 5] = [
    ("Gasoline Sunset", ["Amps On", "Riff", "Verse", "Chorus", "Stop and Go", "Solo", "Last Chorus", "Riff Again"]),
    ("Postcard Summer", ["Piano", "Verse", "Build", "Chorus", "Bridge", "Party", "Last Chorus", "Goodbye"]),
    ("Corner Pocket", ["Hat and Wah", "The One", "Greasy", "Turnaround", "Bridge", "Break", "Unison", "Street Party"]),
    ("Sunday Dub", ["Empty Yard", "Bass and Drop", "Verse", "Chorus", "Bridge", "Steppers", "Dub", "Going Home"]),
    ("Tunnel Nine", ["Kick", "Rumble", "One Chord", "Worm", "Deeper", "No Kick", "Full Tunnel", "Broken"]),
];

/// The names of the stages.
fn finish(app_dir: &Path) {
    for (name, stages) in STAGES {
        let path = app_dir.join("performances").join(format!("{name}.json"));
        let mut file: PerformanceFile = serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("a performance");
        let perf = file.multi.performance.as_mut().unwrap();
        perf.stages.iter_mut().flatten().zip(stages).for_each(|(s, n)| s.name = n.into());
        std::fs::write(&path, serde_json::to_string(&file).unwrap()).expect("write");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let app_dir = Path::new(args.first().expect("app folder"));
    make_all_with(app_dir, args.get(1).map(Path::new), &[(Kit::Studio, rock), (Kit::Studio, pop), (Kit::Studio, funk), (Kit::Studio, reggae), (Kit::Synth, techno)]);
    finish(app_dir);
}
