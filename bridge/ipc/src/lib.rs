//! # Universal Bridge IPC
//!
//! One plugin binary (VST3 / CLAP), any standalone app. The plugin forwards the host's MIDI,
//! transport and (optional) audio input to an app over shared memory; the app renders the block
//! **synchronously** and sends the audio back, so there is no added latency and offline bounces
//! render correctly.
//!
//! - App side: [`server::BridgeServer`] + your [`server::BridgeHandler`].
//! - Plugin side: [`client::Connection`].
//! - Wire format: [`layout`] (`#[repr(C)]`, versioned, documented in `bridge/README.md`).

pub mod client;
pub mod layout;
pub mod os;
pub mod registry;
pub mod server;

pub use layout::{MidiEvent, TransportInfo, MAX_FRAMES, MAX_OUTPUTS};
pub use registry::AppEntry;
pub use server::{AppInfo, Block, BridgeHandler, BridgeServer, ServerStatus, SessionInfo};

#[cfg(test)]
mod tests {
    use super::client::{Connection, Outcome};
    use super::layout::transport_flags;
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    struct Echo {
        attaches: Arc<AtomicU32>,
        detaches: Arc<AtomicU32>,
    }

    impl BridgeHandler for Echo {
        fn attach(&mut self, s: &SessionInfo) -> bool {
            assert_eq!(s.sample_rate, 48000.0);
            self.attaches.fetch_add(1, Ordering::SeqCst);
            true
        }
        fn detach(&mut self) {
            self.detaches.fetch_add(1, Ordering::SeqCst);
        }
        fn process(&mut self, b: &mut Block<'_>) {
            // ch0 = input + 1, ch1 = note number at the event frame, rest = tempo
            let ev: Vec<MidiEvent> = b.events.to_vec();
            let tempo = b.transport.tempo as f32;
            let n = b.num_outputs();
            for i in 0..b.frames {
                let x = if b.num_inputs() > 0 { b.input(0)[i] } else { 0.0 };
                b.output(0)[i] = x + 1.0;
            }
            for e in ev {
                b.output(1)[e.frame as usize] = e.data[1] as f32;
            }
            let last = b.frames - 1;
            b.output(1)[last] = if b.params_changed & 4 != 0 { b.params[2] } else { -1.0 };
            for c in 2..n {
                b.output(c).fill(tempo);
            }
        }
    }

    #[test]
    fn round_trip_with_events_transport_and_detach() {
        let app_id = format!("ubridge-test-{}", std::process::id());
        let attaches = Arc::new(AtomicU32::new(0));
        let detaches = Arc::new(AtomicU32::new(0));
        let server = BridgeServer::start(
            AppInfo::new(&app_id, "Test App", 4),
            Echo { attaches: attaches.clone(), detaches: detaches.clone() },
        )
        .expect("server");

        assert!(client::list_apps().unwrap().iter().any(|a| a.app_id == app_id));

        let session = SessionInfo {
            sample_rate: 48000.0,
            max_frames: 256,
            num_inputs: 1,
            num_outputs: 4,
            offline: false,
        };
        let mut conn = Connection::connect(Some(&app_id), &session).expect("connect");
        assert!(conn.is_alive());
        // a second instance cannot take the same app
        assert!(matches!(
            Connection::connect(Some(&app_id), &session),
            Err(client::ConnectError::Busy(_))
        ));

        for round in 0..50 {
            let out = conn.process(
                |r| {
                    r.frames = 256;
                    r.num_inputs = 1;
                    r.num_outputs = 4;
                    r.sample_rate = 48000.0;
                    r.transport = TransportInfo {
                        flags: transport_flags::HAS_TEMPO | transport_flags::PLAYING,
                        tempo: 133.0,
                        ..Default::default()
                    };
                    r.inputs[0][..256].fill(round as f32);
                    r.params[2] = 0.25;
                    r.params_changed = if round == 0 { 4 } else { 0 };
                    r.num_events = 1;
                    r.events[0] = MidiEvent { frame: 17, len: 3, data: [0x90, 60, 100] };
                },
                Duration::from_secs(2),
            );
            match out {
                Outcome::Done(resp) => {
                    assert_eq!(resp.outputs[0][255], round as f32 + 1.0);
                    assert_eq!(resp.outputs[1][17], 60.0);
                    assert_eq!(resp.outputs[1][16], 0.0);
                    assert_eq!(resp.outputs[1][255], if round == 0 { 0.25 } else { -1.0 });
                    assert_eq!(resp.outputs[3][0], 133.0);
                }
                _ => panic!("round {round}: no answer"),
            }
        }
        assert_eq!(attaches.load(Ordering::SeqCst), 1);
        drop(conn);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(detaches.load(Ordering::SeqCst), 1);

        // free again after detach
        let conn2 = Connection::connect(Some(&app_id), &session).expect("reconnect");
        drop(conn2);
        drop(server);
        assert!(!client::list_apps().unwrap().iter().any(|a| a.app_id == app_id));
    }
}
