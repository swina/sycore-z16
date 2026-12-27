//! Hardware MIDI: any number of inputs open together, each with its own parser and its role
//! (plays, or only moves learned controls). Parsing itself is `z16_core::midi_parser`.

use crate::audio_engine::{AudioCommand, SharedTelemetry};
use crate::launchkey::{self, Launchkey, LaunchkeyInfo, LaunchkeyUse};
use crossbeam_channel::Sender;
use midir::{Ignore, MidiInput, MidiInputConnection, MidiInputPort};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
pub use z16_core::midi_parser::{MidiParser, PortRole};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum InputRole {
    #[default]
    Off,
    /// Notes, controllers and learned controls
    Play,
    /// Only learned controls and the macros
    Control,
}

/// An input the user has set, kept also while the device is not connected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputSetting {
    pub name: String,
    pub role: InputRole,
}

/// `clock`: input that gives MIDI Clock and Start / Stop (two of them would fight over the tempo).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MidiSettings {
    #[serde(default)]
    pub inputs: Vec<InputSetting>,
    #[serde(default)]
    pub clock: Option<String>,
    /// The Launchkey is left alone (its pads are used otherwise)
    #[serde(default)]
    pub launchkey_off: bool,
    /// It plays the rack too, while no PERFORMANCE is on
    #[serde(default)]
    pub launchkey_rack: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MidiInputInfo {
    pub name: String,
    /// As in the learned controls (`DmLearn::port`)
    pub id: u32,
    pub role: InputRole,
    pub connected: bool,
    /// Another program has it: it couldn't be opened
    pub busy: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MidiDeviceList {
    pub inputs: Vec<MidiInputInfo>,
    pub clock: Option<String>,
    /// `None`: not connected
    pub launchkey: Option<LaunchkeyInfo>,
}

struct Open {
    key: String,
    clock: bool,
    role: InputRole,
    conn: MidiInputConnection<MidiParser>,
}

#[derive(Default)]
struct Inner {
    settings: MidiSettings,
    open: Vec<Open>,
    /// Inputs that couldn't be opened (used by another program): logged once
    failed: Vec<String>,
}

pub struct MidiRouter {
    inner: Mutex<Inner>,
    cmd_tx: Sender<AudioCommand>,
    pc_tx: Sender<z16_core::session::Control>,
    telemetry: Arc<SharedTelemetry>,
    launchkey: Launchkey,
}

impl MidiRouter {
    pub fn new(cmd_tx: Sender<AudioCommand>, pc_tx: Sender<z16_core::session::Control>, telemetry: Arc<SharedTelemetry>) -> Self {
        Self { inner: Mutex::default(), cmd_tx, pc_tx, telemetry, launchkey: Launchkey::default() }
    }

    /// The lights and pads of a Launchkey MK4 follow the PERFORMANCE from now on.
    pub fn start_launchkey(&self, core: Arc<crate::audio_engine::AudioEngine>, app: impl launchkey::App) {
        self.launchkey.start(core, self.pc_tx.clone(), app);
    }

    /// Gives the Launchkey back its own pads; before the app closes.
    pub fn stop_launchkey(&self) {
        self.launchkey.stop();
    }

    pub fn set_launchkey(&self, when: LaunchkeyUse) -> MidiSettings {
        let s = MidiSettings { launchkey_off: when == LaunchkeyUse::Never, launchkey_rack: when == LaunchkeyUse::Always, ..self.settings() };
        self.set_settings(s.clone());
        s
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        z16_core::lock_unpoisoned(&self.inner)
    }

    fn log(&self, text: String) {
        self.telemetry.push_midi_log(0, "SYS", "--".to_string(), text);
    }

    pub fn list(&self) -> MidiDeviceList {
        let present = scan().map(|(_, p)| p).unwrap_or_default();
        let inner = self.lock();
        let role = |key: &str| inner.settings.inputs.iter().find(|s| key_of(&s.name) == key).map_or(InputRole::Off, |s| s.role);
        let mut inputs: Vec<MidiInputInfo> = present
            .iter()
            .map(|p| MidiInputInfo { name: p.name.clone(), id: port_id(&p.key), role: role(&p.key), connected: true, busy: inner.failed.contains(&p.key) })
            .collect();
        for s in &inner.settings.inputs {
            let key = key_of(&s.name);
            if s.role != InputRole::Off && !present.iter().any(|p| p.key == key) {
                inputs.push(MidiInputInfo { name: s.name.clone(), id: port_id(&key), role: s.role, connected: false, busy: false });
            }
        }
        // the clock by the name shown
        let clock = inner.settings.clock.as_ref().filter(|c| !c.is_empty()).map(|c| key_of(c));
        let clock = clock.and_then(|c| inputs.iter().find(|i| port_id(&c) == i.id).map(|i| i.name.clone()));
        MidiDeviceList { inputs, clock, launchkey: self.launchkey.info() }
    }

    pub fn settings(&self) -> MidiSettings {
        self.lock().settings.clone()
    }

    pub fn set_settings(&self, settings: MidiSettings) {
        self.launchkey.set_use(match (settings.launchkey_off, settings.launchkey_rack) {
            (true, _) => LaunchkeyUse::Never,
            (_, true) => LaunchkeyUse::Always,
            _ => LaunchkeyUse::Performance,
        });
        self.lock().settings = settings;
        self.sync();
    }

    /// Role of an input. The first one switched on also gives the clock.
    pub fn set_input(&self, name: &str, role: InputRole) -> MidiSettings {
        let mut s = self.settings();
        let key = key_of(name);
        s.inputs.retain(|i| key_of(&i.name) != key);
        if role != InputRole::Off {
            s.inputs.push(InputSetting { name: name.to_string(), role });
        }
        let clock_gone = role == InputRole::Off && s.clock.as_ref().is_some_and(|c| key_of(c) == key);
        if clock_gone || s.clock.is_none() {
            s.clock = s.inputs.first().map(|i| i.name.clone());
        }
        self.lock().failed.retain(|f| *f != key); // tried again
        self.set_settings(s.clone());
        s
    }

    /// Input that gives the clock; `None` = no MIDI clock.
    pub fn set_clock(&self, name: Option<String>) -> MidiSettings {
        let s = MidiSettings { clock: Some(name.unwrap_or_default()), ..self.settings() };
        self.set_settings(s.clone());
        s
    }

    /// Looks at the inputs again, those that couldn't be opened too.
    pub fn refresh(&self) {
        self.lock().failed.clear();
        self.launchkey.retry();
        self.sync();
    }

    /// Opens and closes the inputs as set and as connected now. Called again every few seconds, so a
    /// device unplugged and plugged back in works again by itself.
    pub fn sync(&self) {
        let mut inner = self.lock();
        let Inner { settings, open, failed } = &mut *inner;
        if settings.inputs.is_empty() && open.is_empty() {
            return;
        }
        let Ok((_, present)) = scan() else { return };
        let clock = settings.clock.as_ref().map(|c| key_of(c)).unwrap_or_default();
        let wanted: Vec<(String, InputRole, bool)> = settings
            .inputs
            .iter()
            .filter(|s| s.role != InputRole::Off)
            .map(|s| (key_of(&s.name), s.role))
            .filter(|(key, _)| present.iter().any(|p| p.key == *key))
            .map(|(key, role)| (key.clone(), role, key == clock))
            .collect();
        failed.retain(|f| present.iter().any(|p| p.key == *f));
        let mut changed = false;
        let mut i = 0;
        while i < open.len() {
            if wanted.iter().any(|(k, r, c)| *k == open[i].key && *r == open[i].role && *c == open[i].clock) {
                i += 1;
                continue;
            }
            let gone = open.swap_remove(i);
            self.log(format!("MIDI IN closed: {}", gone.key));
            let (_, mut parser) = gone.conn.close();
            parser.release_held(); // no note is left hanging
            changed = true;
        }
        for (key, role, clock) in wanted {
            if open.iter().any(|o| o.key == key) || failed.contains(&key) {
                continue;
            }
            match self.open_input(&key, role, clock) {
                Ok(o) => open.push(o),
                Err(e) => {
                    self.log(e);
                    failed.push(key);
                }
            }
            changed = true;
        }
        if changed {
            self.telemetry.midi_rev.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn open_input(&self, key: &str, role: InputRole, clock: bool) -> Result<Open, String> {
        let (midi_in, present) = scan()?;
        let p = present.into_iter().find(|p| p.key == key).ok_or_else(|| format!("MIDI IN '{key}' not found"))?;
        let mut parser = MidiParser::new(self.cmd_tx.clone(), self.pc_tx.clone(), Arc::clone(&self.telemetry));
        parser.set_port(port_id(key), PortRole { plays: role == InputRole::Play, clock });
        let conn = midi_in
            .connect(
                &p.port,
                "sycore-z16-in",
                |_stamp, msg, parser: &mut MidiParser| {
                    if !parser.hardware_muted() {
                        parser.handle(msg);
                    }
                },
                parser,
            )
            .map_err(|e| format!("Failed to open MIDI IN '{}': {}", p.name, e))?;
        self.log(format!("MIDI IN open: {}", p.name));
        Ok(Open { key: key.to_string(), clock, role, conn })
    }
}

struct Present {
    port: MidiInputPort,
    name: String,
    key: String,
}

/// The inputs connected now.
fn scan() -> Result<(MidiInput, Vec<Present>), String> {
    let mut midi_in = MidiInput::new("SYCORE-Z16").map_err(|e| format!("MIDI init error: {e}"))?;
    midi_in.ignore(Ignore::None);
    let ports: Vec<(MidiInputPort, String)> = midi_in.ports().into_iter().filter_map(|p| midi_in.port_name(&p).ok().map(|n| (p, n))).collect();
    let names = shown_names(ports.iter().map(|(_, n)| n.as_str()));
    let present = ports.into_iter().zip(names)
        // the port the Launchkey is controlled from is not for playing
        .filter(|(_, name)| !launchkey::is_control_port(name))
        .map(|((port, _), name)| Present { port, key: key_of(&name), name })
        .collect();
    Ok((midi_in, present))
}

/// Names without the "2- " that Windows puts before a device (it changes with the USB port); a second
/// device of the same model gets " #2".
fn shown_names<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    names
        .map(|n| {
            let base = strip_number(n).to_string();
            let key = base.to_lowercase();
            let nth = seen.iter().filter(|s| **s == key).count() + 1;
            seen.push(key);
            if nth > 1 { format!("{base} #{nth}") } else { base }
        })
        .collect()
}

fn strip_number(name: &str) -> &str {
    let t = name.trim();
    match t.split_once("- ") {
        Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => rest.trim(),
        _ => t,
    }
}

fn key_of(name: &str) -> String {
    strip_number(name).to_lowercase()
}

/// Number of an input in the learned controls: from its name, so it is the same at every start.
fn port_id(key: &str) -> u32 {
    key.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs_keep_their_identity() {
        let names = shown_names(["Launchkey MK4 49 MIDI", "2- nanoKONTROL", "3- nanoKONTROL", "  Pad "].into_iter());
        assert_eq!(names, ["Launchkey MK4 49 MIDI", "nanoKONTROL", "nanoKONTROL #2", "Pad"]);
        assert_eq!(key_of("2- nanoKONTROL"), key_of("nanokontrol"));
        assert_ne!(port_id(&key_of("nanoKONTROL")), port_id(&key_of("nanoKONTROL #2")));
    }
}
