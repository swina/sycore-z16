use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

pub const MOD_SLOTS: usize = 24;
pub const NUM_MACROS: usize = 16; // MIDI A .. MIDI P

// ==================== 5-STAGE DADSR ENVELOPE ====================

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct EnvParams {
    pub delay_ms: f32,
    pub attack_ms: f32,
    pub hold_ms: f32,
    pub decay_ms: f32,
    pub sustain: f32,
    pub release_ms: f32,
}

impl EnvParams {
    pub fn default_amp() -> Self {
        Self {
            delay_ms: 0.0,
            attack_ms: 4.0,
            hold_ms: 0.0,
            decay_ms: 320.0,
            sustain: 0.82,
            release_ms: 240.0,
        }
    }

    pub fn default_filter() -> Self {
        Self {
            delay_ms: 0.0,
            attack_ms: 8.0,
            hold_ms: 15.0,
            decay_ms: 480.0,
            sustain: 0.35,
            release_ms: 300.0,
        }
    }

    pub fn default_aux() -> Self {
        Self {
            delay_ms: 0.0,
            attack_ms: 40.0,
            hold_ms: 0.0,
            decay_ms: 600.0,
            sustain: 0.0,
            release_ms: 350.0,
        }
    }
}

/// Additive per-voice envelope offsets produced by the modulation matrix.
#[derive(Debug, Clone, Copy, Default)]
pub struct EnvModOffsets {
    /// delay ms, attack ms, hold ms, decay ms, sustain level, release ms
    pub stage: [f32; 6],
}

impl EnvModOffsets {
    #[inline]
    pub fn is_zero(&self) -> bool {
        self.stage.iter().all(|v| v.abs() < 1e-6)
    }
}

impl EnvParams {
    /// Returns these params with modulation offsets applied (times clamped to >= 0 ms).
    #[inline]
    pub fn modulated(&self, m: &EnvModOffsets) -> Self {
        if m.is_zero() {
            return *self;
        }
        let t = |base: f32, off: f32, max: f32| (base + off).clamp(0.0, max);
        Self {
            delay_ms: t(self.delay_ms, m.stage[0], 10_000.0),
            attack_ms: t(self.attack_ms, m.stage[1], 20_000.0),
            hold_ms: t(self.hold_ms, m.stage[2], 10_000.0),
            decay_ms: t(self.decay_ms, m.stage[3], 30_000.0),
            sustain: (self.sustain + m.stage[4]).clamp(0.0, 1.0),
            release_ms: t(self.release_ms, m.stage[5], 30_000.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EnvStage {
    Idle,
    Delay,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
}

#[derive(Debug, Clone, Copy)]
pub struct DadsrEnvelope {
    stage: EnvStage,
    value: f32,
    stage_time: f32,
    release_start: f32,
}

impl Default for DadsrEnvelope {
    fn default() -> Self {
        Self::new()
    }
}

impl DadsrEnvelope {
    pub fn new() -> Self {
        Self {
            stage: EnvStage::Idle,
            value: 0.0,
            stage_time: 0.0,
            release_start: 0.0,
        }
    }

    pub fn trigger(&mut self, params: &EnvParams) {
        self.stage_time = 0.0;
        if params.delay_ms > 0.5 {
            self.stage = EnvStage::Delay;
            self.value = 0.0;
        } else if params.attack_ms > 0.5 {
            self.stage = EnvStage::Attack;
            self.value = 0.0;
        } else {
            self.value = 1.0;
            self.stage = if params.hold_ms > 0.5 {
                EnvStage::Hold
            } else {
                EnvStage::Decay
            };
        }
    }

    pub fn release(&mut self) {
        if self.stage != EnvStage::Idle && self.stage != EnvStage::Release {
            self.release_start = self.value;
            self.stage_time = 0.0;
            self.stage = EnvStage::Release;
        }
    }

    pub fn quick_steal_release(&mut self) {
        self.release_start = self.value;
        self.stage_time = 0.0;
        self.stage = EnvStage::Release;
    }

    #[inline]
    pub fn is_idle(&self) -> bool {
        self.stage == EnvStage::Idle
    }

    #[inline]
    pub fn current(&self) -> f32 {
        self.value
    }

    /// Advances envelope by `dt_sec` seconds and returns normalized value in `0.0..=1.0`.
    #[inline]
    pub fn advance(&mut self, params: &EnvParams, dt_sec: f32) -> f32 {
        match self.stage {
            EnvStage::Idle => {
                self.value = 0.0;
            }
            EnvStage::Delay => {
                self.stage_time += dt_sec;
                let dur = (params.delay_ms * 0.001).max(0.0001);
                if self.stage_time >= dur {
                    self.stage_time = 0.0;
                    self.stage = EnvStage::Attack;
                }
                self.value = 0.0;
            }
            EnvStage::Attack => {
                self.stage_time += dt_sec;
                let dur = (params.attack_ms * 0.001).max(0.0005);
                let p = (self.stage_time / dur).min(1.0);
                // Mild concave attack curve for punchy transients
                self.value = p * (2.0 - p);
                if p >= 1.0 {
                    self.value = 1.0;
                    self.stage_time = 0.0;
                    self.stage = if params.hold_ms > 0.5 {
                        EnvStage::Hold
                    } else {
                        EnvStage::Decay
                    };
                }
            }
            EnvStage::Hold => {
                self.stage_time += dt_sec;
                self.value = 1.0;
                let dur = (params.hold_ms * 0.001).max(0.0001);
                if self.stage_time >= dur {
                    self.stage_time = 0.0;
                    self.stage = EnvStage::Decay;
                }
            }
            EnvStage::Decay => {
                self.stage_time += dt_sec;
                let dur = (params.decay_ms * 0.001).max(0.001);
                let sus = params.sustain.clamp(0.0, 1.0);
                let p = (self.stage_time / dur).min(1.0);
                // Exponential-feel decay
                let curve = (1.0 - p) * (1.0 - p);
                self.value = sus + (1.0 - sus) * curve;
                if p >= 1.0 {
                    self.value = sus;
                    self.stage = EnvStage::Sustain;
                }
            }
            EnvStage::Sustain => {
                self.value = params.sustain.clamp(0.0, 1.0);
            }
            EnvStage::Release => {
                self.stage_time += dt_sec;
                let dur = (params.release_ms * 0.001).max(0.002);
                let p = (self.stage_time / dur).min(1.0);
                let curve = (1.0 - p) * (1.0 - p);
                self.value = self.release_start * curve;
                if p >= 1.0 || self.value < 0.0003 {
                    self.value = 0.0;
                    self.stage = EnvStage::Idle;
                }
            }
        }
        self.value
    }
}

// ==================== MULTI-WAVEFORM LFO ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LfoWave {
    Sine,
    Triangle,
    Saw,
    Square,
    SampleHold,
}

impl Default for LfoWave {
    fn default() -> Self {
        Self::Sine
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LfoSyncDiv {
    Div4_1,
    Div2_1,
    Div1_1,
    Div1_2,
    Div1_4,
    Div1_8,
    Div1_8T,
    Div1_16,
    Div1_16T,
}

impl Default for LfoSyncDiv {
    fn default() -> Self {
        Self::Div1_4
    }
}

impl LfoSyncDiv {
    pub fn beats_per_cycle(self) -> f32 {
        match self {
            Self::Div4_1 => 16.0,
            Self::Div2_1 => 8.0,
            Self::Div1_1 => 4.0,
            Self::Div1_2 => 2.0,
            Self::Div1_4 => 1.0,
            Self::Div1_8 => 0.5,
            Self::Div1_8T => 1.0 / 3.0,
            Self::Div1_16 => 0.25,
            Self::Div1_16T => 1.0 / 6.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct LfoParams {
    pub wave: LfoWave,
    pub rate_hz: f32,
    pub sync_to_clock: bool,
    pub sync_div: LfoSyncDiv,
    pub delay_ms: f32,
    pub key_sync: bool,
}

impl Default for LfoParams {
    fn default() -> Self {
        Self {
            wave: LfoWave::Sine,
            rate_hz: 2.4,
            sync_to_clock: false,
            sync_div: LfoSyncDiv::Div1_4,
            delay_ms: 0.0,
            key_sync: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LfoState {
    phase: f32,
    elapsed: f32,
    sh_value: f32,
    rng: u32,
    last_out: f32,
    /// Output gate driven by `rate_scale`: glides to 0 while the LFO is stopped (rate x = 0),
    /// back to 1 when it runs, so a stopped LFO stops modulating instead of freezing at an offset.
    gate: f32,
}

impl Default for LfoState {
    fn default() -> Self {
        Self::new(0x1337_cafe)
    }
}

impl LfoState {
    pub fn new(seed: u32) -> Self {
        Self {
            phase: 0.0,
            elapsed: 0.0,
            sh_value: 0.0,
            rng: seed.max(1),
            last_out: 0.0,
            gate: 1.0,
        }
    }

    pub fn on_note_on(&mut self, params: &LfoParams) {
        self.elapsed = 0.0;
        if params.key_sync {
            self.phase = 0.0;
        }
    }

    #[inline]
    fn next_rand_bipolar(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        ((x as f32) / (u32::MAX as f32)) * 2.0 - 1.0
    }

    /// Advances the LFO by `dt_sec` and returns a bipolar value in `-1.0..=1.0`.
    /// `rate_mod` is an octave offset (`Lfo*Rate` cords); `rate_scale` is a linear multiplier in
    /// `0.0..=1.0` (`Lfo*RateScale` cords, 1.0 when unused). At 0.0 the LFO freezes in place.
    #[inline]
    pub fn advance(
        &mut self,
        params: &LfoParams,
        rate_mod: f32,
        rate_scale: f32,
        bpm: f32,
        dt_sec: f32,
    ) -> f32 {
        let base_hz = if params.sync_to_clock {
            let beats_per_sec = (bpm.clamp(30.0, 300.0)) / 60.0;
            beats_per_sec / params.sync_div.beats_per_cycle()
        } else {
            params.rate_hz.clamp(0.04, 40.0)
        };
        let hz = (base_hz * 2.0f32.powf(rate_mod.clamp(-2.0, 2.0))).clamp(0.03, 50.0)
            * rate_scale.clamp(0.0, 1.0);

        self.elapsed += dt_sec;
        let prev_phase = self.phase;
        self.phase += hz * dt_sec;
        if self.phase >= 1.0 {
            self.phase -= self.phase.floor();
            if params.wave == LfoWave::SampleHold {
                self.sh_value = self.next_rand_bipolar();
            }
        } else if prev_phase == 0.0 && params.wave == LfoWave::SampleHold && self.sh_value == 0.0 {
            self.sh_value = self.next_rand_bipolar();
        }

        let raw = match params.wave {
            LfoWave::Sine => (self.phase * TAU).sin(),
            LfoWave::Triangle => {
                if self.phase < 0.25 {
                    self.phase * 4.0
                } else if self.phase < 0.75 {
                    2.0 - self.phase * 4.0
                } else {
                    self.phase * 4.0 - 4.0
                }
            }
            LfoWave::Saw => 1.0 - 2.0 * self.phase,
            LfoWave::Square => {
                if self.phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            LfoWave::SampleHold => self.sh_value,
        };

        let fade = if params.delay_ms > 1.0 {
            (self.elapsed / (params.delay_ms * 0.001)).clamp(0.0, 1.0)
        } else {
            1.0
        };

        // ~50 ms linear glide of the stop gate (click-free on/off)
        let gate_target = if rate_scale > 1e-4 { 1.0 } else { 0.0 };
        let step = (dt_sec / 0.05).min(1.0);
        if self.gate < gate_target {
            self.gate = (self.gate + step).min(gate_target);
        } else if self.gate > gate_target {
            self.gate = (self.gate - step).max(gate_target);
        }

        self.last_out = raw * fade * self.gate;
        self.last_out
    }

    #[inline]
    pub fn current(&self) -> f32 {
        self.last_out
    }
}

// ==================== 16-SLOT MODULATION MATRIX & MIDI A-P ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModSource {
    Off,
    Velocity,
    KeyTrack,
    ModWheel,
    Aftertouch,
    Env1,
    Env2,
    Env3,
    Lfo1,
    Lfo2,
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
    SeqP1,
    SeqP2,
    SeqP3,
    SeqP4,
    SeqP5,
    SeqP6,
    SeqP7,
    SeqP8,
}

impl ModSource {
    /// MIDI A..P as 0..=15
    pub fn macro_index(self) -> Option<usize> {
        let i = (self as usize).checked_sub(Self::MidiA as usize)?;
        (i < NUM_MACROS).then_some(i)
    }
}

impl Default for ModSource {
    fn default() -> Self {
        Self::Off
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModDest {
    Off,
    Pitch,
    FilterCutoff,
    FilterResonance,
    FilterMorph,
    FilterDrive,
    AmpLevel,
    Pan,
    SampleStart,
    Lfo1Rate,
    Lfo2Rate,
    AuxASend,
    AuxBSend,
    InsertFx1Mix,
    InsertFx1Param,
    InsertFx2Mix,
    InsertFx2Param,
    /// Per-voice envelope stage modulation (Env1 = Amp, Env2 = Filter, Env3 = Pitch/Aux)
    Env1Delay,
    Env1Attack,
    Env1Hold,
    Env1Decay,
    Env1Sustain,
    Env1Release,
    Env2Delay,
    Env2Attack,
    Env2Hold,
    Env2Decay,
    Env2Sustain,
    Env2Release,
    Env3Delay,
    Env3Attack,
    Env3Hold,
    Env3Decay,
    Env3Sustain,
    Env3Release,
    /// Per-voice LFO fade-in delay modulation
    Lfo1Delay,
    Lfo2Delay,
    /// Linear LFO rate scaling: the LFO RATE setting is the maximum, the summed cords scale it
    /// from 0 Hz (frozen) to full rate. E.g. `MIDI C -> Lfo1RateScale` at +100%.
    Lfo1RateScale,
    Lfo2RateScale,
    /// Internal synth (SYNTH mode): SUB / NOISE level, DETUNE, FM AMT, FM RATIO
    SynthSub,
    SynthNoise,
    SynthDetune,
    SynthFmAmount,
    SynthFmRatio,
    /// PULSE WIDTH of the Square oscillators: +/-100 % = +/-45 % of the cycle (LFO -> PWM)
    SynthPulseWidth,
    /// OSC B LEVEL offset (0..1)
    SynthOscBLevel,
    /// FX amount scaling (PRESET FX controllers): the BASE send / mix is the level at the
    /// controller's maximum; AMOUNT is the range. +100%: controller 0 -> no effect, max -> BASE;
    /// negative: inverted (controller max -> less effect).
    AuxASendScale,
    AuxBSendScale,
    InsertFx1MixScale,
    InsertFx2MixScale,
    /// SLIDE (portamento) time, on the SLIDE knob's curve: +/-100 % moves the knob position over
    /// its whole range (0 ms .. 5 s), so a preset with SLIDE 0 can still glide through a cord.
    SlideTime,
    /// Output of the preset, whole part: AMP GAIN (+/-100 % = +/-24 dB) and COMP AMOUNT (offset, 0..1)
    AmpGain,
    CompAmount,
    /// Cord-to-Cord modulation: modulates the amount of Modulation Matrix Slot 01..16
    Coord01,
    Coord02,
    Coord03,
    Coord04,
    Coord05,
    Coord06,
    Coord07,
    Coord08,
    Coord09,
    Coord10,
    Coord11,
    Coord12,
    Coord13,
    Coord14,
    Coord15,
    Coord16,
    Coord17,
    Coord18,
    Coord19,
    Coord20,
    Coord21,
    Coord22,
    Coord23,
    Coord24,
}

impl ModDest {
    #[inline]
    pub fn coord_target_index(self) -> Option<usize> {
        match self {
            Self::Coord01 => Some(0),
            Self::Coord02 => Some(1),
            Self::Coord03 => Some(2),
            Self::Coord04 => Some(3),
            Self::Coord05 => Some(4),
            Self::Coord06 => Some(5),
            Self::Coord07 => Some(6),
            Self::Coord08 => Some(7),
            Self::Coord09 => Some(8),
            Self::Coord10 => Some(9),
            Self::Coord11 => Some(10),
            Self::Coord12 => Some(11),
            Self::Coord13 => Some(12),
            Self::Coord14 => Some(13),
            Self::Coord15 => Some(14),
            Self::Coord16 => Some(15),
            Self::Coord17 => Some(16),
            Self::Coord18 => Some(17),
            Self::Coord19 => Some(18),
            Self::Coord20 => Some(19),
            Self::Coord21 => Some(20),
            Self::Coord22 => Some(21),
            Self::Coord23 => Some(22),
            Self::Coord24 => Some(23),
            _ => None,
        }
    }

    /// Cord-to-cord destination aimed at slot `i` (0-based).
    pub fn coord(i: usize) -> Option<ModDest> {
        const C: [ModDest; MOD_SLOTS] = [
            ModDest::Coord01, ModDest::Coord02, ModDest::Coord03, ModDest::Coord04, ModDest::Coord05,
            ModDest::Coord06, ModDest::Coord07, ModDest::Coord08, ModDest::Coord09, ModDest::Coord10,
            ModDest::Coord11, ModDest::Coord12, ModDest::Coord13, ModDest::Coord14, ModDest::Coord15,
            ModDest::Coord16, ModDest::Coord17, ModDest::Coord18, ModDest::Coord19, ModDest::Coord20,
            ModDest::Coord21, ModDest::Coord22, ModDest::Coord23, ModDest::Coord24,
        ];
        C.get(i).copied()
    }
}

impl ModDest {
    /// FX scale destinations -> index in `ModTotals::fx_scale`.
    #[inline]
    pub fn fx_scale_index(self) -> Option<usize> {
        match self {
            Self::AuxASendScale => Some(0),
            Self::AuxBSendScale => Some(1),
            Self::InsertFx1MixScale => Some(2),
            Self::InsertFx2MixScale => Some(3),
            _ => None,
        }
    }

    /// Maps an envelope-stage destination to `(envelope index 0..3, stage index 0..6)`.
    /// Stage order: delay, attack, hold, decay, sustain, release.
    #[inline]
    fn env_target(self) -> Option<(usize, usize)> {
        use ModDest::*;
        Some(match self {
            Env1Delay => (0, 0),
            Env1Attack => (0, 1),
            Env1Hold => (0, 2),
            Env1Decay => (0, 3),
            Env1Sustain => (0, 4),
            Env1Release => (0, 5),
            Env2Delay => (1, 0),
            Env2Attack => (1, 1),
            Env2Hold => (1, 2),
            Env2Decay => (1, 3),
            Env2Sustain => (1, 4),
            Env2Release => (1, 5),
            Env3Delay => (2, 0),
            Env3Attack => (2, 1),
            Env3Hold => (2, 2),
            Env3Decay => (2, 3),
            Env3Sustain => (2, 4),
            Env3Release => (2, 5),
            _ => return None,
        })
    }
}

/// Full-scale (|source × amount| = 1.0) linear offset per envelope stage, matching the UI slider
/// ranges: delay ms, attack ms, hold ms, decay ms, sustain level, release ms.
pub const ENV_STAGE_MOD_RANGE: [f32; 6] = [1500.0, 3000.0, 1500.0, 5000.0, 1.0, 6000.0];
/// Full-scale LFO delay offset in ms (matches the LFO DELAY slider).
pub const LFO_DELAY_MOD_RANGE_MS: f32 = 2000.0;

impl Default for ModDest {
    fn default() -> Self {
        Self::Off
    }
}

/// A sequence parameter route: SEQ P<k> -> `dest` by `amount` (-1..=1). Kept in the sequence.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq)]
pub struct SeqPRoute {
    #[serde(default)]
    pub dest: ModDest,
    #[serde(default)]
    pub amount: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct ModMatrixSlot {
    pub source: ModSource,
    /// Modulation depth in `-1.0..=1.0` (-100% .. +100%)
    pub amount: f32,
    pub dest: ModDest,
}

impl Default for ModMatrixSlot {
    fn default() -> Self {
        Self {
            source: ModSource::Off,
            amount: 0.0,
            dest: ModDest::Off,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacroControl {
    pub id: u8,
    pub label: String,
    pub cc: u8,
    pub value: f32,
}

pub fn default_macros() -> Vec<MacroControl> {
    (0..NUM_MACROS)
        .map(|i| {
            let letter = (b'A' + (i as u8)) as char;
            MacroControl {
                id: i as u8,
                label: format!("MIDI {}", letter),
                cc: 20 + (i as u8),
                value: 0.0,
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
pub struct ModInputs<'a> {
    pub velocity: f32,
    pub key_track: f32,
    pub mod_wheel: f32,
    pub aftertouch: f32,
    pub env1: f32,
    pub env2: f32,
    pub env3: f32,
    pub lfo1: f32,
    pub lfo2: f32,
    pub macros: &'a [f32; NUM_MACROS],
    /// The channel sequencer's step parameters P1..P8 (0..1, held between steps).
    pub seq: &'a [f32; 8],
    /// The sequence's own routes for P1..P8.
    pub seq_routes: &'a [SeqPRoute; 8],
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ModTotals {
    pub pitch_semitones: f32,
    pub filter_cutoff_oct: f32,
    pub filter_res: f32,
    pub filter_morph: f32,
    pub filter_drive: f32,
    pub amp_level: f32,
    pub pan: f32,
    pub sample_start: f32,
    pub lfo1_rate: f32,
    pub lfo2_rate: f32,
    pub aux_a_send: f32,
    pub aux_b_send: f32,
    pub insert_fx1_mix: f32,
    pub insert_fx1_param: f32,
    pub insert_fx2_mix: f32,
    pub insert_fx2_param: f32,
    /// Envelope stage offsets for Env1 (Amp), Env2 (Filter), Env3 (Pitch/Aux)
    pub env: [EnvModOffsets; 3],
    pub lfo1_delay_ms: f32,
    pub lfo2_delay_ms: f32,
    /// Summed `Lfo*RateScale` cord values; only applied when the matching `*_on` flag is set.
    pub lfo1_rate_scale: f32,
    pub lfo2_rate_scale: f32,
    pub lfo1_rate_scale_on: bool,
    pub lfo2_rate_scale_on: bool,
    /// Internal synth offsets: levels 0..1, detune in cents, FM ratio (x)
    pub synth_sub: f32,
    pub synth_noise: f32,
    pub synth_detune_cents: f32,
    pub synth_fm_amount: f32,
    pub synth_fm_ratio: f32,
    /// Pulse width offset (fraction of the cycle) and OSC B level offset
    pub synth_pw: f32,
    pub synth_osc_b_level: f32,
    /// SLIDE knob position offset (-1..1 of the 0..5 s curve)
    pub slide_pos: f32,
    pub amp_gain_db: f32,
    pub comp_amount: f32,
    /// FX scale cords (Aux A, Aux B, Insert 1 mix, Insert 2 mix): product of their factors
    pub fx_scale: [f32; 4],
    pub fx_scale_on: [bool; 4],
}

impl ModTotals {
    /// Factor (0..1) for FX `k` (0 Aux A, 1 Aux B, 2 Insert 1 mix, 3 Insert 2 mix): 1 without a cord.
    #[inline]
    pub fn fx_scale_mul(&self, k: usize) -> f32 {
        if self.fx_scale_on[k] { self.fx_scale[k].clamp(0.0, 1.0) } else { 1.0 }
    }

    /// Adds one scale cord: source `s` (0..1) with AMOUNT `a` (-1..1).
    #[inline]
    fn apply_fx_scale(&mut self, k: usize, s: f32, a: f32) {
        let s = s.clamp(0.0, 1.0);
        let a = a.clamp(-1.0, 1.0);
        let f = if a >= 0.0 { 1.0 - a + a * s } else { 1.0 + a * s };
        self.fx_scale[k] = if self.fx_scale_on[k] { self.fx_scale[k] * f } else { f };
        self.fx_scale_on[k] = true;
    }

    /// Effective linear rate multiplier for LFO 1 (1.0 when no `Lfo1RateScale` cord is active).
    #[inline]
    pub fn lfo1_rate_mul(&self) -> f32 {
        if self.lfo1_rate_scale_on { self.lfo1_rate_scale.clamp(0.0, 1.0) } else { 1.0 }
    }

    /// Effective linear rate multiplier for LFO 2 (1.0 when no `Lfo2RateScale` cord is active).
    #[inline]
    pub fn lfo2_rate_mul(&self) -> f32 {
        if self.lfo2_rate_scale_on { self.lfo2_rate_scale.clamp(0.0, 1.0) } else { 1.0 }
    }
}

/// SynthDetune at +/-100 % adds +/-50 cents (the DETUNE knob's full range)
pub const SYNTH_DETUNE_MOD_RANGE_CENTS: f32 = 50.0;
/// SynthPulseWidth at +/-100 % moves the pulse width by +/-0.45 (from 50 %: 5 % .. 95 %)
const SYNTH_PW_MOD_RANGE: f32 = 0.45;
/// SynthFmRatio at +/-100 % adds +/-7.5 (the FM RATIO knob's full range, 0.5..8)
pub const SYNTH_FM_RATIO_MOD_RANGE: f32 = 7.5;

/// AmpGain at +/-100 %
pub const AMP_GAIN_MOD_RANGE_DB: f32 = 24.0;

/// Adds a modulation value `v` (source x amount) to the total of `dest`.
#[inline]
fn apply_mod_dest(out: &mut ModTotals, dest: ModDest, v: f32) {
    match dest {
        ModDest::Off => {}
        ModDest::Pitch => out.pitch_semitones += v * 12.0,
        ModDest::FilterCutoff => out.filter_cutoff_oct += v * 5.0,
        ModDest::FilterResonance => out.filter_res += v * 0.85,
        ModDest::FilterMorph => out.filter_morph += v * 2.0,
        ModDest::FilterDrive => out.filter_drive += v * 0.9,
        ModDest::AmpLevel => out.amp_level += v,
        ModDest::Pan => out.pan += v,
        ModDest::SampleStart => out.sample_start += v,
        ModDest::Lfo1Rate => out.lfo1_rate += v * 2.0,
        ModDest::Lfo2Rate => out.lfo2_rate += v * 2.0,
        ModDest::AuxASend => out.aux_a_send += v,
        ModDest::AuxBSend => out.aux_b_send += v,
        ModDest::InsertFx1Mix => out.insert_fx1_mix += v,
        ModDest::InsertFx1Param => out.insert_fx1_param += v,
        ModDest::InsertFx2Mix => out.insert_fx2_mix += v,
        ModDest::InsertFx2Param => out.insert_fx2_param += v,
        ModDest::Lfo1Delay => out.lfo1_delay_ms += v * LFO_DELAY_MOD_RANGE_MS,
        ModDest::Lfo2Delay => out.lfo2_delay_ms += v * LFO_DELAY_MOD_RANGE_MS,
        ModDest::Lfo1RateScale => out.lfo1_rate_scale += v,
        ModDest::Lfo2RateScale => out.lfo2_rate_scale += v,
        ModDest::SynthSub => out.synth_sub += v,
        ModDest::SynthNoise => out.synth_noise += v,
        ModDest::SynthDetune => out.synth_detune_cents += v * SYNTH_DETUNE_MOD_RANGE_CENTS,
        ModDest::SynthFmAmount => out.synth_fm_amount += v,
        ModDest::SynthFmRatio => out.synth_fm_ratio += v * SYNTH_FM_RATIO_MOD_RANGE,
        ModDest::SynthPulseWidth => out.synth_pw += v * SYNTH_PW_MOD_RANGE,
        ModDest::SynthOscBLevel => out.synth_osc_b_level += v,
        ModDest::SlideTime => out.slide_pos += v,
        ModDest::AmpGain => out.amp_gain_db += v * AMP_GAIN_MOD_RANGE_DB,
        ModDest::CompAmount => out.comp_amount += v,
        d => {
            if let Some((e, st)) = d.env_target() {
                out.env[e].stage[st] += v * ENV_STAGE_MOD_RANGE[st];
            }
        }
    }
}

#[inline]
fn read_mod_source(source: ModSource, inp: &ModInputs<'_>) -> f32 {
    match source {
        ModSource::Off => 0.0,
        ModSource::Velocity => inp.velocity,
        ModSource::KeyTrack => inp.key_track,
        ModSource::ModWheel => inp.mod_wheel,
        ModSource::Aftertouch => inp.aftertouch,
        ModSource::Env1 => inp.env1,
        ModSource::Env2 => inp.env2,
        ModSource::Env3 => inp.env3,
        ModSource::Lfo1 => inp.lfo1,
        ModSource::Lfo2 => inp.lfo2,
        ModSource::MidiA => inp.macros[0],
        ModSource::MidiB => inp.macros[1],
        ModSource::MidiC => inp.macros[2],
        ModSource::MidiD => inp.macros[3],
        ModSource::MidiE => inp.macros[4],
        ModSource::MidiF => inp.macros[5],
        ModSource::MidiG => inp.macros[6],
        ModSource::MidiH => inp.macros[7],
        ModSource::MidiI => inp.macros[8],
        ModSource::MidiJ => inp.macros[9],
        ModSource::MidiK => inp.macros[10],
        ModSource::MidiL => inp.macros[11],
        ModSource::MidiM => inp.macros[12],
        ModSource::MidiN => inp.macros[13],
        ModSource::MidiO => inp.macros[14],
        ModSource::MidiP => inp.macros[15],
        ModSource::SeqP1 => inp.seq[0],
        ModSource::SeqP2 => inp.seq[1],
        ModSource::SeqP3 => inp.seq[2],
        ModSource::SeqP4 => inp.seq[3],
        ModSource::SeqP5 => inp.seq[4],
        ModSource::SeqP6 => inp.seq[5],
        ModSource::SeqP7 => inp.seq[6],
        ModSource::SeqP8 => inp.seq[7],
    }
}

/// Two-pass patch cord evaluation (zero allocations):
/// Pass 1 resolves Cord-to-Cord modulators (`Coord01`..`Coord16`), e.g. `MIDI A -> Coord 01` modulating `01 LFO -> FilterCutoff`.
/// Pass 2 applies each slot's effective amount to its target audio parameter.
#[inline]
pub fn evaluate_mod_matrix(slots: &[ModMatrixSlot; MOD_SLOTS], inp: &ModInputs<'_>) -> ModTotals {
    let mut eff_amounts = [0.0f32; MOD_SLOTS];
    for i in 0..MOD_SLOTS {
        eff_amounts[i] = slots[i].amount;
    }

    // Pass 1: Cord-to-Cord amount modulation (e.g., Slot 02: MIDI A -> Coord 01)
    for (idx, slot) in slots.iter().enumerate() {
        if slot.source == ModSource::Off || slot.amount.abs() < 1e-4 {
            continue;
        }
        if let Some(target_idx) = slot.dest.coord_target_index() {
            if target_idx < MOD_SLOTS && target_idx != idx {
                let src_val = read_mod_source(slot.source, inp);
                eff_amounts[target_idx] =
                    (eff_amounts[target_idx] + src_val * slot.amount).clamp(-1.5, 1.5);
            }
        }
    }

    // Sequence routes aimed at a cord (Coord01..16) modulate that slot's amount too
    for (k, r) in inp.seq_routes.iter().enumerate() {
        if r.amount.abs() < 1e-4 {
            continue;
        }
        if let Some(target_idx) = r.dest.coord_target_index() {
            if target_idx < MOD_SLOTS {
                eff_amounts[target_idx] = (eff_amounts[target_idx] + inp.seq[k] * r.amount).clamp(-1.5, 1.5);
            }
        }
    }

    // Pass 2: Evaluate all parameter-destination cords using their modulated effective amounts
    let mut out = ModTotals::default();
    for (i, slot) in slots.iter().enumerate() {
        if slot.source == ModSource::Off
            || slot.dest == ModDest::Off
            || slot.dest.coord_target_index().is_some()
        {
            continue;
        }
        let amt = eff_amounts[i];
        // FX scale cord: needs the source and the amount apart (even at value 0: controller 0
        // means no effect); bipolar sources (LFOs) are taken as 0..1
        if let Some(k) = slot.dest.fx_scale_index() {
            let raw = read_mod_source(slot.source, inp);
            let s = if matches!(slot.source, ModSource::Lfo1 | ModSource::Lfo2) { (raw + 1.0) * 0.5 } else { raw };
            out.apply_fx_scale(k, s, amt);
            continue;
        }
        // A rate-scale cord takes over the LFO rate even when its value is 0 (that is the point:
        // MIDI C = 0 -> LFO stopped), so mark it active before the zero-amount skip.
        match slot.dest {
            ModDest::Lfo1RateScale => out.lfo1_rate_scale_on = true,
            ModDest::Lfo2RateScale => out.lfo2_rate_scale_on = true,
            _ => {}
        }
        if amt.abs() < 1e-4 {
            continue;
        }
        let src_val = read_mod_source(slot.source, inp);
        let v = src_val * amt;
        apply_mod_dest(&mut out, slot.dest, v);
    }

    // The sequence's own P1..P8 routes (saved with the sequence, so they follow it across presets)
    for (k, r) in inp.seq_routes.iter().enumerate() {
        if r.dest == ModDest::Off || r.dest.coord_target_index().is_some() {
            continue;
        }
        if let Some(fk) = r.dest.fx_scale_index() {
            out.apply_fx_scale(fk, inp.seq[k], r.amount);
            continue;
        }
        match r.dest {
            ModDest::Lfo1RateScale => out.lfo1_rate_scale_on = true,
            ModDest::Lfo2RateScale => out.lfo2_rate_scale_on = true,
            _ => {}
        }
        if r.amount.abs() < 1e-4 {
            continue;
        }
        apply_mod_dest(&mut out, r.dest, inp.seq[k] * r.amount);
    }
    out
}

#[cfg(test)]
mod seq_route_tests {
    use super::*;

    #[test]
    fn sequence_routes_act_without_matrix_slots() {
        let slots = [ModMatrixSlot::default(); MOD_SLOTS];
        let macros = [0.0f32; NUM_MACROS];
        let mut seq = [0.0f32; 8];
        seq[0] = 1.0;
        let mut routes = [SeqPRoute::default(); 8];
        routes[0] = SeqPRoute { dest: ModDest::FilterCutoff, amount: 0.5 };
        let inp = ModInputs {
            velocity: 0.0, key_track: 0.0, mod_wheel: 0.0, aftertouch: 0.0,
            env1: 0.0, env2: 0.0, env3: 0.0, lfo1: 0.0, lfo2: 0.0,
            macros: &macros, seq: &seq, seq_routes: &routes,
        };
        let out = evaluate_mod_matrix(&slots, &inp);
        assert!((out.filter_cutoff_oct - 2.5).abs() < 1e-6); // 1.0 x 0.5 x 5 octaves
        assert_eq!(out.pan, 0.0);
    }
}

#[cfg(test)]
mod fx_scale_tests {
    use super::*;

    fn eval(source: ModSource, amount: f32, k_value: f32) -> ModTotals {
        let mut slots = [ModMatrixSlot::default(); MOD_SLOTS];
        slots[0] = ModMatrixSlot { source, amount, dest: ModDest::AuxASendScale };
        let mut macros = [0.0f32; NUM_MACROS];
        macros[10] = k_value; // MIDI K
        let seq = [0.0f32; 8];
        let routes = [SeqPRoute::default(); 8];
        let inp = ModInputs {
            velocity: 0.0, key_track: 0.0, mod_wheel: 0.0, aftertouch: 0.0,
            env1: 0.0, env2: 0.0, env3: 0.0, lfo1: 0.0, lfo2: 0.0,
            macros: &macros, seq: &seq, seq_routes: &routes,
        };
        evaluate_mod_matrix(&slots, &inp)
    }

    #[test]
    fn controller_scales_the_base_send() {
        // +100%: K at 0 -> no effect, K at max -> the BASE send
        assert_eq!(eval(ModSource::MidiK, 1.0, 0.0).fx_scale_mul(0), 0.0);
        assert_eq!(eval(ModSource::MidiK, 1.0, 1.0).fx_scale_mul(0), 1.0);
        assert!((eval(ModSource::MidiK, 1.0, 0.25).fx_scale_mul(0) - 0.25).abs() < 1e-6);
        // +50%: K at 0 -> half the BASE
        assert!((eval(ModSource::MidiK, 0.5, 0.0).fx_scale_mul(0) - 0.5).abs() < 1e-6);
        // -100%: inverted, K at max -> no effect
        assert_eq!(eval(ModSource::MidiK, -1.0, 1.0).fx_scale_mul(0), 0.0);
        assert_eq!(eval(ModSource::MidiK, -1.0, 0.0).fx_scale_mul(0), 1.0);
        // no cord: unscaled; the other FX untouched
        let none = eval(ModSource::Off, 1.0, 0.0);
        assert_eq!(none.fx_scale_mul(0), 1.0);
        assert_eq!(eval(ModSource::MidiK, 1.0, 0.0).fx_scale_mul(1), 1.0);
    }
}

/// Reads a saved matrix of any length (presets saved with 16 slots load into the 24 slots;
/// longer lists are cut).
pub fn de_mod_matrix<'de, D>(d: D) -> Result<[ModMatrixSlot; MOD_SLOTS], D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v: Vec<ModMatrixSlot> = serde::Deserialize::deserialize(d)?;
    let mut out = [ModMatrixSlot::default(); MOD_SLOTS];
    for (i, s) in v.into_iter().take(MOD_SLOTS).enumerate() {
        out[i] = s;
    }
    Ok(out)
}

#[cfg(test)]
mod matrix_size_tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Holder {
        #[serde(deserialize_with = "de_mod_matrix")]
        m: [ModMatrixSlot; MOD_SLOTS],
    }

    #[test]
    fn a_16_slot_matrix_loads_into_24_slots() {
        let slots16: Vec<ModMatrixSlot> = (0..16)
            .map(|i| ModMatrixSlot { source: ModSource::MidiA, amount: i as f32 / 16.0, dest: ModDest::Pan })
            .collect();
        let json = format!("{{\"m\": {}}}", serde_json::to_string(&slots16).unwrap());
        let h: Holder = serde_json::from_str(&json).unwrap();
        assert_eq!(h.m[15].amount, 15.0 / 16.0);
        assert_eq!(h.m[16].dest, ModDest::Off);
        assert_eq!(h.m[23].source, ModSource::Off);
        assert_eq!(ModDest::coord(23), Some(ModDest::Coord24));
        assert_eq!(ModDest::Coord24.coord_target_index(), Some(23));
    }
}
