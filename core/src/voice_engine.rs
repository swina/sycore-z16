use crate::modulation_matrix::{
    evaluate_mod_matrix, DadsrEnvelope, EnvParams, LfoParams, LfoState, ModInputs, ModMatrixSlot,
    ModDest, ModSource, ModTotals, MOD_SLOTS, NUM_MACROS,
};
use crate::zplane_filter::{ZPlaneFilter, ZPlaneParams};
use crossbeam_channel::Sender;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const NUM_CHANNELS: usize = 16;
pub const MAX_VOICES: usize = 128;
pub const NUM_STEREO_BUSES: usize = 8; // OUT 1/2 .. OUT 15/16

// ==================== OUTPUT BUS ROUTING ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputBus {
    Stereo1_2,
    Stereo3_4,
    Stereo5_6,
    Stereo7_8,
    Stereo9_10,
    Stereo11_12,
    Stereo13_14,
    Stereo15_16,
    Mono1,
    Mono2,
    Mono3,
    Mono4,
    Mono5,
    Mono6,
    Mono7,
    Mono8,
}

impl Default for OutputBus {
    fn default() -> Self {
        Self::Stereo1_2
    }
}

impl OutputBus {
    /// Returns `(stereo_bus_index_0_to_7, mono_channel_option)`
    /// Stereo buses route L/R to `(bus*2, bus*2+1)`.
    /// Mono outputs sum L+R into a single channel within the first 4 stereo pairs (channels 0..7).
    #[inline]
    pub fn routing_info(self) -> (usize, Option<usize>) {
        match self {
            Self::Stereo1_2 => (0, None),
            Self::Stereo3_4 => (1, None),
            Self::Stereo5_6 => (2, None),
            Self::Stereo7_8 => (3, None),
            Self::Stereo9_10 => (4, None),
            Self::Stereo11_12 => (5, None),
            Self::Stereo13_14 => (6, None),
            Self::Stereo15_16 => (7, None),
            Self::Mono1 => (0, Some(0)),
            Self::Mono2 => (0, Some(1)),
            Self::Mono3 => (1, Some(0)),
            Self::Mono4 => (1, Some(1)),
            Self::Mono5 => (2, Some(0)),
            Self::Mono6 => (2, Some(1)),
            Self::Mono7 => (3, Some(0)),
            Self::Mono8 => (3, Some(1)),
        }
    }
}

// ==================== SAMPLE BUFFER & HERMITE RESAMPLER ====================

#[derive(Debug)]
pub struct SampleBuffer {
    pub name: String,
    pub source_path: String,
    pub sample_rate: f32,
    pub left: Vec<f32>,
    /// Empty for mono samples to cut memory footprint in half.
    pub right: Vec<f32>,
    /// 128 precomputed normalized peak values for UI waveform visualization.
    pub preview_peaks: Vec<f32>,
}

impl SampleBuffer {
    pub fn from_pcm(
        name: String,
        source_path: String,
        sample_rate: f32,
        left: Vec<f32>,
        right: Vec<f32>,
    ) -> Self {
        let preview_peaks = compute_preview_peaks(&left, &right, 128);
        Self {
            name,
            source_path,
            sample_rate: sample_rate.max(4000.0),
            left,
            right,
            preview_peaks,
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.left.len()
    }

    /// 4-point cubic Hermite interpolation for crystalline pitch shifting.
    #[inline]
    pub fn read_hermite(&self, pos: f64) -> (f32, f32) {
        let len = self.left.len();
        if len == 0 {
            return (0.0, 0.0);
        }
        let idx = pos.floor() as isize;
        let frac = (pos - (idx as f64)) as f32;

        let i0 = (idx - 1).clamp(0, (len - 1) as isize) as usize;
        let i1 = idx.clamp(0, (len - 1) as isize) as usize;
        let i2 = (idx + 1).clamp(0, (len - 1) as isize) as usize;
        let i3 = (idx + 2).clamp(0, (len - 1) as isize) as usize;

        let l = hermite4(
            self.left[i0],
            self.left[i1],
            self.left[i2],
            self.left[i3],
            frac,
        );
        if self.right.is_empty() {
            (l, l)
        } else {
            let r = hermite4(
                self.right[i0],
                self.right[i1],
                self.right[i2],
                self.right[i3],
                frac,
            );
            (l, r)
        }
    }
}

#[inline]
fn hermite4(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + c0
}

pub fn compute_preview_peaks(left: &[f32], right: &[f32], bins: usize) -> Vec<f32> {
    if left.is_empty() || bins == 0 {
        return vec![0.0; bins];
    }
    let mut out = vec![0.0f32; bins];
    let step = (left.len() as f64) / (bins as f64);
    for (b, slot) in out.iter_mut().enumerate() {
        let start = ((b as f64) * step) as usize;
        let end = (((b + 1) as f64) * step).ceil() as usize;
        let end = end.min(left.len()).max(start + 1).min(left.len());
        let mut peak = 0.0f32;
        for i in start..end {
            let v = left[i].abs();
            if v > peak {
                peak = v;
            }
            if !right.is_empty() {
                let vr = right[i].abs();
                if vr > peak {
                    peak = vr;
                }
            }
        }
        *slot = peak.clamp(0.0, 1.0);
    }
    out
}

/// Lowest and highest value of every column of a waveform display (both channels together).
#[derive(Debug, Clone, Serialize)]
pub struct Waveform {
    pub min: Vec<f32>,
    pub max: Vec<f32>,
}

pub fn waveform(sample: &SampleBuffer, bins: usize) -> Waveform {
    let n = sample.left.len();
    let bins = bins.clamp(1, 8192);
    let (mut min, mut max) = (vec![0.0f32; bins], vec![0.0f32; bins]);
    if n > 0 {
        for b in 0..bins {
            let start = (b * n / bins).min(n - 1);
            let end = ((b + 1) * n / bins).clamp(start + 1, n);
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for ch in [&sample.left, &sample.right] {
                for &v in ch.get(start..end).unwrap_or(&[]) {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            min[b] = lo.clamp(-1.0, 1.0);
            max[b] = hi.clamp(-1.0, 1.0);
        }
    }
    Waveform { min, max }
}

// ==================== KEYGROUPS, ZONES & SYNTH CONFIG ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyZone {
    pub id: u32,
    pub name: String,
    pub sample_path: String,
    pub low_key: u8,
    pub high_key: u8,
    pub root_key: u8,
    pub low_vel: u8,
    pub high_vel: u8,
    pub tune_semitones: i8,
    pub fine_cents: i8,
    pub volume: f32,
    pub pan: f32,
    pub sample_start: usize,
    pub loop_enabled: bool,
    pub loop_start: usize,
    pub loop_end: usize,
    pub loop_crossfade: usize,
    pub sample_frames: usize,
    pub sample_rate: u32,
    #[serde(default)]
    pub preview_peaks: Vec<f32>,
    #[serde(skip)]
    pub sample: Option<Arc<SampleBuffer>>,
}

impl KeyZone {
    pub fn from_sample(
        id: u32,
        sample: Arc<SampleBuffer>,
        low_key: u8,
        high_key: u8,
        root_key: u8,
    ) -> Self {
        let frames = sample.len();
        let sr = sample.sample_rate as u32;
        let name = sample.name.clone();
        let path = sample.source_path.clone();
        let peaks = sample.preview_peaks.clone();
        Self {
            id,
            name,
            sample_path: path,
            low_key,
            high_key,
            root_key,
            low_vel: 0,
            high_vel: 127,
            tune_semitones: 0,
            fine_cents: 0,
            volume: 1.0,
            pan: 0.0,
            sample_start: 0,
            loop_enabled: false,
            loop_start: 0,
            loop_end: frames.saturating_sub(1),
            loop_crossfade: 256,
            sample_frames: frames,
            sample_rate: sr,
            preview_peaks: peaks,
            sample: Some(sample),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SynthWaveform {
    Saw,
    Square,
    Sine,
    Sub,
    Noise,
    FmBell,
}

impl Default for SynthWaveform {
    fn default() -> Self {
        Self::Saw
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct SynthConfig {
    pub use_samples: bool,
    pub waveform: SynthWaveform,
    pub sub_level: f32,
    pub noise_level: f32,
    pub detune_cents: f32,
    pub fm_amount: f32,
    pub fm_ratio: f32,
    /// POLY / MONO (one voice, last-note priority, legato on overlapping notes)
    #[serde(default)]
    pub voice_mode: VoiceMode,
    /// SLIDE (portamento) time in ms, 0 = off
    #[serde(default)]
    pub slide_ms: f32,
    /// SLIDE: ALWAYS from the previous note, or LEGATO only (overlapping notes / tied steps)
    #[serde(default)]
    pub slide_mode: SlideMode,
    /// SLIDE curve: EXPONENTIAL (fast, then slowing down: TB-303 / Minimoog) or LINEAR
    #[serde(default)]
    pub slide_curve: SlideCurve,
    /// ANALOG DRIFT 0..1: slow random pitch wander per oscillator, per-note tuning tolerance
    /// and voice-to-voice cutoff spread. Missing in older presets = 0 (unchanged sound).
    #[serde(default)]
    pub analog_drift: f32,
    /// OSC B waveform: None = same as OSC A. Only Saw / Square / Sine; applies when OSC A is
    /// one of those (Sub / Noise / FM Bell are combined modes of their own).
    #[serde(default)]
    pub osc_b_waveform: Option<SynthWaveform>,
    /// OSC B level 0..1 (older presets: 1)
    #[serde(default = "default_one")]
    pub osc_b_level: f32,
    /// OSC B coarse tune in semitones (-24..+24), on top of DETUNE
    #[serde(default)]
    pub osc_b_semi: f32,
    /// PULSE WIDTH of the Square oscillators, 0.05..0.95 (older presets: 0.5)
    #[serde(default = "default_half")]
    pub pulse_width: f32,
    /// WIDTH 0..1: 0 = both oscillators in the center (unison), 1 = OSC A mostly left and OSC B
    /// mostly right (90 / 10, older presets).
    #[serde(default = "default_one")]
    pub stereo_width: f32,
}

fn default_one() -> f32 {
    1.0
}
fn default_half() -> f32 {
    0.5
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SlideCurve {
    #[default]
    Exponential,
    Linear,
}

/// SLIDE time from a 0..1 position (knob / MIDI CC 5): fine at short times, up to 5 s.
/// 10/127 = ~7 ms, 30 = ~117 ms, 50 = ~440 ms, 80 = ~1.5 s, 127 = 5 s.
pub fn slide_ms_from_pos(pos: f32) -> f32 {
    SLIDE_MAX_MS * pos.clamp(0.0, 1.0).powf(SLIDE_POS_CURVE)
}
const SLIDE_POS_CURVE: f32 = 2.6;

/// Inverse of `slide_ms_from_pos`: knob position (0..1) of a SLIDE time.
pub fn slide_pos_from_ms(ms: f32) -> f32 {
    (ms.clamp(0.0, SLIDE_MAX_MS) / SLIDE_MAX_MS).powf(1.0 / SLIDE_POS_CURVE)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum VoiceMode {
    #[default]
    Poly,
    Mono,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SlideMode {
    #[default]
    Always,
    Legato,
}

/// Longest SLIDE time (ms)
pub const SLIDE_MAX_MS: f32 = 5000.0;

impl Default for SynthConfig {
    fn default() -> Self {
        Self {
            use_samples: false,
            waveform: SynthWaveform::Saw,
            sub_level: 0.25,
            noise_level: 0.0,
            detune_cents: 10.0,
            fm_amount: 0.0,
            fm_ratio: 2.0,
            voice_mode: VoiceMode::Poly,
            slide_ms: 0.0,
            slide_mode: SlideMode::Always,
            slide_curve: SlideCurve::Exponential,
            analog_drift: 0.25,
            osc_b_waveform: None,
            osc_b_level: 1.0,
            osc_b_semi: 0.0,
            pulse_width: 0.5,
            // 1 = split: same-wave detune heard as width, no tremolo (see `osc_split`)
            stereo_width: 1.0,
        }
    }
}

/// LATCH: what happens when more notes than HOLD are played.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum LatchMode {
    /// The oldest latched note is released for the new one.
    #[default]
    Fifo,
    /// New notes are ignored while HOLD notes are latched.
    Block,
}

fn default_latch_hold() -> u8 {
    1
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ChannelMix {
    pub output_bus: OutputBus,
    pub level: f32,
    pub pan: f32,
    pub transpose: i8,
    pub fine_tune: i8,
    pub mute: bool,
    pub solo: bool,
    pub aux_a_send: f32,
    pub aux_b_send: f32,
    /// LATCH: notes stay on after the key is released (up to `latch_hold`, 1..=6).
    #[serde(default)]
    pub latch: bool,
    #[serde(default = "default_latch_hold")]
    pub latch_hold: u8,
    #[serde(default)]
    pub latch_mode: LatchMode,
    /// PC: the channel accepts MIDI Program Change (false: ignored).
    #[serde(default = "default_true")]
    pub pc_enabled: bool,
    /// SEQ button: the channel's sequencer is enabled (armed for TRANSPORT / KEY, playing in MANUAL).
    #[serde(default)]
    pub seq_enabled: bool,
    /// MIDI IN: MIDI channel (0..15) this part listens to; MIDI_IN_OWN = its own channel.
    /// Several parts on the same MIDI IN play together (layer).
    #[serde(default = "default_midi_in")]
    pub midi_in: u8,
    /// DENSITY of the part's sequence (0..=1) while the part is in the PERFORMANCE
    #[serde(default = "default_seq_density")]
    pub seq_density: f32,
}

fn default_seq_density() -> f32 {
    1.0
}

pub const MIDI_IN_OWN: u8 = 255;

fn default_midi_in() -> u8 {
    MIDI_IN_OWN
}

impl ChannelMix {
    /// MIDI channel (0..15) part `part` listens to.
    pub fn midi_in_channel(&self, part: usize) -> u8 {
        if self.midi_in < 16 { self.midi_in } else { part.min(15) as u8 }
    }
}

impl Default for ChannelMix {
    fn default() -> Self {
        Self {
            output_bus: OutputBus::Stereo1_2,
            level: 0.85,
            pan: 0.0,
            transpose: 0,
            fine_tune: 0,
            mute: false,
            solo: false,
            aux_a_send: 0.18,
            aux_b_send: 0.12,
            latch: false,
            latch_hold: default_latch_hold(),
            latch_mode: LatchMode::Fifo,
            pc_enabled: true,
            seq_enabled: false,
            midi_in: MIDI_IN_OWN,
            seq_density: default_seq_density(),
        }
    }
}

// ==================== PER-PRESET INSERT FX & MASTER SENDS ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InsertFxType {
    Off,
    Chorus,
    Phaser,
    Flanger,
    Delay,
    Drive,
    EqTilt,
    Tremolo,
    Bitcrush,
    Compressor,
}

impl Default for InsertFxType {
    fn default() -> Self {
        Self::Off
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct InsertFxSlot {
    pub fx_type: InsertFxType,
    pub enabled: bool,
    /// Wet/Dry mix in `0.0..=1.0`
    pub mix: f32,
    /// Primary parameter in `0.0..=1.0` (Rate / Time / Drive / Low / Bits)
    pub param1: f32,
    /// Secondary parameter in `0.0..=1.0` (Depth / Feedback / Tone / High / Downsample)
    pub param2: f32,
    /// Tertiary parameter in `0.0..=1.0` (Tone / Feedback / Trim / Mid / Spread)
    pub param3: f32,
}

impl Default for InsertFxSlot {
    fn default() -> Self {
        Self {
            fx_type: InsertFxType::Off,
            enabled: false,
            mix: 0.35,
            param1: 0.45,
            param2: 0.45,
            param3: 0.50,
        }
    }
}

fn default_master_fx1_send() -> f32 {
    0.18
}

fn default_master_fx2_send() -> f32 {
    0.12
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct PresetFxConfig {
    /// Master FX 1 (Aux A — Algorithmic Stereo Reverb) Send saved with preset
    #[serde(default = "default_master_fx1_send")]
    pub master_fx1_send: f32,
    /// Master FX 2 (Aux B — Stereo Chorus / Delay) Send saved with preset
    #[serde(default = "default_master_fx2_send")]
    pub master_fx2_send: f32,
    /// Per-preset Insert FX Slot 1 (processed before Slot 2)
    #[serde(default)]
    pub slot1: InsertFxSlot,
    /// Per-preset Insert FX Slot 2 (processed in series after Slot 1)
    #[serde(default)]
    pub slot2: InsertFxSlot,
    /// Compressor on the whole preset, after the insert FX and before AMP: amount (0 = off), attack
    /// and release, 0..=1 as in the insert Compressor
    #[serde(default)]
    pub comp_amount: f32,
    #[serde(default = "default_comp_attack")]
    pub comp_attack: f32,
    #[serde(default = "default_comp_release")]
    pub comp_release: f32,
    /// AMP: preset output gain in dB (-24..=+12), after the insert FX
    #[serde(default)]
    pub amp_gain_db: f32,
    /// LIMITER after AMP (on by default: protects against loud imported samples)
    #[serde(default = "default_true")]
    pub limiter: bool,
    /// LIMITER ceiling, dBFS (-24..=0)
    #[serde(default = "default_limiter_ceiling_db")]
    pub limiter_ceiling_db: f32,
}

fn default_comp_attack() -> f32 {
    0.7
}
fn default_comp_release() -> f32 {
    0.45
}
fn default_limiter_ceiling_db() -> f32 {
    -1.0
}

impl Default for PresetFxConfig {
    fn default() -> Self {
        Self {
            master_fx1_send: default_master_fx1_send(),
            master_fx2_send: default_master_fx2_send(),
            slot1: InsertFxSlot::default(),
            slot2: InsertFxSlot::default(),
            comp_amount: 0.0,
            comp_attack: default_comp_attack(),
            comp_release: default_comp_release(),
            amp_gain_db: 0.0,
            limiter: true,
            limiter_ceiling_db: default_limiter_ceiling_db(),
        }
    }
}

/// Look-ahead peak limiter of a preset (per channel, stereo-linked).
pub const LIMITER_LOOKAHEAD: usize = 64;

#[derive(Debug, Clone)]
pub struct PresetLimiter {
    buf: [(f32, f32); LIMITER_LOOKAHEAD],
    pos: usize,
    gain: f32,
    attack: f32,
    release: f32,
    /// Lowest gain since the last `take_min_gain` (gain-reduction meter)
    min_gain: f32,
    /// Processed in the current chunk (a channel skipped for a chunk restarts clean)
    pub running: bool,
}

impl PresetLimiter {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        Self {
            buf: [(0.0, 0.0); LIMITER_LOOKAHEAD],
            pos: 0,
            gain: 1.0,
            // reaches the needed gain within the look-ahead (~1.3 ms at 48 kHz)
            attack: 1.0 - (-4.0 / LIMITER_LOOKAHEAD as f32).exp(),
            release: 1.0 - (-1.0 / (0.12 * sr)).exp(),
            min_gain: 1.0,
            running: false,
        }
    }

    pub fn reset(&mut self) {
        self.buf = [(0.0, 0.0); LIMITER_LOOKAHEAD];
        self.pos = 0;
        self.gain = 1.0;
    }

    /// One stereo sample in, the sample `LIMITER_LOOKAHEAD` frames earlier out, limited to
    /// `ceiling` (linear). Never exceeds the ceiling (final safety clamp).
    #[inline]
    pub fn process(&mut self, l: f32, r: f32, ceiling: f32) -> (f32, f32) {
        let l = if l.is_finite() { l } else { 0.0 };
        let r = if r.is_finite() { r } else { 0.0 };
        let peak = l.abs().max(r.abs());
        let target = if peak > ceiling { ceiling / peak } else { 1.0 };
        if target < self.gain {
            // reaches the target before this sample leaves the delay line
            self.gain += (target - self.gain) * self.attack;
        } else {
            self.gain += (target - self.gain) * self.release;
        }
        let (dl, dr) = self.buf[self.pos];
        self.buf[self.pos] = (l, r);
        self.pos = (self.pos + 1) % LIMITER_LOOKAHEAD;
        let g = self.gain;
        if g < self.min_gain {
            self.min_gain = g;
        }
        ((dl * g).clamp(-ceiling, ceiling), (dr * g).clamp(-ceiling, ceiling))
    }

    pub fn take_min_gain(&mut self) -> f32 {
        let m = self.min_gain;
        self.min_gain = 1.0;
        m
    }
}

#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    10.0f32.powf(db / 20.0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelProgram {
    pub name: String,
    pub category: String,
    pub synth: SynthConfig,
    pub filter: ZPlaneParams,
    pub env1: EnvParams,
    pub env2: EnvParams,
    pub env3: EnvParams,
    pub lfo1: LfoParams,
    pub lfo2: LfoParams,
    #[serde(deserialize_with = "crate::modulation_matrix::de_mod_matrix")]
    pub mod_matrix: [ModMatrixSlot; MOD_SLOTS],
    #[serde(default)]
    pub fx: PresetFxConfig,
    pub zones: Vec<KeyZone>,
    /// Step sequence played on this channel (saved with the preset).
    #[serde(default)]
    pub sequence: crate::sequencer::SeqPattern,
    /// SEQ was armed (enabled) on the channel when the preset was saved: loading the preset
    /// arms the channel's sequencer again.
    #[serde(default)]
    pub seq_armed: bool,
    /// The preset had no sequence of its own: the one shown was kept from the previous preset
    /// (not "the preset's sequence" until edited or saved).
    #[serde(default)]
    pub seq_inherited: bool,
    /// Where the preset comes from: "synth", "e4b", "sf2", "sfz", "wav" (empty in presets
    /// saved before this field: see `preset_source_kind`).
    #[serde(default)]
    pub source: String,
}

/// Source kind of a preset for the bank manager filter: the stored `source`, or (older
/// presets) derived from the zones' sample references and the import category.
pub fn preset_source_kind<'a>(
    source: &str,
    category: &str,
    sample_paths: impl Iterator<Item = &'a str>,
) -> &'static str {
    match source.trim().to_ascii_lowercase().as_str() {
        "synth" => return "synth",
        "e4b" => return "e4b",
        "sf2" => return "sf2",
        "sfz" => return "sfz",
        "wav" => return "wav",
        _ => {}
    }
    let mut any_zone = false;
    for p in sample_paths {
        any_zone = true;
        let l = p.to_ascii_lowercase();
        if let Some((bank, _)) = l.rsplit_once("#s") {
            return if bank.ends_with(".sf2") { "sf2" } else { "e4b" };
        }
    }
    if !any_zone {
        return "synth";
    }
    match category.trim().to_ascii_lowercase().as_str() {
        "e4b" => "e4b",
        "sf2" => "sf2",
        "sfz" => "sfz",
        _ => "wav",
    }
}

impl ChannelProgram {
    /// The same sound: not its name, nor the sequence.
    pub fn sounds_as(&self, o: &Self) -> bool {
        let zone = |z: &KeyZone| {
            (
                (z.low_key, z.high_key, z.root_key, z.low_vel, z.high_vel, z.tune_semitones, z.fine_cents, z.volume, z.pan),
                (z.sample_start, z.loop_enabled, z.loop_start, z.loop_end, z.loop_crossfade),
            )
        };
        self.synth == o.synth
            && self.filter == o.filter
            && (self.env1, self.env2, self.env3) == (o.env1, o.env2, o.env3)
            && (self.lfo1, self.lfo2) == (o.lfo1, o.lfo2)
            && self.mod_matrix == o.mod_matrix
            && self.fx == o.fx
            && self.zones.len() == o.zones.len()
            && self.zones.iter().zip(&o.zones).all(|(a, b)| a.sample_path == b.sample_path && zone(a) == zone(b))
    }

    pub fn source_kind(&self) -> &'static str {
        preset_source_kind(&self.source, &self.category, self.zones.iter().map(|z| z.sample_path.as_str()))
    }
}

impl Default for ChannelProgram {
    fn default() -> Self {
        Self {
            name: "Init Saw Patch".to_string(),
            category: "Synth".to_string(),
            synth: SynthConfig::default(),
            filter: ZPlaneParams::default(),
            env1: EnvParams::default_amp(),
            env2: EnvParams::default_filter(),
            env3: EnvParams::default_aux(),
            lfo1: LfoParams::default(),
            lfo2: LfoParams {
                rate_hz: 0.45,
                ..LfoParams::default()
            },
            mod_matrix: [ModMatrixSlot::default(); MOD_SLOTS],
            fx: PresetFxConfig::default(),
            zones: Vec::new(),
            sequence: Default::default(),
            seq_armed: false,
            seq_inherited: false,
            source: String::new(),
        }
    }
}

// ==================== CHANNEL RUNTIME STATE ====================

#[derive(Debug, Clone)]
pub struct ChannelRuntime {
    pub program: ChannelProgram,
    pub mix: ChannelMix,
    pub pitch_bend: f32, // -1.0 .. +1.0 (+/- 2 semitones)
    pub mod_wheel: f32,  // 0.0 .. 1.0
    pub aftertouch: f32, // 0.0 .. 1.0
    pub sustain: bool,
}

impl Default for ChannelRuntime {
    fn default() -> Self {
        Self {
            program: ChannelProgram::default(),
            mix: ChannelMix::default(),
            pitch_bend: 0.0,
            mod_wheel: 0.0,
            aftertouch: 0.0,
            sustain: false,
        }
    }
}

// ==================== POLYPHONIC VOICE (128 VOICES) ====================

pub const MAX_CHUNK_FRAMES: usize = 1024;

#[derive(Debug, Clone, Copy)]
pub struct ChannelCtrl {
    pub pitch_bend: f32,
    pub mod_wheel: f32,
    pub aftertouch: f32,
    pub mix: ChannelMix,
    /// Sequencer step parameters P1..P8 (0..1) of the step playing.
    pub seq_params: [f32; 8],
    /// MIDI CC 5 Portamento Time (ms) received on the part; < 0 = use the preset SLIDE
    pub porta_ms: f32,
    /// MIDI CC 65 Portamento On/Off; true until an Off is received
    pub porta_on: bool,
    /// MIDI A..P controller values (0..1) seen by this part: a learned CC moves only the parts
    /// that receive its MIDI channel; the UI knobs / Multi-Setups move every part.
    pub macros: [f32; NUM_MACROS],
}

impl ChannelCtrl {
    /// SLIDE time in effect: the preset's, or CC 5's when received; 0 when CC 65 is off.
    #[inline]
    pub fn slide_ms(&self, synth: &SynthConfig) -> f32 {
        if !self.porta_on {
            return 0.0;
        }
        let ms = if self.porta_ms >= 0.0 { self.porta_ms } else { synth.slide_ms };
        ms.clamp(0.0, SLIDE_MAX_MS)
    }

    /// `slide_ms` with the `SlideTime` cords applied (`pos_off` = summed knob-position offset).
    /// CC 65 Off still wins.
    #[inline]
    pub fn slide_ms_mod(&self, synth: &SynthConfig, pos_off: f32) -> f32 {
        let ms = self.slide_ms(synth);
        if pos_off == 0.0 || !self.porta_on {
            return ms;
        }
        slide_ms_from_pos(slide_pos_from_ms(ms) + pos_off)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BlockRenderCtx {
    pub frames: usize,
    pub bpm: f32,
    pub sample_rate: f32,
    pub ch_ctrl: [ChannelCtrl; NUM_CHANNELS],
}

#[derive(Debug)]
struct Voice {
    active: bool,
    channel: usize,
    note: u8,
    velocity: f32,
    age: u64,
    released: bool,
    sustained: bool,
    // Sample playback state
    sample: Option<Arc<SampleBuffer>>,
    sample_pos: f64,
    loop_enabled: bool,
    loop_start: usize,
    loop_end: usize,
    loop_crossfade: usize,
    zone_root_key: u8,
    zone_tune_semi: f32,
    zone_volume: f32,
    zone_pan: f32,
    // Synth oscillator state
    phase_a: f32,
    phase_b: f32,
    phase_sub: f32,
    phase_fm: f32,
    noise_rng: u32,
    // Modulation & Filter
    env1: DadsrEnvelope,
    env2: DadsrEnvelope,
    env3: DadsrEnvelope,
    lfo1: LfoState,
    lfo2: LfoState,
    /// Effective (mod-matrix modulated) envelope params: Env1 Amp, Env2 Filter, Env3 Pitch/Aux
    env_p: [EnvParams; 3],
    /// Effective (mod-matrix modulated) LFO params
    lfo_p: [LfoParams; 2],
    filter: ZPlaneFilter,
    mod_counter: u8,
    cached_mod: ModTotals,
    cached_pl: f32,
    cached_pr: f32,
    steal_fade: f32,
    is_stealing: bool,
    /// SLIDE: pitch offset from `note` in semitones, gliding to 0
    glide_semi: f32,
    /// SLIDE: offset when the glide began (LINEAR curve speed)
    glide_start: f32,
    drift: AnalogDrift,
}

/// Slow pitch wander of each oscillator at ANALOG DRIFT 1 (cents, peak).
const DRIFT_WANDER_CENTS: f32 = 6.0;
/// Fixed tuning offset per note and oscillator at ANALOG DRIFT 1 (cents, peak).
const DRIFT_TUNE_CENTS: f32 = 3.0;
/// Voice-to-voice cutoff spread at ANALOG DRIFT 1 (octaves, peak).
const DRIFT_CUTOFF_OCT: f32 = 0.15;
/// Time constant of the wander toward each new random target (s).
const DRIFT_SLEW_S: f32 = 0.35;

/// Analog drift of one voice (all values -1..1, scaled by ANALOG DRIFT when used): a random
/// walk per oscillator (smoothed random targets every 0.2-0.6 s), a tuning offset drawn at
/// note-on (oscillator tolerance) and a cutoff offset per note (voice-card spread).
#[derive(Debug, Clone, Copy, Default)]
struct AnalogDrift {
    val: [f32; 2],
    tgt: [f32; 2],
    timer: [f32; 2],
    tune: [f32; 2],
    cutoff: f32,
}

impl Voice {
    fn new(seed: u32) -> Self {
        Self {
            active: false,
            channel: 0,
            note: 60,
            velocity: 0.0,
            age: 0,
            released: false,
            sustained: false,
            sample: None,
            sample_pos: 0.0,
            loop_enabled: false,
            loop_start: 0,
            loop_end: 0,
            loop_crossfade: 256,
            zone_root_key: 60,
            zone_tune_semi: 0.0,
            zone_volume: 1.0,
            zone_pan: 0.0,
            phase_a: 0.0,
            phase_b: 0.0,
            phase_sub: 0.0,
            phase_fm: 0.0,
            noise_rng: seed.max(1),
            env1: DadsrEnvelope::new(),
            env2: DadsrEnvelope::new(),
            env3: DadsrEnvelope::new(),
            lfo1: LfoState::new(seed ^ 0x55aa_1234),
            lfo2: LfoState::new(seed ^ 0xa55a_4321),
            env_p: [
                EnvParams::default_amp(),
                EnvParams::default_filter(),
                EnvParams::default_aux(),
            ],
            lfo_p: [LfoParams::default(); 2],
            filter: ZPlaneFilter::new(),
            mod_counter: 0,
            cached_mod: ModTotals::default(),
            cached_pl: 1.0,
            cached_pr: 1.0,
            steal_fade: 1.0,
            is_stealing: false,
            glide_semi: 0.0,
            glide_start: 0.0,
            drift: AnalogDrift::default(),
        }
    }

    fn drift_note_on(&mut self) {
        for i in 0..2 {
            self.drift.tune[i] = self.next_noise();
            self.drift.val[i] = self.next_noise() * 0.5;
            self.drift.tgt[i] = self.next_noise();
            self.drift.timer[i] = 0.2 + 0.2 * (self.next_noise() + 1.0);
        }
        self.drift.cutoff = self.next_noise();
    }

    fn drift_advance(&mut self, dt: f32) {
        let k = (dt / DRIFT_SLEW_S).min(1.0);
        for i in 0..2 {
            self.drift.timer[i] -= dt;
            if self.drift.timer[i] <= 0.0 {
                self.drift.tgt[i] = self.next_noise();
                self.drift.timer[i] = 0.2 + 0.2 * (self.next_noise() + 1.0);
            }
            self.drift.val[i] += (self.drift.tgt[i] - self.drift.val[i]) * k;
        }
    }

    /// Frequency ratios of oscillator A (with sub / FM) and B for an ANALOG DRIFT amount.
    #[inline]
    fn drift_ratios(&self, amt: f32) -> (f32, f32) {
        if amt <= 1e-4 {
            return (1.0, 1.0);
        }
        let d = &self.drift;
        let cents = |i: usize| amt * (d.tune[i] * DRIFT_TUNE_CENTS + d.val[i] * DRIFT_WANDER_CENTS);
        (2.0f32.powf(cents(0) / 1200.0), 2.0f32.powf(cents(1) / 1200.0))
    }

    /// Cutoff multiplier of this voice for an ANALOG DRIFT amount.
    #[inline]
    fn drift_cutoff_mul(&self, amt: f32) -> f32 {
        if amt <= 1e-4 { 1.0 } else { 2.0f32.powf(self.drift.cutoff * amt * DRIFT_CUTOFF_OCT) }
    }

    #[inline]
    fn update_pan_gains(&mut self) {
        let pan = (self.zone_pan + self.cached_mod.pan).clamp(-1.0, 1.0);
        let angle = (pan + 1.0) * 0.25 * std::f32::consts::PI;
        self.cached_pl = angle.cos() * 1.4142;
        self.cached_pr = angle.sin() * 1.4142;
    }

    /// Recomputes per-voice envelope / LFO params from the program plus cached mod-matrix offsets.
    #[inline]
    fn update_mod_params(&mut self, prog: &ChannelProgram) {
        let m = &self.cached_mod;
        self.env_p[0] = prog.env1.modulated(&m.env[0]);
        self.env_p[1] = prog.env2.modulated(&m.env[1]);
        self.env_p[2] = prog.env3.modulated(&m.env[2]);
        self.lfo_p[0] = prog.lfo1;
        self.lfo_p[0].delay_ms = (prog.lfo1.delay_ms + m.lfo1_delay_ms).clamp(0.0, 10_000.0);
        self.lfo_p[1] = prog.lfo2;
        self.lfo_p[1].delay_ms = (prog.lfo2.delay_ms + m.lfo2_delay_ms).clamp(0.0, 10_000.0);
    }

    #[inline]
    fn next_noise(&mut self) -> f32 {
        let mut x = self.noise_rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.noise_rng = x;
        ((x as f32) / (u32::MAX as f32)) * 2.0 - 1.0
    }

    #[inline]
    fn clear_sample(&mut self, gc_tx: &Sender<Arc<SampleBuffer>>) {
        if let Some(s) = self.sample.take() {
            let _ = gc_tx.try_send(s);
        }
    }
}

pub struct VoiceShard {
    voices: Vec<Voice>,
    /// Pre-allocated per-channel stereo output buffer: `ch_buf[ch * MAX_CHUNK_FRAMES + frame]`
    pub ch_buf: Vec<(f32, f32)>,
    /// Bitmask of channels (bits 0..15) that received voice output during the last chunk
    pub active_ch_mask: u16,
    gc_tx: Sender<Arc<SampleBuffer>>,
}

impl VoiceShard {
    fn new(voice_count: usize, seed_offset: usize, gc_tx: Sender<Arc<SampleBuffer>>) -> Self {
        let mut voices = Vec::with_capacity(voice_count);
        for i in 0..voice_count {
            let idx = seed_offset + i;
            voices.push(Voice::new(0x9e37_79b9u32.wrapping_mul((idx as u32) + 1)));
        }
        Self {
            voices,
            ch_buf: vec![(0.0, 0.0); NUM_CHANNELS * MAX_CHUNK_FRAMES],
            active_ch_mask: 0,
            gc_tx,
        }
    }

    #[inline]
    pub fn has_active_voices(&self) -> bool {
        self.voices.iter().any(|v| v.active)
    }

    #[inline]
    pub fn active_count(&self) -> u32 {
        self.voices.iter().filter(|v| v.active).count() as u32
    }

    /// Renders a full audio chunk across all active voices in this shard (lock-free, zero allocations).
    pub fn render_chunk(
        &mut self,
        programs: &[Arc<ChannelProgram>; NUM_CHANNELS],
        ctx: &BlockRenderCtx,
    ) {
        let frames = ctx.frames.min(MAX_CHUNK_FRAMES);
        self.active_ch_mask = 0;
        if frames == 0 {
            return;
        }

        let mut ch_mask: u16 = 0;
        for v in &self.voices {
            if v.active {
                ch_mask |= 1u16 << v.channel;
            }
        }
        if ch_mask == 0 {
            return;
        }

        // Zero only channel slices that actually have active voices in this shard
        for c in 0..NUM_CHANNELS {
            if (ch_mask & (1u16 << c)) != 0 {
                let base = c * MAX_CHUNK_FRAMES;
                self.ch_buf[base..base + frames].fill((0.0, 0.0));
            }
        }
        self.active_ch_mask = ch_mask;

        let sample_rate = ctx.sample_rate;
        let dt = 1.0 / sample_rate;
        let dt_ctrl = dt * 32.0;
        let bpm = ctx.bpm;

        for v in self.voices.iter_mut() {
            if !v.active {
                continue;
            }
            let ch_idx = v.channel;
            let prog = &programs[ch_idx];
            let ctrl = &ctx.ch_ctrl[ch_idx];
            let base = ch_idx * MAX_CHUNK_FRAMES;
            let out_slice = &mut self.ch_buf[base..base + frames];

            let key_track = ((v.note as f32) - 60.0) / 60.0;
            let vel_gain = 0.22 + 0.78 * v.velocity;
            let base_semi = (ctrl.mix.transpose as f32)
                + (ctrl.mix.fine_tune as f32) * 0.01
                + ctrl.pitch_bend * 2.0
                + v.zone_tune_semi;
            let mut syn = SynthEffective::new(&prog.synth, &v.cached_mod);
            let mut detune_ratio = syn.detune_ratio;
            // ANALOG DRIFT: internal synth only
            let drift_amt = if v.sample.is_none() { prog.synth.analog_drift.clamp(0.0, 1.0) } else { 0.0 };
            let (mut dr_a, mut dr_b) = v.drift_ratios(drift_amt);
            // OSC B: own waveform only when both are basic waves (Saw / Square / Sine)
            let wave_a = prog.synth.waveform;
            let wave_b = match prog.synth.osc_b_waveform {
                Some(w) if is_basic_wave(w) && is_basic_wave(wave_a) => w,
                _ => wave_a,
            };
            let (osc_main, osc_cross) = osc_split(prog.synth.stereo_width);

            let mut total_semi = base_semi + v.cached_mod.pitch_semitones + v.glide_semi;
            let mut amp_mod = (1.0 + v.cached_mod.amp_level).clamp(0.0, 2.0);
            let mut inc_a = 0.0f32;
            let mut inc_b = 0.0f32;
            let mut inc_sub = 0.0f32;
            let mut inc_fm = 0.0f32;
            let mut sample_step = 0.0f64;

            if let Some(ref sample) = v.sample {
                let semitone_delta = ((v.note as f32) - (v.zone_root_key as f32)) + total_semi;
                sample_step = 2.0f64.powf((semitone_delta as f64) / 12.0)
                    * ((sample.sample_rate as f64) / (sample_rate as f64));
            } else {
                let freq = 440.0 * 2.0f32.powf((((v.note as f32) - 69.0) + total_semi) / 12.0);
                inc_a = (freq * detune_ratio * dr_a / sample_rate).clamp(0.0, 0.48);
                inc_b = (freq / detune_ratio * syn.osc_b_ratio * dr_b / sample_rate).clamp(0.0, 0.48);
                inc_sub = (freq * 0.5 * dr_a / sample_rate).clamp(0.0, 0.48);
                inc_fm = (freq * syn.fm_ratio * dr_a / sample_rate).clamp(0.0, 0.48);
            }

            for frame_idx in 0..frames {
                let e1 = v.env1.advance(&v.env_p[0], dt);
                let e2 = v.env2.advance(&v.env_p[1], dt);
                let e3 = v.env3.advance(&v.env_p[2], dt);

                if v.env1.is_idle() {
                    v.active = false;
                    v.clear_sample(&self.gc_tx);
                    break;
                }

                // Control-rate modulation + morph filter coefficient update every 32 samples
                if v.mod_counter == 0 {
                    let l1 = v.lfo1.advance(
                        &v.lfo_p[0],
                        v.cached_mod.lfo1_rate,
                        v.cached_mod.lfo1_rate_mul(),
                        bpm,
                        dt_ctrl,
                    );
                    let l2 = v.lfo2.advance(
                        &v.lfo_p[1],
                        v.cached_mod.lfo2_rate,
                        v.cached_mod.lfo2_rate_mul(),
                        bpm,
                        dt_ctrl,
                    );
                    let mod_in = ModInputs {
                        velocity: v.velocity,
                        key_track,
                        mod_wheel: ctrl.mod_wheel,
                        aftertouch: ctrl.aftertouch,
                        env1: e1,
                        env2: e2,
                        env3: e3,
                        lfo1: l1,
                        lfo2: l2,
                        macros: &ctrl.macros,
                        seq: &ctrl.seq_params,
                        seq_routes: &prog.sequence.p_routes,
                    };
                    v.cached_mod = evaluate_mod_matrix(&prog.mod_matrix, &mod_in);
                    v.update_pan_gains();
                    v.update_mod_params(prog);
                    syn = SynthEffective::new(&prog.synth, &v.cached_mod);
                    detune_ratio = syn.detune_ratio;
                    if drift_amt > 0.0 {
                        v.drift_advance(dt_ctrl);
                        (dr_a, dr_b) = v.drift_ratios(drift_amt);
                    }

                    let cutoff = (prog.filter.cutoff_hz
                        * 2.0f32.powf(v.cached_mod.filter_cutoff_oct)
                        * v.drift_cutoff_mul(drift_amt))
                    .clamp(20.0, 20000.0);
                    v.filter.update(
                        &prog.filter,
                        cutoff,
                        prog.filter.resonance + v.cached_mod.filter_res,
                        prog.filter.morph + v.cached_mod.filter_morph,
                        prog.filter.drive + v.cached_mod.filter_drive,
                        sample_rate,
                    );

                    if v.glide_semi != 0.0 {
                        let slide_ms = ctrl.slide_ms_mod(&prog.synth, v.cached_mod.slide_pos);
                        let time = slide_ms.max(1.0) * 0.001;
                        if prog.synth.slide_curve == SlideCurve::Linear {
                            // constant time: the whole distance in SLIDE ms
                            let step = v.glide_start.abs() * dt_ctrl / time;
                            v.glide_semi = if v.glide_semi > 0.0 {
                                (v.glide_semi - step).max(0.0)
                            } else {
                                (v.glide_semi + step).min(0.0)
                            };
                        } else {
                            // exponential: ~95 % of the way in SLIDE ms
                            v.glide_semi *= (-dt_ctrl * 3.0 / time).exp();
                        }
                        if v.glide_semi.abs() < 0.002 || slide_ms < 0.5 {
                            v.glide_semi = 0.0;
                        }
                    }
                    total_semi = base_semi + v.cached_mod.pitch_semitones + v.glide_semi;
                    amp_mod = (1.0 + v.cached_mod.amp_level).clamp(0.0, 2.0);
                    if let Some(ref sample) = v.sample {
                        let semitone_delta =
                            ((v.note as f32) - (v.zone_root_key as f32)) + total_semi;
                        sample_step = 2.0f64.powf((semitone_delta as f64) / 12.0)
                            * ((sample.sample_rate as f64) / (sample_rate as f64));
                    } else {
                        let freq =
                            440.0 * 2.0f32.powf((((v.note as f32) - 69.0) + total_semi) / 12.0);
                        inc_a = (freq * detune_ratio * dr_a / sample_rate).clamp(0.0, 0.48);
                        inc_b = (freq / detune_ratio * syn.osc_b_ratio * dr_b / sample_rate).clamp(0.0, 0.48);
                        inc_sub = (freq * 0.5 * dr_a / sample_rate).clamp(0.0, 0.48);
                        inc_fm = (freq * syn.fm_ratio * dr_a / sample_rate).clamp(0.0, 0.48);
                    }
                }
                v.mod_counter = (v.mod_counter + 1) & 31;

                // Source audio generation (Multisample OR Internal Synth)
                let (raw_l, raw_r) = if let Some(ref sample) = v.sample {
                    let (mut sl, mut sr) = sample.read_hermite(v.sample_pos);

                    // Click-free crossfade loop: fade the loop tail into the audio
                    // leading up to loop_start, so at the wrap the output is already
                    // exactly at loop_start and playback continues seamlessly.
                    if v.loop_enabled && v.loop_crossfade > 8 {
                        let xf = v.loop_crossfade as f64;
                        let loop_end_f = v.loop_end as f64;
                        let loop_start_f = v.loop_start as f64;
                        if v.sample_pos >= loop_end_f - xf && v.sample_pos < loop_end_f {
                            let t = ((v.sample_pos - (loop_end_f - xf)) / xf).clamp(0.0, 1.0)
                                as f32;
                            let wrap_pos =
                                loop_start_f - xf + (v.sample_pos - (loop_end_f - xf));
                            let (wl, wr) = sample.read_hermite(wrap_pos);
                            sl = sl * (1.0 - t) + wl * t;
                            sr = sr * (1.0 - t) + wr * t;
                        }
                    }

                    v.sample_pos += sample_step;
                    if v.loop_enabled && v.sample_pos >= (v.loop_end as f64) {
                        let loop_len = (v.loop_end - v.loop_start).max(1) as f64;
                        v.sample_pos = (v.loop_start as f64)
                            + ((v.sample_pos - (v.loop_start as f64)) % loop_len);
                    } else if v.sample_pos >= ((sample.len().saturating_sub(1)) as f64) {
                        v.active = false;
                        v.clear_sample(&self.gc_tx);
                        break;
                    }

                    (sl * v.zone_volume, sr * v.zone_volume)
                } else {
                    v.phase_a = (v.phase_a + inc_a).fract();
                    v.phase_b = (v.phase_b + inc_b).fract();
                    v.phase_sub = (v.phase_sub + inc_sub).fract();

                    let (osc_l, osc_r) = match prog.synth.waveform {
                        SynthWaveform::Saw | SynthWaveform::Square | SynthWaveform::Sine => {
                            let pw = syn.pulse_width;
                            let a = basic_osc(wave_a, v.phase_a, inc_a, pw);
                            let b = basic_osc(wave_b, v.phase_b, inc_b, pw) * syn.osc_b_level;
                            (a * osc_main + b * osc_cross, b * osc_main + a * osc_cross)
                        }
                        SynthWaveform::Sub => {
                            let a = (v.phase_sub * TAU).sin();
                            let b = (2.0 * v.phase_a - 1.0 - poly_blep4(v.phase_a, inc_a)) * 0.28;
                            (a * 0.8 + b, a * 0.8 + b)
                        }
                        SynthWaveform::Noise => {
                            let n1 = v.next_noise();
                            let n2 = v.next_noise();
                            (n1 * 0.65, n2 * 0.65)
                        }
                        SynthWaveform::FmBell => {
                            v.phase_fm = (v.phase_fm + inc_fm).fract();
                            let mod_idx = fm_index_limited(
                                (1.0 + syn.fm_amount * 7.5) * (0.25 + 0.75 * e2),
                                inc_a.max(inc_b),
                                inc_fm,
                            );
                            let fm_mod = (v.phase_fm * TAU).sin() * mod_idx;
                            let a = (v.phase_a * TAU + fm_mod).sin();
                            let b = (v.phase_b * TAU + fm_mod * 0.85).sin();
                            (a * osc_main + b * osc_cross, b * osc_main + a * osc_cross)
                        }
                    };

                    let sub = if syn.sub_level > 0.001 {
                        (v.phase_sub * TAU).sin() * syn.sub_level * 0.45
                    } else {
                        0.0
                    };
                    let n = if syn.noise_level > 0.001 {
                        v.next_noise() * syn.noise_level * 0.35
                    } else {
                        0.0
                    };
                    ((osc_l + sub + n) * 0.42, (osc_r + sub + n) * 0.42)
                };

                // morph filter 6/12-pole morphable filter
                let (fl, fr) = v.filter.process_stereo(raw_l, raw_r);

                let amp = e1 * vel_gain * amp_mod * v.steal_fade;
                if v.is_stealing {
                    v.steal_fade *= 0.985;
                }

                let acc = &mut out_slice[frame_idx];
                acc.0 += fl * amp * v.cached_pl;
                acc.1 += fr * amp * v.cached_pr;
            }
        }
    }
}

pub struct VoicePool {
    shards: Vec<Option<Box<VoiceShard>>>,
    age_counter: u64,
    gc_tx: Sender<Arc<SampleBuffer>>,
    /// MONO: keys held per channel, oldest first (last = sounding note)
    mono_keys: [[u8; MONO_STACK]; 16],
    mono_n: [u8; 16],
    /// MONO / SLIDE settings seen at the channel's last note on (used at note off)
    mono_cfg: [(VoiceMode, f32, SlideMode); 16],
    /// Pitch of the channel's last note (SLIDE ALWAYS starts from it)
    last_pitch: [f32; 16],
}

const MONO_STACK: usize = 10;

/// Voices a shard takes before the next shard is used (see `allocate_and_trigger`).
const SHARD_FILL: u32 = 24;

impl VoicePool {
    pub fn new(gc_tx: Sender<Arc<SampleBuffer>>, shard_count: usize) -> Self {
        let count = shard_count.clamp(1, 16);
        let base = MAX_VOICES / count;
        let rem = MAX_VOICES % count;
        let mut shards = Vec::with_capacity(count);
        let mut offset = 0usize;
        for s in 0..count {
            let n = base + usize::from(s < rem);
            shards.push(Some(Box::new(VoiceShard::new(n, offset, gc_tx.clone()))));
            offset += n;
        }
        Self {
            shards,
            age_counter: 1,
            gc_tx,
            mono_keys: [[0; MONO_STACK]; 16],
            mono_n: [0; 16],
            mono_cfg: [(VoiceMode::Poly, 0.0, SlideMode::Always); 16],
            last_pitch: [f32::NAN; 16],
        }
    }

    #[inline]
    pub fn shard_count(&self) -> usize {
        self.shards.len()
    }

    #[inline]
    pub fn shard_has_active(&self, idx: usize) -> bool {
        self.shards
            .get(idx)
            .and_then(|s| s.as_deref())
            .map(|s| s.has_active_voices())
            .unwrap_or(false)
    }

    #[inline]
    pub fn shard_mut(&mut self, idx: usize) -> Option<&mut VoiceShard> {
        self.shards.get_mut(idx).and_then(|s| s.as_deref_mut())
    }

    #[inline]
    pub fn shard_ref(&self, idx: usize) -> Option<&VoiceShard> {
        self.shards.get(idx).and_then(|s| s.as_deref())
    }

    #[inline]
    pub fn take_shard(&mut self, idx: usize) -> Option<Box<VoiceShard>> {
        self.shards.get_mut(idx).and_then(|s| s.take())
    }

    #[inline]
    pub fn put_shard(&mut self, idx: usize, shard: Box<VoiceShard>) {
        if let Some(slot) = self.shards.get_mut(idx) {
            *slot = Some(shard);
        }
    }

    pub fn active_count(&self) -> u32 {
        self.shards
            .iter()
            .flatten()
            .map(|s| s.active_count())
            .sum()
    }

    pub fn note_on(
        &mut self,
        ch_idx: usize,
        note: u8,
        velocity_u7: u8,
        prog: &ChannelProgram,
        ctrl: &ChannelCtrl,
        sustain: bool,
        macros: &[f32; NUM_MACROS],
        sample_rate: f32,
    ) {
        if velocity_u7 == 0 {
            self.note_off(ch_idx, note, sustain);
            return;
        }
        let vel = (velocity_u7 as f32) / 127.0;
        let ch = ch_idx.min(15);
        let s = &prog.synth;
        let mut slide_ms = ctrl.slide_ms(s);
        // SlideTime cords decide at the note whether it glides (Velocity / Key / macros / wheel)
        if prog.mod_matrix.iter().any(|m| m.dest == ModDest::SlideTime && m.source != ModSource::Off) {
            let mod_in = ModInputs {
                velocity: vel,
                key_track: ((note as f32) - 60.0) / 60.0,
                mod_wheel: ctrl.mod_wheel,
                aftertouch: ctrl.aftertouch,
                env1: 0.0,
                env2: 0.0,
                env3: 0.0,
                lfo1: 0.0,
                lfo2: 0.0,
                macros,
                seq: &ctrl.seq_params,
                seq_routes: &prog.sequence.p_routes,
            };
            slide_ms = ctrl.slide_ms_mod(s, evaluate_mod_matrix(&prog.mod_matrix, &mod_in).slide_pos);
        }
        self.mono_cfg[ch] = (s.voice_mode, slide_ms, s.slide_mode);
        let slide = slide_ms >= 0.5;
        let mut glide_from = f32::NAN;
        if s.voice_mode == VoiceMode::Mono {
            let held_before = self.mono_n[ch] > 0;
            self.mono_push(ch, note);
            if held_before && self.mono_retarget(ch, note, slide) {
                // legato: the sounding voice moves to the new note, no retrigger
                self.last_pitch[ch] = note as f32;
                return;
            }
            // new phrase: the channel's previous voices fade out fast
            self.mono_cut(ch);
            if slide && s.slide_mode == SlideMode::Always {
                glide_from = self.last_pitch[ch];
            }
        } else {
            self.mono_n[ch] = 0;
            if slide && s.slide_mode == SlideMode::Always {
                glide_from = self.last_pitch[ch];
            } else if slide && self.channel_has_held(ch) {
                glide_from = self.last_pitch[ch];
            }
        }
        let first_age = self.age_counter.wrapping_add(1);

        // Collect matching sample zones (if use_samples and zones exist)
        let mut matched_any_zone = false;
        let sampled = prog.synth.use_samples && !prog.zones.is_empty();
        let mut in_a_zone = false;
        if sampled {
            for z in &prog.zones {
                if note >= z.low_key
                    && note <= z.high_key
                    && velocity_u7 >= z.low_vel
                    && velocity_u7 <= z.high_vel
                {
                    in_a_zone = true;
                    if let Some(ref sample) = z.sample {
                        matched_any_zone = true;
                        self.allocate_and_trigger(
                            ch_idx,
                            note,
                            vel,
                            prog,
                            ctrl,
                            macros,
                            sample_rate,
                            Some((z, Arc::clone(sample))),
                        );
                    }
                }
            }
        }

        if sampled && !in_a_zone {
            return; // the samples don't cover this note: silence, not the oscillators
        }
        // (a zone whose file is missing still sounds, with the oscillators)
        if !matched_any_zone {
            self.allocate_and_trigger(ch_idx, note, vel, prog, ctrl, macros, sample_rate, None);
        }
        if glide_from.is_finite() {
            let offset = (glide_from - note as f32).clamp(-48.0, 48.0);
            for v in self.shards.iter_mut().flatten().flat_map(|sh| sh.voices.iter_mut()) {
                if v.active && v.channel == ch_idx && v.note == note && v.age >= first_age {
                    v.glide_semi = offset;
                    v.glide_start = offset;
                }
            }
        }
        self.last_pitch[ch] = note as f32;
    }

    // ---------- MONO / SLIDE ----------

    fn mono_push(&mut self, ch: usize, note: u8) {
        self.mono_remove(ch, note);
        let n = self.mono_n[ch] as usize;
        if n >= MONO_STACK {
            self.mono_keys[ch].copy_within(1..MONO_STACK, 0);
            self.mono_keys[ch][MONO_STACK - 1] = note;
        } else {
            self.mono_keys[ch][n] = note;
            self.mono_n[ch] += 1;
        }
    }

    /// Removes `note` from the held keys; true when it was there.
    fn mono_remove(&mut self, ch: usize, note: u8) -> bool {
        let n = self.mono_n[ch] as usize;
        if let Some(i) = self.mono_keys[ch][..n].iter().position(|&k| k == note) {
            self.mono_keys[ch].copy_within(i + 1..n, i);
            self.mono_n[ch] -= 1;
            true
        } else {
            false
        }
    }

    /// Moves the channel's sounding (not released) voices to `note`, gliding when `slide`.
    /// False when nothing is sounding.
    fn mono_retarget(&mut self, ch: usize, note: u8, slide: bool) -> bool {
        let mut any = false;
        for v in self.shards.iter_mut().flatten().flat_map(|sh| sh.voices.iter_mut()) {
            if v.active && v.channel == ch && !v.released && !v.is_stealing {
                let pitch = v.note as f32 + v.glide_semi;
                v.glide_semi = if slide { (pitch - note as f32).clamp(-48.0, 48.0) } else { 0.0 };
                v.glide_start = v.glide_semi;
                v.note = note;
                v.sustained = false;
                any = true;
            }
        }
        any
    }

    /// Fades out every voice of the channel quickly (MONO: a new phrase starts).
    fn mono_cut(&mut self, ch: usize) {
        for v in self.shards.iter_mut().flatten().flat_map(|sh| sh.voices.iter_mut()) {
            if v.active && v.channel == ch {
                v.released = true;
                v.sustained = false;
                v.env1.quick_steal_release();
                v.env2.release();
                v.env3.release();
            }
        }
    }

    fn channel_has_held(&self, ch: usize) -> bool {
        self.shards
            .iter()
            .flatten()
            .flat_map(|sh| sh.voices.iter())
            .any(|v| v.active && v.channel == ch && !v.released)
    }

    fn allocate_and_trigger(
        &mut self,
        ch_idx: usize,
        note: u8,
        vel: f32,
        prog: &ChannelProgram,
        ctrl: &ChannelCtrl,
        macros: &[f32; NUM_MACROS],
        sample_rate: f32,
        zone_opt: Option<(&KeyZone, Arc<SampleBuffer>)>,
    ) {
        // 1. Packed allocation: fill shard 0, then 1, ... up to SHARD_FILL voices each, so normal
        //    playing renders on the audio thread alone (no per-block worker wake-ups, which can
        //    come late and crackle); past that, the least-loaded shard (multi-core).
        let mut chosen: Option<(usize, usize)> = None;
        let mut least: Option<(usize, usize)> = None;
        let mut min_active = u32::MAX;
        for (si, shard_opt) in self.shards.iter().enumerate() {
            let Some(shard) = shard_opt.as_deref() else {
                continue;
            };
            if let Some(vi) = shard.voices.iter().position(|v| !v.active) {
                let active_n = shard.active_count();
                if active_n < SHARD_FILL {
                    chosen = Some((si, vi));
                    break;
                }
                if active_n < min_active {
                    min_active = active_n;
                    least = Some((si, vi));
                }
            }
        }
        if chosen.is_none() {
            chosen = least;
        }

        // 2. Otherwise steal oldest released voice with lowest envelope across all shards
        if chosen.is_none() {
            let mut best_score = f64::MAX;
            let mut best_pair = (0usize, 0usize);
            for (si, shard_opt) in self.shards.iter().enumerate() {
                let Some(shard) = shard_opt.as_deref() else {
                    continue;
                };
                for (vi, v) in shard.voices.iter().enumerate() {
                    let rel_bias = if v.released { 0.0 } else { 10.0 };
                    let score =
                        rel_bias + (v.env1.current() as f64) * 2.0 + (v.age as f64) * 1e-12;
                    if score < best_score {
                        best_score = score;
                        best_pair = (si, vi);
                    }
                }
            }
            chosen = Some(best_pair);
        }

        let (si, vi) = chosen.unwrap_or((0, 0));
        self.age_counter = self.age_counter.wrapping_add(1);
        let age = self.age_counter;
        let Some(shard) = self.shards[si].as_deref_mut() else {
            return;
        };
        let v = &mut shard.voices[vi];
        v.clear_sample(&self.gc_tx);

        v.active = true;
        v.channel = ch_idx;
        v.note = note;
        v.velocity = vel;
        v.age = age;
        v.released = false;
        v.sustained = false;
        v.is_stealing = false;
        v.steal_fade = 1.0;
        v.glide_semi = 0.0;
        v.glide_start = 0.0;

        // both oscillators start in phase: at DETUNE 0 they add up (a quarter-cycle offset
        // cancelled h2, h6, h10... in mono); detuned, they drift apart from a clean attack
        v.phase_a = 0.0;
        v.phase_b = 0.0;
        v.phase_sub = 0.0;
        v.phase_fm = 0.0;
        v.drift_note_on();

        v.env1.trigger(&prog.env1);
        v.env2.trigger(&prog.env2);
        v.env3.trigger(&prog.env3);
        v.lfo1.on_note_on(&prog.lfo1);
        v.lfo2.on_note_on(&prog.lfo2);
        v.filter.reset();

        // Evaluate initial mod matrix (for SampleStart offset + initial morph filter state)
        let key_track = ((note as f32) - 60.0) / 60.0;
        let mod_in = ModInputs {
            velocity: vel,
            key_track,
            mod_wheel: ctrl.mod_wheel,
            aftertouch: ctrl.aftertouch,
            env1: v.env1.current(),
            env2: v.env2.current(),
            env3: v.env3.current(),
            lfo1: v.lfo1.current(),
            lfo2: v.lfo2.current(),
            macros,
            seq: &ctrl.seq_params,
            seq_routes: &prog.sequence.p_routes,
        };
        v.cached_mod = evaluate_mod_matrix(&prog.mod_matrix, &mod_in);
        v.mod_counter = 0;

        // Apply note-on modulation (e.g. Velocity -> Amp Attack) and re-arm envelopes/LFOs with
        // the modulated delay/attack/hold so the first stage choice reflects it.
        v.update_mod_params(prog);
        v.env1.trigger(&v.env_p[0]);
        v.env2.trigger(&v.env_p[1]);
        v.env3.trigger(&v.env_p[2]);

        if let Some((z, sample)) = zone_opt {
            let len = sample.len();
            let start_mod = (v.cached_mod.sample_start.clamp(0.0, 0.9) * (len as f32)) as usize;
            let start = (z.sample_start + start_mod).min(len.saturating_sub(1));
            // Zone loop_end is inclusive (SFZ / RIFF smpl convention); the voice
            // stores the exclusive wrap point so the last loop frame is played.
            let loop_end = (z.loop_end.min(len.saturating_sub(1)) + 1).min(len);
            let loop_start = z.loop_start.min(loop_end.saturating_sub(2));
            v.sample = Some(sample);
            v.sample_pos = start as f64;
            v.loop_enabled = z.loop_enabled && loop_end > loop_start + 16;
            v.loop_start = loop_start;
            v.loop_end = loop_end;
            // The crossfade blends the loop tail with the audio just *before*
            // loop_start, so it can't be longer than the pre-loop region.
            v.loop_crossfade = z
                .loop_crossfade
                .min((loop_end - loop_start) / 2)
                .min(loop_start);
            v.zone_root_key = z.root_key;
            v.zone_tune_semi = (z.tune_semitones as f32) + (z.fine_cents as f32) * 0.01;
            v.zone_volume = z.volume;
            v.zone_pan = z.pan;
        } else {
            v.sample = None;
            v.zone_root_key = 60;
            v.zone_tune_semi = 0.0;
            v.zone_volume = 1.0;
            v.zone_pan = 0.0;
        }
        v.update_pan_gains();

        let drift_amt = if v.sample.is_none() { prog.synth.analog_drift.clamp(0.0, 1.0) } else { 0.0 };
        let cutoff = (prog.filter.cutoff_hz
            * 2.0f32.powf(v.cached_mod.filter_cutoff_oct)
            * v.drift_cutoff_mul(drift_amt))
            .clamp(20.0, 20000.0);
        v.filter.update(
            &prog.filter,
            cutoff,
            prog.filter.resonance + v.cached_mod.filter_res,
            prog.filter.morph + v.cached_mod.filter_morph,
            prog.filter.drive + v.cached_mod.filter_drive,
            sample_rate,
        );
    }

    pub fn note_off(&mut self, ch_idx: usize, note: u8, sustain_held: bool) {
        let ch = ch_idx.min(15);
        if self.mono_cfg[ch].0 == VoiceMode::Mono && self.mono_n[ch] > 0 {
            let n = self.mono_n[ch] as usize;
            let was_top = self.mono_keys[ch][n - 1] == note;
            if !self.mono_remove(ch, note) {
                return;
            }
            if !was_top {
                return; // a key under the sounding one
            }
            if self.mono_n[ch] > 0 {
                // back to the last key still held (legato)
                let back = self.mono_keys[ch][self.mono_n[ch] as usize - 1];
                if self.mono_retarget(ch, back, self.mono_cfg[ch].1 >= 0.5) {
                    self.last_pitch[ch] = back as f32;
                    return;
                }
            }
        }
        for shard in self.shards.iter_mut().flatten() {
            for v in shard.voices.iter_mut() {
                if v.active && v.channel == ch_idx && v.note == note && !v.released {
                    if sustain_held {
                        v.sustained = true;
                    } else {
                        v.released = true;
                        v.env1.release();
                        v.env2.release();
                        v.env3.release();
                    }
                }
            }
        }
    }

    pub fn release_sustain(&mut self, ch_idx: usize) {
        for shard in self.shards.iter_mut().flatten() {
            for v in shard.voices.iter_mut() {
                if v.active && v.channel == ch_idx && v.sustained {
                    v.sustained = false;
                    v.released = true;
                    v.env1.release();
                    v.env2.release();
                    v.env3.release();
                }
            }
        }
    }

    pub fn all_notes_off_channel(&mut self, ch_idx: usize) {
        self.mono_n[ch_idx.min(15)] = 0;
        for shard in self.shards.iter_mut().flatten() {
            for v in shard.voices.iter_mut() {
                if v.active && v.channel == ch_idx {
                    v.sustained = false;
                    v.released = true;
                    v.env1.release();
                    v.env2.release();
                    v.env3.release();
                }
            }
        }
    }

    /// Ends the voices of a channel that can't be heard any more, without their release.
    pub fn cut_channel(&mut self, ch_idx: usize) {
        self.mono_n[ch_idx.min(15)] = 0;
        for v in self.shards.iter_mut().flatten().flat_map(|s| s.voices.iter_mut()) {
            if v.active && v.channel == ch_idx {
                v.clear_sample(&self.gc_tx);
                v.active = false;
            }
        }
    }

    pub fn panic_all(&mut self) {
        self.mono_n = [0; 16];
        for shard in self.shards.iter_mut().flatten() {
            for v in shard.voices.iter_mut() {
                if v.active {
                    v.is_stealing = true;
                    v.env1.quick_steal_release();
                    v.clear_sample(&self.gc_tx);
                    v.active = false;
                }
            }
        }
    }
}

/// Internal synth parameters after the Modulation Matrix (Synth* destinations).
#[derive(Clone, Copy)]
struct SynthEffective {
    sub_level: f32,
    noise_level: f32,
    detune_ratio: f32,
    fm_amount: f32,
    fm_ratio: f32,
    pulse_width: f32,
    osc_b_level: f32,
    /// OSC B coarse tune as a frequency ratio
    osc_b_ratio: f32,
}

impl SynthEffective {
    #[inline]
    fn new(s: &SynthConfig, m: &ModTotals) -> Self {
        let cents = (s.detune_cents + m.synth_detune_cents).clamp(-100.0, 100.0);
        Self {
            sub_level: (s.sub_level + m.synth_sub).clamp(0.0, 1.0),
            noise_level: (s.noise_level + m.synth_noise).clamp(0.0, 1.0),
            detune_ratio: if cents.abs() > 0.001 { 2.0f32.powf(cents / 1200.0) } else { 1.0 },
            fm_amount: (s.fm_amount + m.synth_fm_amount).clamp(0.0, 1.0),
            fm_ratio: (s.fm_ratio + m.synth_fm_ratio).clamp(0.25, 16.0),
            pulse_width: (s.pulse_width + m.synth_pw).clamp(0.05, 0.95),
            osc_b_level: (s.osc_b_level + m.synth_osc_b_level).clamp(0.0, 1.0),
            osc_b_ratio: if s.osc_b_semi.abs() > 0.001 {
                2.0f32.powf(s.osc_b_semi.clamp(-24.0, 24.0) / 12.0)
            } else {
                1.0
            },
        }
    }
}

/// Two-oscillator stereo split: osc A mostly left, osc B mostly right. Detuned oscillators
/// beat; mixed equally in each channel that beating is an LFO-like tremolo (6-8 dB). Kept
/// mostly apart, each side stays steady and the detune is heard as width / movement.
/// WIDTH sets the split: 0 -> 0.5 / 0.5 (unison in the center: the oscillators blend, and a
/// detuned pair beats like the classic mono "fat" sound), 1 -> 0.9 / 0.1.
#[inline]
fn osc_split(width: f32) -> (f32, f32) {
    let main = 0.5 + 0.4 * width.clamp(0.0, 1.0);
    (main, 1.0 - main)
}

/// Anti-aliasing for phase-modulation FM: limits the modulation index so the significant
/// sidebands (Carson: carrier + (index + 1) x modulator) stay below ~0.9 x Nyquist.
/// `inc_carrier` / `inc_mod` are frequencies normalised to the sample rate (Nyquist = 0.5).
#[inline]
fn fm_index_limited(index: f32, inc_carrier: f32, inc_mod: f32) -> f32 {
    const BAND_LIMIT: f32 = 0.45;
    if inc_mod <= 1e-6 {
        return index;
    }
    let max_index = ((BAND_LIMIT - inc_carrier) / inc_mod - 1.0).max(0.0);
    index.min(max_index)
}

#[inline]
fn is_basic_wave(w: SynthWaveform) -> bool {
    matches!(w, SynthWaveform::Saw | SynthWaveform::Square | SynthWaveform::Sine)
}

/// One band-limited oscillator sample (Saw / Square with PULSE WIDTH / Sine), phase 0..1.
#[inline]
fn basic_osc(w: SynthWaveform, phase: f32, inc: f32, pw: f32) -> f32 {
    match w {
        SynthWaveform::Square => {
            // keep the two edges' 4-sample corrections from overlapping on high notes
            let pw = pw.clamp((4.0 * inc).min(0.5), (1.0 - 4.0 * inc).max(0.5));
            let raw = if phase < pw { 1.0 } else { -1.0 };
            let edges = poly_blep4(phase, inc) - poly_blep4((phase + 1.0 - pw).fract(), inc);
            // remove the DC of an asymmetric pulse (mean = 2 pw - 1), 0.8 = old Square level
            (raw + edges - (2.0 * pw - 1.0)) * 0.8
        }
        SynthWaveform::Sine => (phase * TAU).sin(),
        _ => 2.0 * phase - 1.0 - poly_blep4(phase, inc),
    }
}

/// 4-point PolyBLEP: residual of the integrated cubic B-spline, correcting 2 samples on each side
/// of the discontinuity (the 2-point version corrects 1). Aliasing on high notes is far lower;
/// the top octave is rolled off slightly (about -1 dB at sr/8, -3.6 dB at sr/4 on the edge
/// spectrum), which also softens the "digital" top. Same sign convention as `poly_blep`
/// (unit = a jump of 2). Above sr/4 the 4-sample windows would overlap: 2-point fallback.
#[inline]
fn poly_blep4(t: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        return 0.0;
    }
    if dt > 0.25 {
        return poly_blep(t, dt);
    }
    // 1 - C(a) for a >= 0, C = CDF of the centered cubic B-spline (support -2..2)
    #[inline]
    fn tail(a: f32) -> f32 {
        if a < 1.0 {
            let a2 = a * a;
            0.5 - (4.0 * a - 2.0 * a2 * a + 0.75 * a2 * a2) / 6.0
        } else if a < 2.0 {
            let b = 2.0 - a;
            let b2 = b * b;
            b2 * b2 / 24.0
        } else {
            0.0
        }
    }
    if t < 2.0 * dt {
        -2.0 * tail(t / dt) // just after the wrap
    } else if t > 1.0 - 2.0 * dt {
        2.0 * tail((1.0 - t) / dt) // just before the wrap
    } else {
        0.0
    }
}

#[inline]
fn poly_blep(t: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        return 0.0;
    }
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

// ==================== WAV LOADER, NOTE PARSER & SFZ IMPORTER ====================

/// Loads a `.wav` or `.flac` sample (by extension). Kept for callers that don't need loop info.
pub fn load_wav_file(path: &Path) -> Result<Arc<SampleBuffer>, String> {
    load_sample_file(path).map(|(buf, _)| buf)
}

/// Returns true for sample file extensions the loader can decode.
pub fn is_supported_sample_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("wav") || e.eq_ignore_ascii_case("flac"))
        .unwrap_or(false)
}

/// Loads a `.wav` or `.flac` sample and the first loop (inclusive start/end frames)
/// from its RIFF `smpl` chunk, if any. For FLAC the chunk is read from the
/// `riff` APPLICATION metadata blocks written by `flac --keep-foreign-metadata`.
pub fn load_sample_file(
    path: &Path,
) -> Result<(Arc<SampleBuffer>, Option<(usize, usize)>), String> {
    let bytes = fs::read(path)
        .map_err(|e| format!("Failed to read sample '{}': {}", path.display(), e))?;
    let is_flac = bytes.starts_with(b"fLaC");

    let (ch, sr, interleaved, smpl_loop) = if is_flac {
        let mut reader = claxon::FlacReader::new(std::io::Cursor::new(&bytes))
            .map_err(|e| format!("Failed to open FLAC '{}': {}", path.display(), e))?;
        let info = reader.streaminfo();
        let ch = (info.channels as usize).max(1);
        let max_val = (1u64 << (info.bits_per_sample.clamp(1, 32) - 1)) as f32;
        let mut interleaved: Vec<f32> =
            Vec::with_capacity(info.samples.unwrap_or(0) as usize * ch);
        for s in reader.samples() {
            let s = s.map_err(|e| format!("FLAC decode error in '{}': {}", path.display(), e))?;
            interleaved.push((s as f32 / max_val).clamp(-1.0, 1.0));
        }
        (ch, info.sample_rate as f32, interleaved, flac_smpl_loop(&bytes))
    } else {
        let mut reader = hound::WavReader::new(std::io::Cursor::new(&bytes))
            .map_err(|e| format!("Failed to open WAV '{}': {}", path.display(), e))?;
        let spec = reader.spec();
        let ch = spec.channels.max(1) as usize;
        let interleaved: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader
                .samples::<f32>()
                .map(|s| s.unwrap_or(0.0).clamp(-1.0, 1.0))
                .collect(),
            hound::SampleFormat::Int => {
                let max_val = match spec.bits_per_sample {
                    8 => 128.0f32,
                    16 => 32768.0f32,
                    24 => 8_388_608.0f32,
                    32 => 2_147_483_648.0f32,
                    b => (1u64 << b.saturating_sub(1).min(31)) as f32,
                };
                reader
                    .samples::<i32>()
                    .map(|s| ((s.unwrap_or(0) as f32) / max_val).clamp(-1.0, 1.0))
                    .collect()
            }
        };
        (ch, spec.sample_rate as f32, interleaved, wav_smpl_loop(&bytes))
    };

    let frames = interleaved.len() / ch;
    if frames == 0 {
        return Err(format!("Sample file '{}' contains 0 frames", path.display()));
    }

    let mut left = Vec::with_capacity(frames);
    let mut right = if ch >= 2 {
        Vec::with_capacity(frames)
    } else {
        Vec::new()
    };
    for i in 0..frames {
        left.push(interleaved[i * ch]);
        if ch >= 2 {
            right.push(interleaved[i * ch + 1]);
        }
    }

    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Sample")
        .to_string();

    let smpl_loop = smpl_loop.filter(|&(ls, le)| ls < le && le < frames);
    Ok((
        Arc::new(SampleBuffer::from_pcm(
            name,
            path.to_string_lossy().to_string(),
            sr,
            left,
            right,
        )),
        smpl_loop,
    ))
}

/// Parses the body of a RIFF `smpl` chunk and returns the first loop's (start, end).
fn parse_smpl_body(body: &[u8]) -> Option<(usize, usize)> {
    let u32_at = |o: usize| -> Option<u32> {
        body.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if u32_at(28)? == 0 {
        return None;
    }
    // First loop record starts at 36: cue id, type, start, end, fraction, play count
    let start = u32_at(36 + 8)? as usize;
    let end = u32_at(36 + 12)? as usize;
    Some((start, end))
}

/// Finds the `smpl` chunk in a RIFF/WAVE file.
fn wav_smpl_loop(bytes: &[u8]) -> Option<(usize, usize)> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut p = 12usize;
    while p + 8 <= bytes.len() {
        let id = &bytes[p..p + 4];
        let size = u32::from_le_bytes([bytes[p + 4], bytes[p + 5], bytes[p + 6], bytes[p + 7]]) as usize;
        let body = bytes.get(p + 8..(p + 8 + size).min(bytes.len()))?;
        if id == b"smpl" {
            return parse_smpl_body(body);
        }
        p += 8 + size + (size & 1);
    }
    None
}

/// Finds a `smpl` chunk stored in FLAC `riff` APPLICATION metadata blocks.
fn flac_smpl_loop(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut p = 4usize; // skip "fLaC"
    loop {
        let hdr = *bytes.get(p)?;
        let len = u32::from_be_bytes([0, *bytes.get(p + 1)?, *bytes.get(p + 2)?, *bytes.get(p + 3)?]) as usize;
        let block = bytes.get(p + 4..p + 4 + len)?;
        if hdr & 0x7f == 2 && block.len() >= 12 && &block[0..4] == b"riff" && &block[4..8] == b"smpl" {
            return parse_smpl_body(&block[12..]);
        }
        if hdr & 0x80 != 0 {
            return None;
        }
        p += 4 + len;
    }
}

/// Parses MIDI note strings like `C3`, `F#4`, `Bb2`, `C-1`, or integer `0..=127`.
pub fn parse_midi_note_token(token: &str) -> Option<u8> {
    let t = token.trim();
    if let Ok(n) = t.parse::<u8>() {
        if n <= 127 {
            return Some(n);
        }
    }
    let bytes = t.as_bytes();
    if bytes.len() < 2 || bytes.len() > 4 {
        return None;
    }
    let base = match (bytes[0] as char).to_ascii_uppercase() {
        'C' => 0i32,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let mut pos = 1usize;
    let mut accidental = 0i32;
    if pos < bytes.len() {
        match bytes[pos] as char {
            '#' | 's' | 'S' => {
                accidental = 1;
                pos += 1;
            }
            'b' => {
                accidental = -1;
                pos += 1;
            }
            _ => {}
        }
    }
    let oct_str = &t[pos..];
    let oct: i32 = oct_str.parse().ok()?;
    if !(-2..=9).contains(&oct) {
        return None;
    }
    // Standard MIDI: C-1 = 0, C3 = 48 (or C4 = 60 -> (oct + 1)*12)
    let midi = (oct + 1) * 12 + base + accidental;
    if (0..=127).contains(&midi) {
        Some(midi as u8)
    } else {
        None
    }
}

/// Extracts a MIDI note from a filename like `GrandPiano_C#3_v100.wav` or `Strings-F4.wav`.
pub fn parse_note_from_filename(stem: &str) -> Option<u8> {
    // Split on common separators and inspect tokens from right to left (note is usually near end)
    let tokens: Vec<&str> = stem
        .split(|c: char| matches!(c, '_' | '-' | ' ' | '.' | '(' | ')'))
        .filter(|s| !s.is_empty())
        .collect();

    // Handle negative octave like `C-1` split on `-`
    for w in tokens.windows(2).rev() {
        if w[1] == "1" || w[1] == "2" {
            let combined = format!("{}-{}", w[0], w[1]);
            if let Some(n) = parse_midi_note_token(&combined) {
                return Some(n);
            }
        }
    }

    for tok in tokens.iter().rev() {
        // Avoid matching bare integers unless prefixed with note letter
        if tok.chars().next().map(|c| c.is_ascii_alphabetic()).unwrap_or(false) {
            if let Some(n) = parse_midi_note_token(tok) {
                return Some(n);
            }
        }
    }
    None
}

/// Loads all `.wav` files in a folder and auto-maps them across C-1..G9 by parsed filename note.
pub fn import_wav_folder(dir: &Path) -> Result<ChannelProgram, String> {
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read WAV folder '{}': {}", dir.display(), e))?;

    let mut wav_paths: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            if is_supported_sample_ext(&p) {
                wav_paths.push(p);
            }
        }
    }
    wav_paths.sort();
    if wav_paths.is_empty() {
        return Err(format!("No .wav or .flac files found in '{}'", dir.display()));
    }

    let mut loaded: Vec<(u8, Arc<SampleBuffer>)> = Vec::new();
    for (idx, path) in wav_paths.iter().enumerate() {
        if let Ok(sample) = load_wav_file(path) {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let root = parse_note_from_filename(stem)
                .unwrap_or_else(|| (36 + (idx as u8).saturating_mul(2)).min(108));
            loaded.push((root, sample));
        }
    }
    if loaded.is_empty() {
        return Err("None of the WAV/FLAC files could be decoded".to_string());
    }

    loaded.sort_by_key(|(root, _)| *root);
    let zones = build_auto_keyzones(&loaded);
    let folder_name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("WAV Multisample")
        .to_string();

    let mut prog = ChannelProgram::default();
    prog.name = folder_name;
    prog.category = "WAV Multi".to_string();
    prog.source = "wav".to_string();
    prog.synth.use_samples = true;
    prog.filter.cutoff_hz = 16000.0;
    prog.filter.resonance = 0.08;
    prog.filter.drive = 0.0;
    prog.zones = zones;
    Ok(prog)
}

/// Generates clean non-overlapping key zones spanning `0..=127` from `(root_key, sample)` pairs.
pub fn build_auto_keyzones(samples: &[(u8, Arc<SampleBuffer>)]) -> Vec<KeyZone> {
    if samples.is_empty() {
        return Vec::new();
    }
    let mut zones = Vec::with_capacity(samples.len());
    let n = samples.len();
    for (i, (root, buf)) in samples.iter().enumerate() {
        let low = if i == 0 {
            0
        } else {
            let prev = samples[i - 1].0 as u16;
            let curr = *root as u16;
            ((prev + curr) / 2 + 1).min(curr) as u8
        };
        let high = if i + 1 == n {
            127
        } else {
            let curr = *root as u16;
            let next = samples[i + 1].0 as u16;
            ((curr + next) / 2).max(curr) as u8
        };
        zones.push(KeyZone::from_sample(
            (i as u32) + 1,
            Arc::clone(buf),
            low,
            high,
            *root,
        ));
    }
    zones
}

#[derive(Default, Clone)]
struct SfzBlock {
    default_path: String,
    sample: Option<String>,
    lokey: Option<u8>,
    hikey: Option<u8>,
    pitch_keycenter: Option<u8>,
    lovel: Option<u8>,
    hivel: Option<u8>,
    tune: i8,
    transpose: i8,
    volume_db: f32,
    pan: f32,
    offset: usize,
    loop_mode: Option<String>,
    loop_start: Option<usize>,
    loop_end: Option<usize>,
    ampeg_attack: Option<f32>,
    ampeg_decay: Option<f32>,
    ampeg_sustain: Option<f32>,
    ampeg_release: Option<f32>,
    cutoff: Option<f32>,
    resonance: Option<f32>,
}

/// Native SFZ importer supporting `<global>`, `<group>`, `<region>` and standard sampler opcodes.
pub fn import_sfz_file(path: &Path) -> Result<ChannelProgram, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read SFZ '{}': {}", path.display(), e))?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));

    // Strip `//` comments
    let mut cleaned = String::with_capacity(text.len());
    for line in text.lines() {
        let stripped = match line.find("//") {
            Some(idx) => &line[..idx],
            None => line,
        };
        cleaned.push_str(stripped);
        cleaned.push('\n');
    }

    let mut global_blk = SfzBlock::default();
    let mut group_blk = SfzBlock::default();
    let mut regions: Vec<SfzBlock> = Vec::new();
    let mut current_section = "";
    let mut current_region: Option<SfzBlock> = None;

    // Split on `<header>` tokens
    let mut rest = cleaned.as_str();
    while !rest.is_empty() {
        if let Some(lt) = rest.find('<') {
            let chunk = rest[..lt].trim();
            if !chunk.is_empty() {
                match current_section {
                    "global" | "control" => apply_sfz_opcodes(&mut global_blk, chunk),
                    "group" => apply_sfz_opcodes(&mut group_blk, chunk),
                    "region" => {
                        if let Some(ref mut r) = current_region {
                            apply_sfz_opcodes(r, chunk);
                        }
                    }
                    _ => {}
                }
            }
            let after_lt = &rest[lt + 1..];
            if let Some(gt) = after_lt.find('>') {
                let tag = after_lt[..gt].trim().to_ascii_lowercase();
                if let Some(r) = current_region.take() {
                    if r.sample.is_some() {
                        regions.push(r);
                    }
                }
                match tag.as_str() {
                    "control" => current_section = "control",
                    "global" => current_section = "global",
                    "group" => {
                        group_blk = global_blk.clone();
                        current_section = "group";
                    }
                    "region" => {
                        let base = if current_section == "group" || current_section == "region" {
                            group_blk.clone()
                        } else {
                            global_blk.clone()
                        };
                        current_region = Some(base);
                        current_section = "region";
                    }
                    _ => current_section = "",
                }
                rest = &after_lt[gt + 1..];
            } else {
                break;
            }
        } else {
            let chunk = rest.trim();
            if !chunk.is_empty() {
                match current_section {
                    "global" | "control" => apply_sfz_opcodes(&mut global_blk, chunk),
                    "group" => apply_sfz_opcodes(&mut group_blk, chunk),
                    "region" => {
                        if let Some(ref mut r) = current_region {
                            apply_sfz_opcodes(r, chunk);
                        }
                    }
                    _ => {}
                }
            }
            break;
        }
    }
    if let Some(r) = current_region.take() {
        if r.sample.is_some() {
            regions.push(r);
        }
    }

    if regions.is_empty() {
        return Err(format!("No <region> entries found in SFZ '{}'", path.display()));
    }

    let mut prog = ChannelProgram::default();
    prog.name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("SFZ Program")
        .to_string();
    prog.category = "SFZ".to_string();
    prog.source = "sfz".to_string();
    prog.synth.use_samples = true;
    prog.filter.cutoff_hz = global_blk.cutoff.unwrap_or(16000.0).clamp(20.0, 20000.0);
    prog.filter.resonance = global_blk.resonance.unwrap_or(0.08).clamp(0.0, 0.95);
    prog.filter.drive = 0.0;

    if let Some(a) = global_blk.ampeg_attack {
        prog.env1.attack_ms = (a * 1000.0).clamp(0.5, 5000.0);
    }
    if let Some(d) = global_blk.ampeg_decay {
        prog.env1.decay_ms = (d * 1000.0).clamp(1.0, 8000.0);
    }
    if let Some(s) = global_blk.ampeg_sustain {
        prog.env1.sustain = (s * 0.01).clamp(0.0, 1.0);
    }
    if let Some(r) = global_blk.ampeg_release {
        prog.env1.release_ms = (r * 1000.0).clamp(2.0, 10000.0);
    }

    let mut next_id = 1u32;
    let mut failed = 0usize;
    let mut first_error: Option<String> = None;
    for reg in regions {
        let Some(ref raw_sample) = reg.sample else {
            continue;
        };
        let norm_rel = raw_sample.replace('\\', "/");
        let full_rel = if !reg.default_path.is_empty() {
            let dp = reg.default_path.replace('\\', "/");
            format!("{}{}", dp, norm_rel)
        } else {
            norm_rel
        };
        let sample_path = base_dir.join(&full_rel);
        let (sample_buf, file_loop) = match load_sample_file(&sample_path) {
            Ok(v) => v,
            Err(e) => {
                failed += 1;
                if first_error.is_none() {
                    first_error = Some(e);
                }
                continue;
            }
        };

        // Pick first region's envelope overrides if global wasn't set
        if next_id == 1 {
            if let Some(a) = reg.ampeg_attack {
                prog.env1.attack_ms = (a * 1000.0).clamp(0.5, 5000.0);
            }
            if let Some(d) = reg.ampeg_decay {
                prog.env1.decay_ms = (d * 1000.0).clamp(1.0, 8000.0);
            }
            if let Some(s) = reg.ampeg_sustain {
                prog.env1.sustain = (s * 0.01).clamp(0.0, 1.0);
            }
            if let Some(r) = reg.ampeg_release {
                prog.env1.release_ms = (r * 1000.0).clamp(2.0, 10000.0);
            }
        }

        let lo = reg.lokey.unwrap_or(0);
        let hi = reg.hikey.unwrap_or(127).max(lo);
        let root = reg
            .pitch_keycenter
            .or_else(|| parse_note_from_filename(&sample_buf.name))
            .unwrap_or(lo);

        let frames = sample_buf.len();
        let mut zone = KeyZone::from_sample(next_id, sample_buf, lo, hi, root);
        zone.low_vel = reg.lovel.unwrap_or(0);
        zone.high_vel = reg.hivel.unwrap_or(127).max(zone.low_vel);
        zone.tune_semitones = reg.transpose;
        zone.fine_cents = reg.tune;
        zone.volume = 10.0f32.powf(reg.volume_db / 20.0).clamp(0.05, 2.0);
        zone.pan = (reg.pan / 100.0).clamp(-1.0, 1.0);
        zone.sample_start = reg.offset.min(frames.saturating_sub(1));

        let looped = matches!(
            reg.loop_mode.as_deref(),
            Some("loop_continuous") | Some("loop_sustain")
        ) || (reg.loop_start.is_some() && reg.loop_end.is_some());
        zone.loop_enabled = looped;
        // SFZ loop points override the ones embedded in the sample file (smpl chunk)
        let file_loop = if reg.loop_mode.as_deref() == Some("no_loop") { None } else { file_loop };
        if let Some((ls, le)) = file_loop {
            if !looped && reg.loop_mode.is_none() {
                zone.loop_enabled = true;
            }
            zone.loop_start = ls;
            zone.loop_end = le;
        }
        if let Some(ls) = reg.loop_start {
            zone.loop_start = ls.min(frames.saturating_sub(1));
        }
        if let Some(le) = reg.loop_end {
            zone.loop_end = le.min(frames.saturating_sub(1));
        }
        prog.zones.push(zone);
        next_id += 1;
    }

    if prog.zones.is_empty() {
        return Err(format!(
            "SFZ '{}' parsed, but none of its {} referenced samples could be loaded. First error: {}",
            path.display(),
            failed,
            first_error.unwrap_or_else(|| "unknown".to_string())
        ));
    }
    Ok(prog)
}

fn apply_sfz_opcodes(blk: &mut SfzBlock, text: &str) {
    // Parse key=value pairs, handling spaces in `sample=` / `default_path=` values up to next opcode or newline
    for line in text.lines() {
        let mut s = line.trim();
        while !s.is_empty() {
            let Some(eq_pos) = s.find('=') else {
                break;
            };
            let key = s[..eq_pos].trim().to_ascii_lowercase();
            let after_eq = &s[eq_pos + 1..];

            let (val, remainder) = if key == "sample" || key == "default_path" {
                // Value runs until end of line or next ` word=` opcode
                if let Some(next_op) = find_next_opcode_start(after_eq) {
                    (after_eq[..next_op].trim(), after_eq[next_op..].trim())
                } else {
                    (after_eq.trim(), "")
                }
            } else {
                match after_eq.find(char::is_whitespace) {
                    Some(ws) => (after_eq[..ws].trim(), after_eq[ws..].trim()),
                    None => (after_eq.trim(), ""),
                }
            };

            match key.as_str() {
                "default_path" => blk.default_path = val.to_string(),
                "sample" => blk.sample = Some(val.to_string()),
                "lokey" => blk.lokey = parse_midi_note_token(val),
                "hikey" => blk.hikey = parse_midi_note_token(val),
                "key" => {
                    if let Some(k) = parse_midi_note_token(val) {
                        blk.lokey = Some(k);
                        blk.hikey = Some(k);
                        blk.pitch_keycenter = Some(k);
                    }
                }
                "pitch_keycenter" => blk.pitch_keycenter = parse_midi_note_token(val),
                "lovel" => blk.lovel = val.parse::<u8>().ok().map(|v| v.min(127)),
                "hivel" => blk.hivel = val.parse::<u8>().ok().map(|v| v.min(127)),
                "tune" => blk.tune = val.parse::<i32>().unwrap_or(0).clamp(-100, 100) as i8,
                "transpose" => blk.transpose = val.parse::<i32>().unwrap_or(0).clamp(-36, 36) as i8,
                "volume" => blk.volume_db = val.parse::<f32>().unwrap_or(0.0).clamp(-48.0, 12.0),
                "pan" => blk.pan = val.parse::<f32>().unwrap_or(0.0).clamp(-100.0, 100.0),
                "offset" => blk.offset = val.parse::<usize>().unwrap_or(0),
                "loop_mode" => blk.loop_mode = Some(val.to_ascii_lowercase()),
                "loop_start" => blk.loop_start = val.parse::<usize>().ok(),
                "loop_end" => blk.loop_end = val.parse::<usize>().ok(),
                "ampeg_attack" => blk.ampeg_attack = val.parse::<f32>().ok(),
                "ampeg_decay" => blk.ampeg_decay = val.parse::<f32>().ok(),
                "ampeg_sustain" => blk.ampeg_sustain = val.parse::<f32>().ok(),
                "ampeg_release" => blk.ampeg_release = val.parse::<f32>().ok(),
                "cutoff" => blk.cutoff = val.parse::<f32>().ok(),
                "resonance" => {
                    if let Ok(r) = val.parse::<f32>() {
                        blk.resonance = Some((r / 24.0).clamp(0.0, 0.95));
                    }
                }
                _ => {}
            }
            s = remainder;
        }
    }
}

fn find_next_opcode_start(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    for i in 1..bytes.len() {
        if bytes[i] == b'=' {
            // Walk back to preceding whitespace
            let mut j = i;
            while j > 0 && !bytes[j - 1].is_ascii_whitespace() {
                j -= 1;
            }
            if j > 0 {
                let candidate = &s[j..i];
                if !candidate.is_empty()
                    && candidate
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    return Some(j);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod sfz_flac_local_test {
    use super::*;

    /// Needs the local jRhodes3c library; run with `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn imports_jrhodes_flac_sfz() {
        let p = Path::new("F:/SoundFont-SZF/jlearman.jRhodes3c/jRhodes3c-looped-flac-sfz/_jRhodes-stereo-looped.sfz");
        let prog = import_sfz_file(p).expect("import");
        println!("zones: {}", prog.zones.len());
        let z = &prog.zones[0];
        println!(
            "zone0 keys {}-{} vel {}-{} root {} loop {} {}..{} frames {}",
            z.low_key, z.high_key, z.low_vel, z.high_vel, z.root_key,
            z.loop_enabled, z.loop_start, z.loop_end, z.sample.as_ref().map(|s| s.len()).unwrap_or(0)
        );
        assert!(z.loop_enabled && z.loop_start == 48450);
    }

    /// Max sample-to-sample jump while looping, old (post-loop) vs pre-loop crossfade.
    #[test]
    #[ignore]
    fn loop_crossfade_discontinuity() {
        let p = Path::new("F:/SoundFont-SZF/jlearman.jRhodes3c/jRhodes3c-looped-flac-sfz/As_029__F1_51-stereo.flac");
        let (buf, lp) = load_sample_file(p).unwrap();
        let (ls, le) = lp.unwrap();
        let run = |pre: bool, end: usize| -> f32 {
            let (start, endf, xf) = (ls as f64, end as f64, 256.0f64);
            let mut pos = start;
            let mut prev: Option<f32> = None;
            let mut worst = 0.0f32;
            for _ in 0..(3 * (end - ls)) {
                let (mut s, _) = buf.read_hermite(pos);
                if pos >= endf - xf && pos < endf {
                    let t = ((pos - (endf - xf)) / xf) as f32;
                    let base = if pre { start - xf } else { start };
                    let (w, _) = buf.read_hermite(base + (pos - (endf - xf)));
                    s = s * (1.0 - t) + w * t;
                }
                if let Some(pv) = prev { worst = worst.max((s - pv).abs()); }
                prev = Some(s);
                pos += 1.0;
                if pos >= endf { pos = start + (pos - start) % (endf - start); }
            }
            worst
        };
        let mut natural = 0.0f32;
        for i in ls + 1..=le { natural = natural.max((buf.left[i] - buf.left[i - 1]).abs()); }
        println!("natural max step in loop: {natural:.5}");
        println!("old  (post-loop xfade, end excl): {:.5}", run(false, le));
        println!("new  (pre-loop xfade,  end incl): {:.5}", run(true, le + 1));
    }
}

#[cfg(test)]
mod fm_alias_tests {
    use super::fm_index_limited;

    #[test]
    fn low_notes_keep_full_index() {
        // 110 Hz carrier, ratio 2, 48 kHz: plenty of headroom
        let inc_c = 110.0 / 48000.0;
        assert_eq!(fm_index_limited(8.5, inc_c, inc_c * 2.0), 8.5);
    }

    #[test]
    fn high_notes_keep_sidebands_below_nyquist() {
        let inc_c = 2093.0 / 48000.0; // C7
        let inc_m = inc_c * 8.0;
        let idx = fm_index_limited(8.5, inc_c, inc_m);
        assert!(idx < 8.5);
        assert!(inc_c + (idx + 1.0) * inc_m <= 0.45 + 1e-6);
        // modulator beyond the band: pure carrier
        assert_eq!(fm_index_limited(8.5, 0.1, 0.4), 0.0);
    }
}

#[cfg(test)]
mod mono_slide_tests {
    use super::*;

    fn setup(mode: VoiceMode, slide_ms: f32, slide_mode: SlideMode) -> (VoicePool, ChannelProgram, ChannelCtrl) {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let pool = VoicePool::new(tx, 2);
        let mut prog = ChannelProgram::default();
        prog.synth.voice_mode = mode;
        prog.synth.slide_ms = slide_ms;
        prog.synth.slide_mode = slide_mode;
        let ctrl = ChannelCtrl { pitch_bend: 0.0, mod_wheel: 0.0, aftertouch: 0.0, mix: ChannelMix::default(), seq_params: [0.0; 8], porta_ms: -1.0, porta_on: true, macros: [0.0; NUM_MACROS] };
        (pool, prog, ctrl)
    }

    fn sounding(p: &VoicePool) -> Vec<(u8, f32)> {
        p.shards.iter().flatten().flat_map(|s| s.voices.iter())
            .filter(|v| v.active && !v.released)
            .map(|v| (v.note, v.glide_semi))
            .collect()
    }

    #[test]
    fn a_note_outside_the_zones_is_silent() {
        let (mut pool, mut prog, ctrl) = setup(VoiceMode::Poly, 0.0, SlideMode::Always);
        let sample = Arc::new(SampleBuffer::from_pcm("s".into(), String::new(), 48000.0, vec![0.5; 4800], Vec::new()));
        let zone = |low, high| KeyZone { low_vel: 1, high_vel: 100, ..KeyZone::from_sample(1, Arc::clone(&sample), low, high, low) };
        prog.synth.use_samples = true;
        prog.zones = vec![zone(48, 59), KeyZone { sample: None, ..zone(60, 71) }];
        let mut sounds = |prog: &ChannelProgram, note, vel| {
            let before = pool.active_count();
            pool.note_on(0, note, vel, prog, &ctrl, false, &[0.0; NUM_MACROS], 48000.0);
            pool.active_count() > before
        };
        assert!(sounds(&prog, 50, 90));
        assert!(!sounds(&prog, 40, 90) && !sounds(&prog, 80, 90), "outside the keys");
        assert!(!sounds(&prog, 51, 120), "outside the velocities");
        assert!(sounds(&prog, 62, 90), "its file is missing");
        prog.synth.use_samples = false;
        assert!(sounds(&prog, 40, 90));
        prog.synth.use_samples = true;
        prog.zones.clear();
        assert!(sounds(&prog, 41, 90));
    }

    #[test]
    fn mono_legato_glides_and_returns_to_held_key() {
        let (mut p, prog, ctrl) = setup(VoiceMode::Mono, 200.0, SlideMode::Legato);
        let m = [0.0; NUM_MACROS];
        p.note_on(0, 60, 100, &prog, &ctrl, false, &m, 48000.0);
        assert_eq!(sounding(&p), vec![(60, 0.0)]);
        p.note_on(0, 64, 100, &prog, &ctrl, false, &m, 48000.0);
        let s = sounding(&p);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].0, 64);
        assert!((s[0].1 + 4.0).abs() < 1e-4); // starts 4 semitones below, glides up
        p.note_off(0, 64, false);
        let s = sounding(&p);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].0, 60);
        p.note_off(0, 60, false);
        assert!(sounding(&p).is_empty());
    }

    #[test]
    fn mono_legato_mode_does_not_slide_detached_notes() {
        let (mut p, prog, ctrl) = setup(VoiceMode::Mono, 200.0, SlideMode::Legato);
        let m = [0.0; NUM_MACROS];
        p.note_on(0, 60, 100, &prog, &ctrl, false, &m, 48000.0);
        p.note_off(0, 60, false);
        p.note_on(0, 67, 100, &prog, &ctrl, false, &m, 48000.0);
        assert_eq!(sounding(&p), vec![(67, 0.0)]);
    }

    #[test]
    fn slide_always_glides_from_previous_note_in_poly() {
        let (mut p, prog, ctrl) = setup(VoiceMode::Poly, 150.0, SlideMode::Always);
        let m = [0.0; NUM_MACROS];
        p.note_on(0, 60, 100, &prog, &ctrl, false, &m, 48000.0);
        p.note_off(0, 60, false);
        p.note_on(0, 72, 100, &prog, &ctrl, false, &m, 48000.0);
        let s = sounding(&p);
        assert_eq!(s.len(), 1);
        assert!((s[0].1 + 12.0).abs() < 1e-4);
    }

    #[test]
    fn slide_scale_and_midi_overrides() {
        assert_eq!(slide_ms_from_pos(0.0), 0.0);
        assert!((slide_ms_from_pos(1.0) - 5000.0).abs() < 1e-3);
        let acid = slide_ms_from_pos(30.0 / 127.0);
        assert!(acid > 80.0 && acid < 200.0, "CC5 = 30 -> {acid} ms");
        let (_, mut prog, mut ctrl) = setup(VoiceMode::Mono, 150.0, SlideMode::Legato);
        assert_eq!(ctrl.slide_ms(&prog.synth), 150.0);
        ctrl.porta_ms = 400.0; // CC 5 received
        assert_eq!(ctrl.slide_ms(&prog.synth), 400.0);
        ctrl.porta_on = false; // CC 65 off
        assert_eq!(ctrl.slide_ms(&prog.synth), 0.0);
        prog.synth.slide_curve = SlideCurve::Linear;
        assert_eq!(prog.synth.slide_curve, SlideCurve::Linear);
    }

    #[test]
    fn slide_time_cord_enables_and_scales_slide() {
        // knob-curve offset: round trip and clamping
        assert!((slide_ms_from_pos(slide_pos_from_ms(440.0)) - 440.0).abs() < 0.01);
        let (mut p, mut prog, mut ctrl) = setup(VoiceMode::Poly, 0.0, SlideMode::Always);
        assert_eq!(ctrl.slide_ms_mod(&prog.synth, 0.5), slide_ms_from_pos(0.5));
        assert_eq!(ctrl.slide_ms_mod(&prog.synth, -1.0), 0.0);
        assert!((ctrl.slide_ms_mod(&prog.synth, 2.0) - SLIDE_MAX_MS).abs() < 1e-3);

        // SLIDE knob at 0 + Velocity -> SlideTime: a loud note glides, a soft one does not
        prog.mod_matrix[0] = ModMatrixSlot { source: ModSource::Velocity, amount: 0.6, dest: ModDest::SlideTime };
        let m = [0.0; NUM_MACROS];
        p.note_on(0, 60, 127, &prog, &ctrl, false, &m, 48000.0);
        p.note_off(0, 60, false);
        p.note_on(0, 72, 127, &prog, &ctrl, false, &m, 48000.0);
        assert!((sounding(&p)[0].1 + 12.0).abs() < 1e-4);
        p.note_off(0, 72, false);
        p.note_on(0, 60, 0, &prog, &ctrl, false, &m, 48000.0); // vel 0 = note off: nothing
        prog.mod_matrix[0].amount = 0.0;
        p.note_on(0, 64, 100, &prog, &ctrl, false, &m, 48000.0);
        assert_eq!(sounding(&p), vec![(64, 0.0)]);

        // CC 65 Off still wins over the cord
        ctrl.porta_on = false;
        assert_eq!(ctrl.slide_ms_mod(&prog.synth, 1.0), 0.0);
    }

    #[test]
    fn normal_playing_stays_on_one_shard() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let mut p = VoicePool::new(tx, 4); // 4 shards of 32 voices
        let (_, prog, ctrl) = setup(VoiceMode::Poly, 0.0, SlideMode::Always);
        let m = [0.0; NUM_MACROS];
        for n in 0..20u8 {
            p.note_on(0, 40 + n, 100, &prog, &ctrl, false, &m, 48000.0);
        }
        assert!(p.shard_has_active(0));
        assert!(!p.shard_has_active(1), "20 voices must not wake a worker shard");
        for n in 0..10u8 {
            p.note_on(1, 40 + n, 100, &prog, &ctrl, false, &m, 48000.0);
        }
        assert!(p.shard_has_active(1), "past SHARD_FILL the load spreads");
    }

    #[test]
    fn poly_without_slide_keeps_all_notes() {
        let (mut p, prog, ctrl) = setup(VoiceMode::Poly, 0.0, SlideMode::Always);
        let m = [0.0; NUM_MACROS];
        for n in [60, 64, 67] {
            p.note_on(0, n, 100, &prog, &ctrl, false, &m, 48000.0);
        }
        assert_eq!(sounding(&p).len(), 3);
        assert!(sounding(&p).iter().all(|&(_, g)| g == 0.0));
    }
}

#[cfg(test)]
mod limiter_tests {
    use super::*;

    #[test]
    fn loud_input_never_exceeds_ceiling() {
        let mut lim = PresetLimiter::new(48000.0);
        let ceiling = db_to_gain(-1.0);
        let mut max_out = 0.0f32;
        let mut tail_max = 0.0f32;
        for n in 0..48000 {
            let x = 4.0 * (n as f32 * 0.05).sin(); // +12 dBFS
            let (l, r) = lim.process(x, -x, ceiling);
            max_out = max_out.max(l.abs()).max(r.abs());
            if n > 24000 { tail_max = tail_max.max(l.abs()); }
        }
        assert!(max_out <= ceiling + 1e-6);
        assert!(tail_max > ceiling * 0.9, "limited, not muted: {tail_max}");
        assert!(lim.take_min_gain() < 0.3);
    }

    #[test]
    fn quiet_input_passes_unchanged_after_lookahead() {
        let mut lim = PresetLimiter::new(48000.0);
        let ceiling = db_to_gain(-1.0);
        let input: Vec<f32> = (0..1000).map(|n| 0.3 * (n as f32 * 0.03).sin()).collect();
        let out: Vec<f32> = input.iter().map(|&x| lim.process(x, x, ceiling).0).collect();
        for n in LIMITER_LOOKAHEAD..1000 {
            assert!((out[n] - input[n - LIMITER_LOOKAHEAD]).abs() < 1e-6);
        }
        assert!(lim.process(f32::NAN, f32::INFINITY, ceiling).0.is_finite());
    }
}

#[cfg(test)]
mod source_kind_tests {
    use super::preset_source_kind as k;

    #[test]
    fn stored_or_derived_source() {
        assert_eq!(k("SFZ", "Pad", std::iter::empty()), "sfz");
        assert_eq!(k("", "Pad", std::iter::empty()), "synth");
        assert_eq!(k("", "Pad", ["C:/x/Bank.E4B#S12"].into_iter()), "e4b");
        assert_eq!(k("", "Pad", ["C:/x/Font.sf2#S3"].into_iter()), "sf2");
        assert_eq!(k("", "SFZ", ["piano/c4.flac"].into_iter()), "sfz");
        assert_eq!(k("", "E4B", ["Bank_samples/a.wav"].into_iter()), "e4b");
        assert_eq!(k("", "Keys", ["a.wav"].into_iter()), "wav");
    }
}

#[cfg(test)]
mod drift_tests {
    use super::*;

    #[test]
    fn drift_is_off_at_zero() {
        let mut v = Voice::new(7);
        v.drift_note_on();
        assert_eq!(v.drift_ratios(0.0), (1.0, 1.0));
        assert_eq!(v.drift_cutoff_mul(0.0), 1.0);
    }

    #[test]
    fn drift_wanders_within_range_and_oscillators_differ() {
        let mut v = Voice::new(12345);
        v.drift_note_on();
        let max_cents = DRIFT_TUNE_CENTS + DRIFT_WANDER_CENTS;
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        let mut apart = 0.0f32;
        let dt = 32.0 / 48000.0;
        for _ in 0..(48000 * 10 / 32) {
            v.drift_advance(dt);
            let (a, b) = v.drift_ratios(1.0);
            let ca = 1200.0 * a.log2();
            let cb = 1200.0 * b.log2();
            assert!(ca.abs() <= max_cents + 0.01 && cb.abs() <= max_cents + 0.01);
            lo = lo.min(ca);
            hi = hi.max(ca);
            apart = apart.max((ca - cb).abs());
        }
        assert!(hi - lo > 2.0, "A should wander, range {}", hi - lo);
        assert!(apart > 1.0, "A and B should drift independently, {apart}");
        let m = v.drift_cutoff_mul(1.0);
        assert!(m > 2.0f32.powf(-DRIFT_CUTOFF_OCT) - 1e-4 && m < 2.0f32.powf(DRIFT_CUTOFF_OCT) + 1e-4);
    }
}

#[cfg(test)]
mod osc_b_pwm_tests {
    use super::*;

    #[test]
    fn square_at_half_width_matches_classic_square() {
        let inc = 220.0 / 48000.0;
        let mut ph = 0.0f32;
        for _ in 0..2000 {
            ph = (ph + inc).fract();
            let classic = ((if ph < 0.5 { 1.0 } else { -1.0 }) + poly_blep4(ph, inc)
                - poly_blep4((ph + 0.5).fract(), inc))
                * 0.8;
            assert!((basic_osc(SynthWaveform::Square, ph, inc, 0.5) - classic).abs() < 1e-4);
        }
    }

    #[test]
    fn narrow_pulse_has_no_dc_and_stays_bounded() {
        for &pw in &[0.1f32, 0.25, 0.75, 0.9] {
            let inc: f32 = 110.0 / 48000.0;
            let n = (1.0 / inc).round() as usize * 20;
            let (mut ph, mut sum, mut peak) = (0.0f32, 0.0f64, 0.0f32);
            for _ in 0..n {
                ph = (ph + inc).fract();
                let y = basic_osc(SynthWaveform::Square, ph, inc, pw);
                sum += y as f64;
                peak = peak.max(y.abs());
            }
            assert!((sum / n as f64).abs() < 0.01, "pw {pw} dc {}", sum / n as f64);
            assert!(peak < 1.8, "pw {pw} peak {peak}");
        }
    }

    #[test]
    fn old_presets_get_osc_b_defaults() {
        let json = r#"{"use_samples":false,"waveform":"Saw","sub_level":0.2,"noise_level":0.0,
            "detune_cents":10.0,"fm_amount":0.0,"fm_ratio":2.0}"#;
        let s: SynthConfig = serde_json::from_str(json).unwrap();
        assert!(s.osc_b_waveform.is_none());
        assert_eq!((s.osc_b_level, s.osc_b_semi, s.pulse_width, s.analog_drift), (1.0, 0.0, 0.5, 0.0));
        assert_eq!(s.stereo_width, 1.0);
        let (m, c) = osc_split(1.0);
        assert!((m - 0.9).abs() < 1e-6 && (c - 0.1).abs() < 1e-6, "width 1 = old 90 / 10 split");
        assert_eq!(osc_split(0.0), (0.5, 0.5));
    }

    #[test]
    fn osc_b_only_overrides_basic_waves() {
        assert!(is_basic_wave(SynthWaveform::Square));
        assert!(!is_basic_wave(SynthWaveform::FmBell));
        assert!(!is_basic_wave(SynthWaveform::Sub));
    }
}

#[cfg(test)]
mod blep4_tests {
    use super::*;
    const SR: f32 = 48000.0;

    /// Power at an integer frequency over exactly 1 s (no leakage), Goertzel.
    fn power_at(x: &[f32], hz: f32) -> f64 {
        let w = 2.0 * std::f64::consts::PI * hz as f64 / SR as f64;
        let c = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0f64, 0.0f64);
        for &v in x {
            let s0 = v as f64 + c * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        s1 * s1 + s2 * s2 - c * s1 * s2
    }

    fn saw(f: f32, four: bool) -> Vec<f32> {
        let inc = f / SR;
        let mut ph = 0.0f32;
        (0..SR as usize)
            .map(|_| {
                ph = (ph + inc).fract();
                let b = if four { poly_blep4(ph, inc) } else { poly_blep(ph, inc) };
                2.0 * ph - 1.0 - b
            })
            .collect()
    }

    #[test]
    fn residual_is_continuous_and_matches_edge_values() {
        // right at the wrap: +1 before, -1 after (half the jump of 2), as the 2-point version
        let dt = 0.01;
        assert!((poly_blep4(1.0 - 1e-7, dt) - 1.0).abs() < 1e-3);
        assert!((poly_blep4(1e-7, dt) + 1.0).abs() < 1e-3);
        // fades to 0 at 2 samples
        assert!(poly_blep4(2.0 * dt - 1e-6, dt).abs() < 1e-4);
        assert!(poly_blep4(1.0 - 2.0 * dt + 1e-6, dt).abs() < 1e-4);
    }

    #[test]
    fn far_less_aliasing_than_two_point() {
        let f = 2500.0; // harmonics 10..19 fold to 23000, 20500 ... 500 Hz (between harmonics)
        let aliases: Vec<f32> = (10..20).map(|k| SR - k as f32 * f).collect();
        let (a2, a4) = (saw(f, false), saw(f, true));
        let al2: f64 = aliases.iter().map(|&h| power_at(&a2, h)).sum();
        let al4: f64 = aliases.iter().map(|&h| power_at(&a4, h)).sum();
        assert!(al4 < al2 * 0.25, "alias power 2-pt {al2:e} 4-pt {al4:e}");
        // the fundamental stays (within 0.5 dB)
        let (f2, f4) = (power_at(&a2, f), power_at(&a4, f));
        assert!((10.0 * (f4 / f2).log10()).abs() < 0.5);
    }
}
