//! Composes the demo performance (Berlin School), saves it and measures it.
//!   cargo run --release --example berlin_demo -- <app folder> [folder for the WAV files]
//! With `--pack <performance.json>` it makes `packs/Berlin_Night_Train.json`, the demo of a new
//! installation (`factory.rs`), out of a saved performance: the one saved here, or refined in the app.
//! Everything is written here: original notes, sounds made of oscillators and the synthesized drum kit.

use serde_json::json;
use std::path::Path;
use std::sync::atomic::Ordering;
use z16_core::audio_engine::{AudioCommand, BusMatrixConfig, RenderConfig};
use z16_core::bank_manager::MultiSetup;
use z16_core::drum_machine::{DmPattern, DmStep, DrumConfig, DM_TRACK_NOTES};
use z16_core::host::{HostInstance, HostRenderer};
use z16_core::modulation_matrix::{EnvParams, LfoParams, LfoSyncDiv, LfoWave, ModDest, ModMatrixSlot, ModSource, SeqPRoute};
use z16_core::perf_controls::PerfParam;
use z16_core::performance::{PerfConfig, PerfPad, PerfQuant, PerfSeq, PERF_DRUMS};
use z16_core::sequencer::{SeqDirection, SeqPattern, SeqRate, SeqStep, SeqTriggerMode};
use z16_core::voice_engine::{ChannelProgram, InsertFxSlot, InsertFxType, SlideMode, SynthWaveform, VoiceMode};
use z16_core::zplane_filter::FilterModel;
use z16_core::{drum_kit, performance_store, session};

const NAME: &str = "Berlin Night Train";
const BPM: f32 = 108.0;

// ==================== SEQUENCES ====================

/// A line as text: `C2 . Eb3+C4 G2! Bb1~4 D5?60`: `.` rest, `+` chord, `!` accent, `~n` held for n
/// steps, `?n` plays n times out of 100.
fn line(name: &str, rate: SeqRate, gate: u8, text: &str) -> PerfSeq {
    let steps: Vec<SeqStep> = text.split_whitespace().enumerate().map(|(i, w)| step(w, gate, i)).collect();
    let sequence = SeqPattern { length: steps.len() as u8, rate, steps, ..SeqPattern::default() };
    PerfSeq { name: name.into(), sequence }
}

fn step(word: &str, gate: u8, i: usize) -> SeqStep {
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
fn note(n: &str) -> u8 {
    let (name, oct) = n.split_at(n.find(|c: char| c.is_ascii_digit()).unwrap_or_else(|| panic!("note {n}")));
    let pc = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"].iter().position(|x| *x == name).unwrap_or_else(|| panic!("note {n}"));
    (oct.parse::<i32>().unwrap() * 12 + 12 + pc as i32) as u8
}

fn with(mut s: PerfSeq, f: impl FnOnce(&mut SeqPattern)) -> PerfSeq {
    f(&mut s.sequence);
    s
}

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

fn env(attack_ms: f32, decay_ms: f32, sustain: f32, release_ms: f32) -> EnvParams {
    EnvParams { delay_ms: 0.0, attack_ms, hold_ms: 0.0, decay_ms, sustain, release_ms }
}

fn lfo(wave: LfoWave, rate_hz: f32) -> LfoParams {
    LfoParams { wave, rate_hz, sync_to_clock: false, sync_div: LfoSyncDiv::Div1_4, delay_ms: 0.0, key_sync: false }
}

fn fx(fx_type: InsertFxType, mix: f32, param1: f32, param2: f32, param3: f32) -> InsertFxSlot {
    InsertFxSlot { fx_type, enabled: true, mix, param1, param2, param3 }
}

fn sound(name: &str, category: &str, cords: &[(ModSource, f32, ModDest)]) -> ChannelProgram {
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

/// Rows of 16: `x` hit, `X` accent, `o` soft, `g` ghost, `2` ratchet.
fn beat(name: &str, rows: &[(usize, &str)]) -> DmPattern {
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

const KICK: usize = 0;
const SNARE: usize = 1;
const CLAP: usize = 2;
const HAT: usize = 3;
const OPEN: usize = 4;
const LOW_TOM: usize = 5;
const HIGH_TOM: usize = 6;
const CYMBAL: usize = 7;
const RIM: usize = 8;
const SHAKER: usize = 10;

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

// ==================== MEASURES ====================

const SR: f32 = 48_000.0;

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// Peak, RMS and share of the energy below 150 Hz / above 3 kHz of an interleaved stereo signal.
fn measure(x: &[f32]) -> (f32, f32, f32, f32) {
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
fn pack(saved: &Path) {
    let mut file: performance_store::PerformanceFile = serde_json::from_str(&std::fs::read_to_string(saved).expect("read")).expect("a performance");
    for z in file.multi.channels.iter_mut().flat_map(|c| &mut c.program.zones) {
        let path = z.sample_path.replace('\\', "/");
        let at = path.find(&format!("kits/{}/", drum_kit::SYNTH_KIT_NAME)).unwrap_or_else(|| panic!("not a sample of the synth kit: {path}"));
        z.sample_path = path[at..].to_string();
        z.preview_peaks.clear();
    }
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packs/Berlin_Night_Train.json");
    std::fs::write(&out, serde_json::to_string(&file).unwrap()).expect("write");
    println!("packed: {}", out.display());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--pack") {
        return pack(Path::new(args.get(1).expect("performance file")));
    }
    let app_dir = Path::new(args.first().expect("app folder"));
    let tmp = std::env::temp_dir().join("z16_berlin_demo");
    let _ = std::fs::remove_dir_all(&tmp);
    let inst = HostInstance::new(&tmp);
    let (multi, drum) = compose(app_dir, session::current_setup(&inst.core, NAME));
    performance_store::save(app_dir, NAME, multi.clone(), Default::default(), drum.clone()).expect("save");
    println!("saved: {}", app_dir.join("performances").join(format!("{NAME}.json")).display());

    println!("{:<22}{:>8}{:>8}{:>8}{:>8}{:>8}", "", "peak dB", "RMS dB", "<150 %", ">3k %", "voices");
    let all = [CHORDS as u8, BASS as u8, ARP as u8, PERF_DRUMS];
    let groups: [(&str, &[u8], usize); 5] = [("chords", &all[..1], 6), ("bass", &all[1..2], 6), ("arp", &all[2..3], 6), ("drums", &all[3..], 8), ("ALL", &all, 6)];
    // every group has its own engine: they are measured together
    let reports: Vec<String> = std::thread::scope(|s| {
        let (multi, drum, tmp, wav) = (&multi, &drum, &tmp, args.get(1).map(Path::new));
        let jobs = groups.map(|(name, on, slots)| {
            s.spawn(move || {
                let inst = HostInstance::new(&tmp.join(name));
                (0..slots).map(|slot| report(&inst, multi, drum, name, on, slot, wav)).collect::<String>()
            })
        });
        jobs.map(|j| j.join().unwrap()).into()
    });
    print!("{}", reports.concat());
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Eight bars of some pads on their sequence `slot`: a line of measures, and the WAV of the whole.
fn report(inst: &HostInstance, multi: &MultiSetup, drum: &DrumConfig, name: &str, on: &[u8], slot: usize, wav: Option<&Path>) -> String {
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
    while out.len() < (SR * 60.0 / BPM * 4.0) as usize * 8 * 2 {
        out.extend_from_slice(r.render(512));
        voices = voices.max(core.telemetry.active_voices.load(Ordering::Relaxed));
    }
    core.send(AudioCommand::SeqTransport { play: false });
    r.render(512);
    if let Some(dir) = wav.filter(|_| on.len() > 1) {
        let spec = hound::WavSpec { channels: 2, sample_rate: SR as u32, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(dir.join(format!("berlin_{}.wav", slot + 1)), spec).unwrap();
        out.iter().for_each(|s| w.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16).unwrap());
        w.finalize().unwrap();
    }
    let (p, rms, l, h) = measure(&out);
    format!("{:<22}{p:>8.1}{rms:>8.1}{l:>8.0}{h:>8.1}{voices:>8}\n", format!("{name} {}", slot + 1))
}
