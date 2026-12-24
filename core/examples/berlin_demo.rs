//! Composes the demo performance (Berlin School), saves it and measures it.
//!   cargo run --release --example berlin_demo -- <app folder> [folder for the WAV files]
//! With `--pack <performance.json>` it makes `packs/Berlin_Night_Train.json`, the demo of a new
//! installation (`factory.rs`), out of a saved performance: the one saved here, or refined in the app.
//! Everything is written here: original notes, sounds made of oscillators and the synthesized drum kit.

mod common;

use common::*;
use serde_json::json;
use std::path::Path;
use z16_core::audio_engine::BusMatrixConfig;
use z16_core::bank_manager::MultiSetup;
use z16_core::drum_machine::{DrumConfig, DM_TRACK_NOTES};
use z16_core::modulation_matrix::{LfoWave, ModDest, ModSource, SeqPRoute};
use z16_core::perf_controls::PerfParam;
use z16_core::performance::{PerfConfig, PerfPad, PerfQuant, PerfSeq, PERF_DRUMS};
use z16_core::sequencer::{SeqDirection, SeqRate, SeqTriggerMode};
use z16_core::voice_engine::{ChannelProgram, InsertFxType, SlideMode, SynthWaveform, VoiceMode};
use z16_core::zplane_filter::FilterModel;
use z16_core::{drum_kit, session};

const NAME: &str = "Berlin Night Train";
const BPM: f32 = 108.0;

// ==================== SEQUENCES ====================

// The bass and the arpeggios use C Eb F G Bb D only, over a pedal of C: every one of them fits every
// chord, so any pad can be played with any other.

fn bass() -> Vec<PerfSeq> {
    use SeqRate::*;
    vec![
        line("Night Engine", Div1_16, 48, "C2! C2 C3 C2  G2 C2 Bb2 C2  C2! C3 C2 G2  Eb3 C2 Bb2 G2"),
        line("Octave Rails", Div1_16, 42, "C2! C3 C2 C3  C2 C3 Bb1 Bb2  C2! C3 C2 C3  G2 G3 F2 F3"),
        line("Gallop", Div1_16, 40, "C2! . C2 C2  C3 . C2 C2  C2! . C2 C2  Bb2 . G2 G2"),
        line("Twelve Wheels", Div1_16, 46, "C2! G2 C3 C2  Eb3 C2 G2 Bb2  C2 G2 C3 Bb2"), // 12 steps: it turns against the bar
        line("Slow Roots", Div1_8, 70, "C2! . . C2  . . G2 .  C2! . . Eb2  . . F2 G2"),
        line("Long Breath", Div1_4, 90, "C2~4 . . .  Bb1~4 . . ."),
    ]
}

fn arp() -> Vec<PerfSeq> {
    use SeqRate::*;
    vec![
        line("Window Lights", Div1_16, 40, "C4! Eb4 G4 C5  Eb5 C5 G4 Eb4  C4! Eb4 G4 Bb4  D5 Bb4 G4 Eb4"),
        line("Ten Against Sixteen", Div1_16, 40, "C5! G4 Eb4 Bb4 G4  C4! D5 G4 Eb4 Bb4"),
        line("Long Climb", Div1_16, 40, "C4! Eb4 F4 G4  Eb4 F4 G4 Bb4  F4! G4 Bb4 C5  G4 Bb4 C5 D5  Bb4! C5 D5 Eb5  C5 D5 Eb5 G5  D5! Eb5 G5 Bb5  G5 Eb5 D5 Bb4"),
        line("Signals", Div1_8D, 45, "C5! G4 Eb5 Bb4  D5! G4 Bb4 F4"),
        line("Glass Rain", Div1_16, 30, "C6?70 . G5?55 .  Eb6?45 . Bb5?60 G5?35  . C6?50 . D6?40  G5?65 . Eb5?50 ."),
        with(line("Drifting", Div1_16, 40, "C4 G4 Eb5 Bb4  D5 G4 C5 Eb4"), |q| q.direction = SeqDirection::Random),
    ]
}

fn chords() -> Vec<PerfSeq> {
    use SeqRate::*;
    // four bars each, a quarter per step
    vec![
        line("Slow Tide", Div1_4, 95, "Eb3+G3+Bb3+D4~4 . . .  Ab3+C4+Eb4+G4~4 . . .  F3+Ab3+C4+G4~4 . . .  G3+Bb3+D4+F4~4 . . ."),
        line("Two Shores", Div1_4, 95, "Eb3+G3+C4+D4~8 . . .  . . . .  Ab3+C4+Eb4+G4~8 . . .  . . . ."),
        line("Rising", Div1_4, 95, "Eb3+G3+C4+D4~4 . . .  G3+Bb3+D4+Eb4~4 . . .  Ab3+C4+Eb4+Bb4~4 . . .  Bb3+D4+F4+C5~4 . . ."),
        line("Dorian Light", Div1_4, 95, "Eb3+G3+Bb3+D4~4 . . .  F3+A3+C4+F4~4 . . .  Eb3+G3+Bb3+D4~4 . . .  G3+Bb3+D4+F4~4 . . ."),
        line("Pulse Choir", Div1_8, 92, "Eb3+G3+Bb3+D4!~3 . . Eb3+G3+Bb3+D4~3 . . Eb3+G3+Bb3+D4~2 .  Ab3+C4+Eb4+G4!~3 . . Ab3+C4+Eb4+G4~3 . . Ab3+C4+Eb4+G4~2 .  F3+Ab3+C4+G4!~3 . . F3+Ab3+C4+G4~3 . . F3+Ab3+C4+G4~2 .  G3+Bb3+D4+F4!~3 . . G3+Bb3+D4+F4~3 . . G3+Bb3+D4+F4~2 ."),
        line("Open Fifths", Div1_4, 95, "C3+G3+C4+G4~16 . . .  . . . .  . . . .  . . . ."),
    ]
}

// ==================== SOUNDS ====================

/// Round and dark, a short bite from the filter envelope.
fn bass_sound() -> ChannelProgram {
    let mut p = sound("Engine Room Bass", "Bass", &[(ModSource::Env2, 0.42, ModDest::FilterCutoff), (ModSource::Velocity, 0.14, ModDest::FilterCutoff), (ModSource::ModWheel, 0.30, ModDest::FilterCutoff)]);
    let s = &mut p.synth;
    (s.waveform, s.sub_level, s.noise_level, s.detune_cents, s.analog_drift, s.stereo_width) = (SynthWaveform::Saw, 0.55, 0.0, 6.0, 0.22, 0.25);
    let f = &mut p.filter;
    (f.frame_a, f.frame_b, f.cutoff_hz, f.resonance, f.poles, f.drive) = (FilterModel::Ladder, FilterModel::Lp24Resonant, 170.0, 0.38, 12, 0.18);
    p.env1 = env(2.0, 260.0, 0.55, 90.0);
    p.env2 = env(1.0, 190.0, 0.12, 120.0);
    (p.fx.master_fx1_send, p.fx.master_fx2_send, p.fx.comp_amount) = (0.06, 0.0, 0.30);
    p
}

/// Pulses with a dotted echo: the arpeggio answers itself.
fn arp_sound() -> ChannelProgram {
    let mut p = sound("Window Pulse", "Arp/Seq", &[
        (ModSource::Env2, 0.40, ModDest::FilterCutoff),
        (ModSource::Lfo2, 0.16, ModDest::FilterCutoff),
        (ModSource::Lfo1, 0.45, ModDest::SynthPulseWidth),
        (ModSource::Velocity, 0.16, ModDest::FilterCutoff),
        (ModSource::ModWheel, 0.30, ModDest::FilterCutoff),
    ]);
    let s = &mut p.synth;
    (s.waveform, s.osc_b_waveform, s.sub_level, s.noise_level, s.detune_cents, s.analog_drift) = (SynthWaveform::Square, Some(SynthWaveform::Saw), 0.10, 0.0, 9.0, 0.25);
    (s.osc_b_level, s.pulse_width, s.stereo_width) = (0.7, 0.38, 0.8);
    let f = &mut p.filter;
    (f.frame_a, f.frame_b, f.cutoff_hz, f.resonance, f.poles) = (FilterModel::Ladder, FilterModel::PhaserNotch, 1050.0, 0.36, 12);
    p.env1 = env(2.0, 260.0, 0.34, 190.0);
    p.env2 = env(1.0, 210.0, 0.08, 160.0);
    p.lfo1 = lfo(LfoWave::Triangle, 0.31);
    p.lfo2 = lfo(LfoWave::Sine, 0.045); // opens and closes over about 20 seconds
    let dotted = (60_000.0 / BPM * 0.75 - 40.0) / 740.0;
    p.fx.slot1 = fx(InsertFxType::Delay, 0.34, dotted, 0.50, 0.55);
    (p.fx.master_fx1_send, p.fx.master_fx2_send) = (0.30, 0.0);
    p
}

/// Wide strings through a slow phaser.
fn chord_sound() -> ChannelProgram {
    let mut p = sound("Platform Strings", "Pad", &[
        (ModSource::Env2, 0.22, ModDest::FilterCutoff),
        (ModSource::Lfo2, 0.14, ModDest::FilterCutoff),
        (ModSource::Lfo2, 0.30, ModDest::FilterMorph),
        (ModSource::ModWheel, 0.35, ModDest::FilterCutoff),
    ]);
    let s = &mut p.synth;
    (s.waveform, s.osc_b_waveform, s.sub_level, s.noise_level, s.detune_cents, s.analog_drift) = (SynthWaveform::Saw, Some(SynthWaveform::Square), 0.0, 0.03, 14.0, 0.35);
    (s.osc_b_level, s.pulse_width, s.stereo_width) = (0.55, 0.42, 1.0);
    let f = &mut p.filter;
    (f.frame_a, f.frame_b, f.cutoff_hz, f.resonance, f.poles, f.morph) = (FilterModel::Lp24Resonant, FilterModel::FormantAh, 820.0, 0.10, 6, -0.75);
    p.env1 = env(620.0, 1500.0, 0.82, 1900.0);
    p.env2 = env(1400.0, 2600.0, 0.55, 2000.0);
    p.lfo2 = lfo(LfoWave::Sine, 0.07);
    p.fx.slot1 = fx(InsertFxType::Chorus, 0.42, 0.16, 0.55, 0.60);
    p.fx.slot2 = fx(InsertFxType::Phaser, 0.45, 0.04, 0.70, 0.45);
    (p.fx.master_fx1_send, p.fx.master_fx2_send) = (0.48, 0.10);
    p
}

/// For the player's right hand.
fn lead_sound() -> ChannelProgram {
    let mut p = sound("Lonely Signal", "Lead", &[
        (ModSource::Env2, 0.24, ModDest::FilterCutoff),
        (ModSource::Velocity, 0.20, ModDest::FilterCutoff),
        (ModSource::Lfo1, 0.0, ModDest::Pitch),
        (ModSource::ModWheel, 0.03, ModDest::Coord03),
        (ModSource::Aftertouch, 0.03, ModDest::Coord03),
    ]);
    let s = &mut p.synth;
    (s.waveform, s.osc_b_waveform, s.sub_level, s.noise_level, s.detune_cents, s.analog_drift) = (SynthWaveform::Saw, Some(SynthWaveform::Square), 0.12, 0.0, 7.0, 0.25);
    (s.osc_b_level, s.pulse_width, s.stereo_width, s.voice_mode, s.slide_ms, s.slide_mode) = (0.5, 0.5, 0.5, VoiceMode::Mono, 85.0, SlideMode::Legato);
    let f = &mut p.filter;
    (f.frame_a, f.frame_b, f.cutoff_hz, f.resonance, f.poles) = (FilterModel::Ladder, FilterModel::FormantOo, 1500.0, 0.28, 12);
    p.env1 = env(18.0, 700.0, 0.78, 420.0);
    p.env2 = env(30.0, 900.0, 0.35, 400.0);
    p.lfo1 = lfo(LfoWave::Sine, 5.1);
    let dotted = (60_000.0 / BPM * 0.75 - 40.0) / 740.0;
    p.fx.slot1 = fx(InsertFxType::Delay, 0.30, dotted, 0.45, 0.55);
    (p.fx.master_fx1_send, p.fx.master_fx2_send) = (0.38, 0.12);
    p
}

// ==================== DRUMS ====================

fn drums() -> DrumConfig {
    let mut d = DrumConfig::default();
    d.patterns = [
        beat("Departure", &[(KICK, "X...x...x...x..."), (HAT, "..o...o...o...o."), (SHAKER, "g.g.g.g.g.g.g.g.")]),
        beat("Rails", &[(KICK, "X...x...x...x..o"), (SNARE, "....x.......x..."), (HAT, "o.oxo.oxo.oxo.ox"), (RIM, "......o.......o.")]),
        beat("Tunnel", &[(KICK, "X.....x...x....."), (LOW_TOM, "...o.....o...o.."), (HIGH_TOM, "......o....o...."), (SHAKER, "ogogogogogogogog")]),
        beat("Half Speed", &[(KICK, "X.........o....."), (SNARE, "........x......."), (HAT, "o...o...o...o.g."), (OPEN, "..............o.")]),
        beat("Sleepers", &[(HAT, "x.go.gx.go.g"), (RIM, "o....o....o....."), (SHAKER, "..g...g...g...g.")]), // hats of 12 steps
        beat("Express", &[(KICK, "X..xx..xx..xx.x."), (CLAP, "....x.......x..."), (HAT, "xoxoxoxoxoxoxo2o"), (OPEN, "..x...x...x...x.")]),
        beat("Station", &[(KICK, "X..............."), (CYMBAL, "o..............."), (RIM, "......g.....g...")]),
        beat("Arrival", &[(KICK, "X...x...x...x..."), (SNARE, "....X..g....X.g2"), (HAT, "xoxoxoxoxoxoxoxo"), (OPEN, "..o...o...o...o."), (LOW_TOM, "..............x."), (HIGH_TOM, ".............x.."), (CYMBAL, "x...............")]),
    ];
    for (i, v) in [0.86, 0.62, 0.50, 0.46, 0.40, 0.58, 0.55, 0.42, 0.46, 0.40, 0.40].into_iter().enumerate() {
        d.tracks[i].volume = v;
    }
    (d.master, d.swing, d.style, d.preset_name) = (0.85, 0.0, "Berlin School".into(), NAME.into());
    d
}

// ==================== THE PERFORMANCE ====================

/// Part (0-based), level and pan.
const LEAD: usize = 0;
const BASS: usize = 1;
const ARP: usize = 2;
const CHORDS: usize = 3;
const DRUM_PART: usize = 9;
const MIX: [(usize, f32, f32); 5] = [(LEAD, 0.62, 0.0), (BASS, 0.64, 0.0), (ARP, 0.80, 0.0), (CHORDS, 0.46, 0.0), (DRUM_PART, 0.56, 0.0)];

fn compose(app_dir: &Path, base: MultiSetup) -> (MultiSetup, DrumConfig) {
    let mut m = base;
    (m.name, m.bpm) = (NAME.into(), BPM);
    m.bus_config = BusMatrixConfig { dly_time_ms: 60_000.0 / BPM * 0.75, dly_feedback: 0.40, rev_size: 0.86, rev_damp: 0.42, ..BusMatrixConfig::default() };
    let zones = drum_kit::build_synth_kit(&drum_kit::synth_kit_dir(app_dir), &DM_TRACK_NOTES).expect("kit");
    let mut kit = drum_kit::drum_program(drum_kit::SYNTH_KIT_NAME, zones);
    (kit.fx.master_fx1_send, kit.fx.master_fx2_send, kit.fx.comp_amount) = (0.14, 0.0, 0.35);

    let gen = |style: &str, octave: u8| json!({ "style": style, "key": "C", "scale": "Minor", "octave": octave, "octaveRange": 1, "density": 80 });
    let set = |m: &mut MultiSetup, part: usize, mut p: ChannelProgram, first: Option<(&PerfSeq, serde_json::Value)>| {
        let seq = first.is_some();
        if let Some((q, gen)) = first {
            p.sequence = q.sequence.clone();
            p.sequence.gen = gen;
            p.sequence.trigger_mode = SeqTriggerMode::Transport;
        }
        let (_, level, pan) = MIX.into_iter().find(|x| x.0 == part).unwrap();
        let e = &mut m.channels[part];
        (e.mix.level, e.mix.pan, e.mix.seq_enabled, e.mix.aux_a_send, e.mix.aux_b_send) = (level, pan, seq, p.fx.master_fx1_send, p.fx.master_fx2_send);
        e.program = p;
    };
    // P1 opens the filter along the sequence
    let moving = |mut list: Vec<PerfSeq>, amount: f32, gen: serde_json::Value| {
        for q in &mut list {
            q.sequence.p_routes[0] = SeqPRoute { dest: ModDest::FilterCutoff, amount };
            q.sequence.gen = gen.clone();
        }
        list
    };
    let (g_bass, g_arp, g_chords) = (gen("Berlin School", 2), gen("Arpeggio", 4), gen("Ambient", 3));
    let (b, a, c) = (moving(bass(), 0.16, g_bass.clone()), moving(arp(), 0.14, g_arp.clone()), moving(chords(), 0.0, g_chords.clone()));
    set(&mut m, LEAD, lead_sound(), None);
    set(&mut m, BASS, bass_sound(), Some((&b[0], g_bass)));
    set(&mut m, ARP, arp_sound(), Some((&a[0], g_arp)));
    set(&mut m, CHORDS, chord_sound(), Some((&c[0], g_chords)));
    set(&mut m, DRUM_PART, kit, None);

    use PerfParam::*;
    let pad = |part: usize, seqs: Vec<PerfSeq>, params| Some(PerfPad { part: part as u8, on: true, slot: (!seqs.is_empty()).then_some(0), seqs: seqs.into_iter().map(Some).collect(), presets: Vec::new(), params });
    m.performance = Some(PerfConfig {
        name: NAME.into(),
        info: info("Berlin School", "C", "Minor", "A night journey: rolling bass, glittering arpeggios, wide strings. For improvising over it."),
        enabled: true,
        quant: PerfQuant::Bar,
        pads: vec![
            pad(CHORDS, c, [Cutoff, Morph, Reverb]),
            pad(BASS, b, [Cutoff, Resonance, Density]),
            pad(ARP, a, [Cutoff, Resonance, Density]),
            pad(PERF_DRUMS as usize, vec![], [Cutoff, Reverb, Density]),
            pad(LEAD, vec![], [Cutoff, Resonance, Delay]),
        ],
        ..PerfConfig::default()
    }.sanitize());
    (m, drums())
}

fn main() {
    let all = [CHORDS as u8, BASS as u8, ARP as u8, PERF_DRUMS];
    let groups: [(&str, &[u8], usize); 5] = [("chords", &all[..1], 6), ("bass", &all[1..2], 6), ("arp", &all[2..3], 6), ("drums", &all[3..], 8), ("ALL", &all, 6)];
    run(NAME, 8, &groups, |app_dir, inst| compose(app_dir, session::current_setup(&inst.core, NAME)));
}
