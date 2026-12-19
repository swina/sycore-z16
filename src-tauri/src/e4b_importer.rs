//! E-MU EOS `.e4b` bank importer.
//!
//! Deterministic parser: every field is read at a fixed, documented offset. No
//! heuristics, no guessing of endianness or header sizes.
//!
//! Layout references: lentferj/mpc2emu `docs/E4B_FORMAT.md`, cross-checked on
//! real banks. Markers in the comments:
//!   [V] verified on a real bank (From Best.e4b: 317 presets, 1490 samples)
//!   [D] taken from the documentation, not independently verified
//!   [I] inferred from the data, to be confirmed
//!
//! ```text
//! FORM <u32 BE size> E4B0
//!   TOC1  directory (ignored: its sizes are 2 bytes short of the real chunks [V])
//!   E4P1  one per preset
//!   E3S1  one per sample (header + PCM)
//!   E4Ma / EMSt  multimap / master setup (ignored)
//! chunk = tag[4] size[u32 BE] body[size] pad[size & 1]
//! ```

use crate::modulation_matrix::{EnvParams, LfoParams, LfoWave, ModDest, ModMatrixSlot, ModSource, MOD_SLOTS};
use crate::voice_engine::{
    build_auto_keyzones, parse_note_from_filename, ChannelProgram, KeyZone, SampleBuffer,
};
use crate::zplane_filter::FilterModel;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::sync::Arc;

// ==================== PUBLIC API ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct E4bPresetInfo {
    pub index: usize,
    pub preset_id: u16,
    pub name: String,
    pub zone_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct E4bBankSummary {
    pub bank_name: String,
    pub file_path: String,
    pub sample_count: usize,
    pub detected_chunks: String,
    /// Non-fatal problems found while parsing (skipped voices, invalid sample rates, ...).
    #[serde(default)]
    pub warnings: Vec<String>,
    pub presets: Vec<E4bPresetInfo>,
}

#[derive(Debug, Clone)]
pub struct ParsedE4bBank {
    pub summary: E4bBankSummary,
    pub programs: Vec<ChannelProgram>,
    /// Extracted PCM sample buffers keyed by E-MU sample index (1-based, as referenced by zones).
    pub samples_by_id: HashMap<u16, Arc<SampleBuffer>>,
}

// ==================== FORMAT CONSTANTS ====================

/// E3S1 body: 2-byte index + 92-byte header, PCM follows. Header offsets are relative to
/// the start of the 92-byte header, so body index = offset + 2. [V]
const SAMPLE_HEADER: usize = 94;
const SAMPLE_OFFSET_BASE: usize = 2;

const OPT_LOOP: u16 = 0x0001; // [V] loop enabled
const OPT_LEFT: u16 = 0x0020; // [V] left channel present
const OPT_RIGHT: u16 = 0x0040; // [V] right channel present (0x60 = stereo)

const PRESET_HEADER: usize = 82; // [V]
const VOICE_FIXED: usize = 284; // [V]
const ZONE_SIZE: usize = 22; // [V]
const NUM_CORDS: usize = 20; // [D]

// Voice parameter offsets (relative to voice start).
const V_TRAILER: usize = 2; // [V] u16 BE = 284 + n_zones * 22, also the voice length
const V_KEY_LO: usize = 14; // [I] same layout as zone bytes 2..5 (lo, lo-fade, hi-fade, hi)
const V_KEY_HI: usize = 17; // [D]
const V_VEL_LO: usize = 18; // [D]
const V_VEL_HI: usize = 21; // [D]
const V_COARSE: usize = 34; // [D] signed semitones
const V_FINE: usize = 36; // [D] signed cents
const V_VOLUME: usize = 54; // [D] signed dB (-96 = silent)
const V_PAN: usize = 55; // [D] signed -64..+63
const V_FILTER_TYPE: usize = 58; // [D]
const V_CUTOFF: usize = 60; // [D] 0..255
const V_Q: usize = 61; // [D] 0..127
const V_AMP_ENV: usize = 110; // [D] 6 x (rate, level)
const V_FILT_ENV: usize = 124; // [D]
const V_AUX_ENV: usize = 138; // [D] different stage order, see `aux_env_stages`
const V_LFO1: usize = 152; // [D] rate, shape, delay, variation, sync
const V_LFO2: usize = 160; // [D]
const V_CORDS: usize = 190; // [D] 20 x (source, dest, amount i8, flag)

// Zone offsets (relative to zone start).
const Z_KEY_LO: usize = 2; // [V]
const Z_KEY_HI: usize = 5; // [V]
const Z_VEL_LO: usize = 6; // [V]
const Z_VEL_HI: usize = 9; // [V]
const Z_SAMPLE: usize = 10; // [V] u16 BE, 1-based sample index
const Z_FINE: usize = 12; // [D] i16 BE, 1/64 semitone
const Z_ROOT: usize = 14; // [V]
const Z_VOLUME: usize = 15; // [D] signed dB
const Z_PAN: usize = 16; // [D] signed -64..+63

// ==================== INTERNAL MODEL ====================

struct E4Sample {
    id: u16,
    loop_enabled: bool,
    loop_start: usize,
    /// Exclusive (the engine wraps when the play position reaches it).
    loop_end: usize,
    buffer: Arc<SampleBuffer>,
}

struct E4Zone {
    key_lo: u8,
    key_hi: u8,
    vel_lo: u8,
    vel_hi: u8,
    sample_id: u16,
    fine_64th: i16,
    root_key: u8,
    volume_db: i8,
    pan: i8,
}

struct E4Voice {
    key_lo: u8,
    key_hi: u8,
    vel_lo: u8,
    vel_hi: u8,
    coarse: i8,
    fine_cents: i8,
    volume_db: i8,
    pan: i8,
    filter_type: u8,
    cutoff: u8,
    q: u8,
    amp_env: [u8; 12],
    filt_env: [u8; 12],
    aux_env: [u8; 12],
    lfo1: [u8; 5],
    lfo2: [u8; 5],
    cords: [(u8, u8, i8); NUM_CORDS],
    zones: Vec<E4Zone>,
}

struct E4Preset {
    id: u16,
    name: String,
    voices: Vec<E4Voice>,
}

// ==================== ENTRY POINT ====================

pub fn parse_e4b_bank(path: &Path) -> Result<ParsedE4bBank, String> {
    let bytes =
        fs::read(path).map_err(|e| format!("Failed to read E4B file '{}': {}", path.display(), e))?;
    if bytes.len() < 12 || &bytes[0..4] != b"FORM" || !bytes[8..12].starts_with(b"E4B") {
        return Err(format!(
            "'{}' is not an E-MU E4B bank (expected FORM/E4B0 header)",
            path.display()
        ));
    }

    let bank_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("E4B Bank")
        .to_string();
    let source_tag = path.to_string_lossy().to_string();

    let mut warnings: Vec<String> = Vec::new();
    let mut chunk_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut samples: HashMap<u16, E4Sample> = HashMap::new();
    let mut sample_order: Vec<u16> = Vec::new();
    let mut presets: Vec<E4Preset> = Vec::new();

    // Walk chunks sequentially using each chunk's own header (BE sizes).
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let tag = &bytes[pos..pos + 4];
        let size = be_u32(&bytes, pos + 4) as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(size);
        if body_end > bytes.len() {
            warnings.push(format!(
                "Chunk '{}' at offset {} is truncated ({} of {} bytes)",
                tag_label(tag),
                pos,
                bytes.len() - body_start,
                size
            ));
            break;
        }
        let body = &bytes[body_start..body_end];
        *chunk_counts.entry(tag_label(tag)).or_insert(0) += 1;

        match tag {
            b"E3S1" => match parse_sample(body, &source_tag) {
                Ok(s) => {
                    if s.buffer.sample_rate as u32 != read_rate(body) {
                        warnings.push(format!(
                            "Sample {} '{}': invalid sample rate {}, using {} Hz",
                            s.id,
                            s.buffer.name,
                            read_rate(body),
                            s.buffer.sample_rate
                        ));
                    }
                    if samples.insert(s.id, s).is_none() {
                        sample_order.push(be_u16(body, 0));
                    }
                }
                Err(e) => warnings.push(e),
            },
            b"E4P1" => presets.push(parse_preset(body, &mut warnings)),
            _ => {}
        }
        pos = body_end + (size & 1);
    }

    if samples.is_empty() && presets.is_empty() {
        return Err(format!(
            "No E3S1 samples or E4P1 presets found in '{}'",
            path.display()
        ));
    }

    // Build playable programs.
    let mut programs: Vec<ChannelProgram> = Vec::new();
    let mut preset_infos: Vec<E4bPresetInfo> = Vec::new();

    if presets.is_empty() {
        // Sample-only bank: lay the samples out by the note in their name.
        let ordered: Vec<&E4Sample> = sample_order.iter().filter_map(|id| samples.get(id)).collect();
        let pairs: Vec<(u8, Arc<SampleBuffer>)> = ordered
            .iter()
            .map(|s| {
                (
                    parse_note_from_filename(&s.buffer.name).unwrap_or(60),
                    Arc::clone(&s.buffer),
                )
            })
            .collect();
        let mut zones = build_auto_keyzones(&pairs);
        // build_auto_keyzones may reorder; match loops by sample source path.
        for z in zones.iter_mut() {
            if let Some(s) = ordered.iter().find(|s| s.buffer.source_path == z.sample_path) {
                apply_loop(z, s);
            }
        }
        let mut prog = ChannelProgram::default();
        prog.name = bank_name.clone();
        prog.category = "E4B".to_string();
        prog.source = "e4b".to_string();
        prog.synth.use_samples = !zones.is_empty();
        prog.zones = zones;
        preset_infos.push(E4bPresetInfo {
            index: 0,
            preset_id: 0,
            name: prog.name.clone(),
            zone_count: prog.zones.len(),
        });
        programs.push(prog);
    } else {
        for preset in &presets {
            let prog = build_program(preset, &samples, &mut warnings);
            preset_infos.push(E4bPresetInfo {
                index: programs.len(),
                preset_id: preset.id,
                name: prog.name.clone(),
                zone_count: prog.zones.len(),
            });
            programs.push(prog);
        }
    }

    let chunk_parts: Vec<String> = chunk_counts
        .iter()
        .map(|(k, v)| format!("{}:{}", k, v))
        .collect();
    let detected_chunks = format!(
        "FORM/{} | {}",
        String::from_utf8_lossy(&bytes[8..12]),
        chunk_parts.join(", ")
    );

    let samples_by_id: HashMap<u16, Arc<SampleBuffer>> = samples
        .iter()
        .map(|(&id, s)| (id, Arc::clone(&s.buffer)))
        .collect();

    Ok(ParsedE4bBank {
        summary: E4bBankSummary {
            bank_name,
            file_path: source_tag,
            sample_count: samples.len(),
            detected_chunks,
            warnings,
            presets: preset_infos,
        },
        programs,
        samples_by_id,
    })
}

// ==================== SAMPLES (E3S1) ====================

fn read_rate(body: &[u8]) -> u32 {
    if body.len() >= 58 {
        le_u32(body, 54)
    } else {
        0
    }
}

fn parse_sample(body: &[u8], source_tag: &str) -> Result<E4Sample, String> {
    if body.len() < SAMPLE_HEADER + 2 {
        return Err(format!("E3S1 chunk too short ({} bytes)", body.len()));
    }
    let id = be_u16(body, 0);
    let name = ascii_field(body, 2, 16);
    let name = if name.is_empty() {
        format!("Sample {:04}", id)
    } else {
        name
    };

    // Channel ranges: byte offsets of the first and the last 16-bit word. [V]
    let start_l = le_u32(body, 22) as usize;
    let start_r = le_u32(body, 26) as usize;
    let end_l = le_u32(body, 30) as usize;
    let end_r = le_u32(body, 34) as usize;
    let loop_start_l = le_u32(body, 38) as usize;
    let loop_end_l = le_u32(body, 46) as usize;
    let rate = le_u32(body, 54);
    let pitch_64th = le_i16(body, 58);
    let options = le_u16(body, 60);

    let has_right = options & OPT_RIGHT != 0;
    let has_left = options & OPT_LEFT != 0 || !has_right;

    let read_channel = |start: usize, end: usize| -> Result<Vec<f32>, String> {
        let a = start + SAMPLE_OFFSET_BASE;
        let b = end + SAMPLE_OFFSET_BASE + 2;
        if end < start || a < SAMPLE_HEADER || b > body.len() {
            return Err(format!(
                "Sample {} '{}': channel range {}..{} outside chunk ({} bytes)",
                id,
                name,
                start,
                end,
                body.len()
            ));
        }
        Ok(body[a..b]
            .chunks_exact(2)
            .map(|w| i16::from_le_bytes([w[0], w[1]]) as f32 / 32768.0)
            .collect())
    };

    let (left, right) = match (has_left, has_right) {
        (true, true) => (read_channel(start_l, end_l)?, read_channel(start_r, end_r)?),
        (false, true) => (read_channel(start_r, end_r)?, Vec::new()),
        _ => (read_channel(start_l, end_l)?, Vec::new()),
    };
    let right = if !right.is_empty() && right.len() != left.len() {
        Vec::new() // malformed stereo pair: keep the left channel only
    } else {
        right
    };

    // Sample rate: the stored rate is what Emulator X plays and exports. When it is out of
    // range (seen: 2001 Hz), derive it from the pitch offset (1/64 semitone vs 44.1 kHz). [I]
    let sample_rate = if (4000..=192_000).contains(&rate) {
        rate as f32
    } else {
        44100.0 * 2f32.powf(pitch_64th as f32 / 768.0)
    };

    // Loop: offsets relative to the channel start, end is the last sample played. [V]
    let frames = left.len();
    let base = if has_left || !has_right { start_l } else { start_r };
    let mut loop_enabled = options & OPT_LOOP != 0;
    let mut loop_start = 0usize;
    let mut loop_end = frames;
    if loop_enabled {
        if loop_start_l >= base && loop_end_l >= loop_start_l {
            loop_start = (loop_start_l - base) / 2;
            loop_end = ((loop_end_l - base) / 2 + 1).min(frames);
        }
        if loop_end <= loop_start + 1 {
            loop_enabled = false;
            loop_start = 0;
            loop_end = frames;
        }
    }

    let buffer = Arc::new(SampleBuffer::from_pcm(
        name,
        format!("{}#S{}", source_tag, id),
        sample_rate,
        left,
        right,
    ));

    Ok(E4Sample {
        id,
        loop_enabled,
        loop_start,
        loop_end,
        buffer,
    })
}

// ==================== PRESETS (E4P1) ====================

fn parse_preset(body: &[u8], warnings: &mut Vec<String>) -> E4Preset {
    let id = if body.len() >= 2 { be_u16(body, 0) } else { 0 };
    let name = ascii_field(body, 2, 16);
    let name = if name.is_empty() {
        format!("Preset {:03}", id)
    } else {
        name
    };
    let mut voices = Vec::new();
    if body.len() < PRESET_HEADER {
        warnings.push(format!("Preset {} '{}': header truncated", id, name));
        return E4Preset { id, name, voices };
    }

    let num_voices = be_u16(body, 20) as usize;
    let mut vpos = PRESET_HEADER;
    for vi in 0..num_voices {
        if vpos + VOICE_FIXED > body.len() {
            warnings.push(format!(
                "Preset {} '{}': voice {} truncated, {} of {} voices read",
                id, name, vi, vi, num_voices
            ));
            break;
        }
        let trailer = be_u16(body, vpos + V_TRAILER) as usize;
        if trailer < VOICE_FIXED
            || (trailer - VOICE_FIXED) % ZONE_SIZE != 0
            || vpos + trailer > body.len()
        {
            warnings.push(format!(
                "Preset {} '{}': voice {} has invalid length {}, {} of {} voices read",
                id, name, vi, trailer, vi, num_voices
            ));
            break;
        }
        voices.push(parse_voice(&body[vpos..vpos + trailer]));
        vpos += trailer;
    }

    E4Preset { id, name, voices }
}

fn parse_voice(v: &[u8]) -> E4Voice {
    let n_zones = (v.len() - VOICE_FIXED) / ZONE_SIZE;
    let zones = (0..n_zones)
        .map(|k| {
            let z = &v[VOICE_FIXED + k * ZONE_SIZE..VOICE_FIXED + (k + 1) * ZONE_SIZE];
            E4Zone {
                key_lo: z[Z_KEY_LO].min(127),
                key_hi: z[Z_KEY_HI].min(127),
                vel_lo: z[Z_VEL_LO].min(127),
                vel_hi: z[Z_VEL_HI].min(127),
                sample_id: be_u16(z, Z_SAMPLE),
                fine_64th: be_i16(z, Z_FINE),
                root_key: z[Z_ROOT].min(127),
                volume_db: z[Z_VOLUME] as i8,
                pan: z[Z_PAN] as i8,
            }
        })
        .collect();

    let mut cords = [(0u8, 0u8, 0i8); NUM_CORDS];
    for (k, c) in cords.iter_mut().enumerate() {
        let o = V_CORDS + k * 4;
        *c = (v[o], v[o + 1], v[o + 2] as i8);
    }

    E4Voice {
        key_lo: v[V_KEY_LO].min(127),
        key_hi: v[V_KEY_HI].min(127),
        vel_lo: v[V_VEL_LO].min(127),
        vel_hi: v[V_VEL_HI].min(127),
        coarse: v[V_COARSE] as i8,
        fine_cents: v[V_FINE] as i8,
        volume_db: v[V_VOLUME] as i8,
        pan: v[V_PAN] as i8,
        filter_type: v[V_FILTER_TYPE],
        cutoff: v[V_CUTOFF],
        q: v[V_Q],
        amp_env: v[V_AMP_ENV..V_AMP_ENV + 12].try_into().unwrap(),
        filt_env: v[V_FILT_ENV..V_FILT_ENV + 12].try_into().unwrap(),
        aux_env: v[V_AUX_ENV..V_AUX_ENV + 12].try_into().unwrap(),
        lfo1: v[V_LFO1..V_LFO1 + 5].try_into().unwrap(),
        lfo2: v[V_LFO2..V_LFO2 + 5].try_into().unwrap(),
        cords,
        zones,
    }
}

// ==================== E4B -> ENGINE PROGRAM ====================

/// The engine has one set of envelopes / filter / LFOs / cords per program, while an EOS
/// preset has one per voice. Zones of all voices are kept; the synthesis parameters come
/// from the first voice that has zones.
fn build_program(
    preset: &E4Preset,
    samples: &HashMap<u16, E4Sample>,
    warnings: &mut Vec<String>,
) -> ChannelProgram {
    let mut prog = ChannelProgram::default();
    prog.name = preset.name.clone();
    prog.category = "E4B".to_string();
    prog.source = "e4b".to_string();

    let mut zones: Vec<KeyZone> = Vec::new();
    let mut missing = 0usize;
    for voice in &preset.voices {
        for z in &voice.zones {
            // Effective range = zone range intersected with the voice window.
            // Single-zone voices store a 0..127 placeholder in the zone. [V]
            let key_lo = z.key_lo.max(voice.key_lo);
            let key_hi = z.key_hi.min(voice.key_hi);
            let vel_lo = z.vel_lo.max(voice.vel_lo);
            let vel_hi = z.vel_hi.min(voice.vel_hi);
            // Sample index 0 = no sample (silent voice). [V]
            if key_lo > key_hi || vel_lo > vel_hi || z.sample_id == 0 {
                continue;
            }
            let Some(s) = samples.get(&z.sample_id) else {
                missing += 1;
                continue;
            };

            let mut kz = KeyZone::from_sample(
                zones.len() as u32 + 1,
                Arc::clone(&s.buffer),
                key_lo,
                key_hi,
                z.root_key,
            );
            kz.low_vel = vel_lo;
            kz.high_vel = vel_hi;

            // Tuning: voice coarse + voice fine + zone fine (1/64 semitone).
            let total_cents = voice.coarse as i32 * 100
                + voice.fine_cents as i32
                + (z.fine_64th as f32 * 100.0 / 64.0).round() as i32;
            let semis = ((total_cents as f32) / 100.0).round() as i32;
            kz.tune_semitones = semis.clamp(-127, 127) as i8;
            kz.fine_cents = (total_cents - semis * 100).clamp(-100, 100) as i8;

            let db = voice.volume_db as i32 + z.volume_db as i32;
            kz.volume = if db <= -96 { 0.0 } else { 10f32.powf(db as f32 / 20.0) };
            kz.pan = ((voice.pan as i32 + z.pan as i32) as f32 / 64.0).clamp(-1.0, 1.0);

            apply_loop(&mut kz, s);
            zones.push(kz);
        }
    }
    if missing > 0 {
        warnings.push(format!(
            "Preset {} '{}': {} zone(s) reference samples not in this bank",
            preset.id, preset.name, missing
        ));
    }

    if let Some(v) = preset.voices.iter().find(|v| !v.zones.is_empty()) {
        prog.env1 = env_from_stages(amp_or_filter_env_stages(&v.amp_env));
        prog.env2 = env_from_stages(amp_or_filter_env_stages(&v.filt_env));
        prog.env3 = env_from_stages(aux_env_stages(&v.aux_env));

        let model = filter_model(v.filter_type);
        prog.filter.enabled = true;
        prog.filter.frame_a = model;
        prog.filter.frame_b = model;
        prog.filter.morph = -1.0;
        prog.filter.cutoff_hz = cutoff_hz(v.cutoff);
        prog.filter.resonance = (v.q as f32 / 127.0).clamp(0.0, 1.0);
        prog.filter.drive = 0.0;

        prog.lfo1 = lfo_from(&v.lfo1);
        prog.lfo2 = lfo_from(&v.lfo2);

        let mut matrix = [ModMatrixSlot::default(); MOD_SLOTS];
        // Slot index = cord index, so cord-to-cord destinations keep pointing at the right
        // slot. All 20 EOS cords fit the engine's 24 slots.
        for (k, &(src, dst, amount)) in v.cords.iter().enumerate().take(MOD_SLOTS) {
            if amount == 0 {
                continue;
            }
            if let (Some(source), Some(dest)) = (mod_source(src), mod_dest(dst)) {
                matrix[k] = ModMatrixSlot {
                    source,
                    amount: amount as f32 / 127.0,
                    dest,
                };
            }
        }
        prog.mod_matrix = matrix;
    }

    prog.synth.use_samples = !zones.is_empty();
    prog.zones = zones;
    prog
}

fn apply_loop(kz: &mut KeyZone, s: &E4Sample) {
    kz.loop_enabled = s.loop_enabled;
    kz.loop_start = s.loop_start;
    kz.loop_end = s.loop_end;
    kz.loop_crossfade = 0; // EOS loops are hard loops
}

// ==================== PARAMETER CONVERSIONS ====================

/// (rate, level) for Atk1, Atk2, Dcy1, Dcy2, Rls1, Rls2.
type EnvStages = [(u8, i8); 6];

fn amp_or_filter_env_stages(b: &[u8; 12]) -> EnvStages {
    std::array::from_fn(|i| (b[i * 2], b[i * 2 + 1] as i8))
}

/// The aux envelope is stored as Atk1, Dcy1, Rls1, Atk2, Dcy2, Rls2. [D]
fn aux_env_stages(b: &[u8; 12]) -> EnvStages {
    let p = |i: usize| (b[i * 2], b[i * 2 + 1] as i8);
    [p(0), p(3), p(1), p(4), p(2), p(5)]
}

/// Envelope rate byte -> seconds. Fit from hardware measurements. [D]
fn env_rate_ms(rate: u8) -> f32 {
    if rate == 0 {
        0.0
    } else {
        0.0310 * (0.0581 * rate as f32).exp() * 1000.0
    }
}

/// EOS 6-stage envelope -> engine DADSR (approximation):
/// attack = Atk1 + Atk2, decay = Dcy1 + Dcy2, sustain = Dcy2 level, release = Rls1 + Rls2.
fn env_from_stages(s: EnvStages) -> EnvParams {
    EnvParams {
        delay_ms: 0.0,
        attack_ms: env_rate_ms(s[0].0) + env_rate_ms(s[1].0),
        hold_ms: 0.0,
        decay_ms: env_rate_ms(s[2].0) + env_rate_ms(s[3].0),
        sustain: (s[3].1 as f32 / 127.0).clamp(0.0, 1.0),
        release_ms: env_rate_ms(s[4].0) + env_rate_ms(s[5].0),
    }
}

/// Filter type byte -> closest engine model. Unknown values display as 2-pole LP on EOS. [D]
fn filter_model(t: u8) -> FilterModel {
    match t {
        0x00 | 0x02 => FilterModel::Lp24Resonant, // 4-pole / 6-pole LP
        0x01 => FilterModel::Lp12Classic,         // 2-pole LP
        0x08 | 0x09 => FilterModel::Hp24Resonant,
        0x10..=0x12 => FilterModel::Bp12Vocal,
        0x20..=0x22 | 0x68 => FilterModel::PeakTilt, // swept EQ, peak/shelf
        0x40..=0x42 => FilterModel::PhaserNotch,
        0x48 => FilterModel::CombMetallic, // flanger
        0x50 | 0x51 | 0x60..=0x62 => FilterModel::FormantAh, // vocal, morph
        _ => FilterModel::Lp12Classic,
    }
}

/// Cutoff byte 0..255 -> Hz, exponential between the measured endpoints 133 Hz and
/// 24163 Hz. The real curve is a measured table; this is an approximation. [D]
fn cutoff_hz(b: u8) -> f32 {
    (133.0 * (24163.0f32 / 133.0).powf(b as f32 / 255.0)).clamp(20.0, 20000.0)
}

/// LFO block: rate, shape (signed), delay, variation, sync. [D]
fn lfo_from(b: &[u8; 5]) -> LfoParams {
    let r = b[0] as f32;
    let rate_hz = (-3.006e-4 * r * r + 0.08082 * r - 2.5257).exp();
    let wave = match b[1] as i8 {
        -1 => LfoWave::SampleHold,
        0 => LfoWave::Triangle,
        2 => LfoWave::Saw,
        3..=7 => LfoWave::Square, // square and pulse variants
        _ => LfoWave::Sine,
    };
    LfoParams {
        wave,
        rate_hz,
        delay_ms: b[2] as f32 / 127.0 * 20_000.0,
        key_sync: b[4] == 0,
        ..LfoParams::default()
    }
}

/// Cord source ID -> engine source. Only IDs with a known meaning are mapped. [D]/[I]
fn mod_source(id: u8) -> Option<ModSource> {
    Some(match id {
        0x08 | 0x09 => ModSource::KeyTrack,
        0x0A | 0x0B | 0x0C => ModSource::Velocity, // Vel+ / Vel~ / Vel<
        0x11 => ModSource::ModWheel,
        0x12 => ModSource::Aftertouch,
        0x14 => ModSource::MidiA,
        0x15 => ModSource::MidiB,
        0x20 => ModSource::MidiC,
        0x21 => ModSource::MidiD,
        0x22 => ModSource::MidiE,
        0x23 => ModSource::MidiF,
        0x24 => ModSource::MidiG,
        0x25 => ModSource::MidiH,
        0x50 | 0x51 => ModSource::Env2, // filter envelope (0x51 [I], by analogy with LFO ~/+)
        0x60 | 0x61 => ModSource::Lfo1,
        0x68 | 0x69 => ModSource::Lfo2,
        _ => return None,
    })
}

/// Cord destination ID -> engine destination. 0xA8 + n = amount of cord n. [D]
fn mod_dest(id: u8) -> Option<ModDest> {
    const COORDS: [ModDest; 16] = [
        ModDest::Coord01,
        ModDest::Coord02,
        ModDest::Coord03,
        ModDest::Coord04,
        ModDest::Coord05,
        ModDest::Coord06,
        ModDest::Coord07,
        ModDest::Coord08,
        ModDest::Coord09,
        ModDest::Coord10,
        ModDest::Coord11,
        ModDest::Coord12,
        ModDest::Coord13,
        ModDest::Coord14,
        ModDest::Coord15,
        ModDest::Coord16,
    ];
    Some(match id {
        0x30 => ModDest::Pitch,
        0x38 => ModDest::FilterCutoff,
        0x39 => ModDest::FilterResonance,
        0x40 => ModDest::AmpLevel,
        0x41 => ModDest::Pan,
        0x60 => ModDest::Lfo1Rate,
        0x68 => ModDest::Lfo2Rate,
        0xA8..=0xB7 => COORDS[(id - 0xA8) as usize],
        _ => return None,
    })
}

// ==================== BINARY HELPERS ====================

fn be_u16(b: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([b[o], b[o + 1]])
}

fn be_i16(b: &[u8], o: usize) -> i16 {
    i16::from_be_bytes([b[o], b[o + 1]])
}

fn be_u32(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn le_u16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn le_i16(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([b[o], b[o + 1]])
}

fn le_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn tag_label(tag: &[u8]) -> String {
    tag.iter()
        .map(|&b| if (0x20..=0x7E).contains(&b) { b as char } else { '.' })
        .collect()
}

/// Fixed-width name field: stops at NUL, drops non-printable bytes, trims space padding.
fn ascii_field(b: &[u8], start: usize, len: usize) -> String {
    let end = (start + len).min(b.len());
    if start >= end {
        return String::new();
    }
    b[start..end]
        .iter()
        .take_while(|&&c| c != 0)
        .filter(|&&c| (0x20..=0x7E).contains(&c))
        .map(|&c| c as char)
        .collect::<String>()
        .trim()
        .to_string()
}

// ==================== TESTS ====================

#[cfg(test)]
mod tests {
    use super::*;

    /// Run with: E4B_TEST_FILE="path/to/bank.e4b" cargo test e4b_real_bank -- --nocapture
    #[test]
    fn e4b_real_bank() {
        let Ok(p) = std::env::var("E4B_TEST_FILE") else {
            eprintln!("E4B_TEST_FILE not set, skipping");
            return;
        };
        let bank = parse_e4b_bank(Path::new(&p)).expect("parse");
        let s = &bank.summary;
        let stereo = bank.samples_by_id.values().filter(|b| !b.right.is_empty()).count();
        let zones: usize = bank.programs.iter().map(|p| p.zones.len()).sum();
        let looped: usize = bank
            .programs
            .iter()
            .flat_map(|p| p.zones.iter())
            .filter(|z| z.loop_enabled)
            .count();
        println!("chunks: {}", s.detected_chunks);
        println!(
            "samples {} (stereo {}), presets {}, zones {} (looped {})",
            s.sample_count,
            stereo,
            s.presets.len(),
            zones,
            looped
        );
        for w in &s.warnings {
            println!("warning: {}", w);
        }
        // Dump for external cross-checking.
        if let Ok(out) = std::env::var("E4B_TEST_DUMP") {
            let mut lines = Vec::new();
            let mut ids: Vec<_> = bank.samples_by_id.keys().copied().collect();
            ids.sort();
            for id in ids {
                let b = &bank.samples_by_id[&id];
                let sum: f64 = b.left.iter().map(|&x| (x * 32768.0) as f64).sum();
                lines.push(format!(
                    "S\t{}\t{}\t{}\t{}\t{}\t{}",
                    id,
                    b.name,
                    b.sample_rate,
                    b.left.len(),
                    b.right.len(),
                    sum
                ));
            }
            for (pi, prog) in bank.programs.iter().enumerate() {
                for z in &prog.zones {
                    lines.push(format!(
                        "Z\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.4}\t{:.3}",
                        pi,
                        z.sample_path.rsplit_once("#S").map(|x| x.1).unwrap_or(""),
                        z.low_key,
                        z.high_key,
                        z.low_vel,
                        z.high_vel,
                        z.root_key,
                        z.tune_semitones,
                        z.fine_cents,
                        z.loop_enabled as u8,
                        z.loop_start,
                        z.loop_end,
                        z.volume,
                        z.pan
                    ));
                }
            }
            std::fs::write(out, lines.join("\n")).unwrap();
        }
        assert!(s.sample_count > 0);
    }
}
