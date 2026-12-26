//! The tracks of the setlist, mixed with what the engine plays: MP3, WAV and FLAC read from the disk
//! as they play, brought to the sample rate of the device, with a crossfade from one to the next.
//!
//! A thread per track decodes into blocks allocated beforehand; the audio callback ([`Mixer`]) only
//! takes them. It never waits, allocates or frees: what it is done with goes back in a queue.

use crossbeam_channel::{bounded, Receiver, Sender, TryRecvError};
use std::collections::VecDeque;
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_MP3, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const EXTENSIONS: [&str; 3] = ["mp3", "wav", "flac"];

/// Interleaved stereo samples in a block (2048 frames)
const BLOCK: usize = 4096;
/// About 4 s at 48 kHz
const BLOCKS: usize = 96;
/// Blocks ready before a track may start
const PREROLL: usize = 8;
/// A track cut short goes down in this time, so that it doesn't click
const CUT_S: f32 = 0.01;
/// Time of the engine to go silent, and back, around another performance
pub const DUCK: Duration = Duration::from_millis(80);

// ==================== FILES ====================

pub struct Source {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track: u32,
    pub rate: u32,
    /// Frames, at the rate of the file
    pub frames: Option<u64>,
    pub mp3: bool,
    /// Frames to throw away: a seek arrives a little before
    skip: u64,
    samples: Option<SampleBuffer<f32>>,
}

impl Source {
    pub fn open(path: &Path) -> Result<Self, String> {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let file = File::open(path).map_err(|e| format!("{name}: {e}"))?;
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let options = FormatOptions { enable_gapless: true, ..Default::default() };
        let probed = symphonia::default::get_probe().format(&hint, stream, &options, &MetadataOptions::default()).map_err(|e| format!("{name}: not an audio file that can be read ({e})"))?;
        let format = probed.format;
        let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or_else(|| format!("{name}: no audio in it"))?;
        let p = &track.codec_params;
        let decoder = symphonia::default::get_codecs().make(p, &DecoderOptions::default()).map_err(|e| format!("{name}: {e}"))?;
        let rate = p.sample_rate.filter(|r| *r > 0).ok_or_else(|| format!("{name}: no sample rate"))?;
        Ok(Self { track: track.id, rate, frames: p.n_frames, mp3: p.codec == CODEC_TYPE_MP3, skip: 0, samples: None, decoder, format })
    }

    /// The next frames, stereo, added to `out`; `false`: the end.
    pub fn read(&mut self, out: &mut Vec<f32>) -> bool {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(_) => return false,
            };
            if packet.track_id() != self.track {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(d) => d,
                Err(Error::DecodeError(_)) => continue, // a damaged piece: goes on after it
                Err(_) => return false,
            };
            let (spec, frames) = (*decoded.spec(), decoded.capacity());
            let channels = spec.channels.count().max(1);
            if self.samples.as_ref().is_none_or(|s| s.capacity() < frames * channels) {
                self.samples = Some(SampleBuffer::new(frames as u64, spec));
            }
            let Some(samples) = &mut self.samples else { return false };
            samples.copy_interleaved_ref(decoded);
            let got = samples.samples();
            let skip = self.skip.min((got.len() / channels) as u64);
            self.skip -= skip;
            for f in got[skip as usize * channels..].chunks_exact(channels) {
                out.extend_from_slice(&[f[0], *f.get(1).unwrap_or(&f[0])]);
            }
            return true;
        }
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        let to = SeekTo::Time { time: seconds.into(), track_id: Some(self.track) };
        let at = self.format.seek(SeekMode::Accurate, to).map_err(|e| format!("Can't go to that point: {e}"))?;
        self.decoder.reset();
        self.skip = at.required_ts.saturating_sub(at.actual_ts);
        Ok(())
    }
}

/// Length in seconds. An MP3 is gone through: what its header says may be a guess, and a crossfade
/// has to know where the end is.
pub fn length(path: &Path) -> Result<f64, String> {
    let mut s = Source::open(path)?;
    let frames = match s.frames {
        Some(n) if !s.mp3 => n,
        _ => {
            let mut n = 0;
            while let Ok(p) = s.format.next_packet() {
                if p.track_id() == s.track {
                    n += p.dur();
                }
            }
            n
        }
    };
    if frames == 0 {
        return Err(format!("{}: it is empty", path.file_name().unwrap_or_default().to_string_lossy()));
    }
    Ok(frames as f64 / s.rate as f64)
}

// ==================== SAMPLE RATE ====================

/// Windowed sinc, 32 zero crossings on each side.
pub struct Resampler {
    /// Input frames per output frame
    step: f64,
    half: usize,
    /// The kernel from 0 to `half`, `FINE` values per input frame
    kernel: Vec<f32>,
    input: VecDeque<[f32; 2]>,
    at: f64,
}

const FINE: usize = 512;

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let step = from as f64 / to as f64;
        // going down, what the new rate can't hold is taken away
        let cutoff = (1.0 / step).min(1.0) * 0.95;
        let half = (32.0 / cutoff).ceil() as usize;
        let kernel = (0..=half * FINE + 1)
            .map(|i| {
                let x = i as f64 / FINE as f64;
                let w = (x / half as f64).min(1.0);
                let window = 0.42 + 0.5 * (std::f64::consts::PI * w).cos() + 0.08 * (2.0 * std::f64::consts::PI * w).cos();
                let a = std::f64::consts::PI * cutoff * x;
                let sinc = if x == 0.0 { 1.0 } else { a.sin() / a };
                (cutoff * sinc * window) as f32
            })
            .collect();
        Self { step, half, kernel, input: vec![[0.0; 2]; half].into(), at: half as f64 }
    }

    pub fn push(&mut self, stereo: &[f32], out: &mut Vec<f32>) {
        self.input.extend(stereo.chunks_exact(2).map(|f| [f[0], f[1]]));
        while self.at as usize + self.half < self.input.len() {
            let base = self.at as usize;
            let (mut l, mut r) = (0.0f32, 0.0f32);
            for i in base + 1 - self.half..=base + self.half {
                let x = (i as f64 - self.at).abs() * FINE as f64;
                let (k, frac) = (x as usize, x.fract() as f32);
                let Some(&[a, b]) = self.kernel.get(k..k + 2).and_then(|s| <&[f32; 2]>::try_from(s).ok()) else { continue };
                let h = a + (b - a) * frac;
                let [il, ir] = self.input[i];
                l += il * h;
                r += ir * h;
            }
            out.extend_from_slice(&[l, r]);
            self.at += self.step;
        }
        let done = (self.at as usize + 1).saturating_sub(self.half).min(self.input.len());
        self.input.drain(..done);
        self.at -= done as f64;
    }

    pub fn end(&mut self, out: &mut Vec<f32>) {
        let tail = vec![0.0; self.half * 2]; // `half` frames, stereo
        self.push(&tail, out);
    }
}

// ==================== A TRACK THAT PLAYS ====================

struct Fade {
    from: f32,
    to: f32,
    at: u32,
    len: u32,
}

/// The audio thread's end of a track.
pub struct Deck {
    pub id: u32,
    full: Receiver<Vec<f32>>,
    free: Sender<Vec<f32>>,
    block: Option<Vec<f32>>,
    at: usize,
    /// Frames, at the rate of the device
    pos: u64,
    total: u64,
    volume: f32,
    /// Moves towards `volume`
    now: f32,
    level: f32,
    fade: Option<Fade>,
    /// PLAY of the performance when the track is here
    play_at: Option<u64>,
    over: bool,
}

/// How a track is to be played.
#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub id: u32,
    pub seconds: f64,
    /// Where it begins
    pub from: f64,
    pub volume: f32,
    /// Seconds from its beginning to PLAY of the performance
    pub play_after: Option<f64>,
}

impl Deck {
    /// Opens the file and waits for its first blocks.
    pub fn open(path: &Path, rate: u32, cue: &Cue) -> Result<Self, String> {
        let mut source = Source::open(path)?;
        if cue.from > 0.0 {
            source.seek(cue.from)?;
        }
        let (free, free_rx) = bounded::<Vec<f32>>(BLOCKS);
        let (full_tx, full) = bounded(BLOCKS);
        for _ in 0..BLOCKS {
            let _ = free.send(Vec::with_capacity(BLOCK));
        }
        let ended = Arc::new(AtomicBool::new(false));
        let end = Arc::clone(&ended);
        std::thread::spawn(move || decode(source, rate, full_tx, free_rx, &end));
        let asked = Instant::now();
        // a short track may be all there with fewer blocks
        while full.len() < PREROLL && !ended.load(Ordering::Acquire) && asked.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let frames = |s: f64| (s * rate as f64).round() as u64;
        Ok(Self {
            id: cue.id,
            full,
            free,
            block: None,
            at: 0,
            pos: frames(cue.from),
            total: frames(cue.seconds),
            volume: cue.volume,
            now: cue.volume,
            level: 1.0,
            fade: None,
            play_at: cue.play_after.map(frames),
            over: false,
        })
    }

    fn left(&self) -> u64 {
        if self.over { 0 } else { self.total.saturating_sub(self.pos) }
    }

    fn fade(&mut self, to: f32, len: u32) {
        self.fade = Some(Fade { from: self.level, to, at: 0, len: len.max(1) });
    }

    pub fn over(&self) -> bool {
        self.over
    }

    pub fn pos(&self) -> u64 {
        self.pos
    }

    /// Whether [`Self::frame`] can go on: there is a frame, or the track is over.
    pub fn ready(&mut self) -> bool {
        if self.over {
            return true;
        }
        if self.block.as_ref().is_none_or(|b| self.at + 1 >= b.len()) {
            if let Some(mut b) = self.block.take() {
                b.clear();
                let _ = self.free.try_send(b); // as many places as blocks
            }
            self.at = 0;
            match self.full.try_recv() {
                Ok(b) => self.block = Some(b),
                Err(TryRecvError::Empty) => return false, // the disk is late: waits for it
                Err(TryRecvError::Disconnected) => {
                    self.over = true;
                }
            }
        }
        true
    }

    pub fn frame(&mut self) -> (f32, f32) {
        if !self.ready() || self.over {
            return (0.0, 0.0);
        }
        let Some(b) = self.block.as_ref().filter(|b| b.len() >= 2) else { return (0.0, 0.0) };
        let (l, r) = (b[self.at], b[self.at + 1]);
        self.at += 2;
        self.pos += 1;
        if let Some(f) = &mut self.fade {
            f.at += 1;
            let x = f.at as f32 / f.len as f32 * std::f32::consts::FRAC_PI_2;
            // the two sides of a crossfade have the same power together at every moment
            self.level = if f.to >= f.from { f.from + (f.to - f.from) * x.sin() } else { f.to + (f.from - f.to) * x.cos() };
            if f.at >= f.len {
                self.level = f.to;
                self.over = f.to == 0.0;
                self.fade = None;
            }
        }
        self.now += (self.volume - self.now) * 0.002;
        let g = self.level * self.now;
        (l * g, r * g)
    }
}

fn decode(mut source: Source, rate: u32, full: Sender<Vec<f32>>, free: Receiver<Vec<f32>>, ended: &AtomicBool) {
    let mut resampler = (source.rate != rate).then(|| Resampler::new(source.rate, rate));
    let mut read = Vec::new();
    let mut ready: Vec<f32> = Vec::new();
    let mut more = true;
    while more {
        read.clear();
        more = source.read(&mut read);
        match &mut resampler {
            Some(r) if more => r.push(&read, &mut ready),
            Some(r) => r.end(&mut ready),
            None => ready.extend_from_slice(&read),
        }
        let whole = if more { ready.len() / BLOCK * BLOCK } else { ready.len() };
        for chunk in ready[..whole].chunks(BLOCK) {
            let Ok(mut b) = free.recv() else { return }; // the track was taken away
            b.extend_from_slice(chunk);
            if full.send(b).is_err() {
                return;
            }
        }
        ready.drain(..whole);
    }
    drop(full); // the end
    ended.store(true, Ordering::Release);
    // the blocks come back here to the last, so that the audio thread frees none
    while free.recv().is_ok() {}
}

// ==================== AUDIO CALLBACK ====================

pub enum Cmd {
    /// Now, over what plays, in so many frames
    Start(Box<Deck>, u32),
    /// When the one that plays has so many frames left
    Queue(Box<Deck>, u32),
    Unqueue,
    Stop(u32),
    Pause(bool),
    Volume(u32, f32),
    /// The engine silent, while another performance is put on
    Duck(bool),
}

#[derive(Default)]
struct Meter {
    /// Last track started, 0 when nothing plays
    id: AtomicU32,
    pos: AtomicU64,
    queued: AtomicU32,
    paused: AtomicBool,
}

/// What the callback says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heard {
    pub id: u32,
    pub pos: u64,
    pub queued: u32,
    pub paused: bool,
}

const DECKS: usize = 6;

/// Lives in the audio callback.
pub struct Mixer {
    cmds: Receiver<Cmd>,
    trash: Sender<Box<Deck>>,
    meter: Arc<Meter>,
    /// The last is the one that plays, the others go away
    decks: Vec<Box<Deck>>,
    queued: Option<(Box<Deck>, u32)>,
    paused: bool,
    /// 0 paused, 1 playing
    run: f32,
    ducked: bool,
    engine: f32,
}

/// The other side of the [`Mixer`].
#[derive(Clone)]
pub struct Remote {
    cmds: Sender<Cmd>,
    trash: Receiver<Box<Deck>>,
    meter: Arc<Meter>,
}

impl Remote {
    pub fn send(&self, c: Cmd) {
        // tracks that ended are freed here
        while self.trash.try_recv().is_ok() {}
        let _ = self.cmds.try_send(c);
    }

    pub fn heard(&self) -> Heard {
        while self.trash.try_recv().is_ok() {}
        let m = &self.meter;
        Heard { id: m.id.load(Ordering::Acquire), pos: m.pos.load(Ordering::Relaxed), queued: m.queued.load(Ordering::Relaxed), paused: m.paused.load(Ordering::Relaxed) }
    }
}

pub fn mixer() -> (Mixer, Remote) {
    let (tx, cmds) = bounded(64);
    let (trash, bin) = bounded(256);
    let meter = Arc::new(Meter::default());
    let m = Mixer { cmds, trash, meter: Arc::clone(&meter), decks: Vec::with_capacity(DECKS + 1), queued: None, paused: false, run: 1.0, ducked: false, engine: 1.0 };
    (m, Remote { cmds: tx, trash: bin, meter })
}

impl Mixer {
    fn throw(&self, d: Box<Deck>) {
        let _ = self.trash.try_send(d);
    }

    fn start(&mut self, mut deck: Box<Deck>, fade: u32, cut: u32) {
        if self.decks.iter().any(|d| !d.over) {
            for d in &mut self.decks {
                d.fade(0.0, fade.max(cut));
            }
            if fade > 0 {
                deck.level = 0.0;
                deck.fade(1.0, fade);
            }
        }
        if self.decks.len() >= DECKS {
            let oldest = self.decks.remove(0);
            self.throw(oldest);
        }
        self.decks.push(deck);
    }

    /// Before the engine renders the block; `true`: PLAY of the performance is in it.
    pub fn begin(&mut self, frames: usize, rate: f32) -> bool {
        let cut = (CUT_S * rate) as u32;
        while let Ok(c) = self.cmds.try_recv() {
            match c {
                Cmd::Start(d, fade) => {
                    self.paused = false;
                    self.run = 1.0;
                    self.start(d, fade, cut);
                }
                Cmd::Queue(d, fade) => {
                    if let Some((old, _)) = self.queued.replace((d, fade)) {
                        self.throw(old);
                    }
                }
                Cmd::Unqueue => {
                    if let Some((old, _)) = self.queued.take() {
                        self.throw(old);
                    }
                }
                Cmd::Stop(fade) => {
                    if let Some((old, _)) = self.queued.take() {
                        self.throw(old);
                    }
                    if self.paused {
                        self.decks.iter_mut().for_each(|d| d.over = true);
                        self.paused = false;
                    }
                    self.decks.iter_mut().for_each(|d| d.fade(0.0, fade.max(cut)));
                }
                Cmd::Pause(on) => self.paused = on,
                Cmd::Volume(id, v) => {
                    let queued = self.queued.iter_mut().map(|q| &mut q.0);
                    self.decks.iter_mut().chain(queued).filter(|d| d.id == id).for_each(|d| d.volume = v);
                }
                Cmd::Duck(on) => self.ducked = on,
            }
        }
        if self.paused {
            return false;
        }
        match self.decks.last_mut() {
            Some(d) if !d.over && d.play_at.is_some_and(|at| at < d.pos + frames as u64) => {
                d.play_at = None;
                true
            }
            _ => false,
        }
    }

    /// The engine alone, silent while another performance is put on. `over`: what its limiter took
    /// away (stereo, or empty), that goes with it.
    pub fn duck(&mut self, out: &mut [f32], over: &mut [f32], channels: usize, rate: f32) {
        let to = if self.ducked { 0.0 } else { 1.0 };
        if self.engine == to && to == 1.0 {
            return;
        }
        let step = 1.0 / (DUCK.as_secs_f32() * 0.8 * rate);
        for (i, f) in out.chunks_exact_mut(channels).enumerate() {
            self.engine = if to > self.engine { (self.engine + step).min(1.0) } else { (self.engine - step).max(0.0) };
            let o = over.get_mut(i * 2..i * 2 + 2).unwrap_or_default();
            f.iter_mut().chain(o).for_each(|s| *s *= self.engine);
        }
    }

    /// Adds the tracks to the first two outputs, and to `over` (stereo, or empty) what is limited here.
    pub fn mix(&mut self, out: &mut [f32], over: &mut [f32], channels: usize, rate: f32) {
        let cut = (CUT_S * rate) as u32;
        if !self.decks.is_empty() || self.queued.is_some() {
            let step = 1.0 / (CUT_S * rate);
            for (i, f) in out.chunks_exact_mut(channels).enumerate() {
                let to = if self.paused { 0.0 } else { 1.0 };
                self.run = if to > self.run { (self.run + step).min(1.0) } else { (self.run - step).max(to) };
                if self.paused && self.run == 0.0 {
                    break;
                }
                if self.queued.as_ref().is_some_and(|(_, fade)| self.decks.last().is_some_and(|d| d.left() <= *fade as u64)) {
                    if let Some((d, fade)) = self.queued.take() {
                        self.start(d, fade, cut);
                    }
                }
                let (mut l, mut r) = (0.0, 0.0);
                for d in &mut self.decks {
                    let (a, b) = d.frame();
                    l += a;
                    r += b;
                }
                if l == 0.0 && r == 0.0 {
                    continue;
                }
                let sum = if let [a, b, ..] = f {
                    let sum = [*a + l * self.run, *b + r * self.run];
                    [*a, *b] = sum.map(soft);
                    sum
                } else {
                    let sum = f[0] + (l + r) * 0.5 * self.run;
                    f[0] = soft(sum);
                    [sum; 2]
                };
                if let Some(o) = over.get_mut(i * 2..i * 2 + 2) {
                    o.iter_mut().zip(sum).for_each(|(o, s)| *o += s - soft(s));
                }
            }
            // one still to be followed by the queued one stays: it says when
            while let Some(i) = self.decks.iter().position(|d| d.over) {
                if self.queued.is_some() && self.decks.len() == 1 {
                    break;
                }
                let d = self.decks.remove(i);
                self.throw(d);
            }
        }
        let last = self.decks.last();
        self.meter.pos.store(last.map_or(0, |d| d.pos), Ordering::Relaxed);
        self.meter.queued.store(self.queued.as_ref().map_or(0, |q| q.0.id), Ordering::Relaxed);
        self.meter.paused.store(self.paused, Ordering::Relaxed);
        self.meter.id.store(last.map_or(0, |d| d.id), Ordering::Release);
    }
}

/// Untouched up to 0.9, then round: a track over the engine doesn't crackle.
fn soft(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.9 { x } else { x.signum() * (0.9 + 0.1 * ((a - 0.9) / 0.1).tanh()) }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::path::PathBuf;

    pub fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sycore_player_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A WAV of `seconds`, `f(t)` on the left and half of it on the right.
    pub fn wav(path: &Path, rate: u32, seconds: f64, f: impl Fn(f64) -> f64) {
        let spec = hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..(seconds * rate as f64).round() as usize {
            let v = f(i as f64 / rate as f64) * 32767.0;
            w.write_sample(v as i16).unwrap();
            w.write_sample((v * 0.5) as i16).unwrap();
        }
        w.finalize().unwrap();
    }

    fn cue(id: u32, seconds: f64) -> Cue {
        Cue { id, seconds, from: 0.0, volume: 1.0, play_after: None }
    }

    /// Renders `frames`, giving the decoder the time it has when it really plays.
    pub fn run(m: &mut Mixer, frames: usize, rate: u32) -> Vec<f32> {
        let mut all = Vec::new();
        for _ in 0..frames.div_ceil(480) {
            let mut out = vec![0.0; 960];
            m.begin(480, rate as f32);
            for d in &m.decks {
                let asked = Instant::now();
                while d.full.is_empty() && !d.over && asked.elapsed() < Duration::from_millis(20) {
                    std::thread::yield_now();
                }
            }
            m.mix(&mut out, &mut [], 2, rate as f32);
            all.extend(out);
        }
        all.truncate(frames * 2);
        all
    }

    #[test]
    fn a_file_plays_as_it_is_and_its_length_is_known() {
        let dir = temp("plain");
        let path = dir.join("a.wav");
        wav(&path, 48000, 0.5, |t| t);
        assert_eq!(length(&path).unwrap(), 0.5);
        let (mut m, r) = mixer();
        r.send(Cmd::Start(Box::new(Deck::open(&path, 48000, &cue(7, 0.5)).unwrap()), 0));
        let out = run(&mut m, 24_480, 48000);
        for i in [0, 100, 4095, 4096, 10_000, 23_999] {
            assert!((out[i * 2] - i as f32 / 48000.0).abs() < 1e-3, "{i}: {}", out[i * 2]);
            assert!((out[i * 2 + 1] - i as f32 / 96000.0).abs() < 1e-3);
        }
        assert_eq!(out[24_000 * 2], 0.0);
        assert_eq!(r.heard().id, 0, "it ended");
        assert!(length(&dir.join("none.mp3")).is_err());
        std::fs::write(dir.join("text.mp3"), "not music").unwrap();
        assert!(Deck::open(&dir.join("text.mp3"), 48000, &cue(1, 1.0)).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn another_sample_rate_keeps_pitch_level_and_length() {
        for (from, to) in [(44100u32, 48000u32), (96000, 44100)] {
            let mut r = Resampler::new(from, to);
            let mut out = Vec::new();
            let tone = |rate: u32, hz: f64, i: usize| (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin() as f32 * 0.5;
            let input: Vec<f32> = (0..from as usize / 2).flat_map(|i| [tone(from, 1000.0, i), 0.25]).collect();
            input.chunks(1000).for_each(|c| r.push(c, &mut out));
            r.end(&mut out);
            let frames = out.len() / 2;
            assert!(frames.abs_diff(to as usize / 2) <= 2, "{from} -> {to}: {frames}");
            for i in 2000..frames - 2000 {
                assert!((out[i * 2] - tone(to, 1000.0, i)).abs() < 2e-3, "{from} -> {to} at {i}");
                assert!((out[i * 2 + 1] - 0.25).abs() < 2e-3);
            }
        }
        // what doesn't fit in the new rate isn't heard as something else
        let mut r = Resampler::new(96000, 44100);
        let mut out = Vec::new();
        let input: Vec<f32> = (0..48000).flat_map(|i| [(std::f64::consts::TAU * 30000.0 * i as f64 / 96000.0).sin() as f32; 2]).collect();
        r.push(&input, &mut out);
        assert!(out[4000..out.len() - 4000].iter().all(|s| s.abs() < 1e-3));
    }

    /// With real files: `SYCORE_TRACKS=folder cargo test real_files -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_files_are_as_long_as_they_say() {
        let dir = std::env::var("SYCORE_TRACKS").expect("SYCORE_TRACKS");
        let files = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path());
        for p in files.filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.contains(&e.to_lowercase().as_str()))) {
            let asked = Instant::now();
            let seconds = length(&p).unwrap();
            let measured = asked.elapsed();
            let mut s = Source::open(&p).unwrap();
            let (mut n, mut peak, mut out) = (0, 0.0f32, Vec::new());
            while s.read(&mut out) {
                n += out.len() / 2;
                peak = out.iter().fold(peak, |m, x| m.max(x.abs()));
                out.clear();
            }
            let heard = n as f64 / s.rate as f64;
            // from the middle: the same samples as reading up to there
            s = Source::open(&p).unwrap();
            s.seek(seconds / 2.0).unwrap();
            let mut left = 0;
            while s.read(&mut out) {
                left += out.len() / 2;
                out.clear();
            }
            let rest = left as f64 / s.rate as f64;
            println!("{} Hz mp3={} length {seconds:.3} s in {measured:?}, decoded {heard:.3}, from half {rest:.3}, peak {peak:.2}", s.rate, s.mp3);
            assert!((heard - seconds).abs() < 0.06 && (rest - seconds / 2.0).abs() < 0.06 && peak > 0.01);
        }
    }

    #[test]
    fn a_crossfade_keeps_the_power_and_a_cut_leaves_no_hole() {
        let dir = temp("fade");
        let (a, b) = (dir.join("a.wav"), dir.join("b.wav"));
        wav(&a, 48000, 1.0, |_| 0.5);
        wav(&b, 48000, 1.0, |_| -0.25);
        let open = |p: &Path, id| Box::new(Deck::open(p, 48000, &cue(id, 1.0)).unwrap());
        // half a second together, begun half a second before the end
        let (mut m, r) = mixer();
        r.send(Cmd::Start(open(&a, 1), 0));
        r.send(Cmd::Queue(open(&b, 2), 24_000));
        let out = run(&mut m, 24_000, 48000);
        assert!(out.chunks(2).all(|f| (f[0] - 0.5).abs() < 1e-3));
        assert_eq!((r.heard().id, r.heard().queued), (1, 2));
        let mid = run(&mut m, 24_000, 48000);
        assert_eq!((r.heard().id, r.heard().queued), (2, 0));
        let half = std::f32::consts::FRAC_1_SQRT_2;
        assert!((mid[12_000 * 2] - (0.5 - 0.25) * half).abs() < 2e-3, "{}", mid[12_000 * 2]);
        assert!(mid.chunks(2).zip(mid.chunks(2).skip(1)).all(|(x, y)| (x[0] - y[0]).abs() < 1e-3), "a jump");
        let end = run(&mut m, 24_000, 48000);
        assert!(end[200..].chunks(2).take(23_000).all(|f| (f[0] + 0.25).abs() < 1e-3));
        // no crossfade: the first frame of one after the last of the other
        let (mut m, r) = mixer();
        r.send(Cmd::Start(open(&a, 1), 0));
        r.send(Cmd::Queue(open(&b, 2), 0));
        let out = run(&mut m, 60_000, 48000);
        assert!((out[47_999 * 2] - 0.5).abs() < 1e-3 && (out[48_000 * 2] + 0.25).abs() < 1e-3, "{} {}", out[47_999 * 2], out[48_000 * 2]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pause_volume_seek_and_the_performance_on_time() {
        let dir = temp("pause");
        let a = dir.join("a.wav");
        wav(&a, 48000, 2.0, |t| t / 4.0);
        let (mut m, r) = mixer();
        // from the middle, with PLAY 1.1 s from the beginning of the track
        let c = Cue { from: 1.0, play_after: Some(1.1), ..cue(3, 2.0) };
        r.send(Cmd::Start(Box::new(Deck::open(&a, 48000, &c).unwrap()), 0));
        assert!((run(&mut m, 480, 48000)[0] - 0.25).abs() < 1e-3);
        let blocks = (1..100).find(|_| {
            let play = m.begin(480, 48000.0);
            m.mix(&mut [0.0; 960], &mut [], 2, 48000.0);
            play
        });
        assert_eq!(blocks, Some(10), "PLAY in the block with frame 52800");
        r.send(Cmd::Pause(true));
        run(&mut m, 960, 48000);
        let at = r.heard();
        assert!(at.paused && run(&mut m, 4800, 48000).iter().all(|s| *s == 0.0));
        assert_eq!(r.heard().pos, at.pos);
        r.send(Cmd::Pause(false));
        r.send(Cmd::Volume(3, 0.0));
        run(&mut m, 9600, 48000);
        assert!(run(&mut m, 480, 48000).iter().all(|s| s.abs() < 1e-3));
        r.send(Cmd::Stop(0));
        run(&mut m, 960, 48000);
        assert_eq!(r.heard().id, 0);
        // the engine goes silent and comes back
        let mut out = vec![0.5; 9600];
        r.send(Cmd::Duck(true));
        m.begin(4800, 48000.0);
        m.duck(&mut out, &mut [], 2, 48000.0);
        assert!(out[0] > 0.49 && out[9599] == 0.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
