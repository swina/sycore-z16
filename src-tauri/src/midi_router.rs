//! Hardware MIDI input ports (midir); the messages go to `z16-core`'s [`MidiParser`].

use crossbeam_channel::Sender;
use midir::{Ignore, MidiInput, MidiInputConnection, MidiInputPort};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use z16_core::audio_engine::{AudioCommand, SharedTelemetry};
pub use z16_core::midi_parser::MidiParser;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidiDeviceList {
    pub inputs: Vec<String>,
    pub active_input: Option<String>,
}

struct MidiConnHolder {
    _conn: Option<MidiInputConnection<()>>,
    active_name: Option<String>,
}

pub struct MidiRouter {
    conn: Mutex<MidiConnHolder>,
    cmd_tx: Sender<AudioCommand>,
    pc_tx: Sender<z16_core::session::Control>,
    telemetry: Arc<SharedTelemetry>,
}

impl MidiRouter {
    pub fn new(
        cmd_tx: Sender<AudioCommand>,
        pc_tx: Sender<z16_core::session::Control>,
        telemetry: Arc<SharedTelemetry>,
    ) -> Self {
        Self {
            conn: Mutex::new(MidiConnHolder {
                _conn: None,
                active_name: None,
            }),
            cmd_tx,
            pc_tx,
            telemetry,
        }
    }

    pub fn list_inputs(&self) -> MidiDeviceList {
        let mut inputs = Vec::new();
        if let Ok(mut midi_in) = MidiInput::new("SYCORE-Z16-Scan") {
            midi_in.ignore(Ignore::None);
            for p in midi_in.ports() {
                if let Ok(name) = midi_in.port_name(&p) {
                    inputs.push(name);
                }
            }
        }
        let active_input = self.conn.lock().unwrap().active_name.clone();
        MidiDeviceList {
            inputs,
            active_input,
        }
    }

    pub fn disconnect(&self) {
        let mut h = self.conn.lock().unwrap();
        h._conn = None;
        h.active_name = None;
    }

    pub fn connect_input(&self, port_name: &str) -> Result<String, String> {
        self.disconnect();
        if port_name.is_empty() || port_name.eq_ignore_ascii_case("None") {
            return Ok("Disconnected".to_string());
        }

        let mut midi_in =
            MidiInput::new("SYCORE-Z16-IN").map_err(|e| format!("MIDI init error: {}", e))?;
        midi_in.ignore(Ignore::None);

        // Match by name: exact first, then tolerant (case, spaces, and the "2- "
        // prefix Windows adds when several identical devices are connected).
        let ports: Vec<(MidiInputPort, String)> = midi_in
            .ports()
            .into_iter()
            .filter_map(|p| midi_in.port_name(&p).ok().map(|n| (p, n)))
            .collect();
        let wanted = normalize_port_name(port_name);
        let (target_port, matched_name) = ports
            .iter()
            .find(|(_, n)| n == port_name)
            .or_else(|| ports.iter().find(|(_, n)| normalize_port_name(n) == wanted))
            .cloned()
            .ok_or_else(|| format!("MIDI IN port '{}' not found", port_name))?;
        let port_name = matched_name.as_str();

        let telemetry = Arc::clone(&self.telemetry);
        let mut parser = MidiParser::new(self.cmd_tx.clone(), self.pc_tx.clone(), Arc::clone(&telemetry));

        telemetry.push_midi_log(
            0,
            "SYS",
            "--".to_string(),
            format!("Connected MIDI IN: {}", port_name),
        );

        let conn = midi_in
            .connect(
                &target_port,
                "sycore-z16-multitimbral-in",
                move |_stamp, msg, _| {
                    if !parser.hardware_muted() {
                        parser.handle(msg);
                    }
                },
                (),
            )
            .map_err(|e| format!("Failed to open MIDI IN '{}': {}", port_name, e))?;

        let mut h = self.conn.lock().unwrap();
        h._conn = Some(conn);
        h.active_name = Some(port_name.to_string());
        Ok(port_name.to_string())
    }
}

/// Lowercases, trims, and drops a leading "N- " duplicate-device prefix (Windows).
fn normalize_port_name(name: &str) -> String {
    let t = name.trim();
    let t = match t.split_once("- ") {
        Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => rest,
        _ => t,
    };
    t.trim().to_lowercase()
}
