//! Acts as a minimal DAW host: lists the registered apps, attaches to one, plays a note for one
//! second at 48 kHz / 256 frames and prints the output peak and the round-trip time.
//!
//! `cargo run -p ubridge-ipc --example probe --release [app-id]`

use std::time::{Duration, Instant};
use ubridge_ipc::client::{list_apps, Connection, Outcome};
use ubridge_ipc::layout::transport_flags;
use ubridge_ipc::{MidiEvent, SessionInfo, TransportInfo};

fn main() {
    let apps = list_apps().expect("registry");
    if apps.is_empty() {
        println!("No app registered. Start the standalone app first.");
        return;
    }
    for a in &apps {
        println!("{:<20} {:<24} pid {:<6} {} outputs", a.app_id, a.display_name, a.pid, a.num_outputs);
    }
    let target = std::env::args().nth(1);
    let session = SessionInfo { sample_rate: 48000.0, max_frames: 256, num_inputs: 0, num_outputs: 2, offline: false };
    let mut conn = match Connection::connect(target.as_deref(), &session) {
        Ok(c) => c,
        Err(e) => {
            println!("connect failed: {e}");
            return;
        }
    };
    println!("attached to {}", conn.app().display_name);
    std::thread::sleep(Duration::from_millis(300)); // let the app build its engine

    let blocks = 48000 / 256;
    let (mut peak, mut worst, mut total, mut missed) = (0f32, Duration::ZERO, Duration::ZERO, 0);
    for i in 0..blocks {
        let ev = match i {
            0 => Some([0x90, 60, 100]),
            _ if i == blocks - 20 => Some([0x80, 60, 0]),
            _ => None,
        };
        let t0 = Instant::now();
        let out = conn.process(
            |r| {
                r.frames = 256;
                r.num_inputs = 0;
                r.num_outputs = 2;
                r.sample_rate = 48000.0;
                r.transport = TransportInfo { flags: transport_flags::HAS_TEMPO, tempo: 120.0, ..Default::default() };
                r.num_events = ev.is_some() as u32;
                if let Some(d) = ev {
                    r.events[0] = MidiEvent { frame: 0, len: 3, data: d };
                }
            },
            Duration::from_millis(50),
        );
        let dt = t0.elapsed();
        worst = worst.max(dt);
        total += dt;
        match out {
            Outcome::Done(resp) => {
                for c in 0..2 {
                    peak = resp.outputs[c][..256].iter().fold(peak, |p, x| p.max(x.abs()));
                }
            }
            _ => missed += 1,
        }
    }
    println!(
        "peak {:.3} | round trip avg {:?} worst {:?} (block = 5.33 ms) | missed {}",
        peak,
        total / blocks,
        worst,
        missed
    );
}
