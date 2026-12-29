//! Plays some of the demo performances from stage to stage, as with the buttons, and writes a WAV of each
//! at -14 LUFS: what the site lets you listen to.
//!   cargo run --release --example record_demos -- <folder for the WAV files> [app folder] [names…]
//! With an app folder, the performances saved there: the songs, or those named; a name that begins as one of
//! the lists below follows its plan (`Still Water Hours B`).
//! Nobody plays the live part: what is heard is what the sequences and the drums do by themselves.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;
use z16_core::audio_engine::{AudioCommand, RenderConfig};
use z16_core::host::{HostInstance, HostRenderer};
use z16_core::mastering::{Limiter, Meter, Speed};
use z16_core::performance::{PerfQuant, PA_PLAY, PA_STAGE};
use z16_core::{factory, performance_store, session};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
const LOUDNESS: f64 = -14.0;

/// Stage (from 1) and its bars.
const DEMOS: [(&str, &[(u8, usize)]); 5] = [
    ("Autumn Motorway", &[(1, 4), (2, 4), (3, 4), (4, 6), (5, 8), (6, 6), (7, 4), (8, 4)]),
    ("Still Water Hours", &[(1, 3), (2, 3), (4, 5), (5, 6), (6, 3)]),
    ("Concrete Rain", &[(1, 4), (2, 8), (3, 8), (4, 8), (5, 8), (6, 8), (7, 8), (8, 4)]),
    ("Cloud Harbour", &[(1, 3), (2, 3), (3, 4), (4, 4), (5, 4), (6, 4), (7, 3), (8, 2)]),
    ("Skyline Lift", &[(1, 4), (2, 4), (3, 8), (4, 4), (5, 8), (6, 4), (7, 8), (8, 4)]),
];

/// Of `song_demos.rs`: each section has the time to go round its chords.
const SONGS: [(&str, &[(u8, usize)]); 5] = [
    ("Gasoline Sunset", &[(1, 4), (2, 4), (3, 4), (4, 8), (5, 4), (6, 8), (7, 8), (8, 4)]),
    ("Postcard Summer", &[(1, 4), (2, 4), (3, 4), (4, 8), (5, 4), (6, 4), (7, 4), (8, 4)]),
    ("Corner Pocket", &[(1, 2), (2, 4), (3, 4), (4, 4), (5, 4), (6, 2), (7, 4), (8, 8)]),
    ("Sunday Dub", &[(1, 2), (2, 4), (3, 4), (4, 4), (5, 4), (6, 4), (7, 4), (8, 2)]),
    ("Tunnel Nine", &[(1, 4), (2, 4), (3, 8), (4, 8), (5, 4), (6, 4), (7, 8), (8, 4)]),
];

fn play(app_dir: &Path, name: &str, plan: &[(u8, usize)]) -> Vec<[f32; 2]> {
    let inst = HostInstance::new(app_dir);
    let core = &inst.core;
    let mut file = performance_store::load(app_dir, name, &factory::open_banks(app_dir)).expect("a performance");
    if let Some(p) = &mut file.multi.performance {
        assert!(plan.iter().all(|(n, _)| p.stages[*n as usize - 1].is_some()), "{name}: a stage is missing");
        (p.enabled, p.quant) = (true, PerfQuant::Bar);
    }
    let bar = (RATE as f32 * 240.0 / file.multi.bpm) as usize;
    session::load_performance_multi(core, name, file.multi, &mut file.drum);
    session::apply_drum(core, &file.drum);
    session::cue_drums(core, &file.drum);
    let mut r = HostRenderer::new(core, RenderConfig { sample_rate: RATE as f32, channels: 2, dsp_threads: 1, thread_init: None }, BLOCK);
    let stage = |n: u8| session::perf_press(core, PA_STAGE + n - 1);
    // the encoders of a stage are moved by a thread of the host, that has its own time
    let settle = || std::thread::sleep(Duration::from_millis(60));
    r.render(BLOCK);
    stage(plan[0].0);
    settle();
    r.render(BLOCK);
    settle();
    session::perf_press(core, PA_PLAY);
    let mut out: Vec<[f32; 2]> = Vec::new();
    let mut run = |until: usize, out: &mut Vec<[f32; 2]>| {
        while out.len() < until {
            let waits = core.telemetry.perf_stage_next.load(Ordering::Relaxed);
            out.extend(r.render(BLOCK).chunks_exact(2).map(|f| [f[0], f[1]]));
            if waits != core.telemetry.perf_stage_next.load(Ordering::Relaxed) || waits != 255 {
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    };
    let mut end = 0;
    for (i, (_, bars)) in plan.iter().enumerate() {
        end += bars * bar;
        let Some((next, _)) = plan.get(i + 1) else { break };
        run(end - bar / 8, &mut out); // pressed just before the bar
        stage(*next);
        run(end + bar / 16, &mut out);
        assert_eq!(core.telemetry.perf_stage_next.load(Ordering::Relaxed), 255, "{name}: stage {next} did not begin");
    }
    run(end, &mut out);
    core.send(AudioCommand::SeqTransport { play: false });
    let tail = 6 * RATE as usize;
    run(end + tail, &mut out);
    let n = out.len();
    for (i, f) in out[n - tail..].iter_mut().enumerate() {
        let g = (1.0 - i as f32 / tail as f32).powi(2);
        *f = f.map(|x| x * g);
    }
    out
}

fn loudness(x: &[[f32; 2]]) -> (f64, f64) {
    let mut m = Meter::new(RATE);
    x.iter().for_each(|f| m.push(*f));
    let m = m.end();
    (m.loudness.unwrap_or(-70.0), m.true_peak)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = Path::new(args.first().expect("a folder"));
    let from = args.get(1).map(Path::new);
    let named: Vec<(&str, &[(u8, usize)])> = args.iter().skip(2).map(|n| (n.as_str(), DEMOS.iter().chain(&SONGS).find(|(d, _)| n.starts_with(d)).expect("no plan for it").1)).collect();
    let list: &[(&str, &[(u8, usize)])] = if !named.is_empty() { &named } else if from.is_some() { &SONGS } else { &DEMOS };
    let tmp = std::env::temp_dir().join(format!("z16_record_{}", std::process::id()));
    std::thread::scope(|s| {
        for &(name, plan) in list {
            let app_dir = tmp.join(name);
            if let Some(from) = from {
                let file = format!("performances/{name}.json");
                std::fs::create_dir_all(app_dir.join("performances")).unwrap();
                std::fs::copy(from.join(&file), app_dir.join(&file)).expect("a performance");
            }
            s.spawn(move || {
                let x = play(&app_dir, name, plan);
                let (was, _) = loudness(&x);
                // the limiter takes away a little: the second time it is made up for
                let mut gain = LOUDNESS - was;
                let mut y = Vec::new();
                for _ in 0..2 {
                    let mut l = Limiter::new(RATE, gain, -1.0, Speed::Clean);
                    y = x.iter().filter_map(|f| l.push(*f)).collect();
                    y.extend(l.end());
                    gain += LOUDNESS - loudness(&y).0;
                }
                let (now, peak) = loudness(&y);
                let spec = hound::WavSpec { channels: 2, sample_rate: RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
                let mut w = hound::WavWriter::create(dir.join(format!("{}.wav", name.to_lowercase().replace(' ', "-"))), spec).unwrap();
                y.iter().flatten().for_each(|v| w.write_sample((v.clamp(-1.0, 1.0) * 32767.0) as i16).unwrap());
                w.finalize().unwrap();
                println!("{name:<22}{:>6.0} s   {was:>6.1} -> {now:.1} LUFS   peak {peak:.1} dBTP", y.len() as f32 / RATE as f32);
            });
        }
    });
    let _ = std::fs::remove_dir_all(&tmp);
}
