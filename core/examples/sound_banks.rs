//! Banks of ten sounds, each programmed on its own: keys, bells, plucks.
//!   cargo run --release --example sound_banks -- keys|bells|plucks <new .x3bank.json> <folder for the WAV files>
//! Same loudness for all; the table says how far each is from the nearest one (mean dB between the
//! harmonics along the note). An existing bank is never written over.

mod common;

use common::sounds::{bells, keys, louder, plucks};
use common::*;
use std::path::Path;
use z16_core::audio_engine::{AudioCommand, RenderConfig};
use z16_core::bank_manager::{PresetBank, FX_LAYOUT};
use z16_core::host::{HostInstance, HostRenderer};
use z16_core::session;
use z16_core::voice_engine::ChannelProgram;

const HOLD: f32 = 1.5;
const NOTE: f32 = 2.0;

/// Notes one after the other, 1.5 s held and half a second of tail.
fn play(inst: &HostInstance, p: &ChannelProgram, notes: &[&[u8]], velocity: u8) -> Vec<f32> {
    let core = &inst.core;
    let mut m = session::current_setup(core, "keys");
    let e = &mut m.channels[0];
    (e.mix.level, e.mix.aux_a_send, e.mix.aux_b_send, e.mix.seq_enabled) = (0.75, p.fx.master_fx1_send, p.fx.master_fx2_send, false);
    e.program = p.clone();
    session::restore_multi_setup(core, m);
    let mut r = HostRenderer::new(core, RenderConfig { sample_rate: SR, channels: 2, dsp_threads: 1, thread_init: None }, 480);
    r.render(480);
    let mut out = Vec::new();
    for chord in notes {
        chord.iter().for_each(|&note| core.send(AudioCommand::NoteOn { channel: 0, note, velocity }));
        (0..(HOLD * 100.0) as usize).for_each(|_| out.extend_from_slice(r.render(480)));
        chord.iter().for_each(|&note| core.send(AudioCommand::NoteOff { channel: 0, note }));
        (0..((NOTE - HOLD) * 100.0) as usize).for_each(|_| out.extend_from_slice(r.render(480)));
    }
    out
}

/// Levels (dB under the loudest, down to -60) of the harmonics at five moments of three notes.
fn portrait(inst: &HostInstance, p: &ChannelProgram) -> Vec<f32> {
    let notes = [48u8, 60, 72];
    let x = play(inst, p, &[&[48], &[60], &[72]], 96);
    let mut v = Vec::new();
    for (n, note) in notes.iter().enumerate() {
        let f0 = 440.0 * 2f32.powf((*note as f32 - 69.0) / 12.0);
        for at in [0.0, 0.12, 0.4, 1.2, 1.6] {
            let from = ((n as f32 * NOTE + at) * SR) as usize * 2;
            let w: Vec<f32> = x[from..from + 8192].chunks_exact(2).enumerate().map(|(i, s)| 0.5 * (s[0] + s[1]) * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / 4096.0).cos())).collect();
            for h in [0.5, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 10.0, 12.0, 14.0, 16.0] {
                let k = std::f32::consts::TAU * f0 * h / SR;
                let (re, im) = w.iter().enumerate().fold((0.0, 0.0), |(a, b), (i, s)| (a + s * (k * i as f32).cos(), b + s * (k * i as f32).sin()));
                v.push(db((re * re + im * im).sqrt()));
            }
        }
    }
    let top = v.iter().fold(-200.0f32, |m, x| m.max(*x));
    v.iter().map(|x| (x - top).max(-60.0)).collect()
}

fn far(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32
}

fn table(title: &str, sounds: &[ChannelProgram], inst: &HostInstance) {
    let v: Vec<Vec<f32>> = sounds.iter().map(|p| portrait(inst, p)).collect();
    let mut text = format!("\n{title}: distance from the nearest, dB\n");
    for (i, p) in sounds.iter().enumerate() {
        let near = (0..v.len()).filter(|j| *j != i).map(|j| (far(&v[i], &v[j]), &sounds[j].name)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        text += &format!("  {:<24}{:>6.1}  {}\n", p.name, near.0, near.1);
    }
    print!("{text}");
}

/// Each category in its own engine, together.
fn compare(bank: &str, categories: &[String]) {
    let bank: PresetBank = serde_json::from_str(&std::fs::read_to_string(bank).expect("read")).expect("a bank");
    std::thread::scope(|s| {
        for c in categories {
            let sounds: Vec<_> = bank.presets.iter().filter(|p| &p.category == c && !p.synth.use_samples).cloned().collect();
            s.spawn(move || {
                let tmp = std::env::temp_dir().join(format!("z16_keys_{}_{}", std::process::id(), c.replace('/', "_")));
                let inst = HostInstance::new(&tmp);
                table(c, &sounds, &inst);
                drop(inst);
                let _ = std::fs::remove_dir_all(&tmp);
            });
        }
    });
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--compare") {
        return compare(&args[1], &args[2..]);
    }
    let [which, out, wav] = &args[..] else { panic!("keys|bells|plucks, new bank, WAV folder") };
    // short sounds are heard as low: bells and plucks may have higher peaks
    let (mut presets, top) = match which.as_str() {
        "keys" => (keys(), -6.0),
        "bells" => (bells(), -3.0),
        "plucks" => (plucks(), -3.0),
        _ => panic!("no bank {which}"),
    };
    let (out, wav) = (Path::new(out), Path::new(wav));
    assert!(!out.exists(), "{} is there already", out.display());
    let tmp = std::env::temp_dir().join(format!("z16_keys_{}", std::process::id()));
    let inst = HostInstance::new(&tmp);
    let phrase: [&[u8]; 6] = [&[60], &[48], &[72], &[48, 60, 63, 67, 70], &[53, 60, 63, 68], &[84]];
    println!("{:<24}{:>8}{:>8}{:>8}{:>8}{:>8}", "", "gain", "peak dB", "RMS dB", "<150 %", ">3k %");
    for p in &mut presets {
        for _ in 0..3 {
            let (peak, rms, ..) = measure(&play(&inst, p, &phrase, 96));
            p.fx.amp_gain_db = (p.fx.amp_gain_db + (-20.5 - rms).min(top - peak)).clamp(-24.0, 12.0);
        }
        p.fx.amp_gain_db = (p.fx.amp_gain_db + louder(&p.name)).min(12.0);
        let x = play(&inst, p, &phrase, 96);
        let (peak, rms, l, h) = measure(&x);
        println!("{:<24}{:>8.1}{peak:>8.1}{rms:>8.1}{l:>8.0}{h:>8.1}", p.name, p.fx.amp_gain_db);
        let spec = hound::WavSpec { channels: 2, sample_rate: SR as u32, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(wav.join(format!("{}.wav", p.name.replace(' ', "_"))), spec).unwrap();
        x.iter().for_each(|s| w.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16).unwrap());
        w.finalize().unwrap();
    }
    table("New", &presets, &inst);
    let id = out.file_name().unwrap().to_str().unwrap().trim_end_matches(".x3bank.json").to_string();
    let bank = PresetBank { name: id.replace('_', " "), id, presets, fx_layout: FX_LAYOUT };
    std::fs::write(out, serde_json::to_string_pretty(&bank).unwrap()).expect("write");
    println!("\nsaved: {}", out.display());
    drop(inst);
    let _ = std::fs::remove_dir_all(&tmp);
}
