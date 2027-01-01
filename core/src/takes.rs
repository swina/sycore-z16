//! Takes of the PERFORMANCE: what is played on the keyboard on the played part, recorded for the stage that
//! is on, and played back with it. The [`Player`] lives in the audio thread, records and plays; the control
//! thread (`session::takes_tick`) makes a [`Take`] of what it hears from it, and gives it back.
//!
//! Times are ticks of the transport, 960 a quarter: they follow the tempo.

use crate::audio_engine::EngineCore;
use crate::lock_unpoisoned;
use crate::performance::PERF_STAGES;
use crate::voice_engine::NUM_CHANNELS;
use crossbeam_channel::Sender;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;

pub const TICKS_16TH: u32 = 240;
const TICKS_BAR: u32 = 16 * TICKS_16TH;
pub const MAX_BARS: u32 = 64;
const MAX_EVENTS: usize = 8192;
/// A note so little before the beginning belongs to it: 1/32
const EARLY: f64 = TICKS_16TH as f64 / 2.0;
/// Bend and wheels are written at most once in this time
const THIN: f64 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum What {
    On(u8, u8),
    Off(u8),
    Bend(f32),
    Wheel(f32),
    Pressure(f32),
    Pedal(bool),
    /// Preset pad 9-16 of the part, 0..=7
    Preset(u8),
}

/// When, from the beginning of the take, and what.
pub type Event = (u32, What);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Take {
    pub part: u8,
    pub bars: u32,
    /// In order; every note has its end
    pub events: Vec<Event>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageTake {
    pub take: Take,
    /// Plays a single time, not in loop
    #[serde(default)]
    pub once: bool,
    /// Only in playback, in 16ths; 0 = as played
    #[serde(default)]
    pub quantize: u8,
    #[serde(default = "yes")]
    pub on: bool,
}

fn yes() -> bool {
    true
}

/// One for each stage.
pub type Takes = Vec<Option<StageTake>>;

impl Take {
    /// From what was heard in `len` ticks. `None`: nothing was played.
    fn finish(part: u8, events: &[Event], len: u32) -> Option<Self> {
        // stopped a moment after the end of a bar: that bar is not another one
        let bars = ((len / TICKS_16TH + 11) / 16).clamp(1, MAX_BARS);
        let end = bars * TICKS_BAR;
        let mut out: Vec<Event> = Vec::with_capacity(events.len());
        let mut open: [Option<(u32, u8)>; 128] = [None; 128];
        let close = |out: &mut Vec<Event>, n: u8, (from, vel): (u32, u8), to: u32| {
            out.push((from, What::On(n, vel)));
            out.push((to.clamp(from + 1, end), What::Off(n)));
        };
        for &(at, what) in events.iter().filter(|e| e.0 < end) {
            match what {
                What::On(n, vel) if n < 128 && vel > 0 => {
                    if let Some(was) = open[n as usize].replace((at, vel.min(127))) {
                        close(&mut out, n, was, at);
                    }
                }
                What::On(..) => {}
                What::Off(n) => {
                    if let Some(was) = open.get_mut(n as usize).and_then(Option::take) {
                        close(&mut out, n, was, at);
                    }
                }
                What::Bend(v) | What::Wheel(v) | What::Pressure(v) if !v.is_finite() => {}
                What::Preset(slot) if slot > 7 => {}
                w => out.push((at, w)),
            }
        }
        for (n, was) in open.iter().enumerate().filter_map(|(n, w)| Some((n, (*w)?))) {
            // begun just before the end and still down: it is of what comes after
            if len > end || was.0 as f64 <= len as f64 - EARLY {
                close(&mut out, n as u8, was, end);
            }
        }
        sort(&mut out);
        let played = out.iter().any(|e| matches!(e.1, What::On(..) | What::Preset(_)));
        played.then_some(Self { part, bars, events: out })
    }

    /// As it can be trusted, from a file.
    fn sanitize(self) -> Option<Self> {
        if self.part as usize >= NUM_CHANNELS || self.events.len() > 2 * MAX_EVENTS {
            return None;
        }
        let mut events = self.events;
        sort(&mut events);
        Self::finish(self.part, &events, self.bars.clamp(1, MAX_BARS) * TICKS_BAR)
    }
}

/// At the same moment the ends first, then presets and controllers, then the notes.
fn sort(events: &mut [Event]) {
    events.sort_by_key(|(at, w)| {
        (*at, match w {
            What::Off(_) => 0,
            What::On(..) => 2,
            _ => 1,
        })
    });
}

pub fn sanitize(takes: Takes) -> Takes {
    let mut all: Takes = takes.into_iter().take(PERF_STAGES).map(|t| t.and_then(|t| Some(StageTake { quantize: t.quantize.min(4), take: t.take.sanitize()?, ..t }))).collect();
    all.resize(PERF_STAGES, None);
    all
}

/// A take as the audio thread plays it.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayTake {
    part: u8,
    len: u32,
    once: bool,
    events: Box<[Event]>,
}

impl StageTake {
    fn to_play(&self) -> Option<PlayTake> {
        if !self.on {
            return None;
        }
        let len = self.take.bars * TICKS_BAR;
        let mut events = self.take.events.clone();
        let q = self.quantize as u32 * TICKS_16TH;
        if q > 0 {
            // a note moves whole, and keeps its length
            let mut moved = [0i64; 128];
            for (at, what) in events.iter_mut() {
                match *what {
                    What::On(n, _) => {
                        let to = (*at + q / 2) / q * q % len; // the end of the loop is its beginning
                        moved[n as usize & 127] = to as i64 - *at as i64;
                        *at = to;
                    }
                    What::Off(n) => *at = (*at as i64 + moved[n as usize & 127]).clamp(1, len as i64) as u32,
                    _ => {}
                }
            }
            sort(&mut events);
        }
        Some(PlayTake { part: self.take.part, len, once: self.once, events: events.into() })
    }
}

pub type PlayTakes = [Option<PlayTake>; PERF_STAGES];

pub fn to_play(takes: &Takes) -> Box<PlayTakes> {
    Box::new(std::array::from_fn(|i| takes.get(i)?.as_ref()?.to_play()))
}

/// What the audio thread says to the control thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum News {
    /// Recording of a stage begins on this part
    Begin { stage: u8, part: u8 },
    Heard(Event),
    /// After so many ticks
    End { len: u32 },
    /// A take asks for a preset
    Preset { part: u8, slot: u8 },
}

/// `SharedTelemetry::take_state`
pub const REC_OFF: u8 = 0;
pub const REC_ARMED: u8 = 1;
pub const REC_ON: u8 = 2;
/// Until the end of the bar
pub const REC_ENDING: u8 = 3;

/// What the renderer does for the take.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Do {
    Event(u8, What),
    /// The loop, or the take, is at its end: nothing of it goes on sounding
    Rest(u8),
}

pub struct Player {
    takes: Box<PlayTakes>,
    /// They come at the next change (a take switched on its pad)
    coming: Option<Box<PlayTakes>>,
    stage: Option<u8>,
    /// It comes at the next change
    next: Option<u8>,
    /// Where the stage began, in ticks of the transport
    origin: f64,
    cycle: u64,
    idx: usize,
    done: bool,
    /// Just recorded: it goes on from here when its take comes back
    ended: Option<f64>,

    rec: Option<u8>,
    /// Where the bar now going began: a recording begins there, at its first note. `None`: stopped
    bar: Option<f64>,
    recording: bool,
    ending: bool,
    /// Stages recorded in this pass
    recorded: u8,
    count: usize,
    last_at: [f64; 3],
    /// The last notes played, for the ones a little early
    recent: [(u8, u8, f64); 8],
    recent_at: usize,

    /// Notes that the take holds, its pedal, and where it left bend, wheel and pressure
    pub held: u128,
    pub pedal: bool,
    pub moved: [Option<f32>; 3],
    /// What the hands hold on each part
    pub hand: [u128; NUM_CHANNELS],
    pub hand_pedal: u16,
    news: Sender<News>,
}

impl Player {
    pub fn new(takes: Box<PlayTakes>, stage: Option<u8>, news: Sender<News>) -> Self {
        Self {
            takes, coming: None, stage, next: None, origin: 0.0, cycle: 0, idx: 0, done: false, ended: None,
            rec: None, bar: None, recording: false, ending: false, recorded: 0, count: 0, last_at: [0.0; 3], recent: [(0, 0, 0.0); 8], recent_at: 0,
            held: 0, pedal: false, moved: [None; 3], hand: [0; NUM_CHANNELS], hand_pedal: 0, news,
        }
    }

    fn take(&self) -> Option<&PlayTake> {
        self.takes[self.stage? as usize].as_ref()
    }

    /// The part that a take plays now.
    pub fn part(&self) -> Option<u8> {
        self.take().filter(|_| !self.recording).map(|t| t.part)
    }

    pub fn state(&self) -> u8 {
        match (self.rec, self.recording, self.ending) {
            (None, ..) => REC_OFF,
            (_, false, _) => REC_ARMED,
            (.., false) => REC_ON,
            _ => REC_ENDING,
        }
    }

    /// New takes; the old ones are to be freed elsewhere. `changed`: a bit for each stage. True: what sounds
    /// of the take must be let go.
    pub fn set(&mut self, new: Box<PlayTakes>, changed: u8, now: f64) -> (Box<PlayTakes>, bool) {
        let old = std::mem::replace(&mut self.takes, new);
        let ours = !self.recording && self.stage.is_some_and(|s| changed & (1 << s) != 0);
        if ours {
            let from = self.ended.take().filter(|e| now - e < TICKS_16TH as f64).unwrap_or(now);
            self.seek(from);
        }
        (old, ours)
    }

    /// New takes that wait for the change, as the sequences do; returns the ones to be freed elsewhere.
    pub fn set_later(&mut self, new: Box<PlayTakes>) -> Option<Box<PlayTakes>> {
        self.coming.replace(new)
    }

    /// Something waits for the change.
    pub fn waits(&self) -> bool {
        self.coming.is_some()
    }

    /// The change has come for `set_later`: the take of the stage begins, unless it is going on already. As `set`.
    pub fn settle(&mut self, now: f64) -> Option<(Box<PlayTakes>, bool)> {
        let new = self.coming.take()?;
        let going = !self.done && self.take().is_some();
        let was_once = self.take().is_some_and(|t| t.once);
        let same = self.stage.is_none_or(|s| new[s as usize] == self.takes[s as usize]);
        let old = std::mem::replace(&mut self.takes, new);
        if self.recording || (same && going) {
            return Some((old, false));
        }
        let begins = self.take().is_some_and(|t| !going || (t.once && !was_once));
        if begins {
            self.restart(now);
        }
        // from once to loop, or back, while it goes: what sounds goes on
        Some((old, begins || self.take().is_none()))
    }

    /// Goes on from here: what was before is not played.
    fn seek(&mut self, now: f64) {
        let Some(t) = self.take() else { return };
        let rel = (now - self.origin).max(0.0);
        let cycle = (rel / t.len as f64) as u64;
        let at = rel - (cycle * t.len as u64) as f64;
        let idx = t.events.partition_point(|e| (e.0 as f64) < at - 0.01);
        (self.done, self.cycle, self.idx) = (t.once && cycle > 0, cycle, idx);
    }

    /// A stage pressed. `at`: it is on from there; `None`: it waits for the change. True as in `set`.
    pub fn choose(&mut self, stage: Option<u8>, at: Option<f64>, playing: bool) -> bool {
        if stage == self.stage {
            self.next = None; // the take goes on
            return false;
        }
        match (stage, at) {
            (Some(s), None) => self.next = Some(s),
            _ => return self.enter(stage, at.unwrap_or(0.0), playing),
        }
        false
    }

    /// The change has come. True as in `set`.
    pub fn change(&mut self, now: f64) -> bool {
        match self.next.take() {
            Some(s) => self.enter(Some(s), now, true),
            None => false,
        }
    }

    fn enter(&mut self, stage: Option<u8>, now: f64, playing: bool) -> bool {
        self.end(now);
        (self.stage, self.next) = (stage, None);
        self.restart(now);
        // a pass of recording goes on in the new stage, from where this begins
        // with a note played a moment before; or it waits for the first
        self.bar = playing.then_some(now);
        if playing && self.wanted() && self.early(now) {
            self.begin(now);
        }
        true
    }

    /// The take of the stage, from its beginning.
    pub fn restart(&mut self, now: f64) {
        (self.origin, self.cycle, self.idx, self.done, self.ended) = (now, 0, 0, false, None);
        if std::mem::take(&mut self.recording) {
            self.begin(now);
        }
    }

    /// PLAY.
    pub fn start(&mut self) {
        if let Some(s) = self.next.take() {
            self.stage = Some(s);
        }
        self.recent = [(0, 0, f64::NEG_INFINITY); 8];
        self.restart(0.0);
    }

    /// STOP: a pass of recording is over.
    pub fn stop(&mut self, now: f64) {
        self.end(now);
        (self.rec, self.ending, self.bar) = (None, false, None);
    }

    /// REC TAKE on or off, while playing or not.
    pub fn arm(&mut self, part: Option<u8>) {
        match part {
            Some(_) if self.recording => self.ending = false,
            Some(_) => (self.rec, self.recorded) = (part, 0),
            None if self.recording => self.ending = true,
            None => self.rec = None,
        }
    }

    /// A 16th begins. True: the recording of this stage does too, with a note played a moment before, and the
    /// old take must be silent.
    pub fn sixteenth(&mut self, now: f64, on_bar: bool) -> bool {
        if on_bar {
            self.bar = Some(now);
        }
        if self.recording {
            let len = (now - self.origin).round() as u32;
            if len > 0 && ((self.ending && len % TICKS_BAR == 0) || len >= MAX_BARS * TICKS_BAR) {
                self.end(now);
                self.ended = Some(now);
                self.done = true; // until the new one comes
            }
            return false;
        }
        if !on_bar || !self.wanted() || !self.early(now) {
            return false;
        }
        self.origin = now;
        self.begin(now);
        true
    }

    /// A note is down that was played just before now.
    fn early(&self, now: f64) -> bool {
        self.rec.is_some_and(|part| self.recent.iter().any(|&(n, _, at)| now - at <= EARLY && self.hand[part as usize] & (1u128 << n) != 0))
    }

    /// Armed, and not recorded yet in this pass.
    fn wanted(&self) -> bool {
        self.rec.is_some() && self.stage.is_some_and(|s| self.recorded & (1 << s) == 0)
    }

    fn begin(&mut self, now: f64) {
        let (Some(part), Some(stage)) = (self.rec, self.stage) else { return };
        (self.recording, self.count, self.last_at) = (true, 0, [f64::NEG_INFINITY; 3]);
        let _ = self.news.try_send(News::Begin { stage, part });
        for (note, vel, at) in self.recent {
            if now - at <= EARLY && self.hand[part as usize] & (1u128 << note) != 0 {
                self.hear(now, What::On(note, vel));
            }
        }
        if self.hand_pedal & (1 << part) != 0 {
            self.hear(now, What::Pedal(true));
        }
    }

    fn end(&mut self, now: f64) {
        if std::mem::take(&mut self.recording) {
            self.recorded |= self.stage.map_or(0, |s| 1 << s);
            let _ = self.news.try_send(News::End { len: (now - self.origin).round().max(0.0) as u32 });
            if std::mem::take(&mut self.ending) {
                self.rec = None;
            }
        }
    }

    /// Played by hand: written if it is being recorded. The first note begins the recording, from its bar.
    /// True: it has begun, and the old take must be silent.
    pub fn played(&mut self, part: usize, now: f64, what: What) -> bool {
        if self.rec != Some(part as u8) {
            return false;
        }
        if let What::On(note, vel) = what {
            self.recent[self.recent_at] = (note, vel, now);
            self.recent_at = (self.recent_at + 1) % self.recent.len();
            // a moment before the next bar it is of that one: `sixteenth` begins there
            if let Some(bar) = self.bar.filter(|b| !self.recording && self.wanted() && now < b + TICKS_BAR as f64 - EARLY) {
                self.origin = bar;
                self.begin(now); // this note is among the recent ones
                return true;
            }
        }
        if self.recording {
            self.hear(now, what);
        }
        false
    }

    fn hear(&mut self, now: f64, what: What) {
        let thin = match what {
            What::Bend(v) => Some((0, v)),
            What::Wheel(v) => Some((1, v)),
            What::Pressure(v) => Some((2, v)),
            _ => None,
        };
        if let Some((k, v)) = thin {
            if v != 0.0 && now - self.last_at[k] < THIN {
                return;
            }
            self.last_at[k] = now;
        }
        if self.count >= MAX_EVENTS && !matches!(what, What::Off(_)) {
            return;
        }
        self.count += 1;
        let _ = self.news.try_send(News::Heard(((now - self.origin).round().max(0.0) as u32, what)));
    }

    /// Where the next event is; `None`: nothing plays.
    pub fn next_at(&self) -> Option<f64> {
        if self.recording || self.done {
            return None;
        }
        let t = self.take()?;
        let at = t.events.get(self.idx).map_or(t.len, |e| e.0);
        Some(self.origin + (self.cycle * t.len as u64) as f64 + at as f64)
    }

    /// Where it is, in the ticks of the take, also while it is recorded.
    pub fn position(&self, now: f64) -> Option<u32> {
        let rel = (now - self.origin).max(0.0);
        if self.recording {
            return Some(rel as u32);
        }
        let len = self.take().filter(|_| !self.done)?.len;
        Some((rel % len as f64) as u32)
    }

    /// What is due up to `now`, one at a time.
    pub fn due(&mut self, now: f64) -> Option<Do> {
        if self.next_at()? > now {
            return None;
        }
        let t = self.take()?;
        let (part, once) = (t.part, t.once);
        let Some(&(_, what)) = t.events.get(self.idx) else {
            (self.cycle, self.idx, self.done) = (self.cycle + 1, 0, once);
            return Some(Do::Rest(part));
        };
        self.idx += 1;
        if let What::Preset(slot) = what {
            let _ = self.news.try_send(News::Preset { part, slot });
        }
        Some(Do::Event(part, what))
    }
}

// ---------------------------------------------------------------- control thread

/// A recording being heard.
#[derive(Default)]
pub(crate) struct Heard {
    stage: u8,
    part: u8,
    /// Preset of the part at the beginning
    slot: Option<u8>,
    events: Vec<Event>,
}

/// The takes, what each was before the last change that UNDO takes back, and the recording under way.
#[derive(Default)]
pub(crate) struct Shelf {
    pub takes: Takes,
    undo: [Option<Option<StageTake>>; PERF_STAGES],
    heard: Heard,
}

/// A stage's take, for the page.
#[derive(Debug, Clone, Serialize)]
pub struct Shown {
    pub bars: u32,
    pub notes: usize,
    pub part: u8,
    pub once: bool,
    pub quantize: u8,
    pub on: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShownTakes {
    pub takes: Vec<Option<Shown>>,
    pub undo: Vec<bool>,
    /// `SharedTelemetry::takes_rev`, when these were so
    pub rev: u32,
}

pub fn shown(audio: &EngineCore) -> ShownTakes {
    let s = lock_unpoisoned(&audio.takes);
    ShownTakes {
        takes: (0..PERF_STAGES)
            .map(|i| {
                let t = s.takes.get(i)?.as_ref()?;
                let notes = t.take.events.iter().filter(|e| matches!(e.1, What::On(..))).count();
                Some(Shown { bars: t.take.bars, notes, part: t.take.part, once: t.once, quantize: t.quantize, on: t.on })
            })
            .collect(),
        undo: s.undo.iter().map(Option::is_some).collect(),
        rev: audio.telemetry.takes_rev.load(Ordering::Relaxed),
    }
}

/// Those of the stages there are: what is saved.
pub fn used(audio: &EngineCore, cfg: &crate::performance::PerfConfig) -> Takes {
    let s = lock_unpoisoned(&audio.takes);
    let all: Takes = s.takes.iter().enumerate().map(|(i, t)| t.clone().filter(|_| cfg.stages.get(i).is_some_and(Option::is_some))).collect();
    if all.iter().any(Option::is_some) { all } else { Vec::new() }
}

/// All of them, from a file.
pub fn restore(audio: &EngineCore, takes: Takes) {
    let takes = sanitize(takes);
    send(audio, &takes, 255);
    *lock_unpoisoned(&audio.takes) = Shelf { takes, ..Shelf::default() };
    audio.telemetry.takes_rev.fetch_add(1, Ordering::Relaxed);
}

fn send(audio: &EngineCore, takes: &Takes, changed: u8) {
    audio.send(crate::audio_engine::AudioCommand::SetTakes { takes: to_play(takes), changed });
}

/// It plays, and no take is heard or about to: one that plays once has come to its end.
fn silent(t: &crate::audio_engine::SharedTelemetry) -> bool {
    t.perf_playing.load(Ordering::Relaxed) && !t.take_waits.load(Ordering::Relaxed) && t.take_pos.load(Ordering::Relaxed) == u32::MAX
}

/// The take that is on in this stage: its part, and whether it plays once. `None`: off, or its single time is over.
pub fn on_now(audio: &EngineCore, stage: usize) -> Option<(u8, bool)> {
    let s = lock_unpoisoned(&audio.takes);
    let take = s.takes.get(stage)?.as_ref().filter(|t| t.on && !(t.once && silent(&audio.telemetry)))?;
    Some((take.take.part, take.once))
}

/// The pad of the played part touched so many `times`, quickly: 1 = its take on this stage off, always;
/// 2 = on, once; 3 = on, in loop. From the next change, as the sequences. `None`: there is no take of this part;
/// else, whether it was on.
pub fn press(audio: &EngineCore, stage: usize, part: u8, times: u8) -> Option<bool> {
    let was_on = on_now(audio, stage).is_some();
    let mut s = lock_unpoisoned(&audio.takes);
    let take = s.takes.get_mut(stage)?.as_mut().filter(|t| t.take.part == part)?;
    (take.once, take.on) = (if times > 1 { times == 2 } else { take.once }, times > 1);
    audio.send(crate::audio_engine::AudioCommand::SetTakesLater(to_play(&s.takes)));
    audio.telemetry.takes_rev.fetch_add(1, Ordering::Relaxed);
    Some(was_on)
}

/// Changes how a take plays, `None` = as it is; not what was recorded.
pub fn set(audio: &EngineCore, stage: usize, once: Option<bool>, quantize: Option<u8>, on: Option<bool>) {
    edit(audio, stage, false, |t| {
        let t = t.as_mut()?;
        t.once = once.unwrap_or(t.once);
        t.quantize = quantize.unwrap_or(t.quantize).min(4);
        t.on = on.unwrap_or(t.on);
        Some(())
    });
}

pub fn remove(audio: &EngineCore, stage: usize) {
    edit(audio, stage, true, |t| t.take().map(|_| ()));
}

/// The take as it was before the last recording, or before it was deleted; again: back.
pub fn undo(audio: &EngineCore, stage: usize) {
    let was = lock_unpoisoned(&audio.takes).undo.get_mut(stage).and_then(Option::take);
    if let Some(was) = was {
        edit(audio, stage, true, |t| {
            *t = was;
            Some(())
        });
    }
}

fn edit(audio: &EngineCore, stage: usize, keep: bool, change: impl FnOnce(&mut Option<StageTake>) -> Option<()>) {
    if stage >= PERF_STAGES {
        return;
    }
    let mut s = lock_unpoisoned(&audio.takes);
    s.takes.resize(PERF_STAGES, None);
    let was = s.takes[stage].clone();
    if change(&mut s.takes[stage]).is_none() {
        return;
    }
    if keep {
        s.undo[stage] = Some(was);
    }
    send(audio, &s.takes, 1 << stage);
    audio.telemetry.takes_rev.fetch_add(1, Ordering::Relaxed);
}

/// What was recorded for a stage.
pub fn get(audio: &EngineCore, stage: usize) -> Option<StageTake> {
    lock_unpoisoned(&audio.takes).takes.get(stage)?.clone()
}

/// The take as the piano roll has changed it; without notes there is none. `first`: UNDO goes back to
/// before this, not to before each of the changes that follow.
pub fn put(audio: &EngineCore, stage: usize, take: Take, first: bool) -> ShownTakes {
    let new = take.sanitize();
    edit(audio, stage, first, |t| {
        *t = match (new, t.take()) {
            (Some(take), Some(old)) => Some(StageTake { take, ..old }),
            (Some(take), None) => Some(StageTake { take, once: false, quantize: 0, on: true }),
            (None, _) => None,
        };
        Some(())
    });
    shown(audio)
}

/// As a MIDI file, as it is heard.
pub fn to_midi(take: &StageTake, bpm: f32, name: &str) -> Vec<u8> {
    use crate::midi_file::{write_with, MidiNote};
    let heard = StageTake { on: true, ..take.clone() }.to_play();
    let events = heard.map(|p| p.events).unwrap_or_default();
    let (mut notes, mut other, mut open) = (Vec::new(), Vec::new(), [None; 128]);
    let seven = |v: f32| (v.clamp(0.0, 1.0) * 127.0).round() as u8;
    for &(at, what) in events.iter() {
        let at = at as u64;
        match what {
            What::On(n, vel) => {
                open[n as usize & 127] = Some(notes.len());
                notes.push(MidiNote { start: at, end: at + 1, note: n, vel });
            }
            What::Off(n) => {
                if let Some(i) = open[n as usize & 127].take() {
                    notes[i].end = at;
                }
            }
            What::Bend(v) => {
                let x = ((v.clamp(-1.0, 1.0) * 8192.0) as i32 + 8192).clamp(0, 16383);
                other.push((at, [0xE0, (x & 127) as u8, (x >> 7) as u8]));
            }
            What::Wheel(v) => other.push((at, [0xB0, 1, seven(v)])),
            What::Pressure(v) => other.push((at, [0xD0, seven(v), 0])),
            What::Pedal(down) => other.push((at, [0xB0, 64, if down { 127 } else { 0 }])),
            What::Preset(_) => {} // it means something only here
        }
    }
    write_with(4 * TICKS_16TH as u16, bpm, name, 0, &notes, &other, (take.take.bars * TICKS_BAR) as u64)
}

/// A MIDI file as a take of this part, and how many tracks with notes it has: this is the one with the most.
pub fn from_midi(bytes: &[u8], part: u8) -> Result<(Take, usize), String> {
    let song = crate::midi_file::read(bytes)?;
    let t = song.tracks.iter().max_by_key(|t| t.notes.len()).ok_or("No notes in it")?;
    let at = |tick: u64| (tick as u128 * 4 * TICKS_16TH as u128 / song.ppq as u128).min(u32::MAX as u128) as u32;
    let mut events: Vec<Event> = t.notes.iter().flat_map(|n| [(at(n.start), What::On(n.note, n.vel.max(1))), (at(n.end), What::Off(n.note))]).collect();
    events.extend(t.other.iter().filter_map(|&(tick, [s, a, b])| {
        let what = match (s & 0xF0, a) {
            (0xE0, _) => What::Bend(((b as i32) << 7 | a as i32) as f32 / 8192.0 - 1.0),
            (0xB0, 1) => What::Wheel(b as f32 / 127.0),
            (0xB0, 64) => What::Pedal(b >= 64),
            (0xD0, _) => What::Pressure(a as f32 / 127.0),
            _ => return None,
        };
        Some((at(tick), what))
    }));
    sort(&mut events);
    events.truncate(2 * MAX_EVENTS);
    // to the end of its last note: the end of a track is often somewhere after
    let end = t.notes.iter().map(|n| at(n.end)).max().unwrap_or(0);
    let bars = end.div_ceil(TICKS_BAR).clamp(1, MAX_BARS);
    let take = Take::finish(part, &events, bars * TICKS_BAR).ok_or("No notes in the first 64 bars")?;
    Ok((take, song.tracks.len()))
}

/// What the menu of a stage asks.
#[derive(Debug, Clone, Copy, Deserialize)]
pub enum Asked {
    Set { once: Option<bool>, quantize: Option<u8>, on: Option<bool> },
    Undo,
    Delete,
}

pub fn ask(audio: &EngineCore, stage: usize, what: Asked) -> ShownTakes {
    match what {
        Asked::Set { once, quantize, on } => set(audio, stage, once, quantize, on),
        Asked::Undo => undo(audio, stage),
        Asked::Delete => remove(audio, stage),
    }
    shown(audio)
}

/// What the audio thread has said. `slot_of`: the preset pad that a part has now.
pub(crate) fn listen(audio: &EngineCore, slot_of: impl Fn(u8) -> Option<u8>, preset: impl Fn(u8, u8)) {
    while let Ok(news) = audio.take_news.1.try_recv() {
        match news {
            News::Begin { stage, part } => {
                let slot = slot_of(part);
                lock_unpoisoned(&audio.takes).heard = Heard { stage, part, slot, events: Vec::new() };
            }
            News::Heard(e) => lock_unpoisoned(&audio.takes).heard.events.push(e),
            News::End { len } => {
                let mut h = std::mem::take(&mut lock_unpoisoned(&audio.takes).heard);
                if let Some(slot) = h.slot.filter(|_| h.events.iter().any(|e| matches!(e.1, What::Preset(_)))) {
                    h.events.insert(0, (0, What::Preset(slot))); // the loop begins again with it
                }
                let new = Take::finish(h.part, &h.events, len);
                let stage = h.stage as usize;
                if new.is_none() {
                    // nothing was played: the old one goes on
                    send(audio, &lock_unpoisoned(&audio.takes).takes, 1 << stage);
                }
                edit(audio, stage, true, |t| {
                    let take = new?;
                    *t = Some(match t.take() {
                        Some(old) => StageTake { take, on: true, ..old },
                        None => StageTake { take, once: false, quantize: 0, on: true },
                    });
                    Some(())
                });
            }
            News::Preset { part, slot } => preset(part, slot),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use What::*;

    #[test]
    fn a_take_is_made_of_whole_bars_and_whole_notes() {
        let b = TICKS_BAR;
        let t = Take::finish(0, &[(10, On(60, 90)), (500, Off(60)), (600, Off(61)), (700, On(62, 90)), (b - 50, On(64, 80))], b).unwrap();
        assert_eq!((t.bars, t.events), (1, vec![(10, On(60, 90)), (500, Off(60)), (700, On(62, 90)), (b, Off(62))]), "64 was for the next stage");
        // STOP a little after the bar, and well into it
        let long = |len| Take::finish(0, &[(0, On(60, 90)), (b + 100, On(61, 1))], len).map(|t| (t.bars, t.events.len()));
        assert_eq!((long(b + 900), long(b + 1500)), (Some((1, 2)), Some((2, 4))));
        assert_eq!(Take::finish(0, &[(0, Bend(0.5)), (9, Pedal(true))], b), None);
        // twice the same note without an end between
        let t = Take::finish(0, &[(0, On(60, 90)), (100, On(60, 91)), (200, Off(60))], b).unwrap();
        assert_eq!(t.events, [(0, On(60, 90)), (100, Off(60)), (100, On(60, 91)), (200, Off(60))]);
    }

    #[test]
    fn quantize_moves_whole_notes_and_only_in_playback() {
        let b = TICKS_BAR;
        let take = Take::finish(0, &[(250, On(60, 90)), (400, Off(60)), (b - 100, On(62, 90)), (b - 10, Off(62))], b).unwrap();
        let mut s = StageTake { take: take.clone(), once: false, quantize: 1, on: true };
        assert_eq!(*s.to_play().unwrap().events, [(0, On(62, 90)), (90, Off(62)), (240, On(60, 90)), (390, Off(60))]);
        assert_eq!(s.take, take);
        s.on = false;
        assert!(s.to_play().is_none());
    }

    #[test]
    fn to_a_midi_file_and_back() {
        let b = TICKS_BAR;
        let events = vec![(0, On(60, 90)), (100, Bend(0.5)), (240, Off(60)), (240, Pedal(true)), (250, On(64, 1)), (b + 9, Off(64)), (b + 10, Pedal(false))];
        let take = Take { part: 3, bars: 2, events };
        let s = StageTake { take: take.clone(), once: false, quantize: 0, on: false };
        assert_eq!(from_midi(&to_midi(&s, 97.0, "x"), 3).unwrap(), (take, 1));
        // as it is heard
        let q = from_midi(&to_midi(&StageTake { quantize: 1, ..s }, 97.0, "x"), 3).unwrap().0;
        assert!(q.events.contains(&(240, On(64, 1))));
        assert!(from_midi(b"no", 0).is_err() && from_midi(&crate::midi_file::write(480, 90.0, "", 0, &[], 9), 0).is_err());
    }

    #[test]
    fn a_file_with_nonsense_is_put_right() {
        let events = vec![(9_999_999, On(1, 1)), (500, On(200, 90)), (5, Bend(f32::NAN)), (100, On(60, 200))];
        let one = |part| Some(StageTake { take: Take { part, bars: 999, events: events.clone() }, once: false, quantize: 99, on: true });
        let all = sanitize(vec![one(0), one(16)]);
        assert_eq!(all.len(), PERF_STAGES);
        let s = all[0].as_ref().unwrap();
        assert_eq!((s.take.bars, s.quantize, &s.take.events), (MAX_BARS, 4, &vec![(100, On(60, 127)), (MAX_BARS * TICKS_BAR, Off(60))]));
        assert!(all[1].is_none());
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<StageTake>(&json).unwrap(), *s);
    }
}
