//! Novation Launchkey MK4: while the PERFORMANCE is on, its 16 pads are the pads of the page, with
//! their colours, its transport is the general PLAY, the buttons under the faders are the stages (the
//! ninth is STORE), the faders the volumes and the encoders the parameters of the selected part, with
//! their names and values on its display. Nothing to learn. From the "Launchkey MK4
//! Programmer's Reference Guide" v2: a second pair of ports, "DAW mode" there, gives the control.
//! In the Custom modes the encoders send their CCs from the usual port, as without this.

use crate::audio_engine::AudioEngine;
use crossbeam_channel::Sender;
use midir::{Ignore, MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use z16_core::lock_unpoisoned;
use z16_core::perf_controls::{self, KnobPage, CTL_MASTER, ENCODERS, KNOBS, PAD_CTLS};
use z16_core::perf_view::{self, PadLook, PadView, PerfView, StageLook};
use z16_core::performance::{PA_NEXT, PA_PAD, PA_PLAY, PA_PREV, PA_STAGE, PERF_PADS};
use z16_core::session::Control;

const FRAME: Duration = Duration::from_millis(25);
const LOOK_FOR_IT: Duration = Duration::from_secs(2);

const DAW_MODE_ON: [u8; 3] = [0x9F, 0x0C, 0x7F];
const DAW_MODE_OFF: [u8; 3] = [0x9F, 0x0C, 0x00];
/// Status and controller of the mode of the pads, and its value for the pads we light
const PAD_MODE: [u8; 2] = [0xB6, 0x1D];
const PADS_DAW: u8 = 2;
/// Asked for all the same: another program may have left it in DAW mode, with other choices
const PADS_OURS: [u8; 3] = [0xB6, 0x1D, PADS_DAW];
const FADERS_VOLUME: [u8; 3] = [0xB6, 0x1F, 0x01];
/// Status and controller of the mode of the encoders; "Plugin" is the selected part
const KNOB_MODE: [u8; 2] = [0xB6, 0x1E];
const KNOBS_PLUGIN: [u8; 3] = [0xB6, 0x1E, 0x02];
const CC_KNOBS: u8 = 21;
/// Displays: the one always there; those of encoders and faders have the number of their CC
const SCREEN: u8 = 0x20;
/// Title, name and value, shown by itself when the control moves or is touched
const THREE_LINES: u8 = 0x62;
/// Status and controller of the mode of the faders: their buttons lose the lights when it changes
const FADER_MODE: [u8; 2] = [0xB6, 0x1F];
/// The nine faders, and the buttons under them
const CC_FADERS: u8 = 5;
const CC_FADER_BUTTONS: u8 = 37;
const FADERS: usize = 9;
const CC_TRACK_NEXT: u8 = 102;
const CC_TRACK_PREV: u8 = 103;
/// The two buttons beside the pads: the performance before and after
const CC_UP: u8 = 106;
const CC_DOWN: u8 = 107;
/// The two beside the encoders: the preset before and after. The guide has 51 and 52, but writes 55 and
/// 56 in one of its two pictures of the Mini
const CC_PRESET_PREV: [u8; 2] = [51, 55];
const CC_PRESET_NEXT: [u8; 2] = [52, 56];
const CC_PLAY: u8 = 115;
const CC_STOP: u8 = 116;
const CC_REC: u8 = 117;
/// Notes of the two rows of pads
const ROWS: [u8; 2] = [96, 112];

/// The performance chosen is loaded when the buttons rest for this time: the ones passed by are not.
const CHOSEN: Duration = Duration::from_millis(800);
const NOTICE: Duration = Duration::from_millis(1500);

/// What the keyboard needs of the app.
pub trait App: Send + 'static {
    /// Name of a pattern of the Drum Machine
    fn pattern(&self, i: usize) -> String;
    /// The saved performances, in the order of the list
    fn performances(&self) -> Vec<String>;
    /// Puts one on; returns when it is ready
    fn load(&self, name: &str);
}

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

    pub fn start(&self, core: Arc<AudioEngine>, press: Sender<Control>, app: impl App) {
        let shared = Arc::clone(&self.shared);
        let worker = std::thread::Builder::new().name("z16-launchkey".into()).spawn(move || run(&shared, &core, &press, &app));
        *lock_unpoisoned(&self.worker) = worker.ok();
    }

    pub fn stop(&self) {
        self.shared.quit.store(true, Ordering::Relaxed);
        if let Some(w) = lock_unpoisoned(&self.worker).take() {
            let _ = w.join();
        }
    }
}

fn run(shared: &Shared, core: &Arc<AudioEngine>, press: &Sender<Control>, app: &impl App) {
    let mut link: Option<Link> = None;
    let mut looked: Option<Instant> = None;
    let mut state = ABSENT;
    while !shared.quit.load(Ordering::Relaxed) {
        let view = perf_view::view(core);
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
                match Link::open(press.clone(), Arc::clone(core)) {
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
            let r = core.recorder().status();
            let rec = if !r.recording { RecLook::Off } else if r.waiting { RecLook::Waits } else { RecLook::On };
            if l.show(&view, rec).and_then(|_| l.show_controls(core, app)).is_err() {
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
    since: Instant,
    /// The buttons under the faders must be lit again
    repaint: Arc<AtomicBool>,
    /// Mode of the encoders, and where each of them is for the keyboard (255: to be told)
    knob_mode: Arc<AtomicU8>,
    knobs: Arc<[AtomicU8; KNOBS]>,
    /// Presses of the buttons beside the pads not seen yet (down: +1), and what they are choosing
    steps: Arc<AtomicI32>,
    browse: Browse,
    /// Header of its messages: the Mini has another one
    header: [u8; 6],
    /// Texts as they are on the displays: (display, line)
    texts: HashMap<(u8, u8), String>,
    /// Lights as they are
    lights: Option<[u8; LIGHTS]>,
}

/// The pads, PLAY, the buttons under the faders, REC
const LIGHTS: usize = 16 + 1 + FADERS + 1;
const REC_LIGHT: usize = LIGHTS - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecLook {
    Off,
    /// Begins with PLAY: blinks
    Waits,
    On,
}

impl Link {
    fn open(press: Sender<Control>, core: Arc<AudioEngine>) -> Result<Self, String> {
        let mut input = MidiInput::new("SYCORE-Z16").map_err(|e| e.to_string())?;
        input.ignore(Ignore::All);
        let output = MidiOutput::new("SYCORE-Z16").map_err(|e| e.to_string())?;
        let from = input.ports().into_iter().find(|p| input.port_name(p).is_ok_and(|n| is_control_port(&n))).ok_or("control port not found")?;
        let to = output.ports().into_iter().find(|p| output.port_name(p).is_ok_and(|n| is_control_port(&n))).ok_or("control port not found")?;
        let mini = output.port_name(&to).is_ok_and(|n| n.to_lowercase().contains("mini"));
        let out = output.connect(&to, "sycore-z16-launchkey").map_err(|e| e.to_string())?;
        let mode = Arc::new(AtomicU8::new(PADS_DAW));
        let said = Arc::clone(&mode);
        let repaint = Arc::new(AtomicBool::new(false));
        let faders_moved = Arc::clone(&repaint);
        let mut hands = [None; FADERS];
        let knob_mode = Arc::new(AtomicU8::new(KNOBS_PLUGIN[2]));
        let knobs: Arc<[AtomicU8; KNOBS]> = Arc::new(std::array::from_fn(|_| AtomicU8::new(255)));
        let (their_mode, turned) = (Arc::clone(&knob_mode), Arc::clone(&knobs));
        let steps = Arc::new(AtomicI32::new(0));
        let stepped = Arc::clone(&steps);
        let input = input
            .connect(
                &from,
                "sycore-z16-launchkey",
                move |_, msg, _| match read(msg) {
                    Some(Event::PadMode(m)) => said.store(m, Ordering::Relaxed),
                    Some(Event::FaderMode) => faders_moved.store(true, Ordering::Relaxed),
                    Some(Event::KnobMode(m)) => {
                        their_mode.store(m, Ordering::Relaxed);
                        turned.iter().for_each(|k| k.store(255, Ordering::Relaxed));
                    }
                    Some(Event::Knob(i, v)) => {
                        if let Some(page) = knob_page(their_mode.load(Ordering::Relaxed)) {
                            turned[i].store(v, Ordering::Relaxed);
                            perf_controls::set_knob(&core, page, i, v as f32 / 127.0);
                        }
                    }
                    Some(Event::Rec) => drop(core.telemetry.perf_rec.fetch_add(1, Ordering::Relaxed)),
                    Some(Event::Preset(by)) => drop(core.telemetry.perf_preset.fetch_add(by, Ordering::Relaxed)),
                    Some(Event::Step(by)) => drop(stepped.fetch_add(by, Ordering::Relaxed)),
                    Some(Event::Fader(i, v)) => move_fader(&core, i, v, &mut hands[i]),
                    Some(Event::Stop) if !core.telemetry.perf_playing.load(Ordering::Relaxed) => {}
                    Some(Event::Stop) => drop(press.try_send(Control::Perform(PA_PLAY))),
                    Some(Event::Press(action)) => drop(press.try_send(Control::Perform(action))),
                    None => {}
                },
                (),
            )
            .map_err(|e| e.to_string())?;
        let mut link = Self { out, _input: input, mode, since: Instant::now(), repaint, knob_mode, knobs, steps, browse: Browse::default(), header: [0xF0, 0x00, 0x20, 0x29, 0x02, if mini { 0x13 } else { 0x14 }], texts: HashMap::new(), lights: None };
        for m in [DAW_MODE_ON, PADS_OURS, FADERS_VOLUME, KNOBS_PLUGIN] {
            link.out.send(&m).map_err(|e| e.to_string())?;
        }
        Ok(link)
    }

    fn show(&mut self, view: &PerfView, rec: RecLook) -> Result<(), midir::SendError> {
        if self.mode.load(Ordering::Relaxed) != PADS_DAW {
            self.lights = None; // all of them again when the pads come back
            return Ok(());
        }
        if self.repaint.swap(false, Ordering::Relaxed) {
            self.lights = None;
        }
        let new = lights(view, rec, self.since.elapsed().as_millis() / 250 % 2 == 1);
        for (i, &c) in new.iter().enumerate() {
            if self.lights.map_or(true, |old| old[i] != c) {
                self.out.send(&light(i, c))?;
            }
        }
        self.lights = Some(new);
        Ok(())
    }
}

impl Link {
    /// Tells the encoders where they are, so that they go on from there, and writes the displays.
    fn show_controls(&mut self, core: &AudioEngine, app: &impl App) -> Result<(), midir::SendError> {
        if let Some(page) = knob_page(self.knob_mode.load(Ordering::Relaxed)) {
            for (i, knob) in perf_controls::knobs(core, page).iter().enumerate() {
                let Some(k) = knob else {
                    self.write(CC_KNOBS + i as u8, ["-", "-", ""])?;
                    continue;
                };
                let v = (k.value * 127.0).round() as u8;
                // one step apart is rounding: corrected, the encoder would stick there under the fingers
                if self.knobs[i].load(Ordering::Relaxed).abs_diff(v) > 1 {
                    self.knobs[i].store(v, Ordering::Relaxed);
                    self.out.send(&[0xBF, CC_KNOBS + i as u8, v])?;
                }
                self.write(CC_KNOBS + i as u8, [&k.part, k.param.name(), &k.text])?;
            }
        }
        for i in 0..FADERS {
            let volume = perf_controls::volume_of(core, (i < PERF_PADS).then_some(i));
            let title = if i < PERF_PADS { format!("Pad {}", i + 1) } else { "Master".into() };
            let value = volume.map_or(String::new(), |v| format!("{:.0}%", v * 140.0));
            self.write(CC_FADERS + i as u8, [&title, "Volume", &value])?;
        }
        let [name, part, playing] = perf_view::titles(core, |i| app.pattern(i));
        let steps = self.steps.swap(0, Ordering::Relaxed);
        let running = core.telemetry.perf_playing.load(Ordering::Relaxed);
        match self.browse.tick(steps, running, &name, Instant::now(), || app.performances()) {
            Browsing::No => self.write(SCREEN, [&name, &part, &playing]),
            Browsing::Playing => self.write(SCREEN, [&name, "Stop first,", "then change performance"]),
            Browsing::Shows(chosen, place) => self.write(SCREEN, [&chosen, &place, ""]),
            Browsing::Load(chosen) => {
                self.write(SCREEN, [&chosen, "Loading...", ""])?;
                app.load(&chosen);
                self.steps.store(0, Ordering::Relaxed);
                Ok(())
            }
        }
    }

    /// Three lines of a display: only what changes is sent.
    fn write(&mut self, display: u8, lines: [&str; 3]) -> Result<(), midir::SendError> {
        if !self.texts.contains_key(&(display, 0)) {
            self.sysex(&[0x04, display, THREE_LINES])?;
        }
        let mut changed = false;
        for (i, line) in lines.into_iter().enumerate() {
            let line = ascii(line);
            let key = (display, i as u8);
            if self.texts.get(&key) != Some(&line) {
                self.sysex(&[&[0x06, display, i as u8], line.as_bytes()].concat())?;
                self.texts.insert(key, line);
                changed = true;
            }
        }
        if changed && display == SCREEN {
            self.sysex(&[0x04, SCREEN, 0x7F])?;
        }
        Ok(())
    }

    fn sysex(&mut self, body: &[u8]) -> Result<(), midir::SendError> {
        self.out.send(&[&self.header[..], body, &[0xF7]].concat())
    }
}

/// The choice of a performance with the two buttons beside the pads.
#[derive(Default)]
struct Browse {
    names: Vec<String>,
    /// The one shown, and since when
    at: Option<(usize, Instant)>,
    refused: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
enum Browsing {
    No,
    /// Not while playing: loading stops everything
    Playing,
    /// Its name, and its place in the list
    Shows(String, String),
    Load(String),
}

impl Browse {
    fn tick(&mut self, steps: i32, playing: bool, now: &str, time: Instant, list: impl FnOnce() -> Vec<String>) -> Browsing {
        if playing {
            self.at = None;
            if steps != 0 {
                self.refused = Some(time);
            }
            return match self.refused {
                Some(t) if time - t < NOTICE => Browsing::Playing,
                _ => Browsing::No,
            };
        }
        self.refused = None;
        if steps != 0 {
            let from = match self.at {
                Some((i, _)) => i as i32,
                None => {
                    self.names = list();
                    // one that is not saved comes before the first
                    self.names.iter().position(|n| n == now).map_or(if steps > 0 { -1 } else { 0 }, |i| i as i32)
                }
            };
            if self.names.is_empty() {
                return Browsing::No;
            }
            self.at = Some(((from + steps).rem_euclid(self.names.len() as i32) as usize, time));
        }
        let Some((i, since)) = self.at else { return Browsing::No };
        if time - since < CHOSEN {
            return Browsing::Shows(self.names[i].clone(), format!("{} / {}", i + 1, self.names.len()));
        }
        self.at = None;
        // back where it was: nothing to do
        if self.names[i] == now { Browsing::No } else { Browsing::Load(self.names[i].clone()) }
    }
}

/// The display has no other characters.
fn ascii(text: &str) -> String {
    text.chars().filter_map(|c| match c {
        ' '..='~' => Some(c),
        'à' | 'á' | 'ä' | 'â' => Some('a'),
        'è' | 'é' | 'ë' | 'ê' => Some('e'),
        'ì' | 'í' | 'ï' => Some('i'),
        'ò' | 'ó' | 'ö' => Some('o'),
        'ù' | 'ú' | 'ü' => Some('u'),
        '·' | '–' | '—' => Some('-'),
        _ => None,
    }).take(32).collect()
}

/// What the encoders move in each of their modes; not ours in the others (Transport, Custom).
fn knob_page(mode: u8) -> Option<KnobPage> {
    match mode {
        1 => Some(KnobPage::Pan),
        2 => Some(KnobPage::Part),
        4 => Some(KnobPage::Reverb),
        _ => None,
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
    Rec,
    PadMode(u8),
    FaderMode,
    KnobMode(u8),
    Knob(usize, u8),
    /// Another performance: the next (1) or the one before (-1)
    Step(i32),
    /// Another preset on the selected part, in the same way
    Preset(i32),
    /// Which one, and where it is
    Fader(usize, u8),
}

/// A fader does nothing until it reaches the volume there is: the sound never jumps.
fn move_fader(core: &AudioEngine, i: usize, v: u8, hand: &mut Option<u8>) {
    let pad = (i < PERF_PADS).then_some(i);
    let Some(now) = perf_controls::volume_of(core, pad) else { return };
    let was = hand.replace(v);
    if takes_hold(was, v, now * 127.0) {
        let ctl = pad.map_or(CTL_MASTER, |p| (p * PAD_CTLS + ENCODERS) as u8);
        perf_controls::set(core, ctl, v as f32 / 127.0);
        core.telemetry.perf_ctl_rev.fetch_add(1, Ordering::Relaxed);
    }
}

fn takes_hold(was: Option<u8>, v: u8, now: f32) -> bool {
    let v = v as f32;
    let was = was.map_or(v, |w| w as f32);
    (was.min(v) - 2.0..=was.max(v) + 2.0).contains(&now)
}

fn read(msg: &[u8]) -> Option<Event> {
    let &[status, a, b] = msg else { return None };
    match status {
        0x90 if b > 0 => {
            let row = ROWS.iter().position(|r| (*r..r + 8).contains(&a))?;
            Some(Event::Press(PA_PAD + row as u8 * 8 + a - ROWS[row]))
        }
        _ if [status, a] == PAD_MODE => Some(Event::PadMode(b)),
        _ if [status, a] == FADER_MODE => Some(Event::FaderMode),
        _ if [status, a] == KNOB_MODE => Some(Event::KnobMode(b)),
        0xBF if (CC_KNOBS..CC_KNOBS + KNOBS as u8).contains(&a) => Some(Event::Knob((a - CC_KNOBS) as usize, b)),
        0xBF if (CC_FADERS..CC_FADERS + FADERS as u8).contains(&a) => Some(Event::Fader((a - CC_FADERS) as usize, b)),
        0xB0 | 0xBF if b > 0 => match a {
            CC_PLAY => Some(Event::Press(PA_PLAY)),
            CC_STOP => Some(Event::Stop),
            CC_REC => Some(Event::Rec),
            _ if CC_PRESET_PREV.contains(&a) => Some(Event::Preset(-1)),
            _ if CC_PRESET_NEXT.contains(&a) => Some(Event::Preset(1)),
            CC_UP => Some(Event::Step(-1)),
            CC_DOWN => Some(Event::Step(1)),
            CC_TRACK_PREV => Some(Event::Press(PA_PREV)),
            CC_TRACK_NEXT => Some(Event::Press(PA_NEXT)),
            // the ninth is STORE, which comes after the stages
            _ if (CC_FADER_BUTTONS..CC_FADER_BUTTONS + FADERS as u8).contains(&a) => Some(Event::Press(PA_STAGE + a - CC_FADER_BUTTONS)),
            _ => None,
        },
        _ => None,
    }
}

/// Colours (of the keyboard's palette), but for PLAY and REC: their brightness. `flash`: for what blinks also
/// with the transport stopped.
fn lights(view: &PerfView, rec: RecLook, flash: bool) -> [u8; LIGHTS] {
    // the pads that wait blink with the beat; the keyboard's own blinking needs a clock
    let dark = view.pos / 2 % 2 == 1;
    std::array::from_fn(|i| match view.pads.get(i) {
        Some(p) if p.waits && dark => 0,
        Some(p) => colour(p),
        None if i == 16 => if view.playing { 127 } else { 24 },
        None if i == REC_LIGHT => match rec {
            RecLook::On => 127,
            RecLook::Waits if !flash => 127,
            _ => 24,
        },
        None => match view.stages.get(i - 17) {
            None if view.storing && !flash => 5,
            None => 1,
            Some(StageLook::Empty) if view.storing && !flash => 1,
            Some(StageLook::Empty) => 0,
            Some(StageLook::Stored) => 51,
            Some(StageLook::Coming) if dark => 0,
            Some(StageLook::Edited) if flash => 51,
            Some(StageLook::Coming | StageLook::Current | StageLook::Edited) => 53,
        },
    })
}

/// As on the page. The selected part is red, darker when it is off.
fn colour(p: &PadView) -> u8 {
    match (p.look, p.selected) {
        (PadLook::Free, _) => 0,
        (PadLook::Filled, _) => 47,
        (PadLook::Off, true) => 7,
        (PadLook::Ready | PadLook::On, true) => 5,
        (PadLook::Off, false) => 41,
        (PadLook::Ready, false) => 13,
        (PadLook::On, false) => 21,
        (PadLook::Loop, _) => 9,
        (PadLook::Once, _) => 3,
    }
}

fn light(i: usize, value: u8) -> [u8; 3] {
    match i {
        0..=15 => [0x90, ROWS[i / 8] + (i % 8) as u8, value],
        16 => [0xB3, CC_PLAY, value],
        REC_LIGHT => [0xB3, CC_REC, value],
        _ => [0xB0, CC_FADER_BUTTONS + (i - 17) as u8, value],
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
        let on = |v: &PerfView, i: usize| lights(v, RecLook::Off, false)[i];
        assert_eq!((on(&v, 2), on(&v, 3), on(&v, 16)), (5, 0, 127));
        v.pos = 2;
        assert_eq!(on(&v, 2), 0);
        // under the faders: stages 1-8, then STORE
        v.stages[7] = StageLook::Current;
        assert_eq!((on(&v, 17), on(&v, 24), on(&v, 25)), (0, 53, 1));
        // changed since: between bright and stored, also when stopped
        v.stages[7] = StageLook::Edited;
        assert_eq!([false, true].map(|flash| lights(&v, RecLook::Off, flash)[24]), [53, 51]);
        v.storing = true;
        assert_eq!((on(&v, 17), on(&v, 25)), (1, 5));
        assert_eq!((light(17, 9), light(25, 9)), ([0xB0, 37, 9], [0xB0, 45, 9]));
        assert_eq!(read(&[0xBF, 37, 127]), Some(Event::Press(PA_STAGE)));
        assert_eq!(read(&[0xBF, 45, 127]), Some(Event::Press(z16_core::performance::PA_STORE)));
        assert_eq!((read(&[0xBF, 37, 0]), read(&[0xBF, 13, 0]), read(&[0xB6, 0x1F, 1])), (None, Some(Event::Fader(8, 0)), Some(Event::FaderMode)));
        assert_eq!((read(&[0xBF, 28, 7]), read(&[0xB6, 0x1E, 6])), (Some(Event::Knob(7, 7)), Some(Event::KnobMode(6))));
        assert_eq!((knob_page(2), knob_page(6)), (Some(KnobPage::Part), None));
        // REC: bright while it records, blinks while it waits for PLAY
        assert_eq!((read(&[0xB0, 117, 127]), read(&[0xB0, 117, 0]), light(REC_LIGHT, 9)), (Some(Event::Rec), None, [0xB3, 117, 9]));
        let rec = |r, flash| lights(&v, r, flash)[REC_LIGHT];
        assert_eq!((rec(RecLook::Off, false), rec(RecLook::On, true), rec(RecLook::Waits, false), rec(RecLook::Waits, true)), (24, 127, 127, 24));
        assert_eq!(ascii("Città · 1×"), "Citta - 1");
        // a fader waits for the volume to come under it, then moves it
        assert!(!takes_hold(None, 10, 90.0) && !takes_hold(Some(10), 60, 90.0) && takes_hold(Some(60), 100, 90.0) && takes_hold(Some(100), 101, 100.0));
    }

    #[test]
    fn the_buttons_beside_the_pads_choose_a_performance() {
        assert_eq!((read(&[0xB0, 51, 127]), read(&[0xB0, 52, 127]), read(&[0xB0, 52, 0])), (Some(Event::Preset(-1)), Some(Event::Preset(1)), None));
        assert_eq!((read(&[0xB0, 106, 127]), read(&[0xB0, 107, 127]), read(&[0xB0, 107, 0])), (Some(Event::Step(-1)), Some(Event::Step(1)), None));
        let list = || ["A", "B", "C"].map(String::from).to_vec();
        let shows = |n: &str, i: usize| Browsing::Shows(n.into(), format!("{i} / 3"));
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        let mut b = Browse::default();
        assert_eq!(b.tick(0, false, "B", t, list), Browsing::No);
        // two steps on, round the end: loaded once, after a rest
        assert_eq!(b.tick(1, false, "B", t, list), shows("C", 3));
        assert_eq!(b.tick(1, false, "B", ms(700), list), shows("A", 1));
        assert_eq!(b.tick(0, false, "B", ms(1400), list), shows("A", 1));
        assert_eq!(b.tick(0, false, "B", ms(1500), list), Browsing::Load("A".into()));
        assert_eq!(b.tick(0, false, "A", ms(1600), list), Browsing::No);
        // back to where it was: not loaded again
        assert_eq!(b.tick(-1, false, "A", ms(2000), list), shows("C", 3));
        assert_eq!(b.tick(1, false, "A", ms(2100), list), shows("A", 1));
        assert_eq!(b.tick(0, false, "A", ms(3000), list), Browsing::No);
        // one never saved, and an empty list
        assert_eq!(b.tick(1, false, "new", ms(3000), list), shows("A", 1));
        assert_eq!(Browse::default().tick(-1, false, "new", t, list), shows("C", 3));
        assert_eq!(Browse::default().tick(1, false, "", t, Vec::new), Browsing::No);
        // PLAY calls it off, and while playing nothing is loaded
        assert_eq!(b.tick(0, true, "new", ms(3100), list), Browsing::No);
        assert_eq!(b.tick(1, true, "new", ms(3200), list), Browsing::Playing);
        assert_eq!(b.tick(0, true, "new", ms(5000), list), Browsing::No);
        assert_eq!(b.tick(0, false, "new", ms(9000), list), Browsing::No);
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
        say("knobs", &KNOBS_PLUGIN);
        say("knob at", &[0xBF, CC_KNOBS, 64]);
        say("display", &[0xF0, 0x00, 0x20, 0x29, 0x02, 0x14, 0x04, SCREEN, THREE_LINES, 0xF7]);
        for (i, t) in ["SY.CORE Z-16", "Display", "OK"].iter().enumerate() {
            say("text", &[&[0xF0, 0x00, 0x20, 0x29, 0x02, 0x14, 0x06, SCREEN, i as u8], t.as_bytes(), &[0xF7]].concat());
        }
        say("show", &[0xF0, 0x00, 0x20, 0x29, 0x02, 0x14, 0x04, SCREEN, 0x7F, 0xF7]);
        for c in [0x1D, 0x1E, 0x1F] { say("mode?", &[0xB7, c, 0]); }
        for i in 0..LIGHTS { o.send(&light(i, [41, 13, 21, 9, 3, 47, 5, 53][i % 8])).unwrap(); }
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
