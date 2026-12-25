//! The setlist: tracks one after the other with a crossfade, each with the performance to play over
//! it. [`Control`] decides, on its own thread; what is heard is in [`crate::player`].

use crate::player::{length, Cmd, Cue, Deck, Remote, DUCK};
use crossbeam_channel::{unbounded, RecvTimeoutError, Sender};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use z16_core::lock_unpoisoned;
use z16_core::performance::PERF_STAGES;
use z16_core::performance_store::clean_name;
use z16_core::shared_file::write_atomic;

const CURRENT_FILE: &str = "setlist.json";
const DIR: &str = "setlists";
const MAX_FADE: f32 = 30.0;
/// The next track is opened this long before it is needed
const AHEAD: f64 = 8.0;
/// Its performance is put on this long before the crossfade
const PERF_AHEAD: f64 = 0.3;
/// PREV goes back to the beginning of the track after this, before it to the one before
const RESTART: f64 = 3.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: u32,
    /// `None`: only a performance
    pub file: Option<PathBuf>,
    pub title: String,
    pub seconds: f64,
    pub performance: Option<String>,
    /// Recalled before it begins (0..=7)
    pub stage: Option<u8>,
    /// The performance starts with the track, so many seconds after its beginning
    pub play: bool,
    pub play_after: f64,
    pub volume: f32,
    /// Crossfade into it, in seconds (`None`: the one of the setlist)
    pub fade: Option<f32>,
    /// At its end the setlist stops
    pub stop: bool,
}

impl Default for Item {
    fn default() -> Self {
        Self { id: 0, file: None, title: String::new(), seconds: 0.0, performance: None, stage: None, play: false, play_after: 0.0, volume: 1.0, fade: None, stop: false }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Setlist {
    pub name: String,
    /// Crossfade in seconds, 0 = one right after the other
    pub fade: f32,
    pub items: Vec<Item>,
}

fn finite(x: f64, max: f64) -> f64 {
    if x.is_finite() { x.clamp(0.0, max) } else { 0.0 }
}

impl Setlist {
    pub fn sanitize(mut self) -> Self {
        self.fade = finite(self.fade as f64, MAX_FADE as f64) as f32;
        let mut top = self.items.iter().map(|i| i.id).max().unwrap_or(0);
        let mut seen = std::collections::HashSet::new();
        for i in &mut self.items {
            if i.id == 0 || !seen.insert(i.id) {
                top += 1;
                i.id = top;
                seen.insert(top);
            }
            i.seconds = finite(i.seconds, 1e6);
            i.play_after = finite(i.play_after, 3600.0);
            i.volume = finite(i.volume as f64, 1.5) as f32;
            i.fade = i.fade.map(|f| finite(f as f64, MAX_FADE as f64) as f32);
            i.stage = i.stage.filter(|s| (*s as usize) < PERF_STAGES);
        }
        self
    }

    fn at(&self, id: u32) -> Option<usize> {
        self.items.iter().position(|i| i.id == id)
    }

    fn fade_into(&self, i: &Item) -> f64 {
        i.fade.unwrap_or(self.fade) as f64
    }
}

// ==================== FILES ====================

pub fn load_current(app_dir: &Path) -> Setlist {
    std::fs::read_to_string(app_dir.join(CURRENT_FILE)).ok().and_then(|t| serde_json::from_str::<Setlist>(&t).ok()).unwrap_or_default().sanitize()
}

pub fn save_current(app_dir: &Path, list: &Setlist) -> Result<(), String> {
    write(&app_dir.join(CURRENT_FILE), list)
}

fn write(path: &Path, list: &Setlist) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    write_atomic(path, json).map_err(|e| format!("Failed to save the setlist: {e}"))
}

fn named(app_dir: &Path, name: &str) -> Result<PathBuf, String> {
    let name = clean_name(name).map_err(|_| "Name the setlist".to_string())?;
    Ok(app_dir.join(DIR).join(format!("{name}.json")))
}

pub fn names(app_dir: &Path) -> Vec<String> {
    let files = std::fs::read_dir(app_dir.join(DIR)).into_iter().flatten().flatten().map(|e| e.path());
    let mut names: Vec<String> = files.filter(|p| p.extension().is_some_and(|x| x == "json")).filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// Writes the setlist under `name` and gives it back with it.
pub fn save(app_dir: &Path, name: &str, list: Setlist) -> Result<Setlist, String> {
    let list = Setlist { name: clean_name(name).map_err(|_| "Name the setlist".to_string())?, ..list.sanitize() };
    write(&named(app_dir, name)?, &list)?;
    Ok(list)
}

pub fn load(app_dir: &Path, name: &str) -> Result<Setlist, String> {
    let text = std::fs::read_to_string(named(app_dir, name)?).map_err(|e| format!("Failed to read the setlist: {e}"))?;
    let list: Setlist = serde_json::from_str(&text).map_err(|e| format!("Not a setlist: {e}"))?;
    Ok(Setlist { name: clean_name(name)?, ..list.sanitize() })
}

pub fn delete(app_dir: &Path, name: &str) -> Result<(), String> {
    std::fs::remove_file(named(app_dir, name)?).map_err(|e| format!("Failed to delete: {e}"))
}

/// An entry for a file (its `id` is given by [`Setlist::sanitize`]).
pub fn track(path: &Path) -> Result<Item, String> {
    let title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    Ok(Item { seconds: length(path)?, file: Some(path.to_path_buf()), title, ..Item::default() })
}

// ==================== CONTROL ====================

#[derive(Debug, Clone, Deserialize)]
pub enum Ask {
    /// PLAY and PAUSE
    Toggle,
    Stop,
    Next,
    Prev,
    /// Plays an entry now
    Go(u32),
    /// Seconds from the beginning of the track
    Seek(f64),
    #[serde(skip)]
    Set(Setlist),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Status {
    pub playing: bool,
    pub paused: bool,
    /// The entry that plays
    pub id: Option<u32>,
    /// The one PLAY starts, when nothing plays
    pub cue: Option<u32>,
    pub position: f64,
    pub seconds: f64,
    /// Last thing that went wrong, and how many did
    pub error: String,
    pub errors: u32,
}

/// What the setlist needs of the app.
pub trait Host: Send + 'static {
    type Perf: Send;
    /// Sample rate of the audio device; 0: there is none (a DAW has the audio)
    fn rate(&self) -> u32;
    /// Name of the performance that is on
    fn performance(&self) -> String;
    /// Reads one from the disk
    fn read(&self, name: &str) -> Result<Self::Perf, String>;
    /// Puts it on, stopped
    fn put(&self, name: &str, p: Self::Perf) -> Result<(), String>;
    fn stage(&self, n: u8);
    fn play(&self, on: bool);
}

struct Now {
    item: Item,
    /// The track, if it has one, and the rate it was opened for
    deck: Option<(u32, u32)>,
    /// The callback has begun it
    seen: bool,
}

/// The next entry, waiting for its moment.
struct Ready<P> {
    item: Item,
    fade: f64,
    deck: (u32, u32),
    perf: Option<P>,
    perf_done: bool,
}

pub struct Control<H: Host> {
    host: H,
    remote: Remote,
    list: Setlist,
    now: Option<Now>,
    cue: Option<u32>,
    ready: Option<Ready<H::Perf>>,
    /// Couldn't be opened: not tried again at every turn
    failed: Option<u32>,
    decks: u32,
    error: String,
    errors: u32,
}

impl<H: Host> Control<H> {
    pub fn new(host: H, remote: Remote, list: Setlist) -> Self {
        Self { host, remote, cue: list.items.first().map(|i| i.id), list, now: None, ready: None, failed: None, decks: 0, error: String::new(), errors: 0 }
    }

    fn fail(&mut self, e: String) {
        self.error = e;
        self.errors += 1;
    }

    /// The entry `by` places from this one.
    fn beside(&self, id: u32, by: isize) -> Option<Item> {
        self.list.items.get(self.list.at(id)?.checked_add_signed(by)?).cloned()
    }

    pub fn ask(&mut self, a: Ask) {
        match a {
            Ask::Set(list) => self.set(list),
            Ask::Go(id) => {
                if let Some(i) = self.list.at(id) {
                    self.go(self.list.items[i].clone());
                }
            }
            Ask::Toggle => match &self.now {
                Some(Now { deck: Some(_), .. }) => self.remote.send(Cmd::Pause(!self.remote.heard().paused)),
                Some(Now { deck: None, .. }) => self.stop(),
                None => {
                    if let Some(i) = self.cue.and_then(|c| self.list.at(c)).or((!self.list.items.is_empty()).then_some(0)) {
                        self.go(self.list.items[i].clone());
                    }
                }
            },
            Ask::Stop => self.stop(),
            Ask::Next => self.step(1),
            Ask::Prev => match &self.now {
                Some(n) if self.position() > RESTART || self.list.at(n.item.id) == Some(0) => {
                    // as it is in the list now
                    let i = self.beside(n.item.id, 0).unwrap_or_else(|| n.item.clone());
                    self.go(i);
                }
                _ => self.step(-1),
            },
            Ask::Seek(s) => self.seek(s),
        }
    }

    fn step(&mut self, by: isize) {
        match &self.now {
            Some(n) => {
                if let Some(i) = self.beside(n.item.id, by) {
                    self.go(i);
                }
            }
            None => {
                if let Some(i) = self.cue.and_then(|c| self.beside(c, by)) {
                    self.cue = Some(i.id);
                }
            }
        }
    }

    fn set(&mut self, list: Setlist) {
        let list = list.sanitize();
        self.failed = None;
        // the volumes at once, also of what plays or is about to
        let volume = |id: u32| list.at(id).map(|i| list.items[i].volume);
        if let Some(n) = &mut self.now {
            if let (Some((deck, _)), Some(v)) = (n.deck, volume(n.item.id)) {
                self.remote.send(Cmd::Volume(deck, v));
            }
            if let Some(i) = list.at(n.item.id) {
                // what it does at the end may change while it plays
                n.item.stop = list.items[i].stop;
                n.item.volume = list.items[i].volume;
            }
        }
        if let Some(r) = &mut self.ready {
            if let Some(v) = volume(r.item.id) {
                self.remote.send(Cmd::Volume(r.deck.0, v));
                r.item.volume = v;
            }
        }
        self.list = list;
        let next = self.next();
        if self.ready.as_ref().is_some_and(|r| next.as_ref() != Some(&r.item) || (self.list.fade_into(&r.item) - r.fade).abs() > 1e-6) {
            self.forget_ready();
        }
        if self.cue.is_none_or(|c| self.list.at(c).is_none()) {
            self.cue = self.list.items.first().map(|i| i.id);
        }
    }

    /// What comes by itself after the one that plays.
    fn next(&self) -> Option<Item> {
        let n = self.now.as_ref().filter(|n| !n.item.stop)?;
        self.beside(n.item.id, 1)
    }

    fn forget_ready(&mut self) {
        if self.ready.take().is_some() {
            self.remote.send(Cmd::Unqueue);
        }
    }

    fn open(&mut self, i: &Item, from: f64, rate: u32) -> Result<(u32, Box<Deck>), String> {
        let path = i.file.as_ref().ok_or("No file")?;
        if rate == 0 {
            return Err("No audio device: a DAW has it, or it is closed".to_string());
        }
        self.decks += 1;
        let play_after = (i.play && from <= i.play_after).then_some(i.play_after);
        let cue = Cue { id: self.decks, seconds: i.seconds, from, volume: i.volume, play_after };
        Deck::open(path, rate, &cue).map(|d| (cue.id, Box::new(d)))
    }

    /// Reads the performance of an entry, unless it is the one that is on.
    fn read(&mut self, i: &Item) -> Option<H::Perf> {
        let name = i.performance.as_ref().filter(|n| **n != self.host.performance())?;
        match self.host.read(name) {
            Ok(p) => Some(p),
            Err(e) => {
                self.fail(format!("{name}: {e}"));
                None
            }
        }
    }

    /// The performance of the entry that comes takes the place of the one that goes.
    fn change_performance(&mut self, i: &Item, perf: Option<H::Perf>) {
        if self.now.as_ref().is_some_and(|n| n.item.play) {
            self.host.play(false); // it had begun with its track
        }
        if let (Some(name), Some(p)) = (&i.performance, perf) {
            self.remote.send(Cmd::Duck(true));
            std::thread::sleep(DUCK);
            let done = self.host.put(name, p);
            self.remote.send(Cmd::Duck(false));
            if let Err(e) = done {
                self.fail(format!("{name}: {e}"));
            }
        }
        if let (Some(_), Some(n)) = (&i.performance, i.stage) {
            self.host.stage(n);
        }
    }

    /// Now, whatever plays.
    fn go(&mut self, i: Item) {
        self.forget_ready();
        self.failed = None;
        let rate = self.host.rate();
        let deck = match &i.file {
            Some(_) => match self.open(&i, 0.0, rate) {
                Ok(d) => Some(d),
                Err(e) => {
                    self.fail(e);
                    self.stop();
                    self.cue = Some(i.id);
                    return;
                }
            },
            None => None,
        };
        let perf = self.read(&i);
        self.change_performance(&i, perf);
        let fade = (self.list.fade_into(&i).min(if i.file.is_some() { i.seconds / 2.0 } else { f64::MAX }) * rate as f64) as u32;
        let deck = match deck {
            Some((id, d)) => {
                self.remote.send(Cmd::Start(d, fade));
                Some((id, rate))
            }
            None => {
                self.remote.send(Cmd::Stop(fade));
                if i.play {
                    self.host.play(true);
                }
                None
            }
        };
        self.cue = Some(i.id);
        self.now = Some(Now { item: i, deck, seen: false });
    }

    fn stop(&mut self) {
        self.forget_ready();
        if let Some(n) = self.now.take() {
            if n.item.play {
                self.host.play(false);
            }
            self.cue = Some(n.item.id);
        }
        self.remote.send(Cmd::Stop(0));
    }

    fn seek(&mut self, s: f64) {
        let Some(Now { item, deck: Some(_), .. }) = &self.now else { return };
        let item = item.clone();
        let to = finite(s, (item.seconds - 0.1).max(0.0));
        let rate = self.host.rate();
        match self.open(&item, to, rate) {
            Ok((id, d)) => {
                self.remote.send(Cmd::Start(d, rate / 50));
                self.now = Some(Now { item, deck: Some((id, rate)), seen: false });
            }
            Err(e) => self.fail(e),
        }
    }

    fn position(&self) -> f64 {
        match &self.now {
            Some(Now { deck: Some((id, rate)), .. }) => {
                let h = self.remote.heard();
                if h.id == *id { h.pos as f64 / *rate as f64 } else { 0.0 }
            }
            _ => 0.0,
        }
    }

    /// Again and again, some hundredths of a second apart.
    pub fn tick(&mut self) {
        let Some((deck, rate)) = self.now.as_ref().and_then(|n| n.deck) else { return };
        let h = self.remote.heard();
        if self.host.rate() != rate {
            self.stop();
            self.fail("Stopped: the audio device changed".to_string());
            return;
        }
        // the one that waited has begun
        if self.ready.as_ref().is_some_and(|r| r.deck.0 == h.id) {
            if let Some(mut r) = self.ready.take() {
                if !r.perf_done {
                    let perf = r.perf.take();
                    self.change_performance(&r.item, perf);
                }
                self.cue = Some(r.item.id);
                self.now = Some(Now { item: r.item, deck: Some(r.deck), seen: true });
            }
            return;
        }
        let Some(now) = &mut self.now else { return };
        if h.id == deck {
            now.seen = true;
        } else if now.seen && h.id == 0 {
            self.ended();
            return;
        }
        if !now.seen || h.paused {
            return;
        }
        let left = now.item.seconds - h.pos as f64 / rate as f64;
        let mine = now.item.seconds;
        let Some(next) = self.next() else { return };
        let fade = self.list.fade_into(&next);
        // never more than half of either
        let real = if next.file.is_some() { fade.min(mine / 2.0).min(next.seconds / 2.0) } else { 0.0 };
        if self.ready.is_none() && next.file.is_some() && self.failed != Some(next.id) && left < real + AHEAD {
            match self.open(&next, 0.0, rate) {
                Ok((id, d)) => {
                    let perf = self.read(&next);
                    self.remote.send(Cmd::Queue(d, (real * rate as f64) as u32));
                    self.ready = Some(Ready { item: next, fade, deck: (id, rate), perf, perf_done: false });
                }
                Err(e) => {
                    self.failed = Some(next.id);
                    self.fail(e);
                }
            }
        } else if self.ready.as_ref().is_some_and(|r| !r.perf_done) && left < real + PERF_AHEAD {
            if let Some(mut r) = self.ready.take() {
                r.perf_done = true;
                let perf = r.perf.take();
                self.change_performance(&r.item, perf);
                self.ready = Some(r);
            }
        }
    }

    fn ended(&mut self) {
        match self.next() {
            Some(i) => self.go(i),
            None => {
                let after = self.now.as_ref().and_then(|n| self.beside(n.item.id, 1)).or_else(|| self.list.items.first().cloned());
                self.stop();
                self.cue = after.map(|i| i.id);
            }
        }
    }

    pub fn status(&self) -> Status {
        let n = self.now.as_ref();
        Status {
            playing: n.is_some(),
            paused: n.is_some_and(|n| n.deck.is_some()) && self.remote.heard().paused,
            id: n.map(|n| n.item.id),
            cue: self.cue,
            position: self.position(),
            seconds: n.map_or(0.0, |n| n.item.seconds),
            error: self.error.clone(),
            errors: self.errors,
        }
    }
}

/// The setlist on its thread, which ends with it.
pub struct Player {
    ask: Sender<Ask>,
    status: Arc<Mutex<Status>>,
}

impl Player {
    pub fn start(host: impl Host, remote: Remote, list: Setlist) -> Self {
        let (ask, asked) = unbounded();
        let status = Arc::new(Mutex::new(Status::default()));
        let shown = Arc::clone(&status);
        std::thread::spawn(move || {
            let mut c = Control::new(host, remote, list);
            loop {
                match asked.recv_timeout(Duration::from_millis(10)) {
                    Ok(a) => c.ask(a),
                    Err(RecvTimeoutError::Timeout) => c.tick(),
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                *lock_unpoisoned(&shown) = c.status();
            }
        });
        Self { ask, status }
    }

    pub fn ask(&self, a: Ask) {
        let _ = self.ask.send(a);
    }

    pub fn status(&self) -> Status {
        lock_unpoisoned(&self.status).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::tests::{run, temp, wav};
    use crate::player::{mixer, Mixer};

    /// What the app was asked, in order.
    #[derive(Clone, Default)]
    struct App(Arc<Mutex<(String, Vec<String>)>>);

    impl App {
        fn log(&self, s: String) {
            self.0.lock().unwrap().1.push(s);
        }
        fn done(&self) -> Vec<String> {
            std::mem::take(&mut self.0.lock().unwrap().1)
        }
    }

    impl Host for App {
        type Perf = ();
        fn rate(&self) -> u32 {
            48000
        }
        fn performance(&self) -> String {
            self.0.lock().unwrap().0.clone()
        }
        fn read(&self, name: &str) -> Result<(), String> {
            if name == "Lost" { Err("not there".into()) } else { Ok(()) }
        }
        fn put(&self, name: &str, _: ()) -> Result<(), String> {
            self.0.lock().unwrap().0 = name.to_string();
            self.log(format!("put {name}"));
            Ok(())
        }
        fn stage(&self, n: u8) {
            self.log(format!("stage {n}"));
        }
        fn play(&self, on: bool) {
            self.log(format!("play {on}"));
        }
    }

    /// Plays until `end` says so (30 s of music at most).
    fn until(c: &mut Control<App>, m: &mut Mixer, end: impl Fn(&Status) -> bool) -> f64 {
        for n in 0..3000 {
            if end(&c.status()) {
                return n as f64 / 100.0;
            }
            run(m, 480, 48000);
            c.tick();
        }
        panic!("it never came: {:?}", c.status());
    }

    fn list(dir: &Path) -> Setlist {
        let item = |name: &str, seconds: f64| {
            let p = dir.join(name);
            wav(&p, 48000, seconds, |_| 0.25);
            track(&p).unwrap()
        };
        let a = Item { performance: Some("One".into()), stage: Some(2), play: true, ..item("a.wav", 2.0) };
        let b = Item { performance: Some("Two".into()), ..item("b.wav", 3.0) };
        let c = Item { stop: true, fade: Some(0.0), ..item("c.wav", 1.0) };
        let d = Item { performance: Some("One".into()), title: "Encore".into(), play: true, ..Item::default() };
        Setlist { name: "Gig".into(), fade: 0.5, items: vec![a, b, c, d] }.sanitize()
    }

    #[test]
    fn it_goes_from_one_to_the_next_with_their_performances() {
        let dir = temp("setlist");
        let (mut m, remote) = mixer();
        let app = App::default();
        let mut c = Control::new(app.clone(), remote, list(&dir));
        assert_eq!((c.status().playing, c.status().cue), (false, Some(1)));
        c.ask(Ask::Toggle);
        assert_eq!(app.done(), ["put One", "stage 2"], "PLAY comes from the callback, with the track");
        // half a second before its end the second begins, its performance a little earlier
        let t = until(&mut c, &mut m, |s| s.id == Some(2));
        assert!((1.45..1.6).contains(&t), "{t}");
        assert_eq!(app.done(), ["play false", "put Two"]);
        // no crossfade into the third, then it stops and the fourth is ready
        let t = until(&mut c, &mut m, |s| s.id == Some(3));
        assert!((2.9..3.1).contains(&t), "{t}");
        until(&mut c, &mut m, |s| !s.playing);
        assert_eq!((c.status().cue, app.done()), (Some(4), vec![]));
        // one without a track: only its performance, until it is stopped
        c.ask(Ask::Toggle);
        assert_eq!(app.done(), ["put One", "play true"]);
        c.ask(Ask::Toggle);
        assert_eq!((c.status().playing, app.done()), (false, vec!["play false".to_string()]));
        assert_eq!(c.status().errors, 0, "{}", c.status().error);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_list_can_change_while_it_plays() {
        let dir = temp("change");
        let (mut m, remote) = mixer();
        let app = App::default();
        let gig = list(&dir);
        let mut c = Control::new(app.clone(), remote, gig.clone());
        c.ask(Ask::Go(1));
        until(&mut c, &mut m, |s| s.position > 1.0);
        assert!(c.ready.is_some());
        // the second goes away: after the first comes the third
        let mut other = gig.clone();
        other.items.remove(1);
        c.ask(Ask::Set(other));
        assert!(c.ready.is_none());
        until(&mut c, &mut m, |s| s.id == Some(3));
        // told to go on instead of stopping: the entry with only a performance follows
        let mut other = gig.clone();
        other.items[2].stop = false;
        c.ask(Ask::Set(other));
        until(&mut c, &mut m, |s| s.id == Some(4));
        c.ask(Ask::Prev);
        assert_eq!(c.status().id, Some(3));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pause_seek_and_what_is_missing() {
        let dir = temp("missing");
        let (mut m, remote) = mixer();
        let app = App::default();
        let mut gig = list(&dir);
        gig.items[0].performance = Some("Lost".into());
        std::fs::remove_file(dir.join("b.wav")).unwrap();
        let mut c = Control::new(app.clone(), remote, gig);
        c.ask(Ask::Toggle);
        assert_eq!((c.status().errors, c.status().playing), (1, true), "the track plays all the same");
        until(&mut c, &mut m, |s| s.position > 0.2);
        c.ask(Ask::Toggle);
        run(&mut m, 4800, 48000);
        let at = c.status();
        assert!(at.paused);
        run(&mut m, 4800, 48000);
        assert_eq!(c.status().position, at.position);
        c.ask(Ask::Toggle);
        c.ask(Ask::Seek(1.5));
        until(&mut c, &mut m, |s| s.position > 1.5);
        // the file of the second is gone: it stops there and says why
        until(&mut c, &mut m, |s| !s.playing);
        assert_eq!(c.status().cue, Some(2));
        assert!(c.status().error.contains("b.wav"), "{}", c.status().error);
        // nothing plays: NEXT only moves
        c.ask(Ask::Next);
        assert_eq!((c.status().cue, c.status().playing), (Some(3), false));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn setlists_are_saved_by_name() {
        let dir = temp("store");
        let gig = list(&dir);
        save(&dir, " Gig: one ", gig.clone()).unwrap();
        assert_eq!(names(&dir), ["Gig one"]);
        let read = load(&dir, "Gig one").unwrap();
        assert_eq!((read.name.as_str(), &read.items), ("Gig one", &gig.items));
        save_current(&dir, &read).unwrap();
        assert_eq!(load_current(&dir), read);
        delete(&dir, "Gig one").unwrap();
        assert!(names(&dir).is_empty() && save(&dir, "  ", gig).is_err());
        // ids are one for each, whatever is in the file
        let twice = Setlist { items: vec![Item { id: 3, ..Item::default() }, Item { id: 3, volume: f32::NAN, ..Item::default() }, Item::default()], ..Setlist::default() }.sanitize();
        assert_eq!(twice.items.iter().map(|i| i.id).collect::<Vec<_>>(), [3, 4, 5]);
        assert_eq!(twice.items[1].volume, 0.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
