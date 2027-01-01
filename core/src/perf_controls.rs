//! PERFORMANCE, below the pads: three encoders, a pan and a volume slider for each pad, and the master volume.
//! Moved on the screen or by a learned MIDI controller, always as 0..1; here is what each one means.

use crate::audio_engine::{AudioCommand, EngineCore};
use crate::lock_unpoisoned;
use crate::modulation_matrix::{EnvParams, ModDest};
use crate::performance::{PerfConfig, StageValue, PERF_DRUMS, PERF_PADS};
use crate::voice_engine::{ChannelMix, ChannelRuntime, PresetFxConfig, SynthConfig};
use crate::zplane_filter::ZPlaneParams;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;

pub const ENCODERS: usize = 3;
/// Controls of a pad: the encoders, then the volume
pub const PAD_CTLS: usize = ENCODERS + 1;
/// Control numbers: pad * PAD_CTLS + control, then the master volume
pub const CTL_MASTER: u8 = (PERF_PADS * PAD_CTLS) as u8;
/// After it the pans of the eight pads
pub const CTL_PAN: u8 = CTL_MASTER + 1;
pub const CTL_COUNT: u8 = CTL_PAN + PERF_PADS as u8;

pub(crate) const LEVEL_MAX: f32 = 1.4;

pub fn control_name(ctl: u8) -> String {
    if ctl >= CTL_PAN {
        return format!("PERFORM PAN {}", ctl - CTL_PAN + 1);
    }
    if ctl == CTL_MASTER {
        return "PERFORM MASTER VOLUME".into();
    }
    let (pad, k) = (ctl as usize / PAD_CTLS + 1, ctl as usize % PAD_CTLS);
    if k == ENCODERS { format!("PERFORM VOLUME {pad}") } else { format!("PERFORM PAD {pad} ENCODER {}", k + 1) }
}

/// What an encoder moves on its part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PerfParam {
    Cutoff,
    Resonance,
    Morph,
    Drive,
    Attack,
    Decay,
    Release,
    Sub,
    Noise,
    Detune,
    Fm,
    Reverb,
    Delay,
    Insert1Mix,
    Insert2Mix,
    Insert1Param,
    Insert2Param,
    Compressor,
    /// AMP of the preset, after its effects: louder than the volume can go
    Gain,
    Pan,
    /// Of the part's sequence, on top of the general SEQ DENSITY, or of the drums, while in the performance
    Density,
    /// MIDI A..P of the part: what they do is in its Modulation Matrix
    MidiA,
    MidiB,
    MidiC,
    MidiD,
    MidiE,
    MidiF,
    MidiG,
    MidiH,
    MidiI,
    MidiJ,
    MidiK,
    MidiL,
    MidiM,
    MidiN,
    MidiO,
    MidiP,
}

impl PerfParam {
    /// In the order of the numbers
    const ALL: [PerfParam; 37] = [
        PerfParam::Cutoff, PerfParam::Resonance, PerfParam::Morph, PerfParam::Drive, PerfParam::Attack, PerfParam::Decay, PerfParam::Release, PerfParam::Sub, PerfParam::Noise, PerfParam::Detune, PerfParam::Fm, PerfParam::Reverb, PerfParam::Delay, PerfParam::Insert1Mix, PerfParam::Insert2Mix, PerfParam::Insert1Param, PerfParam::Insert2Param, PerfParam::Compressor, PerfParam::Gain, PerfParam::Pan, PerfParam::Density, PerfParam::MidiA, PerfParam::MidiB, PerfParam::MidiC, PerfParam::MidiD, PerfParam::MidiE, PerfParam::MidiF, PerfParam::MidiG, PerfParam::MidiH, PerfParam::MidiI, PerfParam::MidiJ, PerfParam::MidiK, PerfParam::MidiL, PerfParam::MidiM, PerfParam::MidiN, PerfParam::MidiO, PerfParam::MidiP
    ];

    pub fn macro_index(self) -> Option<usize> {
        (self as usize).checked_sub(PerfParam::MidiA as usize)
    }

    /// Its name on the part: a MIDI control says also the first thing that it moves.
    fn name_on(self, ch: &ChannelRuntime) -> String {
        let Some(i) = self.macro_index() else { return self.name().into() };
        let cord = ch.program.mod_matrix.iter().find(|c| c.source.macro_index() == Some(i) && c.amount != 0.0 && c.dest != ModDest::Off);
        cord.map_or_else(|| self.name().into(), |c| format!("{} {}", &self.name()[5..], dest_name(c.dest)))
    }

    pub fn name(self) -> &'static str {
        match self {
            PerfParam::Cutoff => "Cutoff",
            PerfParam::Resonance => "Resonance",
            PerfParam::Morph => "Filter Morph",
            PerfParam::Drive => "Filter Drive",
            PerfParam::Attack => "Attack",
            PerfParam::Decay => "Decay",
            PerfParam::Release => "Release",
            PerfParam::Sub => "Sub",
            PerfParam::Noise => "Noise",
            PerfParam::Detune => "Detune",
            PerfParam::Fm => "FM Amount",
            PerfParam::Reverb => "Reverb",
            PerfParam::Delay => "Delay",
            PerfParam::Insert1Mix => "FX 1 Mix",
            PerfParam::Insert2Mix => "FX 2 Mix",
            PerfParam::Insert1Param => "FX 1 Param",
            PerfParam::Insert2Param => "FX 2 Param",
            PerfParam::Compressor => "Compressor",
            PerfParam::Gain => "Gain",
            PerfParam::Pan => "Pan",
            PerfParam::Density => "Density",
            PerfParam::MidiA => "MIDI A",
            PerfParam::MidiB => "MIDI B",
            PerfParam::MidiC => "MIDI C",
            PerfParam::MidiD => "MIDI D",
            PerfParam::MidiE => "MIDI E",
            PerfParam::MidiF => "MIDI F",
            PerfParam::MidiG => "MIDI G",
            PerfParam::MidiH => "MIDI H",
            PerfParam::MidiI => "MIDI I",
            PerfParam::MidiJ => "MIDI J",
            PerfParam::MidiK => "MIDI K",
            PerfParam::MidiL => "MIDI L",
            PerfParam::MidiM => "MIDI M",
            PerfParam::MidiN => "MIDI N",
            PerfParam::MidiO => "MIDI O",
            PerfParam::MidiP => "MIDI P",
        }
    }

    pub const DEFAULTS: [PerfParam; ENCODERS] = [PerfParam::Cutoff, PerfParam::Resonance, PerfParam::Density];
}

/// GAIN in dB, as AMP on the PRESET FX page
const GAIN_MIN: f32 = -24.0;
const GAIN_MAX: f32 = 12.0;
fn db_of(v: f32) -> f32 {
    GAIN_MIN + (GAIN_MAX - GAIN_MIN) * v
}

const ENV_MAX_MS: f32 = 8000.0;
fn ms_of(v: f32) -> f32 {
    ENV_MAX_MS * v * v * v
}
fn of_ms(ms: f32) -> f32 {
    (ms / ENV_MAX_MS).clamp(0.0, 1.0).cbrt()
}

/// For the display of a controller.
fn dest_name(d: ModDest) -> String {
    match d {
        ModDest::AuxASend | ModDest::AuxASendScale => "Reverb".into(),
        ModDest::AuxBSend | ModDest::AuxBSendScale => "Delay".into(),
        ModDest::InsertFx1Mix | ModDest::InsertFx1MixScale => "FX 1 Mix".into(),
        ModDest::InsertFx2Mix | ModDest::InsertFx2MixScale => "FX 2 Mix".into(),
        ModDest::FilterCutoff => "Cutoff".into(),
        ModDest::FilterResonance => "Resonance".into(),
        ModDest::FilterMorph => "Filter Morph".into(),
        ModDest::FilterDrive => "Filter Drive".into(),
        ModDest::AmpGain => "Gain".into(),
        ModDest::CompAmount => "Compressor".into(),
        d => format!("{d:?}"),
    }
}

fn read(audio: &EngineCore, part: usize, ch: &ChannelRuntime, p: PerfParam) -> f32 {
    let (prog, mix) = (&ch.program, &ch.mix);
    let v = match p {
        PerfParam::Cutoff => (prog.filter.cutoff_hz.max(20.0) / 20.0).ln() / 1000f32.ln(),
        PerfParam::Resonance => prog.filter.resonance / 0.95,
        PerfParam::Morph => (prog.filter.morph + 1.0) / 2.0,
        PerfParam::Drive => prog.filter.drive,
        PerfParam::Attack => of_ms(prog.env1.attack_ms),
        PerfParam::Decay => of_ms(prog.env1.decay_ms),
        PerfParam::Release => of_ms(prog.env1.release_ms),
        PerfParam::Sub => prog.synth.sub_level,
        PerfParam::Noise => prog.synth.noise_level,
        PerfParam::Detune => prog.synth.detune_cents / 50.0,
        PerfParam::Fm => prog.synth.fm_amount,
        PerfParam::Reverb => mix.aux_a_send,
        PerfParam::Delay => mix.aux_b_send,
        PerfParam::Insert1Mix => prog.fx.slot1.mix,
        PerfParam::Insert2Mix => prog.fx.slot2.mix,
        PerfParam::Insert1Param => prog.fx.slot1.param1,
        PerfParam::Insert2Param => prog.fx.slot2.param1,
        PerfParam::Compressor => prog.fx.comp_amount,
        PerfParam::Gain => (prog.fx.amp_gain_db - GAIN_MIN) / (GAIN_MAX - GAIN_MIN),
        PerfParam::Pan => (mix.pan + 1.0) / 2.0,
        PerfParam::Density => mix.seq_density,
        p => p.macro_index().map_or(0.0, |i| audio.telemetry.part_macro(part, i)),
    };
    v.clamp(0.0, 1.0)
}

fn text(p: PerfParam, v: f32) -> String {
    match p {
        PerfParam::Cutoff => match 20.0 * 1000f32.powf(v) {
            hz if hz >= 1000.0 => format!("{:.1} kHz", hz / 1000.0),
            hz => format!("{hz:.0} Hz"),
        },
        PerfParam::Morph => format!("{:+.0}%", v * 200.0 - 100.0),
        PerfParam::Gain => format!("{:+.1} dB", db_of(v)),
        PerfParam::Detune => format!("{:.0} ct", v * 50.0),
        PerfParam::Attack | PerfParam::Decay | PerfParam::Release => match ms_of(v) {
            ms if ms >= 1000.0 => format!("{:.1} s", ms / 1000.0),
            ms => format!("{ms:.0} ms"),
        },
        PerfParam::Pan => match ((v * 2.0 - 1.0) * 50.0).round() {
            0.0 => "C".into(),
            x if x < 0.0 => format!("L{:.0}", -x),
            x => format!("R{x:.0}"),
        },
        _ => format!("{:.0}%", v * 100.0),
    }
}

/// Sets the parameter on the control-plane part and tells the engine.
fn write(audio: &EngineCore, channel: usize, ch: &mut ChannelRuntime, p: PerfParam, v: f32) {
    let prog = &mut ch.program;
    match p {
        PerfParam::Cutoff | PerfParam::Resonance | PerfParam::Morph | PerfParam::Drive => {
            let f = &mut prog.filter;
            match p {
                PerfParam::Cutoff => f.cutoff_hz = 20.0 * 1000f32.powf(v),
                PerfParam::Resonance => f.resonance = v * 0.95,
                PerfParam::Morph => f.morph = v * 2.0 - 1.0,
                _ => f.drive = v,
            }
            f.enabled = true; // a filter that is off (the drum kit's) would leave the encoder dead
            audio.send(AudioCommand::SetChannelFilter { channel, filter: prog.filter });
        }
        PerfParam::Attack | PerfParam::Decay | PerfParam::Release => {
            let e = &mut prog.env1;
            match p {
                PerfParam::Attack => e.attack_ms = ms_of(v),
                PerfParam::Decay => e.decay_ms = ms_of(v),
                _ => e.release_ms = ms_of(v).max(1.0),
            }
            audio.send(AudioCommand::SetChannelEnv { channel, env_idx: 0, env: prog.env1 });
        }
        PerfParam::Sub | PerfParam::Noise | PerfParam::Detune | PerfParam::Fm => {
            let s = &mut prog.synth;
            match p {
                PerfParam::Sub => s.sub_level = v,
                PerfParam::Noise => s.noise_level = v,
                PerfParam::Detune => s.detune_cents = v * 50.0,
                _ => s.fm_amount = v,
            }
            audio.send(AudioCommand::SetChannelSynth { channel, synth: prog.synth });
        }
        PerfParam::Insert1Mix | PerfParam::Insert2Mix | PerfParam::Insert1Param | PerfParam::Insert2Param | PerfParam::Compressor | PerfParam::Gain => {
            let fx = &mut prog.fx;
            match p {
                PerfParam::Insert1Mix => fx.slot1.mix = v,
                PerfParam::Insert2Mix => fx.slot2.mix = v,
                PerfParam::Insert1Param => fx.slot1.param1 = v,
                PerfParam::Insert2Param => fx.slot2.param1 = v,
                PerfParam::Compressor => fx.comp_amount = v,
                _ => fx.amp_gain_db = db_of(v),
            }
            audio.send(AudioCommand::SetChannelFx { channel, fx: prog.fx });
        }
        PerfParam::Reverb | PerfParam::Delay | PerfParam::Pan | PerfParam::Density => {
            match p {
                PerfParam::Reverb => (ch.mix.aux_a_send, prog.fx.master_fx1_send) = (v, v),
                PerfParam::Delay => (ch.mix.aux_b_send, prog.fx.master_fx2_send) = (v, v),
                PerfParam::Pan => ch.mix.pan = if (v - 0.5).abs() < 0.01 { 0.0 } else { v * 2.0 - 1.0 },
                _ => ch.mix.seq_density = v,
            }
            audio.send(AudioCommand::SetChannelMix { channel, mix: ch.mix });
        }
        p => {
            if let Some(i) = p.macro_index() {
                crate::session::set_part_macro(audio, channel, i, v);
            }
        }
    }
}

/// An encoder or slider as the page shows it.
#[derive(Debug, Clone, Serialize)]
pub struct Shown {
    pub param: Option<PerfParam>,
    pub value: f32,
    pub text: String,
}

/// A pad's controls, and the part's settings they change (for the other pages).
#[derive(Debug, Clone, Serialize)]
pub struct PadControls {
    pub part: usize,
    /// Encoders 1-3, volume, pan
    pub ctls: Vec<Shown>,
    pub filter: ZPlaneParams,
    pub mix: ChannelMix,
    pub fx: PresetFxConfig,
    pub synth: SynthConfig,
    pub env1: EnvParams,
}

#[derive(Debug, Clone, Serialize)]
pub struct Controls {
    pub pads: Vec<Option<PadControls>>,
    /// Moved since the last stage was recalled or stored
    pub moved: bool,
    pub master: Shown,
}

/// The part a pad's controls act on (for the drums, the one its first track plays), and its encoders:
/// a part played live has the reverb in place of DENSITY.
fn target(audio: &EngineCore, cfg: &PerfConfig, pad: usize) -> Option<(usize, [PerfParam; ENCODERS])> {
    let p = cfg.pads.get(pad)?.as_ref()?;
    let drums = p.part == PERF_DRUMS;
    let part = if drums { audio.drum_part() } else { p.part as usize };
    let seq = drums || lock_unpoisoned(&audio.shadow_channels)[part].mix.seq_enabled;
    Some((part, p.params.map(|x| if x == PerfParam::Density && !seq { PerfParam::Reverb } else { x })))
}

fn is_drums(cfg: &PerfConfig, pad: usize) -> bool {
    cfg.pads.get(pad).and_then(|p| p.as_ref()).is_some_and(|p| p.part == PERF_DRUMS)
}

fn pad_controls(audio: &EngineCore, cfg: &PerfConfig, pad: usize) -> Option<PadControls> {
    let (part, params) = target(audio, cfg, pad)?;
    let drums = is_drums(cfg, pad);
    let ch = &lock_unpoisoned(&audio.shadow_channels)[part];
    let mut ctls: Vec<Shown> = params
        .into_iter()
        .map(|p| {
            let value = if drums && p == PerfParam::Density { cfg.drum_density } else { read(audio, part, ch, p) };
            Shown { param: Some(p), value, text: text(p, value) }
        })
        .collect();
    ctls.push(volume(ch.mix.level));
    let pan = read(audio, part, ch, PerfParam::Pan);
    ctls.push(Shown { param: Some(PerfParam::Pan), value: pan, text: text(PerfParam::Pan, pan) });
    let p = &ch.program;
    Some(PadControls { part, ctls, filter: p.filter, mix: ch.mix, fx: p.fx, synth: p.synth, env1: p.env1 })
}

fn volume(level: f32) -> Shown {
    Shown { param: None, value: (level / LEVEL_MAX).clamp(0.0, 1.0), text: format!("{:.0}%", level * 100.0) }
}

pub fn all(audio: &EngineCore) -> Controls {
    let cfg = audio.performance();
    let master = lock_unpoisoned(&audio.shadow_bus_cfg).master_gain;
    let drum_part = audio.drum_part();
    let moved = moved_since_stage(audio, &*lock_unpoisoned(&audio.shadow_channels), &cfg, drum_part);
    Controls { moved, pads: (0..PERF_PADS).map(|i| pad_controls(audio, &cfg, i)).collect(), master: volume(master) }
}

/// What eight encoders of a controller move. With no PERFORMANCE on: the part that the page shows (on
/// DRUMS, that of the drums), or the eight parts of the bank.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnobPage {
    /// The selected pad: its three encoders, then five more parameters
    Part,
    /// One for each pad
    Pan,
    Reverb,
}

pub const KNOBS: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct Knob {
    /// Or the part, with no PERFORMANCE on
    pub pad: usize,
    pub param: PerfParam,
    pub name: String,
    pub value: f32,
    pub text: String,
    /// Sound of the part, or the Drum Machine
    pub part: String,
}

/// After the pad's own three, the first of these that aren't there already.
const MORE: [PerfParam; 9] = [
    PerfParam::Cutoff, PerfParam::Resonance, PerfParam::Reverb, PerfParam::Delay, PerfParam::Release, PerfParam::Attack,
    PerfParam::Drive, PerfParam::Morph, PerfParam::Pan,
];

/// Of the part shown: always the same, so that the hands learn them.
const RACK: [PerfParam; KNOBS] = [
    PerfParam::Cutoff, PerfParam::Resonance, PerfParam::Attack, PerfParam::Release, PerfParam::Drive, PerfParam::Morph, PerfParam::Reverb, PerfParam::Delay,
];

fn knob_target(audio: &EngineCore, page: KnobPage, i: usize) -> Option<(usize, usize, bool, PerfParam)> {
    let drum_part = audio.drum_part();
    let channels = lock_unpoisoned(&audio.shadow_channels);
    let cfg = lock_unpoisoned(&audio.shadow_perf);
    if !cfg.enabled {
        let rack = &audio.telemetry.rack;
        let (part, param) = match page {
            KnobPage::Part if rack.drums.load(Ordering::Relaxed) => (drum_part, *RACK.get(i)?),
            KnobPage::Part => (rack.part(), *RACK.get(i)?),
            KnobPage::Pan => (rack.of_bank(i), PerfParam::Pan),
            KnobPage::Reverb => (rack.of_bank(i), PerfParam::Reverb),
        };
        return Some((part, part, false, param));
    }
    let pad = if page == KnobPage::Part { cfg.selected as usize } else { i };
    let p = cfg.pads.get(pad)?.as_ref()?;
    let drums = p.part == PERF_DRUMS;
    let part = if drums { drum_part } else { p.part as usize };
    let param = match page {
        KnobPage::Pan => PerfParam::Pan,
        KnobPage::Reverb => PerfParam::Reverb,
        KnobPage::Part => {
            let seq = drums || channels[part].mix.seq_enabled;
            let own = p.params.map(|x| if x == PerfParam::Density && !seq { PerfParam::Reverb } else { x });
            own.into_iter().chain(MORE.into_iter().filter(|m| !own.contains(m))).nth(i)?
        }
    };
    Some((pad, part, drums, param))
}

/// The eight encoders as they are now.
pub fn knobs(audio: &EngineCore, page: KnobPage) -> [Option<Knob>; KNOBS] {
    std::array::from_fn(|i| {
        let (pad, part, drums, param) = knob_target(audio, page, i)?;
        let ch = &lock_unpoisoned(&audio.shadow_channels)[part];
        let value = knob_read(audio, part, ch, drums, param);
        let name = param.name_on(ch);
        let part = if drums { "Drum Machine".to_string() } else { ch.program.name.clone() };
        Some(Knob { pad, param, name, value, text: text(param, value), part })
    })
}

/// Where an encoder is, 0..1; `None`: it moves nothing.
pub fn knob_value(audio: &EngineCore, page: KnobPage, i: usize) -> Option<f32> {
    let (_, part, drums, param) = knob_target(audio, page, i)?;
    Some(knob_read(audio, part, &lock_unpoisoned(&audio.shadow_channels)[part], drums, param))
}

fn knob_read(audio: &EngineCore, part: usize, ch: &ChannelRuntime, drums: bool, param: PerfParam) -> f32 {
    if drums && param == PerfParam::Density { audio.telemetry.perf_drum_density.load(Ordering::Relaxed) as f32 / 1000.0 } else { read(audio, part, ch, param) }
}

pub fn set_knob(audio: &EngineCore, page: KnobPage, i: usize, value: f32) {
    let Some((_, part, drums, param)) = knob_target(audio, page, i).filter(|_| value.is_finite()) else { return };
    let v = value.clamp(0.0, 1.0);
    if drums && param == PerfParam::Density {
        audio.telemetry.perf_drum_density.store((v * 1000.0).round() as u32, Ordering::Relaxed);
    } else {
        write(audio, part, &mut lock_unpoisoned(&audio.shadow_channels)[part], param, v);
    }
    audio.telemetry.rack.rev.fetch_add(1, Ordering::Relaxed);
    audio.telemetry.perf_ctl_rev.fetch_add(1, Ordering::Relaxed);
}

/// Everything that a pad's controls could move, and its volume, as it was when a stage was recalled or stored.
pub(crate) type Base = [Option<[f32; PerfParam::ALL.len() + 1]>; PERF_PADS];

fn base_now(audio: &EngineCore, channels: &[ChannelRuntime], cfg: &PerfConfig, drum_part: usize) -> Base {
    std::array::from_fn(|i| {
        let p = cfg.pads.get(i)?.as_ref()?;
        let part = if p.part == PERF_DRUMS { drum_part } else { p.part as usize };
        let ch = channels.get(part)?;
        Some(std::array::from_fn(|k| match PerfParam::ALL.get(k) {
            Some(PerfParam::Density) if p.part == PERF_DRUMS => audio.telemetry.perf_drum_density.load(Ordering::Relaxed) as f32 / 1000.0,
            Some(&param) => read(audio, part, ch, param),
            None => ch.mix.level / LEVEL_MAX,
        }))
    })
}

/// The stage on is from now as the controls are.
pub(crate) fn set_base(audio: &EngineCore) {
    let drum_part = audio.drum_part();
    let base = {
        let channels = lock_unpoisoned(&audio.shadow_channels);
        let cfg = lock_unpoisoned(&audio.shadow_perf);
        base_now(audio, &*channels, &cfg, drum_part)
    };
    *lock_unpoisoned(&audio.perf_base) = Some(base);
}

/// An encoder, a pan or a volume was moved since the stage was recalled or stored: what it keeps would be
/// lost at the next recall. Only what a stage has: what the encoders move now, not every parameter.
pub(crate) fn moved_since_stage(audio: &EngineCore, channels: &[ChannelRuntime], cfg: &PerfConfig, drum_part: usize) -> bool {
    let Some(base) = *lock_unpoisoned(&audio.perf_base) else { return false };
    let now = base_now(audio, channels, cfg, drum_part);
    let differs = |a: f32, b: f32| (a - b).abs() > 0.002;
    cfg.pads.iter().zip(base.iter().zip(&now)).any(|(pad, (was, now))| {
        let (Some(pad), Some(was), Some(now)) = (pad, was, now) else { return false };
        let seq = pad.part == PERF_DRUMS || channels.get(pad.part as usize).is_some_and(|c| c.mix.seq_enabled);
        let own = pad.params.map(|x| if x == PerfParam::Density && !seq { PerfParam::Reverb } else { x });
        let volume = PerfParam::ALL.len();
        differs(was[volume], now[volume]) || own.into_iter().chain([PerfParam::Pan]).any(|p| differs(was[p as usize], now[p as usize]))
    })
}

/// Encoders, volumes and pans of the pads, for a stage.
pub fn snapshot(audio: &EngineCore) -> Vec<Vec<StageValue>> {
    all(audio).pads.into_iter().map(|p| p.map_or_else(Vec::new, |p| p.ctls.iter().map(|c| StageValue { param: c.param, value: c.value }).collect())).collect()
}

/// Puts back those of a pad, whatever its encoders move now.
pub fn recall(audio: &EngineCore, cfg: &PerfConfig, pad: usize, values: &[StageValue]) {
    let Some((part, _)) = target(audio, cfg, pad) else { return };
    let ch = &mut lock_unpoisoned(&audio.shadow_channels)[part];
    for s in values.iter().filter(|s| s.value.is_finite()) {
        let v = s.value.clamp(0.0, 1.0);
        match s.param {
            Some(PerfParam::Density) if is_drums(cfg, pad) => audio.telemetry.perf_drum_density.store((v * 1000.0).round() as u32, Ordering::Relaxed),
            Some(p) if (read(audio, part, ch, p) - v).abs() > 1e-4 => write(audio, part, ch, p, v),
            Some(_) => {}
            None => {
                ch.mix.level = v * LEVEL_MAX;
                audio.send(AudioCommand::SetChannelMix { channel: part, mix: ch.mix });
            }
        }
    }
}

/// Where a volume is now, 0..1: pad 0..=7, or the master.
pub fn volume_of(audio: &EngineCore, pad: Option<usize>) -> Option<f32> {
    let level = match pad {
        None => lock_unpoisoned(&audio.shadow_bus_cfg).master_gain,
        Some(i) => {
            let part = target(audio, &audio.performance(), i)?.0;
            lock_unpoisoned(&audio.shadow_channels)[part].mix.level
        }
    };
    Some((level / LEVEL_MAX).clamp(0.0, 1.0))
}

/// Moves a control to `value` (0..1).
pub fn set(audio: &EngineCore, ctl: u8, value: f32) {
    let v = if value.is_finite() { value.clamp(0.0, 1.0) } else { return };
    if ctl == CTL_MASTER {
        let cfg = {
            let mut c = lock_unpoisoned(&audio.shadow_bus_cfg);
            c.master_gain = v * LEVEL_MAX;
            c.clone()
        };
        return audio.send(AudioCommand::SetBusConfig(cfg));
    }
    let cfg = audio.performance();
    if ctl >= CTL_PAN {
        if let Some((part, _)) = target(audio, &cfg, (ctl - CTL_PAN) as usize) {
            write(audio, part, &mut lock_unpoisoned(&audio.shadow_channels)[part], PerfParam::Pan, v);
        }
        return;
    }
    let (pad, k) = (ctl as usize / PAD_CTLS, ctl as usize % PAD_CTLS);
    let Some((part, params)) = target(audio, &cfg, pad) else { return };
    if params.get(k) == Some(&PerfParam::Density) && is_drums(&cfg, pad) {
        audio.telemetry.perf_drum_density.store((v * 1000.0).round() as u32, Ordering::Relaxed);
        return;
    }
    let ch = &mut lock_unpoisoned(&audio.shadow_channels)[part];
    match params.get(k) {
        Some(&p) => write(audio, part, ch, p, v),
        None => {
            ch.mix.level = v * LEVEL_MAX;
            audio.send(AudioCommand::SetChannelMix { channel: part, mix: ch.mix });
        }
    }
}

/// A learned controller moved: the MIDI thread leaves the latest value in `perf_ctl` and rings once.
pub fn set_from_midi(audio: &EngineCore, ctl: u8) {
    let t = &audio.telemetry;
    let Some(cell) = t.perf_ctl.get(ctl as usize) else { return };
    let raw = cell.swap(0, Ordering::AcqRel);
    if raw != 0 {
        set(audio, ctl, (raw - 1) as f32 / 127.0);
        t.perf_ctl_rev.fetch_add(1, Ordering::Relaxed);
    }
}
