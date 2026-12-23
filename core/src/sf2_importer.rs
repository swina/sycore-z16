//! SoundFont 2 (.sf2) importer.
//!
//! Parses the RIFF `sfbk` file (INFO, sdta/smpl, pdta hydra) and turns every preset into a
//! `ChannelProgram`: one key zone per instrument zone (key / velocity ranges, root key,
//! tuning, attenuation, pan, sample offsets and loops), linked stereo samples merged into
//! one stereo buffer. The SF2 articulation (volume / modulation envelopes, filter, the two
//! LFOs, their routings and the SF2 default modulators) is translated into the engine's
//! envelopes, Z-Plane filter, LFOs and Modulation Matrix, taken from the zone that plays
//! middle C: the engine has one articulation per program, SF2 one per zone.
//! Output is a `ParsedE4bBank`, so the E4B bank browser, load-to-channel and merge-to-bank
//! (with sample extraction) work unchanged. Samples are referenced as `<file>#S<id>`.

use crate::e4b_importer::{E4bBankSummary, E4bPresetInfo, ParsedE4bBank};
use crate::modulation_matrix::{
    EnvParams, LfoParams, LfoWave, ModDest, ModMatrixSlot, ModSource, MOD_SLOTS,
};
use crate::voice_engine::{ChannelProgram, KeyZone, SampleBuffer};
use crate::zplane_filter::FilterModel;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

// ---------- generator operators (SF2.04 §8.1.2) ----------
const G_START_OFS: usize = 0;
const G_END_OFS: usize = 1;
const G_LOOP_START_OFS: usize = 2;
const G_LOOP_END_OFS: usize = 3;
const G_START_COARSE: usize = 4;
const G_MOD_LFO_TO_PITCH: usize = 5;
const G_VIB_LFO_TO_PITCH: usize = 6;
const G_MOD_ENV_TO_PITCH: usize = 7;
const G_FILTER_FC: usize = 8;
const G_FILTER_Q: usize = 9;
const G_MOD_LFO_TO_FC: usize = 10;
const G_MOD_ENV_TO_FC: usize = 11;
const G_END_COARSE: usize = 12;
const G_MOD_LFO_TO_VOL: usize = 13;
const G_CHORUS: usize = 15;
const G_REVERB: usize = 16;
const G_PAN: usize = 17;
const G_DELAY_MOD_LFO: usize = 21;
const G_FREQ_MOD_LFO: usize = 22;
const G_DELAY_VIB_LFO: usize = 23;
const G_FREQ_VIB_LFO: usize = 24;
const G_DELAY_MOD_ENV: usize = 25;
const G_ATTACK_MOD_ENV: usize = 26;
const G_HOLD_MOD_ENV: usize = 27;
const G_DECAY_MOD_ENV: usize = 28;
const G_SUSTAIN_MOD_ENV: usize = 29;
const G_RELEASE_MOD_ENV: usize = 30;
const G_DELAY_VOL_ENV: usize = 33;
const G_ATTACK_VOL_ENV: usize = 34;
const G_HOLD_VOL_ENV: usize = 35;
const G_DECAY_VOL_ENV: usize = 36;
const G_SUSTAIN_VOL_ENV: usize = 37;
const G_RELEASE_VOL_ENV: usize = 38;
const G_INSTRUMENT: usize = 41;
const G_KEY_RANGE: usize = 43;
const G_VEL_RANGE: usize = 44;
const G_LOOP_START_COARSE: usize = 45;
const G_ATTENUATION: usize = 48;
const G_LOOP_END_COARSE: usize = 50;
const G_COARSE_TUNE: usize = 51;
const G_FINE_TUNE: usize = 52;
const G_SAMPLE_ID: usize = 53;
const G_SAMPLE_MODES: usize = 54;
const G_SCALE_TUNING: usize = 56;
const G_ROOT_KEY: usize = 58;
const NUM_GENS: usize = 61;

/// Generators that only exist at instrument level (never added from the preset level).
fn instrument_only(g: usize) -> bool {
    matches!(
        g,
        G_START_OFS | G_END_OFS | G_LOOP_START_OFS | G_LOOP_END_OFS | G_START_COARSE
            | G_END_COARSE | G_LOOP_START_COARSE | G_LOOP_END_COARSE | G_SAMPLE_ID
            | G_SAMPLE_MODES | 57 | G_ROOT_KEY | 46 | 47
    )
}

fn default_gens() -> [i32; NUM_GENS] {
    let mut g = [0i32; NUM_GENS];
    g[G_FILTER_FC] = 13500;
    for i in [
        G_DELAY_MOD_LFO, G_DELAY_VIB_LFO, G_DELAY_MOD_ENV, G_ATTACK_MOD_ENV, G_HOLD_MOD_ENV,
        G_DECAY_MOD_ENV, G_RELEASE_MOD_ENV, G_DELAY_VOL_ENV, G_ATTACK_VOL_ENV, G_HOLD_VOL_ENV,
        G_DECAY_VOL_ENV, G_RELEASE_VOL_ENV,
    ] {
        g[i] = -12000;
    }
    g[G_KEY_RANGE] = 0x7F00; // lo 0, hi 127 (lo in the low byte)
    g[G_VEL_RANGE] = 0x7F00;
    g[G_SCALE_TUNING] = 100;
    g[G_ROOT_KEY] = -1;
    g[46] = -1;
    g[47] = -1;
    g
}

// ---------- raw hydra records ----------
struct Phdr {
    name: String,
    preset: u16,
    bank: u16,
    bag: usize,
}
struct Inst {
    #[allow(dead_code)]
    name: String,
    bag: usize,
}
#[derive(Clone, Copy)]
struct Bag {
    gen: usize,
    modu: usize,
}
#[derive(Clone, Copy)]
struct Gen {
    oper: u16,
    amount: u16,
}
#[derive(Clone, Copy)]
struct Modulator {
    src: u16,
    dest: u16,
    amount: i16,
    amt_src: u16,
}
struct Shdr {
    name: String,
    start: usize,
    end: usize,
    loop_start: usize,
    loop_end: usize,
    rate: u32,
    pitch: u8,
    correction: i8,
    link: u16,
    kind: u16,
}

/// One zone with its generators already layered (instrument absolute + preset relative).
#[derive(Clone)]
struct ResolvedZone {
    gens: [i32; NUM_GENS],
    key_lo: u8,
    key_hi: u8,
    vel_lo: u8,
    vel_hi: u8,
    sample: usize,
}

pub fn parse_sf2_bank(path: &Path) -> Result<ParsedE4bBank, String> {
    let bytes = fs::read(path).map_err(|e| format!("Failed to read SF2 '{}': {}", path.display(), e))?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"sfbk" {
        return Err(format!("'{}' is not a SoundFont 2 file (RIFF sfbk)", path.display()));
    }
    let source_tag = path.to_string_lossy().to_string();
    let mut warnings: Vec<String> = Vec::new();

    let mut bank_name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("SF2").to_string();
    let mut smpl: &[u8] = &[];
    let mut hydra: HashMap<[u8; 4], &[u8]> = HashMap::new();

    // top-level LIST chunks
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = le_u32(&bytes, pos + 4) as usize;
        let body = pos + 8;
        let end = (body + size).min(bytes.len());
        if id == b"LIST" && end >= body + 4 {
            let list_type = &bytes[body..body + 4];
            let mut p = body + 4;
            while p + 8 <= end {
                let cid: [u8; 4] = bytes[p..p + 4].try_into().unwrap();
                let csz = le_u32(&bytes, p + 4) as usize;
                let cb = p + 8;
                let ce = (cb + csz).min(end);
                match (list_type, &cid) {
                    (b"INFO", b"INAM") => {
                        let n = ascii(&bytes[cb..ce]);
                        if !n.is_empty() {
                            bank_name = n;
                        }
                    }
                    (b"sdta", b"smpl") => smpl = &bytes[cb..ce],
                    (b"pdta", _) => {
                        hydra.insert(cid, &bytes[cb..ce]);
                    }
                    _ => {}
                }
                p = cb + csz + (csz & 1);
            }
        }
        pos = body + size + (size & 1);
    }
    if smpl.is_empty() {
        return Err("SF2 has no sample data (sdta/smpl)".to_string());
    }
    let need = |k: &[u8; 4]| hydra.get(k).copied().ok_or_else(|| format!("SF2 is missing the '{}' chunk", String::from_utf8_lossy(k)));

    let phdrs: Vec<Phdr> = need(b"phdr")?
        .chunks_exact(38)
        .map(|r| Phdr { name: ascii(&r[0..20]), preset: le_u16(r, 20), bank: le_u16(r, 22), bag: le_u16(r, 24) as usize })
        .collect();
    let insts: Vec<Inst> = need(b"inst")?
        .chunks_exact(22)
        .map(|r| Inst { name: ascii(&r[0..20]), bag: le_u16(r, 20) as usize })
        .collect();
    let bags = |k: &[u8; 4]| -> Result<Vec<Bag>, String> {
        Ok(need(k)?.chunks_exact(4).map(|r| Bag { gen: le_u16(r, 0) as usize, modu: le_u16(r, 2) as usize }).collect())
    };
    let gens = |k: &[u8; 4]| -> Result<Vec<Gen>, String> {
        Ok(need(k)?.chunks_exact(4).map(|r| Gen { oper: le_u16(r, 0), amount: le_u16(r, 2) }).collect())
    };
    let mods = |k: &[u8; 4]| -> Vec<Modulator> {
        hydra.get(k).map(|b| b.chunks_exact(10).map(|r| Modulator {
            src: le_u16(r, 0), dest: le_u16(r, 2), amount: le_u16(r, 4) as i16, amt_src: le_u16(r, 6),
        }).collect()).unwrap_or_default()
    };
    let pbag = bags(b"pbag")?;
    let ibag = bags(b"ibag")?;
    let pgen = gens(b"pgen")?;
    let igen = gens(b"igen")?;
    let pmod = mods(b"pmod");
    let imod = mods(b"imod");
    let shdrs: Vec<Shdr> = need(b"shdr")?
        .chunks_exact(46)
        .map(|r| Shdr {
            name: ascii(&r[0..20]),
            start: le_u32(r, 20) as usize,
            end: le_u32(r, 24) as usize,
            loop_start: le_u32(r, 28) as usize,
            loop_end: le_u32(r, 32) as usize,
            rate: le_u32(r, 36),
            pitch: r[40],
            correction: r[41] as i8,
            link: le_u16(r, 42),
            kind: le_u16(r, 44),
        })
        .collect();

    // ---------- samples (linked left + right -> one stereo buffer under the left id) ----------
    let total_points = smpl.len() / 2;
    let pcm = |s: &Shdr| -> Vec<f32> {
        let a = s.start.min(total_points);
        let b = s.end.min(total_points).max(a);
        (a..b).map(|i| i16::from_le_bytes([smpl[2 * i], smpl[2 * i + 1]]) as f32 / 32768.0).collect()
    };
    let n_samples = shdrs.len().saturating_sub(1); // last record is the EOS terminal
    let mut samples_by_id: HashMap<u16, Arc<SampleBuffer>> = HashMap::new();
    let mut stereo_right_of: HashMap<usize, usize> = HashMap::new(); // left idx -> right idx
    for (i, s) in shdrs.iter().enumerate().take(n_samples) {
        if s.kind & 0x8000 != 0 {
            warnings.push(format!("Sample '{}' is in ROM, skipped", s.name));
            continue;
        }
        if s.end <= s.start || s.rate < 400 {
            continue;
        }
        let left = pcm(s);
        let mut right = Vec::new();
        if s.kind & 4 != 0 {
            let li = s.link as usize;
            if let Some(r) = shdrs.get(li).filter(|r| li < n_samples && r.kind & 2 != 0) {
                let mut rp = pcm(r);
                rp.resize(left.len(), 0.0);
                right = rp;
                stereo_right_of.insert(i, li);
            }
        }
        let id = (i + 1) as u16;
        samples_by_id.insert(
            id,
            Arc::new(SampleBuffer::from_pcm(s.name.clone(), format!("{}#S{}", source_tag, id), s.rate as f32, left, right)),
        );
    }
    let right_partner: HashMap<usize, usize> = stereo_right_of.iter().map(|(&l, &r)| (r, l)).collect();

    // ---------- zones ----------
    let zone_gens = |bag_list: &[Bag], gen_list: &[Gen], b: usize| -> Vec<Gen> {
        let g0 = bag_list.get(b).map(|x| x.gen).unwrap_or(0);
        let g1 = bag_list.get(b + 1).map(|x| x.gen).unwrap_or(g0);
        gen_list.get(g0..g1.min(gen_list.len())).map(|s| s.to_vec()).unwrap_or_default()
    };
    let zone_mods = |bag_list: &[Bag], mod_list: &[Modulator], b: usize| -> Vec<Modulator> {
        let m0 = bag_list.get(b).map(|x| x.modu).unwrap_or(0);
        let m1 = bag_list.get(b + 1).map(|x| x.modu).unwrap_or(m0);
        mod_list.get(m0..m1.min(mod_list.len())).map(|s| s.to_vec()).unwrap_or_default()
    };

    let mut order: Vec<usize> = (0..phdrs.len().saturating_sub(1)).collect();
    order.sort_by_key(|&i| (phdrs[i].bank, phdrs[i].preset));

    let mut programs = Vec::new();
    let mut infos = Vec::new();
    for &pi in &order {
        let ph = &phdrs[pi];
        let (b0, b1) = (ph.bag, phdrs[pi + 1].bag.max(ph.bag));
        let mut p_global: Option<Vec<Gen>> = None;
        let mut custom_mods = 0usize;
        let mut resolved: Vec<ResolvedZone> = Vec::new();
        let mut extra_mods: Vec<Modulator> = Vec::new();
        for b in b0..b1 {
            let pg = zone_gens(&pbag, &pgen, b);
            let pm = zone_mods(&pbag, &pmod, b);
            let inst_gen = pg.iter().find(|g| g.oper as usize == G_INSTRUMENT);
            let Some(ig) = inst_gen else {
                if b == b0 {
                    p_global = Some(pg);
                    extra_mods.extend(pm.iter().copied());
                }
                continue;
            };
            extra_mods.extend(pm.iter().copied());
            let inst_idx = ig.amount as usize;
            let Some(inst) = insts.get(inst_idx) else { continue };
            let next_bag = insts.get(inst_idx + 1).map(|x| x.bag).unwrap_or(inst.bag).max(inst.bag);
            // preset-level values: global then zone (replace), applied additively below
            let mut p_vals: HashMap<usize, i32> = HashMap::new();
            let mut p_key = (0u8, 127u8);
            let mut p_vel = (0u8, 127u8);
            for g in p_global.iter().flatten().chain(pg.iter()) {
                let o = g.oper as usize;
                match o {
                    G_KEY_RANGE => p_key = range(g.amount),
                    G_VEL_RANGE => p_vel = range(g.amount),
                    G_INSTRUMENT => {}
                    _ if o < NUM_GENS && !instrument_only(o) => {
                        p_vals.insert(o, g.amount as i16 as i32);
                    }
                    _ => {}
                }
            }
            let mut i_global: Option<Vec<Gen>> = None;
            for ib in inst.bag..next_bag {
                let izg = zone_gens(&ibag, &igen, ib);
                let izm = zone_mods(&ibag, &imod, ib);
                extra_mods.extend(izm.iter().copied());
                let has_sample = izg.iter().any(|g| g.oper as usize == G_SAMPLE_ID);
                if !has_sample {
                    if ib == inst.bag {
                        i_global = Some(izg);
                    }
                    continue;
                }
                let mut gv = default_gens();
                for g in i_global.iter().flatten().chain(izg.iter()) {
                    let o = g.oper as usize;
                    if o < NUM_GENS {
                        gv[o] = if o == G_KEY_RANGE || o == G_VEL_RANGE { g.amount as i32 } else { g.amount as i16 as i32 };
                    }
                }
                for (&o, &v) in &p_vals {
                    gv[o] += v;
                }
                let (ik_lo, ik_hi) = range(gv[G_KEY_RANGE] as u16);
                let (iv_lo, iv_hi) = range(gv[G_VEL_RANGE] as u16);
                let key_lo = ik_lo.max(p_key.0);
                let key_hi = ik_hi.min(p_key.1);
                let vel_lo = iv_lo.max(p_vel.0);
                let vel_hi = iv_hi.min(p_vel.1);
                if key_lo > key_hi || vel_lo > vel_hi {
                    continue;
                }
                resolved.push(ResolvedZone { gens: gv, key_lo, key_hi, vel_lo, vel_hi, sample: gv[G_SAMPLE_ID] as usize });
            }
        }
        // custom modulators (the SF2 defaults are applied separately)
        // zero-amount modulators only switch a default off: nothing to translate
        custom_mods += extra_mods.iter().filter(|m| m.amount != 0 && !is_velocity_to_cutoff(m)).count();

        let prog = build_program(&ph.name, &resolved, &shdrs, &samples_by_id, &right_partner, &extra_mods, &mut warnings);
        if prog.zones.is_empty() {
            continue;
        }
        let unmapped = custom_mods.saturating_sub(mapped_custom_mods(&extra_mods));
        if unmapped > 0 {
            warnings.push(format!("Preset '{}': {} custom SF2 modulator(s) not translated", ph.name, unmapped));
        }
        infos.push(E4bPresetInfo {
            index: programs.len(),
            preset_id: ((ph.bank & 0x1FF) << 7) | (ph.preset & 0x7F),
            name: format!("{:03}:{:03} {}", ph.bank, ph.preset, ph.name),
            zone_count: prog.zones.len(),
        });
        programs.push(prog);
    }
    if programs.is_empty() {
        return Err("No playable presets found in this SF2".to_string());
    }

    Ok(ParsedE4bBank {
        summary: E4bBankSummary {
            bank_name,
            file_path: source_tag,
            sample_count: samples_by_id.len(),
            detected_chunks: format!(
                "SF2 · {} presets · {} instruments · {} samples",
                phdrs.len().saturating_sub(1),
                insts.len().saturating_sub(1),
                n_samples
            ),
            warnings,
            presets: infos,
        },
        programs,
        samples_by_id,
    })
}

fn build_program(
    name: &str,
    zones: &[ResolvedZone],
    shdrs: &[Shdr],
    samples: &HashMap<u16, Arc<SampleBuffer>>,
    right_partner: &HashMap<usize, usize>,
    custom: &[Modulator],
    warnings: &mut Vec<String>,
) -> ChannelProgram {
    let mut prog = ChannelProgram::default();
    prog.name = name.trim().to_string();
    prog.category = "SF2".to_string();
    prog.source = "sf2".to_string();

    let mut out: Vec<KeyZone> = Vec::new();
    for z in zones {
        // the right half of a linked stereo pair plays inside the left zone's stereo buffer
        if let Some(&left) = right_partner.get(&z.sample) {
            let paired = zones.iter().any(|o| o.sample == left && o.key_lo == z.key_lo && o.key_hi == z.key_hi && o.vel_lo == z.vel_lo && o.vel_hi == z.vel_hi);
            if paired {
                continue;
            }
        }
        let Some(sh) = shdrs.get(z.sample) else { continue };
        let Some(buf) = samples.get(&((z.sample + 1) as u16)) else { continue };
        let g = &z.gens;
        let root = if g[G_ROOT_KEY] >= 0 { g[G_ROOT_KEY] as u8 } else if sh.pitch <= 127 { sh.pitch } else { 60 };
        let mut kz = KeyZone::from_sample(out.len() as u32 + 1, Arc::clone(buf), z.key_lo, z.key_hi, root.min(127));
        kz.low_vel = z.vel_lo;
        kz.high_vel = z.vel_hi;
        if g[G_SCALE_TUNING] == 0 {
            // no key tracking (drums): one pitch over the whole range
            kz.root_key = z.key_lo;
            if z.key_lo != z.key_hi {
                warnings.push(format!("'{}': a zone without key tracking spans several keys (played tracked)", prog.name));
            }
        }
        let cents = g[G_COARSE_TUNE] * 100 + g[G_FINE_TUNE] + sh.correction as i32;
        let semis = (cents as f32 / 100.0).round() as i32;
        kz.tune_semitones = semis.clamp(-127, 127) as i8;
        kz.fine_cents = (cents - semis * 100).clamp(-100, 100) as i8;
        kz.volume = 10f32.powf(-(g[G_ATTENUATION].clamp(0, 1440) as f32) / 200.0);
        kz.pan = if right_partner.values().any(|&l| l == z.sample) || buf.right.len() == buf.left.len() && !buf.right.is_empty() {
            0.0
        } else {
            (g[G_PAN] as f32 / 500.0).clamp(-1.0, 1.0)
        };
        let len = buf.len();
        let start = (g[G_START_OFS] + 32768 * g[G_START_COARSE]).max(0) as usize;
        kz.sample_start = start.min(len.saturating_sub(1));
        let mode = g[G_SAMPLE_MODES] & 3;
        let ls = sh.loop_start as i64 - sh.start as i64 + (g[G_LOOP_START_OFS] + 32768 * g[G_LOOP_START_COARSE]) as i64;
        let le = sh.loop_end as i64 - sh.start as i64 + (g[G_LOOP_END_OFS] + 32768 * g[G_LOOP_END_COARSE]) as i64;
        if (mode == 1 || mode == 3) && ls >= 0 && le > ls + 1 && (le as usize) <= len {
            kz.loop_enabled = true;
            kz.loop_start = ls as usize;
            kz.loop_end = (le - 1) as usize; // SF2 end loop = first point after the loop
            kz.loop_crossfade = 0; // SF2 loops are hard loops
        } else {
            kz.loop_enabled = false;
        }
        out.push(kz);
    }

    // ---------- articulation from the zone that plays middle C (velocity 100) ----------
    let pick = zones
        .iter()
        .filter(|z| z.vel_lo <= 100 && z.vel_hi >= 100)
        .min_by_key(|z| {
            if z.key_lo <= 60 && z.key_hi >= 60 { 0 } else { (z.key_lo as i32 - 60).abs().min((z.key_hi as i32 - 60).abs()) + 1 }
        })
        .or_else(|| zones.first());
    if let Some(z) = pick {
        apply_articulation(&mut prog, &z.gens, custom);
    }

    prog.synth.use_samples = !out.is_empty();
    prog.zones = out;
    prog
}

fn timecents_ms(tc: i32) -> f32 {
    if tc <= -12000 { 0.0 } else { (1000.0 * 2f32.powf(tc as f32 / 1200.0)).min(60_000.0) }
}
fn abs_cents_hz(c: i32) -> f32 {
    8.176 * 2f32.powf(c as f32 / 1200.0)
}

fn env(g: &[i32; NUM_GENS], base: usize, sustain: f32) -> EnvParams {
    EnvParams {
        delay_ms: timecents_ms(g[base]),
        attack_ms: timecents_ms(g[base + 1]).max(0.5),
        hold_ms: timecents_ms(g[base + 2]),
        decay_ms: timecents_ms(g[base + 3]).max(1.0),
        sustain: sustain.clamp(0.0, 1.0),
        release_ms: timecents_ms(g[base + 5]).max(5.0),
    }
}

fn apply_articulation(prog: &mut ChannelProgram, g: &[i32; NUM_GENS], custom: &[Modulator]) {
    // volume envelope -> ENV 1, modulation envelope -> ENV 2 (filter) and ENV 3 (pitch)
    prog.env1 = env(g, G_DELAY_VOL_ENV, 10f32.powf(-(g[G_SUSTAIN_VOL_ENV].clamp(0, 1440) as f32) / 200.0));
    let mod_env = env(g, G_DELAY_MOD_ENV, 1.0 - g[G_SUSTAIN_MOD_ENV].clamp(0, 1000) as f32 / 1000.0);
    prog.env2 = mod_env;
    prog.env3 = mod_env;

    // filter: SF2 is a 2-pole resonant low-pass
    let fc = g[G_FILTER_FC].clamp(1500, 13500);
    let env_fc = g[G_MOD_ENV_TO_FC];
    let lfo_fc = g[G_MOD_LFO_TO_FC];
    let filter_used = fc < 13500 || env_fc != 0 || lfo_fc != 0;
    prog.filter.enabled = filter_used;
    prog.filter.frame_a = FilterModel::Lp12Classic;
    prog.filter.frame_b = FilterModel::Lp12Classic;
    prog.filter.morph = -1.0;
    prog.filter.drive = 0.0;
    prog.filter.poles = 6;
    prog.filter.resonance = (g[G_FILTER_Q].clamp(0, 960) as f32 / 960.0) * 0.85;
    // SF2 default modulator: low velocities close the filter by up to 2400 cents; a
    // velocity -> cutoff modulator in the file replaces it (amount 0 switches it off)
    let vel_cents = custom
        .iter()
        .rev()
        .find(|m| is_velocity_to_cutoff(m))
        .map(|m| (m.amount as i32).abs())
        .unwrap_or(2400);
    let vel_filter = filter_used && vel_cents > 0;
    let base_fc = if vel_filter { fc - vel_cents } else { fc };
    prog.filter.cutoff_hz = abs_cents_hz(base_fc).clamp(20.0, 20000.0);

    // LFOs: modulation LFO -> LFO 1, vibrato LFO -> LFO 2 (both triangle in SF2)
    prog.lfo1 = LfoParams {
        wave: LfoWave::Triangle,
        rate_hz: abs_cents_hz(g[G_FREQ_MOD_LFO]).clamp(0.05, 40.0),
        delay_ms: timecents_ms(g[G_DELAY_MOD_LFO]),
        key_sync: true,
        ..LfoParams::default()
    };
    prog.lfo2 = LfoParams {
        wave: LfoWave::Triangle,
        rate_hz: abs_cents_hz(g[G_FREQ_VIB_LFO]).clamp(0.05, 40.0),
        delay_ms: timecents_ms(g[G_DELAY_VIB_LFO]),
        key_sync: true,
        ..LfoParams::default()
    };

    // Matrix scales: Pitch 12 st = 1.0, FilterCutoff 5 octaves = 1.0
    let mut slots: Vec<ModMatrixSlot> = Vec::new();
    fn push(slots: &mut Vec<ModMatrixSlot>, source: ModSource, dest: ModDest, amount: f32) {
        if amount.abs() > 1e-4 && slots.len() < MOD_SLOTS {
            slots.push(ModMatrixSlot { source, amount: amount.clamp(-1.0, 1.0), dest });
        }
    }
    let add = |slots: &mut Vec<ModMatrixSlot>, source: ModSource, dest: ModDest, amount: f32| push(slots, source, dest, amount);
    if env_fc != 0 {
        add(&mut slots, ModSource::Env2, ModDest::FilterCutoff, env_fc as f32 / 6000.0);
    }
    if vel_filter {
        add(&mut slots, ModSource::Velocity, ModDest::FilterCutoff, vel_cents as f32 / 6000.0);
    }
    if g[G_MOD_ENV_TO_PITCH] != 0 {
        add(&mut slots, ModSource::Env3, ModDest::Pitch, g[G_MOD_ENV_TO_PITCH] as f32 / 1200.0);
    }
    if g[G_MOD_LFO_TO_PITCH] != 0 {
        add(&mut slots, ModSource::Lfo1, ModDest::Pitch, g[G_MOD_LFO_TO_PITCH] as f32 / 1200.0);
    }
    if lfo_fc != 0 {
        add(&mut slots, ModSource::Lfo1, ModDest::FilterCutoff, lfo_fc as f32 / 6000.0);
    }
    if g[G_MOD_LFO_TO_VOL] != 0 {
        // cB of tremolo depth -> amp level swing
        let depth = 1.0 - 10f32.powf(-(g[G_MOD_LFO_TO_VOL].abs() as f32) / 200.0);
        add(&mut slots, ModSource::Lfo1, ModDest::AmpLevel, depth * g[G_MOD_LFO_TO_VOL].signum() as f32 * -1.0);
    }
    // vibrato LFO -> pitch; SF2 default modulators: mod wheel and channel pressure add up
    // to 50 cents of vibrato each (cord-to-cord on the vibrato slot)
    let vib_slot = slots.len();
    add(&mut slots, ModSource::Lfo2, ModDest::Pitch, g[G_VIB_LFO_TO_PITCH] as f32 / 1200.0);
    let vib_slot_exists = slots.len() > vib_slot;
    let coord = |slot: usize| -> ModDest { ModDest::coord(slot).unwrap_or(ModDest::Coord01) };
    if !vib_slot_exists && slots.len() < MOD_SLOTS {
        // a vibrato slot at depth 0 that the wheel / pressure open
        slots.push(ModMatrixSlot { source: ModSource::Lfo2, amount: 0.0, dest: ModDest::Pitch });
    }
    if slots.len() > vib_slot {
        let c = coord(vib_slot);
        let mut add2 = |source: ModSource, amount: f32| {
            if slots.len() < MOD_SLOTS {
                slots.push(ModMatrixSlot { source, amount, dest: c });
            }
        };
        add2(ModSource::ModWheel, 50.0 / 1200.0);
        add2(ModSource::Aftertouch, 50.0 / 1200.0);
    }
    // custom modulators with a simple source and a supported destination
    for m in custom.iter().filter(|m| !is_velocity_to_cutoff(m)) {
        if let Some((source, dest, amount)) = translate_custom(m) {
            if slots.len() < MOD_SLOTS {
                slots.push(ModMatrixSlot { source, amount, dest });
            }
        }
    }
    let mut matrix = [ModMatrixSlot::default(); MOD_SLOTS];
    for (i, s) in slots.into_iter().enumerate() {
        matrix[i] = s;
    }
    prog.mod_matrix = matrix;

    // reverb -> Master FX 1, chorus -> Master FX 2 (0.1 % units); 0 keeps the engine defaults
    if g[G_CHORUS] > 0 {
        prog.fx.master_fx2_send = (g[G_CHORUS] as f32 / 1000.0).clamp(0.0, 1.0);
    }
    if g[G_REVERB] > 0 {
        prog.fx.master_fx1_send = (g[G_REVERB] as f32 / 1000.0).clamp(0.0, 1.0);
    }
}

/// Source of a modulator: velocity, mod wheel or channel pressure, without a second
/// (amount) source; destination: filter cutoff, attenuation or the vibrato depth.
fn translate_custom(m: &Modulator) -> Option<(ModSource, ModDest, f32)> {
    if m.amt_src & 0x7F != 0 {
        return None;
    }
    let cc = m.src & 0x80 != 0;
    let index = m.src & 0x7F;
    let source = match (cc, index) {
        (false, 2) => ModSource::Velocity,
        (false, 13) => ModSource::Aftertouch,
        (true, 1) => ModSource::ModWheel,
        _ => return None,
    };
    // negative polarity (direction bit) flips the sign
    let sign = if m.src & 0x0100 != 0 { -1.0 } else { 1.0 };
    let amt = m.amount as f32 * sign;
    match m.dest as usize {
        G_FILTER_FC => Some((source, ModDest::FilterCutoff, amt / 6000.0)),
        G_ATTENUATION => Some((source, ModDest::AmpLevel, -(1.0 - 10f32.powf(-amt.abs() / 200.0)) * amt.signum())),
        G_VIB_LFO_TO_PITCH | G_MOD_LFO_TO_PITCH => None, // depth of an LFO: handled by the defaults
        G_PAN => Some((source, ModDest::Pan, amt / 500.0)),
        _ => None,
    }
    .filter(|(_, _, a)| a.abs() > 1e-4)
    .map(|(s, d, a)| (s, d, a.clamp(-1.0, 1.0)))
}

fn mapped_custom_mods(mods: &[Modulator]) -> usize {
    mods.iter().filter(|m| m.amount != 0 && !is_velocity_to_cutoff(m) && translate_custom(m).is_some()).count()
}

/// Note-on velocity -> initial filter cutoff: the file's version of the SF2 default modulator.
fn is_velocity_to_cutoff(m: &Modulator) -> bool {
    m.src & 0x80 == 0 && m.src & 0x7F == 2 && m.dest as usize == G_FILTER_FC
}

fn range(v: u16) -> (u8, u8) {
    let lo = (v & 0xFF) as u8;
    let hi = (v >> 8) as u8;
    (lo.min(127), hi.min(127))
}
fn le_u16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn le_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn ascii(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_choir_soundfont() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/554-Flobakks Choir  Aahs 736KB.sf2");
        if !p.exists() {
            return;
        }
        let bank = parse_sf2_bank(&p).expect("parse");
        assert!(!bank.programs.is_empty());
        let prog = &bank.programs[0];
        assert!(!prog.zones.is_empty());
        for z in &prog.zones {
            assert!(z.sample.is_some());
            assert!(z.low_key <= z.high_key);
            if z.loop_enabled {
                assert!(z.loop_start < z.loop_end && z.loop_end < z.sample_frames);
            }
        }
        println!("{:#?}", bank.summary);
        for z in &prog.zones {
            println!("zone {}-{} vel {}-{} root {} tune {}st {}ct vol {:.2} pan {:.2} loop {} {}..{} / {} frames {} Hz stereo {}",
                z.low_key, z.high_key, z.low_vel, z.high_vel, z.root_key, z.tune_semitones, z.fine_cents,
                z.volume, z.pan, z.loop_enabled, z.loop_start, z.loop_end, z.sample_frames, z.sample_rate,
                z.sample.as_ref().map(|s| !s.right.is_empty()).unwrap_or(false));
        }
        println!("env1 {:?}\nenv2 {:?}\nfilter {:?}\nlfo2 {:?}", prog.env1, prog.env2, prog.filter, prog.lfo2);
        // it plays, in tune: rendered in the engine and analysed on several keys
        for note in [45u8, 52, 60, 67, 74] {
            let a = crate::analyzer::analyze_program_ex(prog, note, false);
            println!("note {note}: peak {:.1} dBFS, h1 {:.1} dB, strong {}, inharmonic {:.0}%", a.peak_dbfs, a.harmonics_db[0], a.strong_harmonics, a.inharmonic_pct);
            assert!(a.peak_dbfs > -40.0, "note {note} is silent");
            // in tune: the played note's harmonic series fits better than a semitone off
            let below = crate::analyzer::analyze_against(prog, note, note - 1).inharmonic_pct;
            let above = crate::analyzer::analyze_against(prog, note, note + 1).inharmonic_pct;
            println!("   inharmonic vs -1 st {below:.0}%, +1 st {above:.0}%");
            assert!(a.inharmonic_pct < below && a.inharmonic_pct < above, "note {note} is out of tune");
        }
        for s in prog.mod_matrix.iter().filter(|s| s.dest != ModDest::Off) {
            println!("mod {:?} -> {:?} {:.3}", s.source, s.dest, s.amount);
        }
    }
}

// ==================== SEVERAL .SF2 FILES / ZIPS ====================

/// The .sf2 files to import: loose ones as they are, the ones inside zips extracted to `tmp`.
pub fn sf2_collect_sources(paths: &[String], tmp: &std::path::Path, errors: &mut Vec<String>) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        let path = std::path::Path::new(p);
        let is_zip = path.extension().map(|e| e.eq_ignore_ascii_case("zip")).unwrap_or(false);
        if !is_zip {
            out.push(path.to_path_buf());
            continue;
        }
        let zip = match crate::zip_reader::ZipArchive::open(path) {
            Ok(z) => z,
            Err(e) => {
                errors.push(format!("{}: {}", p, e));
                continue;
            }
        };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("zip");
        let dir = tmp.join(sanitize_name(stem));
        let mut found = 0;
        for entry in &zip.entries {
            let lower = entry.name.to_ascii_lowercase();
            if !lower.ends_with(".sf2") || lower.starts_with("__macosx/") || lower.contains("/._") {
                continue;
            }
            found += 1;
            let base = entry.name.rsplit('/').next().unwrap_or("bank.sf2");
            let dest = dir.join(sanitize_name(base));
            match zip.read(entry).and_then(|bytes| {
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                std::fs::write(&dest, bytes).map_err(|e| e.to_string())
            }) {
                Ok(()) => out.push(dest),
                Err(e) => errors.push(format!("{} / {}: {}", stem, entry.name, e)),
            }
        }
        if found == 0 {
            errors.push(format!("{}: no .sf2 inside", p));
        }
    }
    out
}

fn sanitize_name(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() || " ._-()".contains(c) { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod sf2_batch_tests {
    use super::*;

    /// A zip holding the choir .sf2 twice (deflated, in a folder) plus junk: both .sf2 are
    /// extracted and parse; macOS resource forks and other files are skipped.
    #[test]
    fn zip_of_soundfonts_is_extracted_and_parsed() {
        let sf2 = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/554-Flobakks Choir  Aahs 736KB.sf2");
        let Ok(bytes) = std::fs::read(&sf2) else { return };
        let zip = crate::zip_reader::tests::build_zip(&[
            ("Choirs/Choir A.sf2", &bytes, true),
            ("Choirs/Choir B.SF2", &bytes, false),
            ("__MACOSX/Choirs/._Choir A.sf2", b"junk", false),
            ("readme.txt", b"hello", true),
        ]);
        let base = std::env::temp_dir().join("sycore_sf2_batch_test");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let zip_path = base.join("choirs.zip");
        std::fs::write(&zip_path, zip).unwrap();
        let mut errors = Vec::new();
        let sources = sf2_collect_sources(&[zip_path.to_string_lossy().to_string()], &base.join("x"), &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(sources.len(), 2);
        for s in &sources {
            let bank = parse_sf2_bank(s).expect("parse extracted sf2");
            assert_eq!(bank.programs[0].zones.len(), 8);
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
