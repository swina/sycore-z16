//! Thirty sounds to play, each programmed on its own: keys, bells, plucks. `sound_banks.rs` makes banks of
//! them, `more_demos.rs` puts them on the played part.

use super::*;
use z16_core::voice_engine::InsertFxType::{Bitcrush, Chorus, Compressor, Delay, Drive, EqTilt, Phaser, Tremolo};
use z16_core::voice_engine::SynthWaveform::{Saw, Sine, Square};
use z16_core::zplane_filter::FilterModel::*;

const VEL: ModSource = ModSource::Velocity;
const KEY: ModSource = ModSource::KeyTrack;
const WHEEL: ModSource = ModSource::ModWheel;
const E2: ModSource = ModSource::Env2;
const E3: ModSource = ModSource::Env3;
const L1: ModSource = ModSource::Lfo1;
const CUT: ModDest = ModDest::FilterCutoff;
const FM: ModDest = ModDest::SynthFmAmount;
const NOISE: ModDest = ModDest::SynthNoise;

type Cord = (ModSource, f32, ModDest);

fn make(category: &str, name: &str, cords: &[Cord], f: impl FnOnce(&mut ChannelProgram)) -> ChannelProgram {
    let mut p = sound(name, category, cords);
    f(&mut p);
    p
}

pub fn keys() -> Vec<ChannelProgram> {
    let keys = |name: &str, cords: &[Cord], f: fn(&mut ChannelProgram)| make("Keys", name, cords, f);
    vec![
        // a tine piano: round, a small bell in the attack, slow stereo tremolo
        keys("Suitcase Tines", &[(VEL, 0.16, FM), (VEL, 0.15, CUT), (KEY, 0.25, CUT), (WHEEL, 0.4, ModDest::InsertFx1Mix)], |p| {
            bell(p, 0.03, 1.0);
            p.synth.detune_cents = 2.0;
            p.synth.sub_level = 0.12;
            filt(p, Lp12Classic, PeakTilt, -1.0, 2300.0, 0.05, 6);
            (p.env1, p.env2) = (env(2.0, 3200.0, 0.0, 320.0), env(0.5, 420.0, 0.10, 300.0));
            p.fx.slot1 = fx(Tremolo, 0.55, 0.52, 0.6, 1.0);
            p.fx.slot2 = fx(Chorus, 0.18, 0.25, 0.35, 0.6);
            sends(p, 0.18, 0.0);
        }),
        // a reed piano: hollow, a little warmth when played hard, mono tremolo
        keys("Diner Reeds", &[(VEL, 0.28, CUT), (E2, 0.22, CUT), (KEY, 0.2, CUT), (VEL, 0.08, ModDest::FilterDrive)], |p| {
            osc(p, Square, Some(Sine), 0.5, 2.0, 0.0);
            p.synth.pulse_width = 0.42;
            filt(p, Ladder, PeakTilt, -1.0, 620.0, 0.12, 6);
            (p.env1, p.env2) = (env(2.0, 1500.0, 0.08, 140.0), env(1.0, 260.0, 0.1, 150.0));
            p.fx.slot1 = fx(Drive, 0.25, 0.25, 0.45, 0.5);
            p.fx.slot2 = fx(Tremolo, 0.7, 0.62, 0.55, 0.0);
            sends(p, 0.10, 0.0);
        }),
        // a clavinet: thin pulse, a string that closes at once, slow phaser
        keys("Backbeat Clav", &[(E2, 0.42, CUT), (VEL, 0.24, CUT), (KEY, 0.3, CUT), (WHEEL, 0.3, CUT)], |p| {
            osc(p, Square, Some(Saw), 0.35, 1.5, 0.1);
            p.synth.pulse_width = 0.13;
            filt(p, Lp24Resonant, Bp12Vocal, -0.35, 780.0, 0.42, 6);
            (p.env1, p.env2) = (env(0.5, 620.0, 0.0, 45.0), env(0.5, 170.0, 0.12, 60.0));
            p.fx.slot1 = fx(Phaser, 0.45, 0.22, 0.6, 0.35);
            p.fx.slot2 = fx(Compressor, 1.0, 0.45, 0.6, 0.4);
            sends(p, 0.05, 0.0);
        }),
        // a drawbar organ: 16', 8', 2 2/3', a click on the key, the rotor slow and far
        keys("Chapel Drawbars", &[(E3, 0.6, NOISE), (WHEEL, 0.5, ModDest::InsertFx1Mix)], |p| {
            osc(p, Sine, Some(Sine), 0.55, 0.0, 0.0);
            (p.synth.osc_b_semi, p.synth.sub_level, p.synth.analog_drift) = (19.0, 1.0, 0.05);
            filt(p, Lp12Classic, PeakTilt, -1.0, 5200.0, 0.0, 6);
            (p.env1, p.env3) = (env(3.0, 100.0, 1.0, 45.0), env(0.5, 14.0, 0.0, 10.0));
            p.fx.slot1 = fx(Chorus, 0.24, 0.35, 0.14, 0.8);
            p.fx.slot2 = fx(Drive, 0.4, 0.35, 0.6, 0.45);
            sends(p, 0.30, 0.0);
        }),
        // the digital piano of the eighties: a high glassy partial over a sine, wide chorus
        keys("Ballad Eighty-Seven", &[(VEL, 0.14, FM), (KEY, -0.1, FM)], |p| {
            bell(p, 0.04, 14.0);
            (p.synth.detune_cents, p.synth.analog_drift, p.synth.stereo_width) = (5.0, 0.0, 1.0);
            filt(p, Lp12Classic, PeakTilt, -1.0, 1800.0, 0.0, 6);
            (p.env1, p.env2) = (env(1.0, 2600.0, 0.0, 480.0), env(0.5, 900.0, 0.0, 400.0));
            p.fx.slot1 = fx(Chorus, 0.45, 0.32, 0.6, 1.0);
            sends(p, 0.32, 0.0);
        }),
        // an upright with felt on the strings: dark, the hammer is heard more than the string
        keys("Attic Upright", &[(E3, 0.5, NOISE), (VEL, 0.22, CUT), (E2, 0.18, CUT), (KEY, 0.3, CUT)], |p| {
            osc(p, Sine, Some(Saw), 0.4, 3.0, 0.35);
            filt(p, Lp24Resonant, FormantOo, -0.8, 480.0, 0.05, 6);
            (p.env1, p.env2, p.env3) = (env(7.0, 1900.0, 0.0, 260.0), env(4.0, 380.0, 0.0, 200.0), env(1.0, 38.0, 0.0, 30.0));
            p.fx.slot1 = fx(EqTilt, 1.0, 0.62, 0.35, 0.5);
            sends(p, 0.24, 0.0);
        }),
        // a harpsichord: two strings an octave apart, no lows, always the same strength
        keys("Two Manuals", &[(KEY, 0.35, CUT), (VEL, -0.25, ModDest::AmpLevel)], |p| {
            osc(p, Saw, Some(Square), 0.7, 1.0, 0.5);
            (p.synth.osc_b_semi, p.synth.pulse_width, p.synth.analog_drift) = (12.0, 0.2, 0.1);
            filt(p, Hp24Resonant, PeakTilt, -1.0, 750.0, 0.1, 6);
            p.env1 = env(0.5, 1300.0, 0.0, 80.0);
            sends(p, 0.26, 0.0);
        }),
        // a toy piano: metal bars out of tune with themselves, short
        keys("Toy Box", &[(VEL, 0.12, FM), (E3, 0.35, NOISE)], |p| {
            bell(p, 0.09, 5.4);
            (p.synth.detune_cents, p.synth.osc_b_semi, p.synth.stereo_width) = (7.0, 12.0, 0.4);
            filt(p, Hp24Resonant, PeakTilt, -0.2, 364.0, 0.05, 6);
            (p.env1, p.env2, p.env3) = (env(0.5, 480.0, 0.0, 220.0), env(0.5, 200.0, 0.05, 150.0), env(0.5, 9.0, 0.0, 8.0));
            p.fx.slot1 = fx(Bitcrush, 0.5, 0.35, 0.3, 0.7);
            sends(p, 0.16, 0.0);
        }),
        // keys from an old tape: they come in late, hold, and the motor is not steady
        keys("Worn Tape Keys", &[(L1, 0.012, ModDest::Pitch), (VEL, 0.12, CUT), (WHEEL, 0.03, ModDest::Pitch)], |p| {
            osc(p, Saw, Some(Saw), 0.8, 9.0, 0.6);
            (p.synth.noise_level, p.synth.analog_drift) = (0.05, 0.7);
            filt(p, FormantAh, Lp12Classic, 0.1, 1100.0, 0.15, 6);
            p.env1 = env(45.0, 900.0, 0.75, 300.0);
            p.lfo1 = lfo(LfoWave::Sine, 0.9);
            p.fx.slot1 = fx(Bitcrush, 0.6, 0.3, 0.35, 0.3);
            p.fx.slot2 = fx(Drive, 0.4, 0.4, 0.35, 0.45);
            sends(p, 0.28, 0.06);
        }),
        // the piano of a dance record: bright, hard, squeezed
        keys("Warehouse Piano", &[(E2, 0.26, CUT), (VEL, 0.18, CUT), (KEY, 0.2, CUT)], |p| {
            osc(p, Saw, Some(Square), 0.8, 7.0, 0.8);
            (p.synth.pulse_width, p.synth.sub_level) = (0.32, 0.25);
            filt(p, Lp12Classic, PeakTilt, -0.6, 2600.0, 0.1, 6);
            (p.env1, p.env2) = (env(1.0, 1100.0, 0.22, 170.0), env(1.0, 340.0, 0.2, 150.0));
            p.fx.slot1 = fx(EqTilt, 1.0, 0.5, 0.78, 0.4);
            p.fx.slot2 = fx(Compressor, 1.0, 0.6, 0.5, 0.35);
            sends(p, 0.20, 0.0);
        }),
    ]
}

pub fn bells() -> Vec<ChannelProgram> {
    let bell_of = |name: &str, cords: &[Cord], f: fn(&mut ChannelProgram)| make("Bell", name, cords, f);
    vec![
        // the big one of the tower: an octave under the note, it goes on for seconds
        bell_of("Cathedral Toll", &[(VEL, 0.12, FM), (VEL, 0.12, CUT)], |p| {
            bell(p, 0.16, 1.4);
            (p.synth.sub_level, p.synth.detune_cents) = (0.9, 3.0);
            filt(p, Lp12Classic, PeakTilt, -1.0, 1500.0, 0.05, 6);
            (p.env1, p.env2) = (env(3.0, 7000.0, 0.0, 3500.0), env(1.0, 2600.0, 0.0, 2000.0));
            sends(p, 0.45, 0.0);
        }),
        // steel bars on wooden boxes: soft, pure, not long
        bell_of("Celesta Cabinet", &[(VEL, 0.08, FM), (E3, 0.25, NOISE)], |p| {
            bell(p, 0.0, 4.0);
            (p.synth.detune_cents, p.synth.stereo_width) = (1.0, 0.3);
            filt(p, Lp12Classic, PeakTilt, -1.0, 5000.0, 0.0, 6);
            p.synth.sub_level = 0.0;
            (p.env1, p.env2, p.env3) = (env(1.0, 1700.0, 0.0, 900.0), env(0.5, 700.0, 0.0, 500.0), env(0.5, 12.0, 0.0, 10.0));
            sends(p, 0.22, 0.0);
        }),
        // many bells of a tower: the minor third over the octave, bright, far
        bell_of("Carillon Square", &[(VEL, 0.12, FM), (KEY, -0.1, FM)], |p| {
            bell(p, 0.10, 2.76);
            (p.synth.osc_b_semi, p.synth.osc_b_level, p.synth.stereo_width) = (15.0, 0.8, 0.9);
            filt(p, Hp24Resonant, PeakTilt, -1.0, 420.0, 0.05, 6);
            (p.env1, p.env2) = (env(1.0, 2600.0, 0.0, 1800.0), env(0.5, 1300.0, 0.1, 900.0));
            p.fx.slot1 = fx(Delay, 0.22, 0.38, 0.35, 0.5);
            sends(p, 0.42, 0.0);
        }),
        // a gong: it blooms after the stroke
        bell_of("Bronze Gong", &[(E2, 0.30, CUT), (L1, 0.004, ModDest::Pitch), (VEL, 0.15, FM)], |p| {
            bell(p, 0.55, 0.73);
            (p.synth.sub_level, p.synth.noise_level, p.synth.detune_cents) = (0.5, 0.06, 14.0);
            filt(p, Lp12Classic, CombMetallic, -0.5, 700.0, 0.2, 6);
            (p.env1, p.env2) = (env(25.0, 6000.0, 0.0, 3000.0), env(420.0, 2800.0, 0.0, 2000.0));
            p.lfo1 = lfo(LfoWave::Sine, 1.7);
            sends(p, 0.40, 0.0);
        }),
        // a finger on the rim: no stroke at all, it sings as long as the key is down
        bell_of("Rim of the Glass", &[(L1, 0.18, ModDest::AmpLevel), (WHEEL, 0.02, ModDest::Pitch)], |p| {
            osc(p, Sine, Some(Sine), 0.22, 2.0, 0.8);
            (p.synth.osc_b_semi, p.synth.noise_level) = (24.0, 0.02);
            filt(p, Hp24Resonant, PeakTilt, -1.0, 200.0, 0.0, 6);
            p.env1 = env(170.0, 2500.0, 0.8, 1400.0);
            p.lfo1 = lfo(LfoWave::Sine, 4.6);
            sends(p, 0.45, 0.0);
        }),
        // two squares a fifth apart in a tin: the bells of a herd
        bell_of("Herd at Dusk", &[(VEL, 0.12, CUT), (KEY, 0.4, CUT)], |p| {
            osc(p, Square, Some(Square), 0.9, 4.0, 0.3);
            (p.synth.osc_b_semi, p.synth.pulse_width) = (6.7, 0.5);
            filt(p, Bp12Vocal, Lp12Classic, 0.1, 1300.0, 0.2, 6);
            p.env1 = env(0.5, 300.0, 0.0, 160.0);
            p.fx.slot1 = fx(Delay, 0.20, 0.30, 0.3, 0.35);
            sends(p, 0.30, 0.0);
        }),
        // orchestra tubes: two of them, never in tune, the metal stays to the end
        bell_of("Orchestra Tubes", &[(VEL, 0.12, FM)], |p| {
            bell(p, 0.30, 3.5);
            (p.synth.detune_cents, p.synth.stereo_width) = (11.0, 0.6);
            filt(p, Lp12Classic, PeakTilt, -1.0, 7000.0, 0.0, 6);
            (p.env1, p.env2) = (env(1.0, 4200.0, 0.0, 2400.0), env(0.5, 4500.0, 0.45, 2500.0));
            sends(p, 0.36, 0.0);
        }),
        // ice made by a computer: high partials, few bits
        bell_of("Digital Frost", &[(VEL, 0.15, FM)], |p| {
            bell(p, 0.35, 7.0);
            (p.synth.analog_drift, p.synth.osc_b_semi, p.synth.stereo_width) = (0.0, 12.0, 1.0);
            filt(p, Hp24Resonant, PeakTilt, -1.0, 1100.0, 0.1, 6);
            (p.env1, p.env2) = (env(0.5, 650.0, 0.0, 380.0), env(0.5, 420.0, 0.15, 300.0));
            p.fx.slot1 = fx(Bitcrush, 0.7, 0.5, 0.35, 0.9);
            p.fx.slot2 = fx(Delay, 0.32, 0.22, 0.5, 0.8);
            sends(p, 0.25, 0.0);
        }),
        // the telephone of a black and white film: it rings while the key is down
        bell_of("Night Telephone", &[(L1, 0.85, ModDest::AmpLevel)], |p| {
            bell(p, 0.12, 1.5);
            (p.synth.osc_b_semi, p.synth.stereo_width) = (4.0, 0.1);
            filt(p, Bp12Vocal, PeakTilt, -0.4, 2200.0, 0.2, 6);
            (p.env1, p.env2) = (env(0.5, 100.0, 1.0, 260.0), env(0.5, 100.0, 0.7, 200.0));
            p.lfo1 = lfo(LfoWave::Saw, 19.0);
            p.lfo1.key_sync = true;
            sends(p, 0.15, 0.0);
        }),
        // the tape turned over: from nothing to the stroke
        bell_of("Bells Backwards", &[(E2, 0.35, CUT)], |p| {
            bell(p, 0.10, 3.0);
            p.synth.detune_cents = 6.0;
            filt(p, Lp24Resonant, PeakTilt, -1.0, 700.0, 0.1, 6);
            (p.env1, p.env2) = (env(1150.0, 260.0, 0.0, 200.0), env(1150.0, 300.0, 0.0, 200.0));
            p.fx.slot1 = fx(Delay, 0.30, 0.45, 0.45, 0.5);
            sends(p, 0.38, 0.0);
        }),
    ]
}

pub fn plucks() -> Vec<ChannelProgram> {
    let pluck = |name: &str, cords: &[Cord], f: fn(&mut ChannelProgram)| make("Pluck", name, cords, f);
    vec![
        // a tongue of metal under the thumb: a sine, a high partial that goes at once, the nail
        pluck("Thumb Kalimba", &[(E3, 0.45, NOISE), (VEL, 0.12, FM)], |p| {
            bell(p, 0.0, 6.3);
            (p.synth.detune_cents, p.synth.stereo_width) = (1.0, 0.2);
            filt(p, Lp12Classic, PeakTilt, -1.0, 6500.0, 0.0, 6);
            (p.env1, p.env2, p.env3) = (env(0.5, 1100.0, 0.0, 600.0), env(0.5, 160.0, 0.0, 120.0), env(0.5, 10.0, 0.0, 8.0));
            sends(p, 0.20, 0.0);
        }),
        // a guitar with nylon strings: warm, it closes as it goes
        pluck("Nylon Evening", &[(E2, 0.36, CUT), (VEL, 0.20, CUT), (KEY, 0.25, CUT)], |p| {
            osc(p, Saw, Some(Sine), 0.8, 1.5, 0.2);
            filt(p, Lp24Resonant, PeakTilt, -1.0, 520.0, 0.1, 6);
            (p.env1, p.env2) = (env(1.0, 1500.0, 0.0, 220.0), env(0.5, 330.0, 0.05, 200.0));
            sends(p, 0.20, 0.0);
        }),
        // a harp: nobody stops the strings
        pluck("Harp by the Window", &[(VEL, 0.18, CUT), (KEY, 0.3, CUT)], |p| {
            osc(p, Sine, Some(Saw), 0.28, 2.0, 0.7);
            filt(p, Lp12Classic, PeakTilt, -1.0, 1500.0, 0.0, 6);
            p.env1 = env(2.0, 3400.0, 0.0, 2200.0);
            p.fx.slot1 = fx(Chorus, 0.15, 0.2, 0.3, 0.7);
            sends(p, 0.40, 0.0);
        }),
        // the strings of an orchestra with the fingers: many, short, the hall answers
        pluck("Pizzicato Section", &[(E2, 0.22, CUT), (VEL, 0.18, CUT), (E3, 0.3, NOISE)], |p| {
            osc(p, Saw, Some(Saw), 1.0, 13.0, 1.0);
            p.synth.analog_drift = 0.6;
            filt(p, Lp12Classic, FormantOo, -0.5, 800.0, 0.1, 6);
            (p.env1, p.env2, p.env3) = (env(4.0, 210.0, 0.0, 160.0), env(1.0, 120.0, 0.0, 100.0), env(0.5, 20.0, 0.0, 15.0));
            sends(p, 0.45, 0.0);
        }),
        // wooden bars over their tubes: round, the fourth partial for an instant
        pluck("Rosewood Bars", &[(VEL, 0.08, FM)], |p| {
            bell(p, 0.0, 4.0);
            (p.synth.sub_level, p.synth.detune_cents, p.synth.stereo_width) = (0.55, 0.5, 0.3);
            filt(p, Lp24Resonant, PeakTilt, -1.0, 1300.0, 0.0, 6);
            (p.env1, p.env2) = (env(1.0, 340.0, 0.0, 240.0), env(0.5, 30.0, 0.0, 25.0));
            sends(p, 0.24, 0.0);
        }),
        // a koto: thin silk, the pitch falls into its place
        pluck("Silk Koto", &[(E3, 0.07, ModDest::Pitch), (VEL, 0.18, CUT), (E2, 0.2, CUT)], |p| {
            osc(p, Square, Some(Saw), 0.3, 1.0, 0.3);
            p.synth.pulse_width = 0.12;
            filt(p, Lp12Classic, Hp24Resonant, -0.5, 1900.0, 0.25, 6);
            (p.env1, p.env2, p.env3) = (env(0.5, 1100.0, 0.0, 420.0), env(0.5, 220.0, 0.1, 150.0), env(0.5, 65.0, 0.0, 50.0));
            sends(p, 0.28, 0.0);
        }),
        // the pluck of a trance record: wide saws, a filter that shuts, the echo
        pluck("Sunrise Supersaw", &[(E2, 0.45, CUT), (VEL, 0.15, CUT), (WHEEL, 0.4, CUT)], |p| {
            osc(p, Saw, Some(Saw), 1.0, 19.0, 1.0);
            filt(p, Lp24Resonant, PeakTilt, -1.0, 650.0, 0.28, 12);
            (p.env1, p.env2) = (env(1.0, 420.0, 0.12, 260.0), env(0.5, 230.0, 0.1, 200.0));
            p.fx.slot1 = fx(Chorus, 0.3, 0.3, 0.5, 0.9);
            p.fx.slot2 = fx(Delay, 0.32, 0.42, 0.45, 0.7);
            sends(p, 0.25, 0.0);
        }),
        // a banjo: a skin under the strings, all in the middle, over at once
        pluck("Porch Banjo", &[(VEL, 0.15, CUT), (KEY, 0.35, CUT), (E3, 0.4, NOISE)], |p| {
            osc(p, Saw, Some(Square), 0.6, 2.0, 0.1);
            (p.synth.osc_b_semi, p.synth.pulse_width) = (12.0, 0.25);
            filt(p, Bp12Vocal, Lp12Classic, -0.2, 1500.0, 0.2, 6);
            (p.env1, p.env3) = (env(0.5, 300.0, 0.0, 120.0), env(0.5, 15.0, 0.0, 10.0));
            p.fx.slot1 = fx(EqTilt, 1.0, 0.25, 0.7, 0.6);
            sends(p, 0.08, 0.0);
        }),
        // little hammers on double strings: bright, they beat against each other
        pluck("Hammered Strings", &[(VEL, 0.10, CUT), (KEY, 0.3, CUT)], |p| {
            osc(p, Saw, Some(Saw), 0.9, 9.0, 1.0);
            p.synth.osc_b_semi = 12.0;
            filt(p, Hp24Resonant, PeakTilt, -1.0, 850.0, 0.05, 6);
            p.env1 = env(0.5, 2100.0, 0.0, 1300.0);
            p.fx.slot1 = fx(Phaser, 0.25, 0.15, 0.4, 0.2);
            sends(p, 0.34, 0.0);
        }),
        // a coin in a video game: a square that falls on its note
        pluck("Coin Slot", &[(E3, 0.6, ModDest::Pitch), (VEL, 0.1, CUT)], |p| {
            osc(p, Square, None, 1.0, 0.0, 0.0);
            p.synth.analog_drift = 0.0;
            filt(p, Lp12Classic, PeakTilt, -1.0, 9000.0, 0.0, 6);
            (p.env1, p.env3) = (env(0.5, 170.0, 0.0, 60.0), env(0.5, 28.0, 0.0, 20.0));
            p.fx.slot1 = fx(Bitcrush, 0.9, 0.7, 0.4, 0.8);
            p.fx.slot2 = fx(Delay, 0.22, 0.14, 0.3, 0.7);
            sends(p, 0.04, 0.0);
        }),
    ]
}

/// Heard as too low at the loudness of the others: short or dark sounds. dB
pub fn louder(name: &str) -> f32 {
    match name {
        "Backbeat Clav" => 5.0,
        "Suitcase Tines" | "Diner Reeds" | "Ballad Eighty-Seven" | "Attic Upright" => 4.0,
        _ => 0.0,
    }
}

pub fn find(name: &str) -> Option<ChannelProgram> {
    [keys(), bells(), plucks()].into_iter().flatten().find(|p| p.name == name)
}
