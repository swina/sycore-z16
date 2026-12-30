//! Hardware MIDI: any number of inputs open together, each with its own parser and its role
//! (plays, or only moves learned controls). Parsing itself is `z16_core::midi_parser`.

use crate::audio_engine::{AudioCommand, SharedTelemetry};
use crate::keyboards::{self, Caught, Listed, Profile, Reader, Said};
use crate::launchkey::{self, Launchkey, LaunchkeyInfo, LaunchkeyUse};
use crate::surface::Hands;
use crossbeam_channel::Sender;
use midir::{Ignore, MidiInput, MidiInputConnection, MidiInputPort};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use z16_core::perf_controls::KnobPage;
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
    /// Id of the profile of its pads, faders and encoders (`keyboards`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<String>,
}

/// `clock`: input that gives MIDI Clock and Start / Stop (two of them would fight over the tempo).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MidiSettings {
    #[serde(default)]
    pub inputs: Vec<InputSetting>,
    #[serde(default)]
    pub clock: Option<String>,
    /// Only its tempo is followed, not Start / Stop
    #[serde(default)]
    pub clock_only: bool,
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
    pub keyboard: Option<String>,
    /// What its encoders move: 0 the part, 1 the pans, 2 the reverbs
    pub page: u8,
}

#[derive(Debug, Clone, Serialize)]
pub struct MidiDeviceList {
    pub inputs: Vec<MidiInputInfo>,
    pub clock: Option<String>,
    pub clock_only: bool,
    /// `None`: not connected
    pub launchkey: Option<LaunchkeyInfo>,
    /// The profiles there are
    pub keyboards: Vec<Listed>,
}

struct Open {
    key: String,
    clock: bool,
    transport: bool,
    role: InputRole,
    keyboard: Option<String>,
    page: Arc<AtomicU8>,
    conn: MidiInputConnection<Port>,
}

/// What an open input has with it.
struct Port {
    key: String,
    parser: MidiParser,
    /// Its profile, and who does what it says
    ours: Option<(Reader, Hands)>,
    page: Arc<AtomicU8>,
    catching: Arc<Mutex<Catching>>,
    telemetry: Arc<SharedTelemetry>,
}

const PAGES: [KnobPage; 3] = [KnobPage::Part, KnobPage::Pan, KnobPage::Reverb];

/// The page asks which control is moved.
#[derive(Default)]
struct Catching {
    /// Key of the input
    from: Option<String>,
    caught: Option<Caught>,
}

impl Port {
    fn receive(&mut self, msg: &[u8]) {
        // the clock comes often: it doesn't ask
        if msg.first().is_some_and(|s| *s < 0xF0) && self.catch(msg) {
            return;
        }
        if let Some((reader, hands)) = &mut self.ours {
            if !self.parser.learned(msg) {
                let page = self.page.load(Ordering::Relaxed);
                match reader.read(msg) {
                    Said::NotOurs => {}
                    Said::Nothing => return,
                    Said::Do(action) => {
                        hands.act(action, PAGES.get(page as usize).copied());
                        let by = hands.take_arrows();
                        if by != 0 {
                            self.telemetry.perf_browse.fetch_add(by, Ordering::Relaxed);
                        }
                        return;
                    }
                    Said::Page(to) => {
                        let to = to.map_or((page + 1) % PAGES.len() as u8, |p| PAGES.iter().position(|x| *x == p).unwrap_or(0) as u8);
                        self.page.store(to, Ordering::Relaxed);
                        self.telemetry.midi_rev.fetch_add(1, Ordering::Relaxed); // the page says it
                        return;
                    }
                }
            }
        }
        self.parser.handle(msg);
    }

    /// While the page asks: nothing is played.
    fn catch(&mut self, msg: &[u8]) -> bool {
        let mut c = z16_core::lock_unpoisoned(&self.catching);
        if c.from.as_ref() != Some(&self.key) {
            return false;
        }
        if c.caught.is_none() {
            c.caught = keyboards::catch(msg);
        }
        // the end of a note begun before
        msg[0] & 0xF0 != 0x80 && !(msg[0] & 0xF0 == 0x90 && msg.get(2) == Some(&0))
    }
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
    /// For the hands on the other keyboards
    core: OnceLock<Arc<crate::audio_engine::AudioEngine>>,
    data: PathBuf,
    catching: Arc<Mutex<Catching>>,
}

impl MidiRouter {
    pub fn new(cmd_tx: Sender<AudioCommand>, pc_tx: Sender<z16_core::session::Control>, telemetry: Arc<SharedTelemetry>, data: PathBuf) -> Self {
        Self { inner: Mutex::default(), cmd_tx, pc_tx, telemetry, launchkey: Launchkey::default(), core: OnceLock::new(), data, catching: Arc::default() }
    }

    /// Before the inputs are opened.
    pub fn set_core(&self, core: Arc<crate::audio_engine::AudioEngine>) {
        let _ = self.core.set(core);
    }

    /// The profile of the keyboard on an input; one that was off is opened, only for its controls.
    pub fn set_keyboard(&self, name: &str, id: Option<String>) -> MidiSettings {
        let mut s = self.settings();
        let key = key_of(name);
        match s.inputs.iter_mut().find(|i| key_of(&i.name) == key) {
            Some(i) => {
                if i.role == InputRole::Off && id.is_some() {
                    i.role = InputRole::Control;
                }
                i.keyboard = id;
            }
            None if id.is_some() => s.inputs.push(InputSetting { name: name.to_string(), role: InputRole::Control, keyboard: id }),
            None => {}
        }
        s.inputs.retain(|i| i.role != InputRole::Off || i.keyboard.is_some());
        self.set_settings(s.clone());
        s
    }

    /// A profile was changed or removed: the inputs that have it read it again.
    pub fn keyboard_changed(&self, id: &str) {
        let closed: Vec<Open> = {
            let mut inner = self.lock();
            let (gone, kept) = std::mem::take(&mut inner.open).into_iter().partition(|o| o.keyboard.as_deref() == Some(id));
            inner.open = kept;
            gone
        };
        for o in closed {
            let (_, mut port) = o.conn.close();
            port.parser.release_held();
        }
        self.sync();
        self.telemetry.midi_rev.fetch_add(1, Ordering::Relaxed);
    }

    /// The next control moved on an input is told and does nothing; `None`: as always.
    pub fn catch(&self, name: Option<&str>) {
        *z16_core::lock_unpoisoned(&self.catching) = Catching { from: name.map(key_of), caught: None };
    }

    pub fn caught(&self) -> Option<Caught> {
        z16_core::lock_unpoisoned(&self.catching).caught.take()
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
        let keyboard = |key: &str| inner.settings.inputs.iter().find(|s| key_of(&s.name) == key).and_then(|s| s.keyboard.clone());
        let page = |key: &str| inner.open.iter().find(|o| o.key == key).map_or(0, |o| o.page.load(Ordering::Relaxed));
        let mut inputs: Vec<MidiInputInfo> = present
            .iter()
            .map(|p| MidiInputInfo { name: p.name.clone(), id: port_id(&p.key), role: role(&p.key), connected: true, busy: inner.failed.contains(&p.key), keyboard: keyboard(&p.key), page: page(&p.key) })
            .collect();
        for s in &inner.settings.inputs {
            let key = key_of(&s.name);
            if s.role != InputRole::Off && !present.iter().any(|p| p.key == key) {
                inputs.push(MidiInputInfo { name: s.name.clone(), id: port_id(&key), role: s.role, connected: false, busy: false, keyboard: s.keyboard.clone(), page: 0 });
            }
        }
        // the clock by the name shown
        let clock = inner.settings.clock.as_ref().filter(|c| !c.is_empty()).map(|c| key_of(c));
        let clock = clock.and_then(|c| inputs.iter().find(|i| port_id(&c) == i.id).map(|i| i.name.clone()));
        MidiDeviceList { inputs, clock, clock_only: inner.settings.clock_only, launchkey: self.launchkey.info(), keyboards: keyboards::list(&self.data) }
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
        let keyboard = s.inputs.iter().find(|i| key_of(&i.name) == key).and_then(|i| i.keyboard.clone());
        s.inputs.retain(|i| key_of(&i.name) != key);
        // one that is off keeps its profile, for when it is on again
        if role != InputRole::Off || keyboard.is_some() {
            s.inputs.push(InputSetting { name: name.to_string(), role, keyboard });
        }
        let clock_gone = role == InputRole::Off && s.clock.as_ref().is_some_and(|c| key_of(c) == key);
        if clock_gone || s.clock.is_none() {
            s.clock = s.inputs.iter().find(|i| i.role != InputRole::Off).map(|i| i.name.clone());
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

    /// Whether Start / Stop of the input that gives the clock are followed too.
    pub fn set_transport(&self, on: bool) -> MidiSettings {
        let s = MidiSettings { clock_only: !on, ..self.settings() };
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
        let transport = !settings.clock_only;
        let wanted: Vec<(String, InputRole, bool, Option<String>)> = settings
            .inputs
            .iter()
            .filter(|s| s.role != InputRole::Off)
            .map(|s| (key_of(&s.name), s.role, s.keyboard.clone()))
            .filter(|(key, ..)| present.iter().any(|p| p.key == *key))
            .map(|(key, role, keyboard)| (key.clone(), role, key == clock, keyboard))
            .collect();
        failed.retain(|f| present.iter().any(|p| p.key == *f));
        let mut changed = false;
        let mut i = 0;
        while i < open.len() {
            if wanted.iter().any(|(k, r, c, p)| *k == open[i].key && *r == open[i].role && *c == open[i].clock && (!*c || transport == open[i].transport) && *p == open[i].keyboard) {
                i += 1;
                continue;
            }
            let gone = open.swap_remove(i);
            self.log(format!("MIDI IN closed: {}", gone.key));
            let (_, mut port) = gone.conn.close();
            port.parser.release_held(); // no note is left hanging
            changed = true;
        }
        for (key, role, clock, keyboard) in wanted {
            if open.iter().any(|o| o.key == key) || failed.contains(&key) {
                continue;
            }
            match self.open_input(&key, role, clock, transport, keyboard) {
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

    fn open_input(&self, key: &str, role: InputRole, clock: bool, transport: bool, keyboard: Option<String>) -> Result<Open, String> {
        let (midi_in, present) = scan()?;
        let p = present.into_iter().find(|p| p.key == key).ok_or_else(|| format!("MIDI IN '{key}' not found"))?;
        let mut parser = MidiParser::new(self.cmd_tx.clone(), self.pc_tx.clone(), Arc::clone(&self.telemetry));
        parser.set_port(port_id(key), PortRole { plays: role == InputRole::Play, clock, transport });
        let profile: Option<Profile> = keyboard.as_ref().and_then(|id| keyboards::get(&self.data, id));
        let ours = profile.zip(self.core.get()).map(|(p, core)| (Reader::new(&p), Hands::new(Arc::clone(core), self.pc_tx.clone(), Arc::default(), Arc::default())));
        let page = Arc::new(AtomicU8::new(0));
        let port = Port { key: key.to_string(), parser, ours, page: Arc::clone(&page), catching: Arc::clone(&self.catching), telemetry: Arc::clone(&self.telemetry) };
        let conn = midi_in
            .connect(
                &p.port,
                "sycore-z16-in",
                |_stamp, msg, port: &mut Port| {
                    if !port.parser.hardware_muted() {
                        port.receive(msg);
                    }
                },
                port,
            )
            .map_err(|e| format!("Failed to open MIDI IN '{}': {}", p.name, e))?;
        self.log(format!("MIDI IN open: {}", p.name));
        Ok(Open { key: key.to_string(), clock, transport, role, keyboard, page, conn })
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
    use crate::audio_engine::{AudioCpuConfig, AudioEngine};
    use crossbeam_channel::unbounded;
    use z16_core::drum_machine::DL_PLAY;
    use z16_core::perf_controls::CTL_MASTER;
    use z16_core::voice_engine::ChannelRuntime;

    #[test]
    fn a_profile_takes_its_controls_and_leaves_the_keys() {
        let core = Arc::new(AudioEngine::new(std::array::from_fn(|_| ChannelRuntime::default()), AudioCpuConfig::default()));
        let (tel, (tx, played), (pc, _pressed)) = (Arc::clone(&core.telemetry), unbounded(), unbounded());
        tel.midi_in_parts[0].store(1, Ordering::Relaxed);
        let catching: Arc<Mutex<Catching>> = Arc::default();
        let port = |id: Option<&str>| {
            let mut parser = MidiParser::new(tx.clone(), pc.clone(), Arc::clone(&tel));
            parser.set_port(7, PortRole { plays: true, clock: false, transport: false });
            let ours = id.map(|id| (Reader::new(&keyboards::get(std::path::Path::new("nowhere"), id).unwrap()), Hands::new(Arc::clone(&core), pc.clone(), Arc::default(), Arc::default())));
            Port { key: "keys".into(), parser, ours, page: Arc::default(), catching: Arc::clone(&catching), telemetry: Arc::clone(&tel) }
        };
        let volume = || z16_core::perf_controls::all(&core).master.value;
        // the slider of the Keystation is the master, once it has reached it
        let mut keys = port(Some("m-audio-keystation"));
        [0, 127].iter().for_each(|v| keys.receive(&[0xB0, 7, *v]));
        assert_eq!((volume(), played.try_iter().count()), (1.0, 0), "control {CTL_MASTER}");
        keys.receive(&[0x90, 60, 100]);
        assert_eq!(played.try_iter().count(), 1, "the keys play");
        // the page asks which control it is: nothing moves; another input is as always
        catching.lock().unwrap().from = Some("keys".into());
        keys.receive(&[0xB0, 7, 0]);
        assert_eq!((volume(), catching.lock().unwrap().caught.take()), (1.0, Some(Caught { note: None, cc: Some(7), channel: 1 })));
        catching.lock().unwrap().from = Some("other".into());
        // MIDI Learn comes first
        tel.dm_learn_armed.store(DL_PLAY as i32, Ordering::Relaxed);
        [1, 0].iter().for_each(|v| keys.receive(&[0xB0, 7, *v]));
        assert_eq!((volume(), tel.dm_learn_armed.load(Ordering::Relaxed)), (1.0, -1));
        // the page of the encoders; the arrows of the rack are not for the performances
        let mut daw = port(Some("mackie-control"));
        [42, 47].iter().for_each(|n| daw.receive(&[0x90, *n, 127]));
        assert_eq!((daw.page.load(Ordering::Relaxed), tel.perf_browse.load(Ordering::Relaxed), tel.rack.of_bank(0)), (1, 0, 8));
        core.set_performance(z16_core::performance::PerfConfig { enabled: true, ..core.performance() }, false);
        daw.receive(&[0x90, 47, 127]);
        assert_eq!(tel.perf_browse.load(Ordering::Relaxed), 1);
        // without a profile everything is as before
        played.try_iter().count();
        port(None).receive(&[0xB0, 7, 64]);
        assert!(played.try_iter().count() > 0);
    }

    #[test]
    fn start_and_stop_are_followed_unless_switched_off() {
        // a file of before the choice was there
        let s: MidiSettings = serde_json::from_str(r#"{"inputs":[],"clock":"Loop A"}"#).unwrap();
        assert!(!s.clock_only);
        let s = MidiSettings { clock_only: true, ..s };
        assert_eq!(serde_json::from_str::<MidiSettings>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
    }

    #[test]
    fn inputs_keep_their_identity() {
        let names = shown_names(["Launchkey MK4 49 MIDI", "2- nanoKONTROL", "3- nanoKONTROL", "  Pad "].into_iter());
        assert_eq!(names, ["Launchkey MK4 49 MIDI", "nanoKONTROL", "nanoKONTROL #2", "Pad"]);
        assert_eq!(key_of("2- nanoKONTROL"), key_of("nanokontrol"));
        assert_ne!(port_id(&key_of("nanoKONTROL")), port_id(&key_of("nanoKONTROL #2")));
    }
}
