//! Composes five demo performances, one per style, saves them and measures their stages.
//!   cargo run --release --example style_demos -- <app folder> [folder for the WAV files]
//! With `--pack <performance.json>` it makes the file in `packs/`, as the other demos.
//! Original notes, oscillators and the synthesized kit only. In each, bass and lines use few notes that
//! fit every chord, so any pad can be played with any other.

mod common;

use common::*;
use std::path::Path;
use z16_core::modulation_matrix::{LfoWave, ModDest, ModSource};
use z16_core::perf_controls::PerfParam::{Cutoff, Delay, Density, Drive, Morph, Release, Resonance, Reverb};
use z16_core::performance::{PerfQuant, PerfSeq};
use z16_core::sequencer::{SeqDirection, SeqRate::*};
use z16_core::voice_engine::SynthWaveform::{Noise, Saw, Sine, Square};
use z16_core::voice_engine::{ChannelProgram, InsertFxType, SlideMode, VoiceMode};
use z16_core::zplane_filter::FilterModel::*;

const ENV: ModSource = ModSource::Env2;
const VEL: ModSource = ModSource::Velocity;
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

fn random(s: PerfSeq) -> PerfSeq {
    with(s, |q| q.direction = SeqDirection::Random)
}

// ==================== AMBIENT ====================

/// Eb, with a slow heart: warmer and more awake than "Still Water Hours".
fn ambient() -> Demo {
    const BPM: f32 = 72.0;
    let pad = make_sound("Harbour Mist", "Pad", &[(ENV, 0.18, CUT), (L1, 0.10, CUT), (L2, 0.35, ModDest::FilterMorph), (WHEEL, 0.35, CUT)], |p| {
        osc(p, Saw, Some(Saw), 0.8, 15.0, 1.0);
        (p.synth.noise_level, p.synth.analog_drift) = (0.04, 0.45);
        filt(p, Lp24Resonant, FormantAh, -0.65, 760.0, 0.08, 6);
        (p.env1, p.env2) = (env(1800.0, 2500.0, 0.85, 3200.0), env(2600.0, 4000.0, 0.5, 3000.0));
        (p.lfo1, p.lfo2) = (lfo(LfoWave::Sine, 0.08), lfo(LfoWave::Triangle, 0.05));
        p.fx.slot1 = fx(InsertFxType::Chorus, 0.45, 0.14, 0.60, 0.50);
        sends(p, 0.55, 0.10);
    });
    let bass = make_sound("Slow Hull", "Bass", &[(ENV, 0.12, CUT), (L1, 0.08, CUT), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Sine, Some(Saw), 0.35, 4.0, 0.3);
        p.synth.sub_level = 0.25;
        filt(p, Ladder, Lp24Resonant, -1.0, 280.0, 0.12, 12);
        (p.env1, p.env2) = (env(90.0, 1600.0, 0.75, 900.0), env(60.0, 1200.0, 0.2, 800.0));
        p.lfo1 = lfo(LfoWave::Sine, 0.07);
        sends(p, 0.16, 0.0);
    });
    let line_s = make_sound("Lantern Pulse", "Arp/Seq", &[(ENV, 0.26, CUT), (VEL, 0.18, CUT), (L2, 0.14, CUT), (L2, 0.30, ModDest::Pan)], |p| {
        osc(p, Sine, Some(Square), 0.30, 6.0, 0.8);
        filt(p, Lp12Classic, PeakTilt, -1.0, 900.0, 0.15, 6);
        (p.env1, p.env2) = (env(6.0, 700.0, 0.12, 900.0), env(2.0, 420.0, 0.0, 400.0));
        p.lfo2 = lfo(LfoWave::Sine, 0.06);
        p.fx.slot1 = echo(BPM, 0.75, 0.42, 0.58, 0.45);
        sends(p, 0.50, 0.12);
    });
    let extra = make_sound("Paper Bells", "Bell", &[(VEL, 0.20, CUT), (L2, 0.50, ModDest::Pan)], |p| {
        bell(p, 0.22, 3.0);
        filt(p, Lp12Classic, PeakTilt, -1.0, 2800.0, 0.05, 6);
        p.env1 = env(6.0, 2600.0, 0.0, 2600.0);
        p.lfo2 = lfo(LfoWave::Triangle, 0.13);
        p.fx.slot1 = echo(BPM, 0.5, 0.34, 0.52, 0.60);
        sends(p, 0.62, 0.30);
    });
    let voice = |name: &str, cat: &str, f: &dyn Fn(&mut ChannelProgram)| make_sound(name, cat, &[(ENV, 0.16, CUT), (VEL, 0.22, CUT), (WHEEL, 0.25, CUT), (ModSource::Aftertouch, 0.20, CUT)], |p| {
        osc(p, Saw, Some(Sine), 0.6, 8.0, 0.8);
        filt(p, Lp24Resonant, FormantOo, -1.0, 1200.0, 0.10, 6);
        (p.env1, p.env2) = (env(180.0, 1500.0, 0.8, 1500.0), env(260.0, 1800.0, 0.4, 1500.0));
        p.fx.slot1 = echo(BPM, 0.75, 0.28, 0.45, 0.5);
        sends(p, 0.48, 0.15);
        f(p);
    });
    Demo {
        name: "Cloud Harbour", description: "Warm mist with a slow heart: soft pulses, paper bells, an anchor below.", style: "Ambient", key: "D#", scale: "Major", bpm: BPM, quant: PerfQuant::Bar,
        parts: [
            Part { sound: pad, params: [Cutoff, Morph, Reverb], motion: 0.0, loud: -21.0, seqs: vec![
                held("Harbour", Div1_2, &[("Eb3+Bb3+D4+G4", 4), ("C3+G3+Bb3+Eb4", 4), ("Ab2+Eb3+G3+C4", 4), ("Bb2+F3+C4+Eb4", 4)]),
                held("Two Lights", Div1_2, &[("Eb3+G3+Bb3+F4", 8), ("Ab2+Eb3+C4+G4", 8)]),
                held("Gulls", Div1_2, &[("G3+Bb3+Eb4+F4", 3), ("F3+Bb3+C4+Eb4", 3), ("Eb3+G3+C4+F4", 5)]),
                held("Swell", Div1_1, &[("Eb3+Bb3+G4", 1), ("Ab3+C4+G4", 1), ("C3+Bb3+Eb4", 1), ("Bb2+F3+C4", 1)]),
                held("High Water", Div1_2, &[("Bb3+Eb4+G4+C5", 6), ("Ab3+Eb4+G4+Bb4", 6)]),
                held("Fog", Div1_1, &[("Eb3+F3+Bb3", 5), (".", 1), ("C3+G3+Bb3", 5), (".", 1)]),
            ] },
            Part { sound: bass, params: [Cutoff, Resonance, Release], motion: 0.0, loud: -21.0, seqs: vec![
                held("Anchor", Div1_2, &[("Eb2", 4), ("C2", 4), ("Eb2", 4), ("Bb1", 4)]),
                line("Slow Heart", Div1_8, 90, "Eb2!~2 . . Eb2 . . . .  . . . . Bb1~2 . . ."),
                held("Keel", Div1_1, &[("Eb1+Eb2", 4), ("C2", 3)]),
                line("Steps Below", Div1_4, 90, "Eb2 . G2 . F2 . C2 . Eb2 . . Bb1 . . . ."),
                held("Undertow", Div1_2, &[("C2", 3), (".", 1), ("Eb2", 3), (".", 1), ("G1", 3), (".", 2)]),
                line("Rowing", Div1_8, 80, "Eb2! . . Eb2 . . Bb1 .  C2! . . C2 . . G1 ."),
            ] },
            Part { sound: line_s, params: [Cutoff, Delay, Density], motion: 0.12, loud: -25.0, seqs: vec![
                line("Lanterns", Div1_8, 60, "Eb4! . Bb4 . G4 . F4 .  Eb4 . C5 . Bb4 . G4 ."),
                line("Ropes", Div1_16, 50, "Eb4! . G4 . Bb4 . C5 G4 . F4 . Bb4 .  Eb5 . C5 . G4 . Bb4 . F4"),
                line("Three Boats", Div1_8T, 60, "Eb4! G4 Bb4 F4 G4 C5 Eb4 Bb4 G4 C5 F4 Bb4"),
                line("Morse", Div1_16, 45, "Bb4! . Bb4 . . . Bb4 . . . . Bb4 . Bb4 . . . . . ."),
                line("Climbing the Mast", Div1_8, 70, "Eb4 F4 G4 . Bb4 . C5 . Eb5 . . C5 . Bb4 . G4 . F4 . ."),
                random(line("Reflections", Div1_16, 50, "Eb4 . G4?60 . Bb4 . C5?50 . F4 . G4?70 . Eb5?40 . Bb4 .")),
            ] },
            Part { sound: extra, params: [Cutoff, Reverb, Density], motion: 0.0, loud: -29.0, seqs: vec![
                line("Buoy", Div1_4, 80, "G5 . . . . Bb5?70 . . . . ."),
                line("Paper", Div1_8, 70, "Eb5?60 . . G5?50 . C6?40 . . . Bb5?60 . . . F5?50 . . . . ."),
                line("Harbour Clock", Div1_2, 90, "Bb5 . G5 . Eb5 . . ."),
                line("Lights Out", Div1_4T, 70, "C6?50 Bb5?50 G5?50 F5?50 Eb5?50 . . . . . . . . . ."),
                line("Far Shore", Div1_2, 90, "G5+C6 . . . . . F5+Bb5 . . . ."),
                random(line("Rain", Div1_16, 40, "Eb6?20 . G5?25 . . Bb5?25 . C6?20 . F5?25 . . G6?15 . . .")),
            ] },
        ],
        kit: |p| { filt(p, Lp12Classic, PeakTilt, -1.0, 3600.0, 0.0, 6); p.filter.enabled = true; sends(p, 0.42, 0.10); },
        drums: on_off([
            beat("Slow Heart", &[(KICK, "x..o............")]),
            beat("Brushes", &[(SHAKER, "o.g.o.g.o.g.o.g."), (KICK, "x...............")]),
            beat("Half Step", &[(KICK, "x.........o....."), (RIM, "........x......."), (SHAKER, "g.g.g.g.g.g.g.g.")]),
            beat("Boards", &[(RIM, "..o...g..o....g."), (LOW_TOM, "x.......o.......")]),
            beat("Oars", &[(LOW_TOM, "x.....o....."), (SHAKER, "..o..g..o..g")]),
            beat("Tide Clock", &[(HAT, "o...g...o...g..."), (KICK, "x......o........"), (RIM, "........o.......")]),
            beat("Bell Buoy", &[(CYMBAL, "x..............."), (LOW_TOM, "......o.........")]),
            beat("Awake", &[(KICK, "X.....o.x......."), (RIM, "....x.......x..g"), (HAT, "o.o.o.o.o.o.o.o."), (SHAKER, "..g...g...g...g.")]),
        ], [0.80, 0.4, 0.4, 0.40, 0.35, 0.62, 0.50, 0.50, 0.50, 0.4, 0.60], 0.12),
        drums_loud: -25.0,
        voices: vec![
            voice("Harbour Horn", "Lead", &|p| mono(p, 140.0)),
            voice("Glass Keys", "Keys", &|p| { bell(p, 0.20, 2.0); p.filter.cutoff_hz = 1800.0; p.env1 = env(5.0, 2600.0, 0.0, 900.0); }),
            voice("Low Clouds", "Pad", &|p| { osc(p, Saw, Some(Saw), 0.9, 16.0, 1.0); p.filter.cutoff_hz = 900.0; p.env1 = env(700.0, 2000.0, 0.85, 2600.0); }),
            voice("Whistle", "Lead", &|p| { osc(p, Sine, None, 0.0, 0.0, 0.4); mono(p, 90.0); p.synth.noise_level = 0.05; p.filter.cutoff_hz = 3000.0; }),
            voice("Reed Organ", "Keys", &|p| { osc(p, Square, Some(Sine), 0.9, 5.0, 0.7); p.synth.osc_b_semi = 12.0; p.env1 = env(60.0, 500.0, 0.9, 500.0); }),
            voice("Music Box", "Bell", &|p| { bell(p, 0.32, 4.0); p.filter.cutoff_hz = 4000.0; p.env1 = env(2.0, 1400.0, 0.0, 1400.0); }),
        ],
        voices_loud: -22.0,
        reverb: (0.90, 0.45), feedback: 0.48,
        hours: [
            ([Some(5), None, None, Some(0), None], 0, -0.04),
            ([Some(0), Some(0), None, Some(1), None], 0, 0.0),
            ([Some(0), Some(1), Some(0), None, Some(0)], 1, 0.0),
            ([Some(1), Some(1), Some(1), Some(1), Some(1)], 1, 0.04),
            ([Some(2), Some(5), Some(2), Some(2), Some(2)], 3, 0.06),
            ([Some(3), Some(3), Some(4), Some(3), Some(7)], 4, 0.10),
            ([Some(4), Some(4), Some(5), Some(4), Some(6)], 5, 0.02),
            ([Some(5), Some(2), None, Some(5), None], 2, -0.04),
        ],
        ceiling: -17.0,
    }
}

// ==================== DRUM & BASS ====================

/// F minor, 174: wide chords above, everything else runs.
fn drum_and_bass() -> Demo {
    const BPM: f32 = 174.0;
    let pad = make_sound("Neon Overpass", "Pad", &[(ENV, 0.22, CUT), (L2, 0.18, CUT), (WHEEL, 0.35, CUT)], |p| {
        osc(p, Saw, Some(Saw), 0.9, 18.0, 1.0);
        filt(p, Lp24Resonant, PhaserNotch, -0.6, 1100.0, 0.10, 6);
        (p.env1, p.env2) = (env(120.0, 1600.0, 0.75, 1100.0), env(300.0, 1600.0, 0.4, 900.0));
        p.lfo2 = lfo(LfoWave::Sine, 0.09);
        p.fx.slot1 = fx(InsertFxType::Chorus, 0.40, 0.22, 0.55, 0.65);
        sends(p, 0.45, 0.10);
    });
    let bass = make_sound("Night Bus Growl", "Bass", &[(ENV, 0.20, CUT), (L1, 0.22, CUT), (VEL, 0.10, CUT), (WHEEL, 0.35, CUT)], |p| {
        osc(p, Saw, Some(Saw), 1.0, 26.0, 0.25); // two saws beating against each other
        p.synth.sub_level = 0.60;
        filt(p, Ladder, PhaserNotch, -0.75, 300.0, 0.22, 12);
        p.filter.drive = 0.40;
        (p.env1, p.env2) = (env(3.0, 400.0, 0.85, 90.0), env(4.0, 260.0, 0.25, 120.0));
        p.lfo1 = lfo(LfoWave::Sine, 1.45);
        p.fx.slot1 = fx(InsertFxType::Drive, 0.45, 0.35, 0.45, 0.50);
        p.fx.comp_amount = 0.40;
        mono(p, 60.0);
        sends(p, 0.03, 0.0);
    });
    let line_s = make_sound("Wet Asphalt", "Arp/Seq", &[(ENV, 0.36, CUT), (VEL, 0.16, CUT), (L2, 0.14, CUT)], |p| {
        osc(p, Square, Some(Saw), 0.5, 8.0, 0.9);
        p.synth.pulse_width = 0.3;
        filt(p, Ladder, Bp12Vocal, -1.0, 1200.0, 0.30, 12);
        (p.env1, p.env2) = (env(1.0, 180.0, 0.10, 160.0), env(1.0, 150.0, 0.0, 120.0));
        p.lfo2 = lfo(LfoWave::Sine, 0.07);
        p.fx.slot1 = echo(BPM, 0.75, 0.34, 0.50, 0.55);
        sends(p, 0.30, 0.10);
    });
    let extra = make_sound("Siren Stab", "Synth", &[(ENV, 0.30, CUT), (VEL, 0.15, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.8, 14.0, 0.9);
        filt(p, Lp24Resonant, FormantAh, -0.5, 1300.0, 0.18, 6);
        (p.env1, p.env2) = (env(2.0, 320.0, 0.0, 260.0), env(1.0, 240.0, 0.0, 200.0));
        p.fx.slot1 = echo(BPM, 1.5, 0.38, 0.55, 0.50);
        sends(p, 0.42, 0.15);
    });
    let voice = |name: &str, cat: &str, f: &dyn Fn(&mut ChannelProgram)| make_sound(name, cat, &[(ENV, 0.22, CUT), (VEL, 0.18, CUT), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.6, 9.0, 0.7);
        filt(p, Ladder, FormantOo, -1.0, 1700.0, 0.20, 12);
        (p.env1, p.env2) = (env(6.0, 600.0, 0.7, 260.0), env(8.0, 500.0, 0.3, 240.0));
        p.fx.slot1 = echo(BPM, 1.5, 0.26, 0.42, 0.55);
        sends(p, 0.30, 0.08);
        f(p);
    });
    Demo {
        name: "Concrete Rain", description: "Rough bass and broken beats under wide, wet chords. Changes every 2 bars.", style: "Drum & Bass", key: "F", scale: "Minor", bpm: BPM, quant: PerfQuant::Bars2,
        parts: [
            Part { sound: pad, params: [Cutoff, Morph, Reverb], motion: 0.0, loud: -20.5, seqs: vec![
                held("Overpass", Div1_1, &[("F3+Ab3+C4+G4", 2), ("Db3+Ab3+C4+F4", 2), ("Ab3+C4+Eb4+G4", 2), ("Eb3+Bb3+C4+G4", 2)]),
                held("Streetlights", Div1_1, &[("F3+C4+Eb4+Ab4", 4), ("Db3+Ab3+Eb4+F4", 4)]),
                held("Last Train", Div1_1, &[("Bb2+F3+Ab3+C4", 2), ("C3+Eb3+G3+Bb3", 2), ("Db3+F3+Ab3+C4", 2), ("Eb3+G3+Bb3+C4", 2)]),
                hits("Cut Chords", Div1_16, 60, "X.....x...x.....", &["F3+Ab3+C4+Eb4", "Db3+F3+Ab3+C4"]),
                held("Upstairs", Div1_1, &[("Ab3+C4+F4+G4", 3), ("Bb3+C4+Eb4+Ab4", 3), ("G3+C4+Eb4+F4", 2)]),
                held("Empty Car Park", Div1_1, &[("F3+C4", 6), (".", 2)]),
            ] },
            Part { sound: bass, params: [Cutoff, Drive, Density], motion: 0.18, loud: -17.5, seqs: vec![
                line("Rolling", Div1_16, 90, "F1!~3 . . . . . F1~2 . . . Ab1~2 . . Eb1 . .  F1!~3 . . . . . F1 . C2~2 . . Bb1~2 . Ab1 ."),
                line("Two Tone", Div1_8, 95, "F1!~3 . . Ab1 . . Eb1~2 .  F1!~3 . . C2 . . Bb1~2 ."),
                line("Runner", Div1_16, 60, "F1! . F1 F2 . F1 . Ab1  . F1 . F2 Eb1 . F1 ."),
                held("Sub Only", Div1_2, &[("F1", 3), ("Ab1", 1), ("F1", 3), ("Eb1", 1)]),
                line("Answer Back", Div1_16, 85, "F1!~2 . . F1 . . C2~2 . . . . . . . . .  F1!~2 . . F1 . . Eb2~2 . . C2~2 . Bb1~2 . Ab1 ."),
                line("Stepper", Div1_16, 70, "F1! . . F1 . . F1 .  . . Ab1 . . Bb1 . . F1! . . F1 . . F1 .  . . Eb1 . . C1 . ."),
            ] },
            Part { sound: line_s, params: [Cutoff, Resonance, Density], motion: 0.16, loud: -24.5, seqs: vec![
                line("Rain", Div1_16, 45, "F4! C5 Ab4 F4 Eb5 C5 Ab4 C5  F4! Bb4 Ab4 F4 C5 Ab4 Eb4 Ab4"),
                line("Wipers", Div1_8, 50, "F4! C5 F4 Eb5 F4 C5 Ab4 Bb4"),
                line("Five in the Morning", Div1_16, 45, "F4! Ab4 C5 Eb5 C5"),
                line("Drops", Div1_16, 40, "C5! . . Ab4 . . F5 . . Eb5 . . C5 . Bb4 ."),
                line("Fast Lane", Div1_16, 45, "F4! F5 Eb5 C5 F5 Eb5 C5 Bb4 Eb5 C5 Bb4 Ab4"),
                random(line("Static", Div1_16, 40, "F4 Ab4?70 C5 Eb5?60 F5?50 Bb4 C5?70 Ab4")),
            ] },
            Part { sound: extra, params: [Cutoff, Reverb, Density], motion: 0.0, loud: -26.0, seqs: vec![
                line("Alarm", Div1_8, 60, "F4+Ab4+C5+Eb5! . . . . . . . . . . F4+Ab4+C5+Eb5 . . . ."),
                line("Call", Div1_16, 60, "Ab4+C5+Eb5! . . Ab4+C5+Eb5 . . . . . . . . . . . .  . . . . . . . . G4+Bb4+C5! . . . . . . ."),
                line("Off the Beat", Div1_8, 45, ". . F4+Ab4+C5 . . . F4+Ab4+C5 ."),
                line("Two Bars Later", Div1_4, 50, "Eb4+Ab4+C5! . . . . . . ."),
                line("Horn", Div1_8, 90, "C5!~3 . . . Bb4~2 . Ab4~2 . . . . . . . . . . ."),
                line("Triplet Stab", Div1_8T, 45, "F4+C5! . F4+C5 . . . . . . Ab4+Eb5 . . . . . . . . ."),
            ] },
        ],
        kit: |p| {
            p.filter.enabled = false;
            for z in &mut p.zones { if [38, 39, 42, 46].contains(&z.root_key) { z.tune_semitones += 2; } }
            p.fx.slot1 = fx(InsertFxType::Drive, 0.30, 0.25, 0.80, 0.55);
            p.fx.comp_amount = 0.45;
            sends(p, 0.09, 0.0);
        },
        drums: on_off([
            beat("Two Step", &[(KICK, "X.........x....."), (SNARE, "....X.......X..."), (HAT, "x.o.x.o.x.o.x.o.")]),
            beat("Broken", &[(KICK, "X.x.......xx...."), (SNARE, "....X..g.g..X..g"), (HAT, "x.x.x.x.x.x.x.x."), (OPEN, "..............o.")]),
            beat("Roller", &[(KICK, "X.........x..o.."), (SNARE, "....X..g....X.g."), (HAT, "xoxoxoxoxoxoxoxo"), (SHAKER, "..o...o...o...o.")]),
            beat("Half Time", &[(KICK, "X.....x........."), (SNARE, "........X......."), (HAT, "x..x..x.x..x..x."), (RIM, "..........o..o..")]),
            beat("Only Hats", &[(HAT, "x.oox.oox.oox.o2"), (OPEN, "......o.......o."), (RIM, "...o......o.....")]),
            beat("Rolling Tom", &[(KICK, "X.........x....."), (SNARE, "....X.......X..."), (LOW_TOM, "...o..o......o.."), (HIGH_TOM, ".......o......o."), (HAT, "x.x.x.x.x.x.x.x.")]),
            beat("Ghost Town", &[(SNARE, "..g.x..g.g..x.gg"), (RIM, "o......o..o....."), (SHAKER, "o.o.o.o.o.o.o.o.")]),
            beat("Full Speed", &[(KICK, "X..x......xx...."), (SNARE, "....X.g..g..X.2g"), (HAT, "xoxoxoxoxoxoxox2"), (OPEN, "..x.......x....."), (CYMBAL, "X...............")]),
        ], [0.90, 0.80, 0.50, 0.42, 0.36, 0.52, 0.50, 0.40, 0.44, 0.4, 0.42], 0.0),
        drums_loud: -16.0,
        voices: vec![
            voice("Night Drive Lead", "Lead", &|p| mono(p, 70.0)),
            voice("Warm Keys", "Keys", &|p| { bell(p, 0.18, 2.0); p.filter.cutoff_hz = 1900.0; p.env1 = env(3.0, 1300.0, 0.15, 400.0); }),
            voice("Hoarse Reese", "Bass", &|p| { osc(p, Saw, Some(Saw), 1.0, 30.0, 0.5); p.filter.cutoff_hz = 700.0; mono(p, 80.0); }),
            voice("Rave Memory", "Synth", &|p| { osc(p, Saw, Some(Saw), 1.0, 22.0, 1.0); p.filter.cutoff_hz = 2600.0; p.env1 = env(2.0, 500.0, 0.3, 300.0); }),
            voice("Sky Strings", "Pad", &|p| { osc(p, Saw, Some(Saw), 0.9, 14.0, 1.0); p.filter.cutoff_hz = 1600.0; p.env1 = env(280.0, 900.0, 0.85, 1100.0); }),
            voice("Wire Pluck", "Synth", &|p| { osc(p, Square, None, 0.0, 6.0, 0.8); p.env1 = env(1.0, 260.0, 0.0, 220.0); p.filter.cutoff_hz = 1500.0; }),
        ],
        voices_loud: -20.0,
        reverb: (0.72, 0.50), feedback: 0.42,
        hours: [
            ([Some(5), None, Some(1), None, Some(4)], 1, -0.06),
            ([Some(0), None, Some(0), Some(3), Some(6)], 1, 0.0),
            ([Some(0), Some(3), Some(0), None, Some(0)], 0, 0.02),
            ([Some(0), Some(0), Some(0), Some(0), Some(2)], 0, 0.05),
            ([Some(1), Some(1), None, Some(4), Some(3)], 4, 0.0),
            ([Some(4), None, Some(2), Some(1), Some(6)], 1, 0.08),
            ([Some(3), Some(4), Some(4), Some(1), Some(7)], 3, 0.08),
            ([Some(2), Some(5), Some(3), Some(5), Some(5)], 0, 0.03),
        ],
        ceiling: -12.5,
    }
}

// ==================== INDUSTRIAL ====================

/// E, with an F that rubs: iron, steam and a machine that doesn't stop.
fn industrial() -> Demo {
    const BPM: f32 = 118.0;
    let pad = make_sound("Furnace Choir", "Pad", &[(ENV, 0.20, CUT), (L1, 0.20, CUT), (L2, 0.60, ModDest::FilterMorph), (WHEEL, 0.35, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.8, 24.0, 1.0);
        p.synth.noise_level = 0.10;
        filt(p, FormantOo, CombMetallic, -0.4, 900.0, 0.25, 6);
        p.filter.drive = 0.35;
        (p.env1, p.env2) = (env(500.0, 1800.0, 0.85, 1400.0), env(900.0, 2200.0, 0.4, 1200.0));
        (p.lfo1, p.lfo2) = (lfo(LfoWave::SampleHold, 3.9), lfo(LfoWave::Triangle, 0.06));
        p.fx.slot1 = fx(InsertFxType::Drive, 0.40, 0.45, 0.45, 0.50);
        sends(p, 0.50, 0.0);
    });
    let bass = make_sound("Piston", "Bass", &[(ENV, 0.40, CUT), (VEL, 0.18, CUT), (WHEEL, 0.35, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.8, 9.0, 0.2);
        p.synth.sub_level = 0.35;
        filt(p, Ladder, CombMetallic, -0.8, 260.0, 0.48, 12);
        p.filter.drive = 0.60;
        (p.env1, p.env2) = (env(1.0, 170.0, 0.35, 60.0), env(1.0, 130.0, 0.05, 80.0));
        p.fx.slot1 = fx(InsertFxType::Drive, 0.70, 0.60, 0.55, 0.45);
        p.fx.comp_amount = 0.45;
        sends(p, 0.05, 0.0);
    });
    let line_s = make_sound("Relay Rack", "Arp/Seq", &[(ENV, 0.30, CUT), (VEL, 0.20, CUT), (L2, 0.40, ModDest::FilterMorph)], |p| {
        bell(p, 0.55, 1.41);
        filt(p, Bp12Vocal, CombMetallic, -0.3, 1500.0, 0.35, 6);
        (p.env1, p.env2) = (env(1.0, 120.0, 0.05, 100.0), env(1.0, 90.0, 0.0, 80.0));
        p.lfo2 = lfo(LfoWave::Triangle, 0.10);
        p.fx.slot1 = fx(InsertFxType::Bitcrush, 0.55, 0.45, 0.40, 0.70);
        p.fx.slot2 = echo(BPM, 0.75, 0.28, 0.50, 0.45);
        sends(p, 0.26, 0.0);
    });
    let extra = make_sound("Steam Valve", "FX", &[(ENV, 0.50, CUT), (L1, 0.30, CUT), (VEL, 0.15, CUT)], |p| {
        osc(p, Noise, None, 1.0, 0.0, 0.8);
        filt(p, Bp12Vocal, CombMetallic, 0.1, 1100.0, 0.55, 6);
        (p.env1, p.env2) = (env(4.0, 520.0, 0.0, 600.0), env(2.0, 420.0, 0.0, 400.0));
        p.lfo1 = lfo(LfoWave::Square, 7.8);
        p.fx.slot1 = fx(InsertFxType::Flanger, 0.50, 0.12, 0.70, 0.75);
        sends(p, 0.48, 0.12);
    });
    let voice = |name: &str, cat: &str, f: &dyn Fn(&mut ChannelProgram)| make_sound(name, cat, &[(ENV, 0.25, CUT), (VEL, 0.18, CUT), (WHEEL, 0.35, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.8, 12.0, 0.6);
        filt(p, Ladder, CombMetallic, -1.0, 1500.0, 0.30, 12);
        p.filter.drive = 0.50;
        (p.env1, p.env2) = (env(4.0, 700.0, 0.75, 220.0), env(4.0, 500.0, 0.3, 200.0));
        p.fx.slot1 = fx(InsertFxType::Drive, 0.55, 0.50, 0.60, 0.45);
        sends(p, 0.28, 0.10);
        f(p);
    });
    Demo {
        name: "Rust Cathedral", description: "Iron, steam and a machine that doesn't stop: distorted bass, metal, pressure.", style: "Industrial", key: "E", scale: "Phrygian", bpm: BPM, quant: PerfQuant::Bar,
        parts: [
            Part { sound: pad, params: [Cutoff, Morph, Drive], motion: 0.0, loud: -21.5, seqs: vec![
                held("Nave", Div1_1, &[("E3+B3+E4", 2), ("F3+C4+E4", 2)]),
                held("Rusted Fifths", Div1_1, &[("E3+B3", 3), ("D3+A3", 1), ("F3+C4", 3), ("D3+A3", 1)]),
                held("Pressure", Div1_1, &[("E3+F3+B3", 4)]),
                hits("Hammer Chords", Div1_16, 70, "X--.....X--.x-..", &["E3+G3+B3", "F3+A3+C4"]),
                held("Collapse", Div1_2, &[("B3+E4+G4", 2), ("A3+D4+F4", 2), ("G3+C4+E4", 2), ("F3+B3+E4", 2)]),
                held("Iron Bell", Div1_1, &[("E2+E3+B3", 1), (".", 3)]),
            ] },
            Part { sound: bass, params: [Cutoff, Drive, Density], motion: 0.22, loud: -18.0, seqs: vec![
                line("Assembly Line", Div1_16, 55, "E1! E1 E1 E2  E1 E1 F1 E1  E1! E1 E1 E2  G1 E1 F1 E1"),
                line("Conveyor", Div1_16, 60, "E1! . E1 E1 . E1 E1 .  E1! . E1 E1 . F1 F1 ."),
                line("Press", Div1_8, 70, "E1! . . E1 F1! . E1 ."),
                line("Gears of Seven", Div1_16, 50, "E1! E2 E1 F1 E1 E2 D1"),
                line("Grinder", Div1_16, 85, "E1!~3 . . F1 E1~3 . . D1  E1!~2 . G1 . F1~2 . E1 ."),
                held("Generator", Div1_1, &[("E1", 3), ("F1", 1)]),
            ] },
            Part { sound: line_s, params: [Cutoff, Morph, Density], motion: 0.20, loud: -24.0, seqs: vec![
                line("Relays", Div1_16, 40, "E4! . E4 B4 . E4 . F5  E4! . B4 . E5 . F4 ."),
                line("Punch Cards", Div1_16, 35, "E4! E4 . E4 . . E5 . E4 . ."),
                line("Alarm Loop", Div1_8, 50, "E5! F5 E5 F5 E5 B4 E5 ."),
                line("Counter", Div1_16, 35, "E4 F4 G4 B4 D5 E5 F5 G5 B5!"),
                line("Bad Contact", Div1_32, 40, "E5! E5?60 . . E5?50 . . . B4?60 . . . F5?50 F5?50 . .  . . . . E4?70 . . . . . . . . . . ."),
                random(line("Sorting Machine", Div1_16, 40, "E4 G4 B4?70 E5 F5?50 D5 E4 B4?60")),
            ] },
            Part { sound: extra, params: [Cutoff, Resonance, Reverb], motion: 0.0, loud: -26.0, seqs: vec![
                line("Exhaust", Div1_4, 80, ". . E4! . . . . B4"),
                line("Steam Hammer", Div1_8, 50, ". . E3! . . . E3 . . . E3! . . E4 . ."),
                line("Long Release", Div1_1, 90, "E5! . C4 ."),
                line("Valves", Div1_16, 40, "E4 . . E5 . . B4 . . E4 . . . . F5 ."),
                line("Breathing Apparatus", Div1_2, 95, "E3 E5 E3 B4"),
                line("Sparks", Div1_32, 30, "E6?40 . E6?30 . . . . . F6?40 . . E6?30 . . . . . . . . . . . ."),
            ] },
        ],
        kit: |p| {
            for z in &mut p.zones { if [36, 45, 50, 37, 49].contains(&z.root_key) { z.tune_semitones -= 3; } }
            filt(p, PeakTilt, CombMetallic, -0.7, 2600.0, 0.15, 6);
            p.filter.drive = 0.45;
            p.fx.slot1 = fx(InsertFxType::Drive, 0.60, 0.55, 0.70, 0.45);
            p.fx.slot2 = fx(InsertFxType::Bitcrush, 0.25, 0.35, 0.30, 0.80);
            p.fx.comp_amount = 0.50;
            sends(p, 0.20, 0.0);
        },
        drums: on_off([
            beat("Stamp", &[(KICK, "X...X...X...X...")]),
            beat("Stamp and Plate", &[(KICK, "X...X...X...X..."), (SNARE, "....X.......X..."), (9, "..x...x...x..x..")]),
            beat("Broken Press", &[(KICK, "X..x..x.X....x.."), (SNARE, "....X.......X.2."), (RIM, "x.xx.x.xx.xx.x.x")]),
            beat("Chain Drive", &[(HAT, "xxoxxxoxxxoxxxo2"), (LOW_TOM, "X..x..x..x..x..."), (9, "....x.......x...")]),
            beat("Anvils", &[(9, "X..x.x..x..x.x.."), (RIM, "..x...x...x...x."), (KICK, "X.......X.......")]),
            beat("Collapse", &[(LOW_TOM, "X.xx..x.X.xx..22"), (HIGH_TOM, "....x..x....x..x"), (CYMBAL, "X.......x......."), (SNARE, "............X...")]),
            beat("Night Shift", &[(KICK, "X...............") , (HAT, "o.o.o.o.o.o.o.o."), (RIM, "......x......x..")]),
            beat("Full Production", &[(KICK, "X..xX...X..xX.x."), (SNARE, "....X..o....X.2x"), (9, "x.x..x.xx.x..x.x"), (HAT, "x.x.x.x.x.x.x.x."), (CYMBAL, "X...............")]),
        ], [0.95, 0.75, 0.50, 0.38, 0.36, 0.70, 0.60, 0.45, 0.55, 0.45, 0.4], 0.0),
        drums_loud: -16.5,
        voices: vec![
            voice("Welding Lead", "Lead", &|p| mono(p, 60.0)),
            voice("Sheet Metal", "Synth", &|p| { bell(p, 0.70, 1.73); p.filter.cutoff_hz = 2400.0; p.env1 = env(1.0, 900.0, 0.0, 900.0); }),
            voice("Foghorn", "Bass", &|p| { osc(p, Saw, Some(Saw), 1.0, 18.0, 0.5); mono(p, 180.0); p.filter.cutoff_hz = 600.0; p.env1 = env(60.0, 900.0, 0.85, 500.0); }),
            voice("Broken Radio", "Synth", &|p| { osc(p, Square, None, 0.0, 0.0, 0.5); p.filter.frame_a = Bp12Vocal; p.fx.slot2 = fx(InsertFxType::Bitcrush, 0.70, 0.60, 0.50, 0.70); }),
            voice("Machine Choir", "Pad", &|p| { filt(p, FormantAh, FormantOo, 0.0, 1400.0, 0.2, 6); p.env1 = env(300.0, 1200.0, 0.85, 1200.0); }),
            voice("Warning Tone", "Lead", &|p| { osc(p, Sine, Some(Sine), 0.8, 0.0, 0.3); p.synth.osc_b_semi = 1.0; p.filter.cutoff_hz = 3000.0; }),
        ],
        voices_loud: -20.5,
        reverb: (0.84, 0.35), feedback: 0.45,
        hours: [
            ([Some(5), None, None, Some(4), None], 4, -0.04),
            ([Some(0), None, None, Some(0), Some(6)], 4, 0.0),
            ([None, Some(5), Some(0), Some(0), Some(0)], 0, 0.0),
            ([Some(0), Some(0), None, Some(1), Some(1)], 0, 0.04),
            ([Some(1), Some(1), Some(1), Some(3), Some(2)], 0, 0.06),
            ([Some(2), None, Some(2), Some(2), Some(4)], 1, 0.02),
            ([Some(3), Some(4), Some(4), Some(5), Some(7)], 3, 0.10),
            ([Some(4), Some(3), Some(3), Some(4), Some(5)], 2, 0.05),
        ],
        ceiling: -12.5,
    }
}

// ==================== EDM ====================

/// A minor, 128: chords that breathe with the kick, a hook, and the way up to it.
fn edm() -> Demo {
    const BPM: f32 = 128.0;
    let pad = make_sound("Skyline Chords", "Synth", &[(ENV, 0.18, CUT), (WHEEL, 0.35, CUT)], |p| {
        osc(p, Saw, Some(Saw), 1.0, 22.0, 1.0);
        filt(p, Lp24Resonant, PeakTilt, -1.0, 2600.0, 0.10, 6);
        (p.env1, p.env2) = (env(6.0, 900.0, 0.80, 260.0), env(4.0, 600.0, 0.4, 240.0));
        p.fx.slot1 = fx(InsertFxType::Chorus, 0.35, 0.24, 0.50, 0.80);
        p.fx.comp_amount = 0.30;
        sends(p, 0.30, 0.06);
        pump(p, 0.62);
    });
    let bass = make_sound("Basement Pump", "Bass", &[(ENV, 0.30, CUT), (VEL, 0.10, CUT), (WHEEL, 0.35, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.6, 8.0, 0.2);
        p.synth.sub_level = 0.55;
        filt(p, Ladder, Lp24Resonant, -1.0, 340.0, 0.26, 12);
        p.filter.drive = 0.30;
        (p.env1, p.env2) = (env(2.0, 240.0, 0.60, 70.0), env(1.0, 160.0, 0.10, 90.0));
        p.fx.comp_amount = 0.45;
        sends(p, 0.02, 0.0);
    });
    let line_s = make_sound("Glitter Pluck", "Arp/Seq", &[(ENV, 0.38, CUT), (VEL, 0.16, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.6, 12.0, 0.9);
        filt(p, Lp24Resonant, PeakTilt, -1.0, 1300.0, 0.22, 6);
        (p.env1, p.env2) = (env(1.0, 220.0, 0.0, 200.0), env(1.0, 170.0, 0.0, 150.0));
        p.fx.slot1 = echo(BPM, 0.75, 0.34, 0.46, 0.65);
        sends(p, 0.32, 0.0);
    });
    let extra = make_sound("Hands Up", "Lead", &[(ENV, 0.16, CUT), (L2, 0.0, ModDest::Pitch), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Saw, Some(Saw), 1.0, 18.0, 0.9);
        filt(p, Lp24Resonant, PeakTilt, -1.0, 3600.0, 0.12, 6);
        (p.env1, p.env2) = (env(4.0, 500.0, 0.75, 180.0), env(3.0, 400.0, 0.4, 160.0));
        p.fx.slot1 = echo(BPM, 0.75, 0.24, 0.40, 0.60);
        sends(p, 0.28, 0.0);
    });
    let voice = |name: &str, cat: &str, f: &dyn Fn(&mut ChannelProgram)| make_sound(name, cat, &[(ENV, 0.20, CUT), (VEL, 0.15, CUT), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Saw, Some(Saw), 0.9, 16.0, 0.9);
        filt(p, Lp24Resonant, FormantAh, -1.0, 2800.0, 0.14, 6);
        (p.env1, p.env2) = (env(4.0, 600.0, 0.75, 240.0), env(4.0, 420.0, 0.35, 200.0));
        p.fx.slot1 = echo(BPM, 0.75, 0.24, 0.40, 0.60);
        sends(p, 0.28, 0.05);
        f(p);
    });
    Demo {
        name: "Skyline Lift", description: "Chords that breathe with the kick, a hook, the way up and the drop.", style: "EDM", key: "A", scale: "Minor", bpm: BPM, quant: PerfQuant::Bar,
        parts: [
            Part { sound: pad, params: [Cutoff, Resonance, Reverb], motion: 0.0, loud: -18.5, seqs: vec![
                held("Lift", Div1_4, &[("F3+A3+C4+E4", 4), ("G3+B3+D4+E4", 4), ("A3+C4+E4+G4", 4), ("C4+E4+G4", 4)]),
                hits("Festival", Div1_16, 75, "X--x--x--x--x-x-", &["F3+A3+C4+E4", "G3+B3+D4", "A3+C4+E4", "E3+G3+B3+D4"]),
                held("Verse", Div1_4, &[("A3+C4+E4", 8), ("F3+A3+C4", 8)]),
                hits("Off Beats", Div1_16, 60, "..x...x...x...x.", &["A3+C4+E4+G4", "F3+A3+C4+E4", "C3+G3+C4+E4", "G3+B3+D4"]),
                held("Break", Div1_2, &[("D3+A3+C4+F4", 4), ("F3+A3+C4+E4", 4), ("C3+G3+C4+E4", 4), ("G3+B3+D4+G4", 4)]),
                hits("Climb", Div1_16, 70, "x-x-x-x-x-x-x-x-", &["A3+C4+E4", "A3+C4+E4", "C4+E4+A4", "E4+A4+C5"]),
            ] },
            Part { sound: bass, params: [Cutoff, Resonance, Density], motion: 0.10, loud: -18.0, seqs: vec![
                line("Offbeat", Div1_16, 70, ". . A1! . . . A1! . . . A1! . . . A1! ."),
                line("Rolling Sixteenths", Div1_16, 55, ". A1 A1 A1  . A1 A1 A1  . A1 A1 A2  . A1 G1 A1"),
                line("Bounce", Div1_16, 65, "A1! . . A1 . . A1 .  . . A1 . A2 . G1 ."),
                line("Long Low", Div1_4, 95, "A1~4 . . . G1~4 . . . A1~4 . . . E1~4 . . ."),
                line("Electro", Div1_16, 60, "A1! . A2 . . A1 . A2  . A1 . C2 . D2 . E2"),
                line("Donk", Div1_8, 50, "A1! A2 A1 A2 A1 A2 G1 G2"),
            ] },
            Part { sound: line_s, params: [Cutoff, Delay, Density], motion: 0.18, loud: -22.5, seqs: vec![
                line("Glitter", Div1_16, 45, "A4! E5 C5 A4 E5 C5 G5 E5  A4! E5 D5 A4 E5 C5 D5 E5"),
                line("Dotted", Div1_16, 50, "A4! . . E5 . . C5 . . G5 . . E5 . D5 ."),
                line("Up There", Div1_16, 45, "A4 C5 D5 E5 G5 A5 G5 E5"),
                line("Question", Div1_16, 50, "E5! . E5 . D5 . C5 . . . A4 . C5 . D5 .  E5! . E5 . G5 . E5 . . . D5 . C5 . A4 ."),
                line("Stutter", Div1_16, 35, "A5! A5 . A5 . A5 A5 .  G5! G5 . G5 . E5 E5 ."),
                random(line("Confetti", Div1_16, 40, "A4 C5?70 E5 G5?60 A5 D5?70 E5 C5")),
            ] },
            Part { sound: extra, params: [Cutoff, Reverb, Density], motion: 0.0, loud: -21.5, seqs: vec![
                line("The Hook", Div1_16, 80, "E5!~3 . . D5~3 . . C5~2 .  A4~3 . . C5~3 . . D5~2 .  E5!~3 . . G5~3 . . E5~2 .  D5~3 . . C5~3 . . A4~2 ."),
                line("Answer", Div1_8, 85, "A5!~2 . G5 E5 . . D5 E5  . . . . . . . ."),
                line("Anthem", Div1_4, 95, "E5!~2 . D5 C5 G5~2 . E5 D5  A5!~2 . G5 E5 D5~3 . . C5"),
                line("Chant", Div1_8, 60, "A4! A4 C5 . D5 . C5 .  A4! A4 C5 . E5 . D5 ."),
                line("Build", Div1_16, 40, "A4 A4 A4 A4 C5 C5 C5 C5  D5 D5 D5 D5 E5 E5 G5 A5!"),
                line("One Note", Div1_16, 45, "A5! . . A5 . . A5 . . A5 . . A5 . A5 ."),
            ] },
        ],
        kit: |p| { p.filter.enabled = false; p.fx.comp_amount = 0.40; p.fx.slot1 = fx(InsertFxType::Drive, 0.25, 0.20, 0.90, 0.55); sends(p, 0.08, 0.0); },
        drums: on_off([
            beat("Kick Only", &[(KICK, "X...X...X...X...")]),
            beat("Four", &[(KICK, "X...X...X...X..."), (CLAP, "....X.......X..."), (OPEN, "..x...x...x...x.")]),
            beat("Groove", &[(KICK, "X...X...X...X..."), (CLAP, "....X.......X..."), (OPEN, "..x...x...x...x."), (HAT, "xo.oxo.oxo.oxo.o"), (SHAKER, "o.o.o.o.o.o.o.o.")]),
            beat("Break Claps", &[(CLAP, "....X.......X..."), (SHAKER, "o.oxo.oxo.oxo.ox"), (RIM, "...o..o....o..o.")]),
            beat("Build", &[(SNARE, "x.x.x.x.x.x.x.x."), (KICK, "X...X...X...X...")]),
            beat("Roll", &[(SNARE, "xxxxxxxxxxxx2222"), (KICK, "X.X.X.X.XXXX....")]),
            beat("Drop", &[(KICK, "X...X...X...X..."), (CLAP, "....X.......X..x"), (SNARE, "....X.......X..."), (OPEN, "..X...X...X...X."), (HAT, "xoxoxoxoxoxoxoxo"), (CYMBAL, "X...............")]),
            beat("Bounce", &[(KICK, "X..x..x.X..x..x."), (CLAP, "....X.......X..."), (HAT, "..x...x...x...x."), (HIGH_TOM, "..............xx")]),
        ], [0.98, 0.55, 0.62, 0.38, 0.42, 0.5, 0.5, 0.45, 0.42, 0.4, 0.38], 0.0),
        drums_loud: -15.5,
        voices: vec![
            voice("Main Stage Lead", "Lead", &|p| { osc(p, Saw, Some(Saw), 1.0, 20.0, 1.0); mono(p, 50.0); p.filter.cutoff_hz = 4200.0; }),
            voice("Sunrise Piano", "Keys", &|p| { bell(p, 0.26, 2.0); p.filter.cutoff_hz = 3200.0; p.env1 = env(2.0, 1500.0, 0.05, 350.0); }),
            voice("Wide Pluck", "Synth", &|p| p.env1 = env(1.0, 280.0, 0.0, 240.0)),
            voice("Pumping Strings", "Pad", &|p| { p.env1 = env(120.0, 900.0, 0.9, 700.0); pump(p, 0.55); }),
            voice("Square Hero", "Lead", &|p| { osc(p, Square, Some(Square), 0.8, 10.0, 0.6); mono(p, 70.0); }),
            voice("Vowel Synth", "Synth", &|p| { p.filter.morph = 0.4; p.filter.cutoff_hz = 1800.0; }),
        ],
        voices_loud: -19.0,
        reverb: (0.74, 0.40), feedback: 0.40,
        hours: [
            ([Some(2), None, Some(1), None, Some(0)], 1, -0.20),
            ([Some(2), Some(0), Some(1), None, Some(1)], 1, -0.12),
            ([Some(3), Some(0), Some(0), Some(3), Some(2)], 0, -0.05),
            ([Some(4), None, Some(3), None, Some(3)], 1, -0.10),
            ([Some(5), None, Some(2), Some(4), Some(5)], 3, 0.0),
            ([Some(1), Some(1), Some(0), Some(0), Some(6)], 0, 0.04),
            ([Some(0), Some(2), Some(4), Some(2), Some(7)], 4, 0.02),
            ([Some(4), Some(3), None, Some(1), None], 1, -0.14),
        ],
        ceiling: -11.5,
    }
}

// ==================== ELECTRONIC ====================

/// Db minor (C sharp, with the names of the flats), 112: small circuits that talk to each other.
fn electronic() -> Demo {
    const BPM: f32 = 112.0;
    let pad = make_sound("Warm Boards", "Pad", &[(ENV, 0.16, CUT), (L2, 0.18, CUT), (L1, 0.0015, ModDest::Pitch), (WHEEL, 0.35, CUT)], |p| {
        osc(p, Saw, Some(Square), 0.6, 12.0, 0.9);
        p.synth.analog_drift = 0.6;
        filt(p, Lp12Classic, PhaserNotch, -0.5, 950.0, 0.10, 6);
        (p.env1, p.env2) = (env(60.0, 1400.0, 0.70, 700.0), env(80.0, 1200.0, 0.3, 600.0));
        (p.lfo1, p.lfo2) = (lfo(LfoWave::Sine, 0.7), lfo(LfoWave::Triangle, 0.09));
        p.fx.slot1 = fx(InsertFxType::Phaser, 0.40, 0.10, 0.55, 0.30);
        sends(p, 0.34, 0.08);
    });
    let bass = make_sound("Rubber Logic", "Bass", &[(ENV, 0.34, CUT), (VEL, 0.16, CUT), (WHEEL, 0.35, CUT)], |p| {
        osc(p, Square, Some(Saw), 0.5, 5.0, 0.15);
        p.synth.sub_level = 0.45;
        filt(p, Ladder, Lp24Resonant, -1.0, 280.0, 0.42, 12);
        p.filter.drive = 0.22;
        (p.env1, p.env2) = (env(1.0, 230.0, 0.45, 80.0), env(1.0, 170.0, 0.05, 90.0));
        p.fx.comp_amount = 0.35;
        mono(p, 55.0);
        sends(p, 0.03, 0.04);
    });
    let line_s = make_sound("Soft Circuit", "Arp/Seq", &[(ENV, 0.28, CUT), (VEL, 0.20, CUT), (L2, 0.45, ModDest::Pan), (L1, 0.25, ModDest::SynthFmAmount)], |p| {
        bell(p, 0.24, 2.0);
        filt(p, Lp12Classic, PeakTilt, -1.0, 1900.0, 0.12, 6);
        (p.env1, p.env2) = (env(1.0, 240.0, 0.04, 220.0), env(1.0, 160.0, 0.0, 150.0));
        (p.lfo1, p.lfo2) = (lfo(LfoWave::Sine, 0.11), lfo(LfoWave::Triangle, 0.31));
        p.fx.slot1 = echo(BPM, 0.75, 0.32, 0.50, 0.55);
        sends(p, 0.26, 0.0);
    });
    let extra = make_sound("Bit Birds", "FX", &[(ENV, 0.30, CUT), (ENV, 0.10, ModDest::Pitch), (VEL, 0.15, CUT), (L2, 0.60, ModDest::Pan)], |p| {
        osc(p, Square, Some(Sine), 0.5, 0.0, 0.8);
        filt(p, Bp12Vocal, PeakTilt, -0.6, 2000.0, 0.30, 6);
        (p.env1, p.env2) = (env(1.0, 110.0, 0.0, 120.0), env(1.0, 60.0, 0.0, 60.0));
        p.lfo2 = lfo(LfoWave::SampleHold, 3.7);
        p.fx.slot1 = fx(InsertFxType::Bitcrush, 0.45, 0.40, 0.35, 0.80);
        p.fx.slot2 = echo(BPM, 0.5, 0.36, 0.55, 0.60);
        sends(p, 0.34, 0.0);
    });
    let voice = |name: &str, cat: &str, f: &dyn Fn(&mut ChannelProgram)| make_sound(name, cat, &[(ENV, 0.22, CUT), (VEL, 0.20, CUT), (WHEEL, 0.30, CUT)], |p| {
        osc(p, Square, Some(Saw), 0.6, 7.0, 0.7);
        filt(p, Ladder, FormantOo, -1.0, 1500.0, 0.22, 12);
        (p.env1, p.env2) = (env(5.0, 700.0, 0.65, 320.0), env(5.0, 420.0, 0.25, 300.0));
        p.fx.slot1 = echo(BPM, 0.75, 0.26, 0.45, 0.55);
        sends(p, 0.28, 0.05);
        f(p);
    });
    Demo {
        name: "Soft Circuits", description: "Small circuits that talk to each other: rubber bass, clicks and warm chords.", style: "Electronic", key: "C#", scale: "Minor", bpm: BPM, quant: PerfQuant::Bar,
        parts: [
            Part { sound: pad, params: [Cutoff, Morph, Reverb], motion: 0.0, loud: -21.0, seqs: vec![
                held("Boards", Div1_4, &[("E3+Ab3+B3+Eb4", 4), ("Db3+Ab3+B3+E4", 4), ("A2+E3+Ab3+Db4", 4), ("B2+Gb3+A3+E4", 4)]),
                hits("Nervous", Div1_16, 55, "x..x..x...x.x...", &["Db3+E3+Ab3+B3", "A2+E3+Ab3+Db4"]),
                held("Two Rooms", Div1_4, &[("Db3+Ab3+E4+Gb4", 8), ("Gb3+A3+Db4+E4", 8)]),
                hits("Push", Div1_16, 80, "x-----..x-----x-", &["Db3+E3+B3", "Gb3+A3+Db4", "A2+E3+Ab3+B3", "B2+E3+Ab3"]),
                held("Slow Boot", Div1_2, &[("Db3+E3+Ab3+Eb4", 5), ("A2+E3+B3+Db4", 6)]),
                hits("Short Circuit", Div1_16, 35, "x.x.....x..x....", &["Db4+E4+Ab4", "Db4+Gb4+B4"]),
            ] },
            Part { sound: bass, params: [Cutoff, Resonance, Density], motion: 0.16, loud: -18.5, seqs: vec![
                line("Rubber", Div1_16, 60, "Db2! . . Db2 . . E2 .  Db2 . B1~2 . . Ab1 . B1"),
                line("Logic Gate", Div1_16, 55, "Db2! Db3 . Db2 . . Db2 Db3  . Db2 . E2 . Gb2 . E2"),
                line("Low Bits", Div1_8, 75, "Db2!~2 . . Ab1 Db2 . B1~2 ."),
                line("Eleven Steps", Div1_16, 55, "Db2! . Db2 . E2 . Db2 Ab1 . B1 ."),
                line("Slide Rule", Div1_16, 85, "Db2!~3 . . E2~2 . Gb2~3 . . E2 .  Db2~2 . B1~2 . Ab1"),
                line("Idle", Div1_4, 85, "Db2 . . Ab1 . . . . B1 . . . . . . ."),
            ] },
            Part { sound: line_s, params: [Cutoff, Delay, Density], motion: 0.14, loud: -23.5, seqs: vec![
                line("Handshake", Div1_16, 45, "Db4! . Ab4 E5 . B4 . Db5  . Ab4 . E4 Gb4 . B4 ."),
                line("Packets", Div1_16, 40, "Db5! Ab4 E4 . Db5 Ab4 . B4 . E4"),
                line("Ping", Div1_8, 45, "Ab5! . . Db5 . . B4 . E5 . . . ."),
                line("Data Stream", Div1_16, 40, "Db4! E4 Ab4 B4 Db5 B4 Ab4 E4 Gb4 B4 Db5 E5 Db5 B4 Gb4 E4"),
                line("Swing Bit", Div1_16T, 45, "Db4! . E4 Ab4 . B4 Db5 . B4 Ab4 . E4"),
                random(line("Garbage Collector", Div1_16, 40, "Db4 Ab4?70 E5?60 B4 Gb4 Db5?70 . E4 . B4?60 . Ab5?40")),
            ] },
            Part { sound: extra, params: [Cutoff, Delay, Density], motion: 0.0, loud: -28.0, seqs: vec![
                line("Birds", Div1_16, 30, "Db6?60 . . . . E6?50 . . . . . Ab5?60 . . B5?50 . . . . . ."),
                line("Chatter", Div1_32, 35, "E5?70 Ab5?60 . B5?60 . . . . . . Db6?50 Db6?50 . . . . . . . . . . . . . . . . . . . ."),
                line("Reply", Div1_8, 35, ". . . Db5 E5 . . . . . . B5 Ab5 . . ."),
                line("Modem", Div1_16T, 30, "Db5?80 E5?80 Db6?80 B5?80 Ab5?80 Gb5?80 . . . . . . . . . . . . . . . . . ."),
                line("Tick", Div1_16, 20, "Db6 . . Db6 . . Db6 . . . Db6 . . . . ."),
                random(line("Insects", Div1_32, 25, "B5?25 . E6?25 . . Ab6?20 . . Gb6?25 . . . Db6?30 . . .")),
            ] },
        ],
        kit: |p| {
            for z in &mut p.zones { if [38, 39, 37].contains(&z.root_key) { z.tune_semitones += 4; } }
            p.filter.enabled = false;
            p.fx.slot1 = fx(InsertFxType::Bitcrush, 0.30, 0.30, 0.22, 0.90);
            p.fx.comp_amount = 0.35;
            sends(p, 0.12, 0.05);
        },
        drums: on_off([
            beat("Power On", &[(KICK, "X.....x...x....."), (HAT, "..o...o...o...o.")]),
            beat("Electro", &[(KICK, "X..x..x...x....."), (SNARE, "....X.......X..."), (HAT, "x.x.x.x.x.x.x.x2")]),
            beat("Clicks", &[(RIM, "x..x..x..x..x.x."), (HAT, "..x...x.2.x...x."), (KICK, "X.........x.....")]),
            beat("Half Clock", &[(KICK, "X......x........"), (CLAP, "........X......."), (HAT, "x.oox.oox.oox.2o"), (RIM, "...o......o.....")]),
            beat("Broken Clock", &[(KICK, "X....x....x..x.."), (SNARE, "....X..g.g..X..."), (HAT, "x.xx.xx.x.xx.x2x"), (OPEN, ".......x........")]),
            beat("Thirteen", &[(HAT, "x.ox.ox.ox.o2"), (RIM, "o....o....o.."), (KICK, "X.......x.......")]),
            beat("Soft Reset", &[(SHAKER, "o.g.o.g.o.g.o.g."), (RIM, "......o.......o."), (LOW_TOM, "x.........o.....")]),
            beat("All Systems", &[(KICK, "X..x..x...xx...."), (SNARE, "....X..g....X.g2"), (CLAP, "....x.......x..."), (HAT, "xoxoxoxoxoxoxo2o"), (OPEN, "..x.......x....."), (9, "...x..x....x....")]),
        ], [0.90, 0.62, 0.50, 0.40, 0.38, 0.55, 0.5, 0.4, 0.50, 0.32, 0.42], 0.10),
        drums_loud: -17.0,
        voices: vec![
            voice("Curious Lead", "Lead", &|p| mono(p, 80.0)),
            voice("Transistor Keys", "Keys", &|p| { bell(p, 0.20, 2.0); p.filter.cutoff_hz = 2200.0; p.env1 = env(2.0, 1300.0, 0.10, 420.0); }),
            voice("Hollow Pluck", "Synth", &|p| { osc(p, Square, None, 0.0, 4.0, 0.8); p.synth.pulse_width = 0.25; p.env1 = env(1.0, 300.0, 0.0, 280.0); }),
            voice("Talking Box", "Synth", &|p| { filt(p, FormantAh, FormantEe, 0.0, 1600.0, 0.2, 6); p.lfo2 = lfo(LfoWave::Triangle, 0.4); p.mod_matrix[5].source = L2; p.mod_matrix[5].amount = 0.8; p.mod_matrix[5].dest = ModDest::FilterMorph; mono(p, 90.0); }),
            voice("Dusty Strings", "Pad", &|p| { osc(p, Saw, Some(Saw), 0.9, 14.0, 1.0); p.synth.noise_level = 0.05; p.filter.cutoff_hz = 1300.0; p.env1 = env(220.0, 1000.0, 0.85, 1000.0); }),
            voice("Toy Bell", "Bell", &|p| { bell(p, 0.40, 3.5); p.filter.cutoff_hz = 4200.0; p.env1 = env(1.0, 900.0, 0.0, 900.0); }),
        ],
        voices_loud: -20.5,
        reverb: (0.70, 0.50), feedback: 0.45,
        hours: [
            ([Some(4), None, Some(2), Some(0), None], 1, -0.04),
            ([Some(4), Some(5), Some(0), Some(0), Some(0)], 1, 0.0),
            ([Some(0), Some(0), Some(0), Some(4), Some(1)], 0, 0.02),
            ([Some(1), Some(1), Some(1), None, Some(2)], 2, 0.04),
            ([Some(2), Some(2), Some(4), Some(2), Some(3)], 4, 0.02),
            ([Some(3), Some(4), Some(3), Some(3), Some(7)], 0, 0.08),
            ([Some(5), Some(3), Some(5), Some(1), Some(5)], 3, 0.05),
            ([Some(2), None, Some(2), Some(5), Some(6)], 5, -0.02),
        ],
        ceiling: -14.0,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--pack") {
        return args[1..].iter().for_each(|f| pack(Path::new(f)));
    }
    let app_dir = Path::new(args.first().expect("app folder"));
    let wav = args.get(1).map(Path::new);
    // the kit's files first: the demos are made together
    z16_core::drum_kit::build_synth_kit(&z16_core::drum_kit::synth_kit_dir(app_dir), &z16_core::drum_machine::DM_TRACK_NOTES).expect("kit");
    let demos: [fn() -> Demo; 5] = [ambient, drum_and_bass, industrial, edm, electronic];
    let reports: Vec<String> = std::thread::scope(|s| {
        let jobs = demos.map(|d| s.spawn(move || make(app_dir, wav, d())));
        jobs.map(|j| j.join().unwrap()).into()
    });
    println!("{}", reports.concat());
}
