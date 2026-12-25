//! Composes the slow demo performance (ambient), saves it and measures it.
//!   cargo run --release --example still_demo -- <app folder> [folder for the WAV files]
//! Loops of different lengths, most of them prime, that never line up the same way twice; notes that
//! may or may not come; sounds that take seconds to arrive and to leave. Everything is written here.

mod common;

use common::*;
use serde_json::json;
use std::path::Path;
use z16_core::audio_engine::BusMatrixConfig;
use z16_core::bank_manager::{MultiSetup, PerfPresetSound};
use z16_core::drum_machine::{DrumConfig, DM_TRACK_NOTES};
use z16_core::host::HostInstance;
use z16_core::modulation_matrix::{LfoWave, ModDest, ModSource};
use z16_core::perf_controls::{self, PerfParam};
use z16_core::performance::{PerfConfig, PerfPad, PerfPreset, PerfQuant, PerfSeq, PerfStage, StagePad, PERF_DRUMS};
use z16_core::sequencer::{SeqDirection, SeqRate, SeqTriggerMode};
use z16_core::voice_engine::{ChannelProgram, InsertFxType, SlideMode, SynthWaveform, VoiceMode};
use z16_core::zplane_filter::FilterModel;
use z16_core::{drum_kit, session};

const NAME: &str = "Still Water Hours";
const BPM: f32 = 56.0;

// D E Gb A B Db over D, and never a G: nothing pulls anywhere, so any pad goes with any other.

/// Soft and even: no beat leans on another.
fn soft(name: &str, rate: SeqRate, text: &str, velocity: u8) -> PerfSeq {
    with(line(name, rate, 96, text), |q| {
        for (i, s) in q.steps.iter_mut().enumerate() {
            s.velocity = velocity - [0, 9, 4, 14, 7][i % 5];
        }
    })
}

/// Chords, each held for some steps (`None`: silence).
fn held(name: &str, rate: SeqRate, chords: &[(&str, usize)]) -> PerfSeq {
    let text: Vec<String> = chords.iter().map(|(c, n)| if *c == "." { ". ".repeat(*n) } else { format!("{c}~{n} {}", ". ".repeat(n - 1)) }).collect();
    soft(name, rate, &text.concat(), 84)
}

fn clouds() -> Vec<PerfSeq> {
    use SeqRate::*;
    vec![
        held("First Light", Div1_2, &[("D3+A3+E4+Gb4", 7), ("B2+Gb3+Db4+E4", 6), ("A2+E3+B3+Db4", 6)]),
        held("Open Water", Div1_2, &[("D3+A3+D4+E4", 9), ("E3+B3+D4+Gb4", 8)]),
        held("Slow Turning", Div1_2, &[("Gb3+A3+Db4+E4", 5), ("E3+A3+B3+D4", 6), ("D3+Gb3+A3+Db4", 5), ("B2+Gb3+A3+D4", 7)]),
        held("Thin Air", Div1_2, &[("Gb4+A4+Db5+E5", 6), (".", 1), ("E4+B4+D5+A5", 6)]),
        held("Under Ice", Div1_2, &[("D3+A3+B3", 8), (".", 2), ("B2+Gb3+A3", 7), (".", 2)]),
        held("Breathing", Div1_2, &[("D3+A3+Gb4", 3), (".", 2), ("E3+B3+Gb4", 3), (".", 3)]),
    ]
}

fn drones() -> Vec<PerfSeq> {
    use SeqRate::*;
    vec![
        held("The Floor", Div1_1, &[("D2", 8), ("A1", 5)]),
        held("Low Tide", Div1_1, &[("D2", 3), (".", 1), ("B1", 3), (".", 1), ("A1", 3)]),
        held("Two Stones", Div1_1, &[("D2+A2", 6), (".", 1)]),
        held("Far Engine", Div1_4, &[("D2", 2), (".", 1), ("D2", 1), (".", 3)]),
        held("Going Down", Div1_1, &[("D2", 2), ("Db2", 2), ("B1", 2), ("A1", 3)]),
        held("One Note", Div1_1, &[("D1+D2", 6), (".", 5)]),
    ]
}

fn keys() -> Vec<PerfSeq> {
    use SeqRate::*;
    vec![
        soft("Seventeen", Div1_4, "Gb4 . . A4 . . . E4 . . . . B4?70 . . . .", 82),
        soft("Twenty Three", Div1_4, "D5 . . . Db5 . . A4 . . . . . Gb4 . . E4?60 . . . . . .", 80),
        soft("Twenty Nine", Div1_8, "E4 . Gb4 . . A4 . . . . . . B4 . . A4?70 . . . . . . D4+A4 . . . . . .", 80),
        soft("A Question", Div1_4, "A4 . B4 . . . E5 . . . . . .", 78),
        soft("Almost a Tune", Div1_4, "Gb4 . E4 D4 . . . A3 . . B3 . . . . D4?80 E4 . . . . . . . . . . . . . .", 84),
        with(soft("Letters", Div1_4, "D4 . . Gb4?60 . A4 . . . Db5?50 . . E5 . . B4?70 . . .", 78), |q| q.direction = SeqDirection::Random),
    ]
}

fn glass() -> Vec<PerfSeq> {
    use SeqRate::*;
    vec![
        soft("Distant", Div1_4D, "A5?60 . . . E6?45 . . . . Gb5?55 .", 74),
        soft("Rain After", Div1_8, "D6?35 . . B5?30 . A5?40 . . . E6?25 . . Gb6?30 . . . A5?35 . . . . . .", 70),
        soft("Two Bells", Div1_2, "Gb5 . . . . B5?80 . . . . . . .", 76),
        soft("Threads", Div1_4T, "D5?50 E5?50 A5?50 B5?40 . . Gb5?50 E5?40 A5?40 . . . . . . . . . .", 68),
        soft("Constellation", Div1_4, "A5?50 . B5?40 . . E6?50 . . . Db6?40 . . Gb5?60 . . . D6?45 . .", 72),
        soft("Last Light", Div1_1, "D6 . . A5?70 . . .", 74),
    ]
}

// ==================== SOUNDS ====================

/// A choir that is not quite there.
fn cloud_sound() -> ChannelProgram {
    let mut p = sound("Slow Weather", "Pad", &[
        (ModSource::Env2, 0.16, ModDest::FilterCutoff),
        (ModSource::Lfo1, 0.10, ModDest::FilterCutoff),
        (ModSource::Lfo2, 0.45, ModDest::FilterMorph),
        (ModSource::Lfo2, 0.12, ModDest::Pan),
        (ModSource::ModWheel, 0.35, ModDest::FilterCutoff),
    ]);
    let s = &mut p.synth;
    (s.waveform, s.osc_b_waveform, s.sub_level, s.noise_level, s.detune_cents, s.analog_drift) = (SynthWaveform::Saw, Some(SynthWaveform::Sine), 0.0, 0.05, 11.0, 0.5);
    (s.osc_b_level, s.stereo_width) = (0.8, 1.0);
    let f = &mut p.filter;
    (f.frame_a, f.frame_b, f.cutoff_hz, f.resonance, f.poles, f.morph) = (FilterModel::Lp24Resonant, FilterModel::FormantOo, 620.0, 0.06, 6, -0.55);
    p.env1 = env(3200.0, 3000.0, 0.85, 5200.0);
    p.env2 = env(4500.0, 5000.0, 0.5, 5000.0);
    p.lfo1 = lfo(LfoWave::Sine, 0.053);
    p.lfo2 = lfo(LfoWave::Triangle, 0.031);
    p.fx.slot1 = fx(InsertFxType::Chorus, 0.45, 0.10, 0.60, 0.40);
    (p.fx.master_fx1_send, p.fx.master_fx2_send) = (0.62, 0.12);
    p
}

fn drone_sound() -> ChannelProgram {
    let mut p = sound("Sea Floor", "Bass", &[(ModSource::Lfo1, 0.12, ModDest::FilterCutoff), (ModSource::Lfo2, 0.10, ModDest::AmpLevel), (ModSource::ModWheel, 0.30, ModDest::FilterCutoff)]);
    let s = &mut p.synth;
    (s.waveform, s.osc_b_waveform, s.sub_level, s.noise_level, s.detune_cents, s.analog_drift) = (SynthWaveform::Sine, Some(SynthWaveform::Saw), 0.22, 0.02, 5.0, 0.35);
    (s.osc_b_level, s.stereo_width) = (0.45, 0.4);
    let f = &mut p.filter;
    (f.frame_a, f.frame_b, f.cutoff_hz, f.resonance, f.poles) = (FilterModel::Ladder, FilterModel::Lp24Resonant, 260.0, 0.12, 12);
    p.env1 = env(1800.0, 2500.0, 0.85, 3600.0);
    p.lfo1 = lfo(LfoWave::Sine, 0.041);
    p.lfo2 = lfo(LfoWave::Sine, 0.067);
    (p.fx.master_fx1_send, p.fx.master_fx2_send) = (0.22, 0.0);
    p
}

/// A piano heard through a wall, on a tape that is not quite steady.
fn key_sound() -> ChannelProgram {
    let mut p = sound("Felt and Tape", "Keys", &[
        (ModSource::Velocity, 0.22, ModDest::FilterCutoff),
        (ModSource::Env2, 0.20, ModDest::FilterCutoff),
        (ModSource::Lfo1, 0.002, ModDest::Pitch),
        (ModSource::ModWheel, 0.30, ModDest::FilterCutoff),
    ]);
    let s = &mut p.synth;
    (s.waveform, s.fm_amount, s.fm_ratio, s.sub_level, s.noise_level, s.detune_cents, s.analog_drift, s.stereo_width) = (SynthWaveform::FmBell, 0.16, 2.0, 0.0, 0.015, 3.0, 0.3, 0.6);
    let f = &mut p.filter;
    (f.frame_a, f.frame_b, f.cutoff_hz, f.resonance, f.poles) = (FilterModel::Lp12Classic, FilterModel::PeakTilt, 1100.0, 0.05, 6);
    p.env1 = env(8.0, 3800.0, 0.0, 2600.0);
    p.env2 = env(2.0, 900.0, 0.0, 800.0);
    p.lfo1 = lfo(LfoWave::Sine, 0.6);
    p.fx.slot1 = fx(InsertFxType::Delay, 0.36, 0.86, 0.58, 0.40);
    (p.fx.master_fx1_send, p.fx.master_fx2_send) = (0.50, 0.30);
    p
}

fn glass_sound() -> ChannelProgram {
    let mut p = sound("Window Frost", "Bell", &[(ModSource::Velocity, 0.20, ModDest::FilterCutoff), (ModSource::Lfo2, 0.55, ModDest::Pan), (ModSource::ModWheel, 0.30, ModDest::FilterCutoff)]);
    let s = &mut p.synth;
    (s.waveform, s.fm_amount, s.fm_ratio, s.sub_level, s.noise_level, s.detune_cents, s.analog_drift, s.stereo_width) = (SynthWaveform::FmBell, 0.30, 3.5, 0.0, 0.0, 4.0, 0.25, 0.9);
    let f = &mut p.filter;
    (f.frame_a, f.frame_b, f.cutoff_hz, f.resonance, f.poles) = (FilterModel::Lp12Classic, FilterModel::PeakTilt, 3200.0, 0.05, 6);
    p.env1 = env(25.0, 4200.0, 0.0, 4200.0);
    p.lfo2 = lfo(LfoWave::Triangle, 0.11);
    p.fx.slot1 = fx(InsertFxType::Delay, 0.40, 0.97, 0.62, 0.65);
    (p.fx.master_fx1_send, p.fx.master_fx2_send) = (0.72, 0.35);
    p
}

/// The voices of the played part, for its pads 9-16.
fn voices() -> Vec<ChannelProgram> {
    let voice = |name: &str, category: &str, wave, b, cutoff: f32, attack: f32, release: f32| {
        let mut p = sound(name, category, &[
            (ModSource::Env2, 0.14, ModDest::FilterCutoff),
            (ModSource::Velocity, 0.22, ModDest::FilterCutoff),
            (ModSource::ModWheel, 0.25, ModDest::FilterCutoff),
            (ModSource::Aftertouch, 0.20, ModDest::FilterCutoff),
            (ModSource::Lfo2, 0.10, ModDest::FilterCutoff),
        ]);
        let s = &mut p.synth;
        (s.waveform, s.osc_b_waveform, s.osc_b_level, s.sub_level, s.noise_level, s.detune_cents, s.analog_drift, s.stereo_width) = (wave, b, 0.6, 0.0, 0.02, 8.0, 0.35, 0.8);
        let f = &mut p.filter;
        (f.frame_a, f.frame_b, f.cutoff_hz, f.resonance, f.poles) = (FilterModel::Lp24Resonant, FilterModel::FormantOo, cutoff, 0.10, 6);
        p.env1 = env(attack, 1800.0, 0.8, release);
        p.env2 = env(attack * 1.5, 2500.0, 0.4, release);
        p.lfo2 = lfo(LfoWave::Sine, 0.09);
        p.fx.slot1 = fx(InsertFxType::Delay, 0.30, 0.86, 0.50, 0.45);
        (p.fx.master_fx1_send, p.fx.master_fx2_send) = (0.58, 0.25);
        p
    };
    use SynthWaveform::*;
    let mut horn = voice("Far Horn", "Lead", Saw, Some(Sine), 900.0, 260.0, 1600.0);
    (horn.synth.voice_mode, horn.synth.slide_ms, horn.synth.slide_mode) = (VoiceMode::Mono, 180.0, SlideMode::Legato);
    let mut reed = voice("Paper Reed", "Lead", Square, Some(Sine), 1100.0, 140.0, 1200.0);
    (reed.synth.voice_mode, reed.synth.slide_ms, reed.synth.slide_mode, reed.synth.pulse_width) = (VoiceMode::Mono, 120.0, SlideMode::Legato, 0.32);
    let mut air = voice("Breath on Glass", "Pad", Sine, Some(Sine), 2400.0, 700.0, 3200.0);
    (air.synth.noise_level, air.synth.osc_b_semi) = (0.14, 12.0);
    let strings = voice("Grey Strings", "Pad", Saw, Some(Saw), 1000.0, 900.0, 3000.0);
    let mut choir = voice("Empty Church", "Pad", Saw, Some(Square), 1500.0, 1100.0, 3600.0);
    (choir.filter.frame_a, choir.filter.frame_b, choir.filter.morph) = (FilterModel::FormantOo, FilterModel::FormantAh, -0.4);
    let mut piano = key_sound();
    piano.name = "Felt, Close By".into();
    piano.filter.cutoff_hz = 1800.0;
    vec![horn, reed, air, strings, choir, piano]
}

// ==================== DRUMS ====================

/// Hardly there: a pulse, some wood, some sand.
fn drums() -> DrumConfig {
    let mut d = DrumConfig::default();
    d.patterns = [
        beat("Heartbeat", &[(KICK, "o..g............")]),
        beat("Sand", &[(SHAKER, "x..o..x...o..x..")]),
        beat("Wood", &[(RIM, "......g.......g."), (LOW_TOM, "o...............")]),
        beat("Walking Slowly", &[(KICK, "o.......g......."), (SHAKER, "....g.......g..."), (RIM, "..........g.....")]),
        beat("Seven Steps", &[(LOW_TOM, "o...g.."), (SHAKER, "..g..")]), // 7 against 5
        beat("Far Bell", &[(CYMBAL, "x...............")]),
        beat("Rain on Wood", &[(RIM, "g..g...g.g..."), (HIGH_TOM, "......g...."), (SHAKER, "g.g.g.g.g.g.g.g.")]),
        beat("Almost a Beat", &[(KICK, "o.....g...o....."), (RIM, "....g.......g..."), (HAT, "..g...g...g...g."), (SHAKER, "g..g..g..g..g..g")]),
    ];
    for (i, v) in [0.80, 0.4, 0.4, 0.5, 0.3, 0.62, 0.55, 0.85, 0.60, 0.40, 1.0].into_iter().enumerate() {
        d.tracks[i].volume = v;
    }
    (d.master, d.swing, d.style, d.preset_name) = (0.8, 0.0, "Ambient".into(), NAME.into());
    d
}

// ==================== THE PERFORMANCE ====================

const VOICE: usize = 0;
const DRONE: usize = 1;
const KEYS: usize = 2;
const CLOUD: usize = 3;
const GLASS: usize = 4;
const DRUM_PART: usize = 9;
const MIX: [(usize, f32); 6] = [(VOICE, 0.46), (DRONE, 0.68), (KEYS, 0.76), (CLOUD, 0.25), (GLASS, 0.84), (DRUM_PART, 0.58)];

/// Stages: sequence of clouds, drone, keys, glass, pattern of the drums, voice; how open the filters are.
type Hour = ([Option<u8>; 5], u8, f32);
const HOURS: [Hour; 8] = [
    ([Some(0), None, None, None, None], 0, 0.0),
    ([Some(0), Some(0), None, Some(0), None], 0, 0.02),
    ([Some(1), Some(1), Some(0), None, None], 1, 0.04),
    ([Some(1), Some(0), Some(1), Some(2), Some(0)], 2, 0.06),
    ([Some(2), Some(4), Some(4), Some(4), Some(3)], 3, 0.10),
    ([Some(3), Some(3), Some(2), Some(3), Some(6)], 4, 0.08),
    ([Some(5), None, Some(3), Some(1), Some(5)], 5, 0.02),
    ([Some(4), Some(5), None, Some(5), None], 0, -0.06),
];

fn compose(app_dir: &Path, inst: &HostInstance) -> (MultiSetup, DrumConfig) {
    let core = &inst.core;
    let mut m = session::current_setup(core, NAME);
    (m.name, m.bpm) = (NAME.into(), BPM);
    m.bus_config = BusMatrixConfig { dly_time_ms: 60_000.0 / BPM * 0.75, dly_feedback: 0.55, rev_size: 0.95, rev_damp: 0.55, rev_level: 0.95, ..BusMatrixConfig::default() };
    let zones = drum_kit::build_synth_kit(&drum_kit::synth_kit_dir(app_dir), &DM_TRACK_NOTES).expect("kit");
    let mut kit = drum_kit::drum_program(drum_kit::SYNTH_KIT_NAME, zones);
    (kit.fx.master_fx1_send, kit.fx.master_fx2_send, kit.filter.enabled, kit.filter.cutoff_hz) = (0.55, 0.12, true, 2600.0);

    let gen = json!({ "style": "Ambient", "key": "D", "scale": "Major", "octave": 4, "octaveRange": 1, "density": 25 });
    let written = |mut list: Vec<PerfSeq>| {
        for q in &mut list {
            q.sequence.gen = gen.clone();
        }
        list
    };
    let (clouds, drones, keys, glass, voices) = (written(clouds()), written(drones()), written(keys()), written(glass()), voices());
    let mut set = |part: usize, mut p: ChannelProgram, first: Option<&PerfSeq>| {
        if let Some(q) = first {
            p.sequence = q.sequence.clone();
            p.sequence.trigger_mode = SeqTriggerMode::Transport;
        }
        let e = &mut m.channels[part];
        e.mix.level = MIX.iter().find(|x| x.0 == part).unwrap().1;
        (e.mix.seq_enabled, e.mix.aux_a_send, e.mix.aux_b_send) = (first.is_some(), p.fx.master_fx1_send, p.fx.master_fx2_send);
        e.program = p;
    };
    set(VOICE, voices[0].clone(), None);
    set(DRONE, drone_sound(), Some(&drones[0]));
    set(KEYS, key_sound(), Some(&keys[0]));
    set(CLOUD, cloud_sound(), Some(&clouds[0]));
    set(GLASS, glass_sound(), Some(&glass[0]));
    set(DRUM_PART, kit, None);

    let presets = voices.iter().enumerate().map(|(i, p)| Some(PerfPreset { id: i as u32 + 1, name: p.name.clone(), category: p.category.clone() })).collect();
    m.perf_presets = voices.into_iter().enumerate().map(|(i, program)| PerfPresetSound { id: i as u32 + 1, program }).collect();
    use PerfParam::*;
    let pad = |part: usize, seqs: Vec<PerfSeq>, params| Some(PerfPad { part: part as u8, on: true, slot: (!seqs.is_empty()).then_some(0), seqs: seqs.into_iter().map(Some).collect(), presets: Vec::new(), params });
    let voice = Some(PerfPad { part: VOICE as u8, on: true, slot: Some(0), seqs: Vec::new(), presets, params: [Cutoff, Reverb, Delay] });
    m.performance = Some(PerfConfig {
        name: NAME.into(),
        info: info("Ambient", "D", "Major", "Slow and suspended: loops of different lengths that never meet the same way twice."),
        enabled: true,
        quant: PerfQuant::Bar,
        pads: vec![
            pad(CLOUD, clouds, [Cutoff, Morph, Reverb]),
            pad(DRONE, drones, [Cutoff, Resonance, Reverb]),
            pad(KEYS, keys, [Cutoff, Delay, Density]),
            pad(GLASS, glass, [Cutoff, Delay, Density]),
            pad(PERF_DRUMS as usize, vec![], [Cutoff, Reverb, Density]),
            voice,
        ],
        ..PerfConfig::default()
    }.sanitize());

    // the stages need the values of the encoders: read from the engine with everything on it
    session::restore_multi_setup(core, m.clone());
    let values = perf_controls::snapshot(core);
    let perf = m.performance.as_mut().unwrap();
    for (n, (slots, voice, open)) in HOURS.into_iter().enumerate() {
        let mut pads: Vec<Option<StagePad>> = perf.pads.iter().zip(slots).map(|(p, slot)| p.as_ref().map(|p| StagePad { part: p.part, on: slot.is_some(), slot })).collect();
        pads.push(Some(StagePad { part: VOICE as u8, on: true, slot: Some(voice) }));
        let mut values = values.clone();
        for (i, pad) in values.iter_mut().enumerate() {
            if i == pads.len() - 1 {
                pad.retain(|v| v.param.is_none()); // each voice has its own filter and echo
            }
            pad.iter_mut().filter(|v| v.param == Some(Cutoff)).for_each(|v| v.value = (v.value + open).clamp(0.0, 1.0));
        }
        perf.stages[n] = Some(PerfStage { pads, values, ..PerfStage::default() });
    }
    (m, drums())
}

fn main() {
    let all = [CLOUD as u8, DRONE as u8, KEYS as u8, GLASS as u8, PERF_DRUMS];
    let groups: [(&str, &[u8], usize); 6] = [("clouds", &all[..1], 6), ("drone", &all[1..2], 6), ("keys", &all[2..3], 6), ("glass", &all[3..4], 6), ("drums", &all[4..], 8), ("ALL", &all, 6)];
    run(NAME, 12, &groups, compose);
}
