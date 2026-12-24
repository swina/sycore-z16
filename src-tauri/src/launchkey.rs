//! Novation Launchkey MK4: while the PERFORMANCE is on, its 16 pads are the pads of the page, with
//! their colours, and its transport is the general PLAY. Nothing to learn. From the "Launchkey MK4
//! Programmer's Reference Guide" v2: a second pair of ports, "DAW mode" there, gives the control.
//! Knobs and faders stay as they are: they send their CCs from the usual port.

use crate::audio_engine::{AudioEngine, SharedTelemetry};
use crossbeam_channel::Sender;
use midir::{Ignore, MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use z16_core::lock_unpoisoned;
use z16_core::perf_view::{self, PadLook, PadView, PerfView};
use z16_core::performance::{PA_NEXT, PA_PAD, PA_PLAY, PA_PREV};
use z16_core::session::Control;

const FRAME: Duration = Duration::from_millis(25);
const LOOK_FOR_IT: Duration = Duration::from_secs(2);

const DAW_MODE_ON: [u8; 3] = [0x9F, 0x0C, 0x7F];
const DAW_MODE_OFF: [u8; 3] = [0x9F, 0x0C, 0x00];
/// Status and controller of the mode of the pads, and its value for the pads we light
const PAD_MODE: [u8; 2] = [0xB6, 0x1D];
const PADS_DAW: u8 = 2;
/// Knobs and faders on "Custom 1", as when it is switched on: DAW mode would take them too
const KNOBS_CUSTOM: [u8; 3] = [0xB6, 0x1E, 0x06];
const FADERS_CUSTOM: [u8; 3] = [0xB6, 0x1F, 0x06];
const CC_TRACK_NEXT: u8 = 102;
const CC_TRACK_PREV: u8 = 103;
const CC_PLAY: u8 = 115;
const CC_STOP: u8 = 116;
/// Notes of the two rows of pads
const ROWS: [u8; 2] = [96, 112];

/// The port that controls the surface, not the one that plays. Windows: `MIDIIN2 (Launchkey MK4 49
/// MIDI)`, `MIDIOUT2 (...`; macOS and Linux: `... DAW In` / `... DAW Out`.
pub fn is_control_port(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("launchkey") && n.contains("mk4") && (n.contains("daw") || n.contains("midiin2") || n.contains("midiout2"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum LaunchkeyState {
    Off,
    /// It waits for the PERFORMANCE to be on
    Ready,
    Active,
    /// Another program has its control port
    Busy,
}

#[derive(Debug, Clone, Serialize)]
pub struct LaunchkeyInfo {
    pub on: bool,
    pub state: LaunchkeyState,
}

const ABSENT: u8 = 0;
const READY: u8 = 1;
const ACTIVE: u8 = 2;
const BUSY: u8 = 3;

#[derive(Default)]
struct Shared {
    wanted: AtomicBool,
    retry: AtomicBool,
    quit: AtomicBool,
    state: AtomicU8,
}

#[derive(Default)]
pub struct Launchkey {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Launchkey {
    pub fn set_wanted(&self, on: bool) {
        self.shared.wanted.store(on, Ordering::Relaxed);
        self.retry();
    }

    /// Tries again a port another program had.
    pub fn retry(&self) {
        self.shared.retry.store(true, Ordering::Relaxed);
    }

    pub fn info(&self) -> Option<LaunchkeyInfo> {
        let on = self.shared.wanted.load(Ordering::Relaxed);
        let state = match self.shared.state.load(Ordering::Relaxed) {
            ABSENT => return None,
            _ if !on => LaunchkeyState::Off,
            ACTIVE => LaunchkeyState::Active,
            BUSY => LaunchkeyState::Busy,
            _ => LaunchkeyState::Ready,
        };
        Some(LaunchkeyInfo { on, state })
    }

    pub fn start(&self, core: Arc<AudioEngine>, press: Sender<Control>, drum_active: impl Fn() -> u8 + Send + 'static) {
        let shared = Arc::clone(&self.shared);
        let worker = std::thread::Builder::new().name("z16-launchkey".into()).spawn(move || run(&shared, &core, &press, drum_active));
        *lock_unpoisoned(&self.worker) = worker.ok();
    }

    pub fn stop(&self) {
        self.shared.quit.store(true, Ordering::Relaxed);
        if let Some(w) = lock_unpoisoned(&self.worker).take() {
            let _ = w.join();
        }
    }
}

fn run(shared: &Shared, core: &AudioEngine, press: &Sender<Control>, drum_active: impl Fn() -> u8) {
    let mut link: Option<Link> = None;
    let mut looked: Option<Instant> = None;
    let mut state = ABSENT;
    while !shared.quit.load(Ordering::Relaxed) {
        let view = perf_view::view(core, drum_active());
        let use_it = view.enabled && shared.wanted.load(Ordering::Relaxed);
        if !use_it {
            link = None; // gives the pads back
        }
        if shared.retry.swap(false, Ordering::Relaxed) || looked.map_or(true, |t| t.elapsed() >= LOOK_FOR_IT) || (use_it && state == READY) {
            looked = Some(Instant::now());
            let there = present();
            if !there {
                link = None;
            } else if use_it && link.is_none() {
                match Link::open(press.clone(), Arc::clone(&core.telemetry)) {
                    Ok(l) => link = Some(l),
                    Err(e) if state != BUSY => core.telemetry.push_midi_log(0, "SYS", "--".to_string(), format!("Launchkey: {e}")),
                    Err(_) => {}
                }
            }
            state = match (there, &link) {
                (false, _) => ABSENT,
                (_, Some(_)) => ACTIVE,
                _ if use_it => BUSY,
                _ => READY,
            };
        } else if link.is_none() && state == ACTIVE {
            state = READY;
        }
        if shared.state.swap(state, Ordering::Relaxed) != state {
            core.telemetry.midi_rev.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(l) = &mut link {
            if l.show(&view).is_err() {
                link = None; // unplugged
                state = READY;
                looked = Some(Instant::now());
            }
        }
        std::thread::sleep(FRAME);
    }
}

fn present() -> bool {
    MidiOutput::new("SYCORE-Z16").is_ok_and(|o| o.ports().iter().any(|p| o.port_name(p).is_ok_and(|n| is_control_port(&n))))
}

struct Link {
    out: MidiOutputConnection,
    _input: MidiInputConnection<()>,
    /// Mode of the pads, as the keyboard says: they are ours only on `PADS_DAW`
    mode: Arc<AtomicU8>,
    /// Lights as they are: the pads, then PLAY
    lights: Option<[u8; 17]>,
}

impl Link {
    fn open(press: Sender<Control>, telemetry: Arc<SharedTelemetry>) -> Result<Self, String> {
        let mut input = MidiInput::new("SYCORE-Z16").map_err(|e| e.to_string())?;
        input.ignore(Ignore::All);
        let output = MidiOutput::new("SYCORE-Z16").map_err(|e| e.to_string())?;
        let from = input.ports().into_iter().find(|p| input.port_name(p).is_ok_and(|n| is_control_port(&n))).ok_or("control port not found")?;
        let to = output.ports().into_iter().find(|p| output.port_name(p).is_ok_and(|n| is_control_port(&n))).ok_or("control port not found")?;
        let out = output.connect(&to, "sycore-z16-launchkey").map_err(|e| e.to_string())?;
        let mode = Arc::new(AtomicU8::new(PADS_DAW));
        let said = Arc::clone(&mode);
        let input = input
            .connect(
                &from,
                "sycore-z16-launchkey",
                move |_, msg, _| match read(msg) {
                    Some(Event::PadMode(m)) => said.store(m, Ordering::Relaxed),
                    Some(Event::Stop) if !telemetry.perf_playing.load(Ordering::Relaxed) => {}
                    Some(Event::Stop) => drop(press.try_send(Control::Perform(PA_PLAY))),
                    Some(Event::Press(action)) => drop(press.try_send(Control::Perform(action))),
                    None => {}
                },
                (),
            )
            .map_err(|e| e.to_string())?;
        let mut link = Self { out, _input: input, mode, lights: None };
        for m in [DAW_MODE_ON, KNOBS_CUSTOM, FADERS_CUSTOM] {
            link.out.send(&m).map_err(|e| e.to_string())?;
        }
        Ok(link)
    }

    fn show(&mut self, view: &PerfView) -> Result<(), midir::SendError> {
        if self.mode.load(Ordering::Relaxed) != PADS_DAW {
            self.lights = None; // all of them again when the pads come back
            return Ok(());
        }
        let new = lights(view);
        for (i, &c) in new.iter().enumerate() {
            if self.lights.map_or(true, |old| old[i] != c) {
                self.out.send(&light(i, c))?;
            }
        }
        self.lights = Some(new);
        Ok(())
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.out.send(&DAW_MODE_OFF);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Press(u8),
    Stop,
    PadMode(u8),
}

fn read(msg: &[u8]) -> Option<Event> {
    let &[status, a, b] = msg else { return None };
    match status {
        0x90 if b > 0 => {
            let row = ROWS.iter().position(|r| (*r..r + 8).contains(&a))?;
            Some(Event::Press(PA_PAD + row as u8 * 8 + a - ROWS[row]))
        }
        _ if [status, a] == PAD_MODE => Some(Event::PadMode(b)),
        0xB0 | 0xBF if b > 0 => match a {
            CC_PLAY => Some(Event::Press(PA_PLAY)),
            CC_STOP => Some(Event::Stop),
            CC_TRACK_PREV => Some(Event::Press(PA_PREV)),
            CC_TRACK_NEXT => Some(Event::Press(PA_NEXT)),
            _ => None,
        },
        _ => None,
    }
}

/// Colours (of the keyboard's palette) of the 16 pads, then the brightness of PLAY.
fn lights(view: &PerfView) -> [u8; 17] {
    // the pads that wait blink with the beat; the keyboard's own blinking needs a clock
    let dark = view.pos / 2 % 2 == 1;
    std::array::from_fn(|i| match view.pads.get(i) {
        Some(p) if p.waits && dark => 0,
        Some(p) => colour(p),
        None => if view.playing { 127 } else { 24 },
    })
}

/// As on the page; the selected part is brighter, there is no rim here.
fn colour(p: &PadView) -> u8 {
    match (p.look, p.selected) {
        (PadLook::Free, _) => 0,
        (PadLook::Filled, _) => 47,
        (PadLook::Off, false) => 43,
        (PadLook::Off, true) => 41,
        (PadLook::Ready, false) => 15,
        (PadLook::Ready, true) => 13,
        (PadLook::On, false) => 23,
        (PadLook::On, true) => 21,
        (PadLook::Loop, _) => 9,
        (PadLook::Once, _) => 3,
    }
}

fn light(i: usize, value: u8) -> [u8; 3] {
    match i {
        0..=15 => [0x90, ROWS[i / 8] + (i % 8) as u8, value],
        _ => [0xB3, CC_PLAY, value],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_messages() {
        for n in ["MIDIIN2 (Launchkey MK4 49 MIDI)", "2- MIDIIN2 (Launchkey MK4 49 MIDI", "MIDIOUT2 (Launchkey MK4 49 MIDI", "Launchkey MK4 49 DAW Out"] {
            assert!(is_control_port(n), "{n}");
        }
        assert!(!is_control_port("Launchkey MK4 49 MIDI") && !is_control_port("MIDIIN2 (Other)"));
        assert_eq!(read(&[0x90, 96, 80]), Some(Event::Press(PA_PAD)));
        assert_eq!(read(&[0x90, 119, 1]), Some(Event::Press(PA_PAD + 15)));
        assert_eq!((read(&[0x90, 96, 0]), read(&[0x90, 104, 9]), read(&[0xB0, CC_PLAY, 0])), (None, None, None));
        assert_eq!((read(&[0xB0, CC_PLAY, 127]), read(&[0xBF, CC_STOP, 127])), (Some(Event::Press(PA_PLAY)), Some(Event::Stop)));
        // an answer about a setting has the same number as a button, on another channel
        assert_eq!((read(&[0xB6, CC_TRACK_NEXT, 1]), read(&[0xB6, 0x1D, 1])), (None, Some(Event::PadMode(1))));
        assert_eq!((light(0, 5), light(15, 5), light(16, 5)), ([0x90, 96, 5], [0x90, 119, 5], [0xB3, 115, 5]));
        let mut v = PerfView { playing: true, ..PerfView::default() };
        v.pads[2] = PadView { look: PadLook::On, waits: true, selected: true };
        assert_eq!((lights(&v)[2], lights(&v)[3], lights(&v)[16]), (21, 0, 127));
        v.pos = 2;
        assert_eq!(lights(&v)[2], 0);
    }

    /// With the keyboard connected: `cargo test launchkey -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn the_keyboard_answers() {
        let input = MidiInput::new("z16-test").unwrap();
        let output = MidiOutput::new("z16-test").unwrap();
        for p in input.ports() { println!("in  {:?}", input.port_name(&p)); }
        for p in output.ports() { println!("out {:?}", output.port_name(&p)); }
        let from = input.ports().into_iter().find(|p| is_control_port(&input.port_name(p).unwrap())).expect("in");
        let to = output.ports().into_iter().find(|p| is_control_port(&output.port_name(p).unwrap())).expect("out");
        let _i = input.connect(&from, "t", |_, m, _| println!("   <- {m:02X?}"), ()).unwrap();
        let mut o = output.connect(&to, "t").unwrap();
        let mut say = |what: &str, m: &[u8]| {
            println!("{what} {m:02X?}");
            o.send(m).unwrap();
            std::thread::sleep(Duration::from_millis(250));
        };
        say("settings on", &[0x9F, 0x0B, 0x7F]);
        for c in [0x1D, 0x1E, 0x1F] { say("mode?", &[0xB7, c, 0]); }
        say("DAW on", &DAW_MODE_ON);
        for c in [0x1D, 0x1E, 0x1F] { say("mode?", &[0xB7, c, 0]); }
        say("knobs", &KNOBS_CUSTOM);
        say("faders", &FADERS_CUSTOM);
        for c in [0x1D, 0x1E, 0x1F] { say("mode?", &[0xB7, c, 0]); }
        for i in 0..16 { o.send(&light(i, [41, 13, 21, 9, 3, 47, 43, 23][i % 8])).unwrap(); }
        std::thread::sleep(Duration::from_millis(1500));
        let mut say = |what: &str, m: &[u8]| {
            println!("{what} {m:02X?}");
            o.send(m).unwrap();
            std::thread::sleep(Duration::from_millis(250));
        };
        say("DAW off", &DAW_MODE_OFF);
        for c in [0x1D, 0x1E, 0x1F] { say("mode?", &[0xB7, c, 0]); }
        say("settings off", &[0x9F, 0x0B, 0x00]);
    }
}
