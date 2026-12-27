//! REC: what the app plays, in a 24-bit stereo WAV; or, for a master, in 32-bit float and as it was
//! before the soft limiter of the outputs.
//!
//! The audio callback copies its output into blocks allocated beforehand; a thread writes them to
//! disk. The callback never waits: if the disk is so late that no block is free, those frames are
//! counted as lost and the page says so.

use crossbeam_channel::{bounded, Receiver, Sender};
use hound::{SampleFormat, WavSpec, WavWriter};
use serde::Serialize;
use std::fs::{File, OpenOptions};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use z16_core::lock_unpoisoned;
use z16_core::performance::PerfInfo;

/// Interleaved stereo samples in a block (2048 frames)
const BLOCK: usize = 4096;
/// About 11 s at 48 kHz: what a slow disk may be late by
const BLOCKS: usize = 256;
/// A WAV can't be over 4 GB: the recording goes on in another file before that.
pub const MAX_FILE_BYTES: u64 = 4_200_000_000;

#[derive(Debug, Clone, Default, Serialize)]
pub struct RecStatus {
    pub recording: bool,
    /// Armed: begins with PLAY
    pub waiting: bool,
    pub seconds: f64,
    pub lost_frames: u64,
    /// The disk refused: the recording ended there
    pub error: Option<String>,
}

/// A recording that ended.
#[derive(Debug, Clone, Serialize)]
pub struct RecDone {
    /// `None`: stopped before it began, no file is left
    pub path: Option<String>,
    pub seconds: f64,
    pub lost_frames: u64,
    pub error: Option<String>,
}

/// `Neon Parade - EDM - 126 BPM - F minor`: what is known of the performance, as a file can have it.
pub fn file_name(name: &str, info: &PerfInfo, bpm: f32) -> String {
    let name = if name.trim().is_empty() { "Performance" } else { name };
    let tempo = format!("{} BPM", (bpm * 10.0).round() / 10.0);
    [name, &info.category, &tempo, &format!("{} {}", info.key, info.scale)]
        .iter()
        .map(|part| {
            let clean: String = part.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { ' ' } else { c }).collect();
            clean.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" - ")
}

#[derive(Default)]
struct Progress {
    waiting: AtomicBool,
    frames: AtomicU64,
    lost: AtomicU64,
    error: Mutex<Option<String>>,
}

/// The audio thread's end.
struct Sink {
    free: Receiver<Vec<f32>>,
    full: Sender<Vec<f32>>,
    block: Option<Vec<f32>>,
    progress: Arc<Progress>,
}

impl Sink {
    fn push(&mut self, out: &[f32], over: &[f32], channels: usize, playing: bool) {
        let p = &self.progress;
        if p.waiting.load(Ordering::Relaxed) {
            if !playing {
                return;
            }
            p.waiting.store(false, Ordering::Relaxed);
        }
        let (mut written, mut lost) = (0, 0);
        for (i, frame) in out.chunks_exact(channels).enumerate() {
            if self.block.is_none() {
                self.block = self.free.try_recv().ok();
            }
            let Some(block) = &mut self.block else {
                lost += 1;
                continue;
            };
            let (l, r) = stereo(frame);
            let (ol, or) = if let Some(&[a, b]) = over.get(i * 2..i * 2 + 2) { (a, b) } else { (0.0, 0.0) };
            block.push(l + ol);
            block.push(r + or);
            written += 1;
            if block.len() >= BLOCK {
                // as many places as blocks: never full
                let _ = self.full.try_send(self.block.take().unwrap());
            }
        }
        p.frames.fetch_add(written, Ordering::Relaxed);
        p.lost.fetch_add(lost, Ordering::Relaxed);
    }
}

/// Every stereo output of a frame together; an output without its pair goes on both sides.
fn stereo(frame: &[f32]) -> (f32, f32) {
    let pairs = frame.chunks_exact(2);
    let single = pairs.remainder().first().copied().unwrap_or(0.0);
    pairs.fold((single, single), |(l, r), p| (l + p[0], r + p[1]))
}

struct Session {
    path: PathBuf,
    sample_rate: u32,
    progress: Arc<Progress>,
    writer: JoinHandle<()>,
}

#[derive(Default)]
pub struct Recorder {
    /// The control side holds it only to put a sink or take it away
    sink: Mutex<Option<Sink>>,
    session: Mutex<Option<Session>>,
    /// The recording is of the mix before the soft limiter
    whole: AtomicBool,
}

impl Recorder {
    /// Whether the audio callback has to give `over` to [`Self::tap`].
    pub fn wants_over(&self) -> bool {
        self.whole.load(Ordering::Relaxed)
    }

    /// Called by the audio callback with each block as it goes out. `over`: what the soft limiter
    /// took away from it (stereo), or empty.
    pub fn tap(&self, out: &[f32], over: &[f32], channels: usize, playing: bool) {
        if let Ok(mut sink) = self.sink.try_lock() {
            if let Some(s) = sink.as_mut() {
                s.push(out, over, channels.max(1), playing);
            }
        }
    }

    /// Begins at once, or with PLAY (`with_play`). `name`: of the file, without extension.
    /// `whole`: 32-bit float, before the soft limiter.
    pub fn start(&self, dir: &Path, name: &str, sample_rate: u32, with_play: bool, whole: bool) -> Result<(), String> {
        let format = if whole { WavFormat::Float32 } else { WavFormat::Int24 };
        self.start_limited(dir, name, sample_rate, with_play, format, MAX_FILE_BYTES / format.frame_bytes())
    }

    fn start_limited(&self, dir: &Path, name: &str, sample_rate: u32, with_play: bool, format: WavFormat, max_frames: u64) -> Result<(), String> {
        let mut session = lock_unpoisoned(&self.session);
        if session.is_some() {
            return Err("Already recording".to_string());
        }
        std::fs::create_dir_all(dir).map_err(|e| format!("Can't make the folder {}: {e}", dir.display()))?;
        let (path, wav) = create(dir, name, sample_rate, format)?;
        let progress = Arc::new(Progress::default());
        progress.waiting.store(with_play, Ordering::Relaxed);
        let (free_tx, free) = bounded(BLOCKS);
        let (full, full_rx) = bounded(BLOCKS);
        for _ in 0..BLOCKS {
            let _ = free_tx.send(Vec::with_capacity(BLOCK));
        }
        let (d, n, p) = (dir.to_path_buf(), name.to_string(), Arc::clone(&progress));
        let writer = std::thread::spawn(move || {
            if let Err(e) = write_blocks(wav, format, &full_rx, &free_tx, sample_rate, max_frames, || create(&d, &n, sample_rate, format).map(|c| c.1)) {
                *lock_unpoisoned(&p.error) = Some(e);
            }
        });
        self.whole.store(format == WavFormat::Float32, Ordering::Relaxed);
        *lock_unpoisoned(&self.sink) = Some(Sink { free, full, block: None, progress: Arc::clone(&progress) });
        *session = Some(Session { path, sample_rate, progress, writer });
        Ok(())
    }

    /// Ends the recording and waits for its file to be complete.
    pub fn stop(&self) -> Option<RecDone> {
        let mut session = lock_unpoisoned(&self.session);
        let s = session.take()?;
        let sink = lock_unpoisoned(&self.sink).take();
        self.whole.store(false, Ordering::Relaxed);
        if let Some(mut sink) = sink {
            if let Some(last) = sink.block.take() {
                let _ = sink.full.send(last);
            }
        }
        if s.writer.join().is_err() {
            lock_unpoisoned(&s.progress.error).get_or_insert("The recording ended unexpectedly".to_string());
        }
        let frames = s.progress.frames.load(Ordering::Relaxed);
        if frames == 0 {
            // the empty file made by `start`
            let _ = std::fs::remove_file(&s.path);
        }
        let error = lock_unpoisoned(&s.progress.error).take();
        Some(RecDone {
            path: (frames > 0).then(|| s.path.to_string_lossy().into_owned()),
            seconds: frames as f64 / s.sample_rate as f64,
            lost_frames: s.progress.lost.load(Ordering::Relaxed),
            error,
        })
    }

    /// The device now runs at `sample_rate`: a file has one only, so a recording at another ends.
    pub fn device_rate(&self, sample_rate: u32) {
        let other = lock_unpoisoned(&self.session).as_ref().is_some_and(|s| s.sample_rate != sample_rate);
        if other {
            self.stop();
        }
    }

    pub fn status(&self) -> RecStatus {
        let session = lock_unpoisoned(&self.session);
        let Some(s) = session.as_ref() else { return RecStatus::default() };
        let p = &s.progress;
        let error = lock_unpoisoned(&p.error).clone();
        RecStatus {
            recording: true,
            waiting: p.waiting.load(Ordering::Relaxed),
            seconds: p.frames.load(Ordering::Relaxed) as f64 / s.sample_rate as f64,
            lost_frames: p.lost.load(Ordering::Relaxed),
            error,
        }
    }
}

pub type Wav = WavWriter<BufWriter<File>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WavFormat {
    Int16,
    Int24,
    Float32,
}

impl WavFormat {
    /// Of a stereo frame
    pub fn frame_bytes(self) -> u64 {
        match self {
            WavFormat::Int16 => 4,
            WavFormat::Int24 => 6,
            WavFormat::Float32 => 8,
        }
    }
}

/// A new file: never over one that exists (`name (2).wav`...).
pub fn new_file(dir: &Path, name: &str, ext: &str) -> Result<(PathBuf, File), String> {
    for n in 1..10_000 {
        let file = if n == 1 { format!("{name}.{ext}") } else { format!("{name} ({n}).{ext}") };
        let path = dir.join(file);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(f) => return Ok((path, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("Can't write {}: {e}", path.display())),
        }
    }
    Err(format!("Too many recordings called {name}"))
}

pub fn create(dir: &Path, name: &str, sample_rate: u32, format: WavFormat) -> Result<(PathBuf, Wav), String> {
    let (bits_per_sample, sample_format) = match format {
        WavFormat::Int16 => (16, SampleFormat::Int),
        WavFormat::Int24 => (24, SampleFormat::Int),
        WavFormat::Float32 => (32, SampleFormat::Float),
    };
    let spec = WavSpec { channels: 2, sample_rate, bits_per_sample, sample_format };
    let (path, f) = new_file(dir, name, "wav")?;
    let wav = WavWriter::new(BufWriter::new(f), spec).map_err(|e| format!("Can't write {}: {e}", path.display()))?;
    Ok((path, wav))
}

pub fn write_sample(wav: &mut Wav, format: WavFormat, s: f32) -> hound::Result<()> {
    match format {
        WavFormat::Int16 => wav.write_sample((s.clamp(-1.0, 1.0) * 32_767.0).round() as i16),
        WavFormat::Int24 => wav.write_sample((s.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32),
        WavFormat::Float32 => wav.write_sample(s),
    }
}

fn write_blocks(
    mut wav: Wav,
    format: WavFormat,
    full: &Receiver<Vec<f32>>,
    free: &Sender<Vec<f32>>,
    sample_rate: u32,
    max_frames: u64,
    next_file: impl Fn() -> Result<Wav, String>,
) -> Result<(), String> {
    let failed = |e: hound::Error| format!("Recording stopped, the disk refused it: {e}");
    let (mut in_file, mut unflushed) = (0u64, 0u64);
    while let Ok(mut block) = full.recv() {
        for frame in block.chunks_exact(2) {
            if in_file >= max_frames {
                std::mem::replace(&mut wav, next_file()?).finalize().map_err(failed)?;
                in_file = 0;
            }
            for s in frame {
                write_sample(&mut wav, format, *s).map_err(failed)?;
            }
            in_file += 1;
        }
        unflushed += block.len() as u64 / 2;
        // the header too: after a crash the file still opens
        if unflushed >= sample_rate as u64 * 5 {
            unflushed = 0;
            wav.flush().map_err(failed)?;
        }
        block.clear();
        let _ = free.try_send(block);
    }
    wav.finalize().map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sycore_rec_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn read(path: &Path) -> Vec<i32> {
        hound::WavReader::open(path).unwrap().samples::<i32>().map(|s| s.unwrap()).collect()
    }

    #[test]
    fn every_frame_is_in_the_file_with_all_outputs() {
        let dir = temp("all");
        let rec = Recorder::default();
        rec.tap(&[0.9; 8], &[], 4, true); // not recording
        rec.start(&dir, "Take", 48000, false, false).unwrap();
        assert!(rec.start(&dir, "Take", 48000, false, false).is_err());
        // two stereo outputs; blocks that are no multiple of the ones written
        let out: Vec<f32> = [0.25, -0.25, 0.25, 0.0].repeat(333);
        for _ in 0..30 {
            rec.tap(&out, &[], 4, false);
        }
        assert!(rec.status().recording);
        let done = rec.stop().unwrap();
        assert_eq!((done.lost_frames, done.error), (0, None));
        let samples = read(Path::new(&done.path.unwrap()));
        assert_eq!(samples.len(), 333 * 30 * 2);
        assert!(samples.chunks(2).all(|f| f == [4_194_304, -2_097_152]), "{:?}", &samples[..2]);
        assert!(!rec.status().recording && rec.stop().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn for_a_master_the_file_has_what_the_limiter_took_away() {
        let dir = temp("whole");
        let rec = Recorder::default();
        assert!(!rec.wants_over());
        rec.start(&dir, "Take", 48000, false, true).unwrap();
        assert!(rec.wants_over());
        rec.tap(&[0.875, -0.875, 0.25, 0.25], &[1.0, -0.5, 0.0, 0.0], 2, false);
        let path = rec.stop().unwrap().path.unwrap();
        assert!(!rec.wants_over());
        let got: Vec<f32> = hound::WavReader::open(path).unwrap().samples().map(|s| s.unwrap()).collect();
        assert_eq!(got, [1.875, -1.375, 0.25, 0.25]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn with_play_it_begins_at_play_and_leaves_no_empty_file() {
        let dir = temp("play");
        let rec = Recorder::default();
        rec.start(&dir, "Take", 44100, true, false).unwrap();
        rec.tap(&[0.5; 200], &[], 2, false);
        assert!(rec.status().waiting);
        assert!(rec.stop().unwrap().path.is_none());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

        rec.start(&dir, "Take", 44100, true, false).unwrap();
        rec.tap(&[0.5; 200], &[], 2, false);
        rec.tap(&[0.25; 200], &[], 2, true);
        rec.tap(&[0.25; 200], &[], 2, false); // STOP doesn't end it: the tails are wanted
        assert!(!rec.status().waiting);
        let first = rec.stop().unwrap().path.unwrap();
        assert_eq!(read(Path::new(&first)), vec![2_097_152; 400]);

        // the same name again doesn't touch the first
        rec.start(&dir, "Take", 44100, false, false).unwrap();
        rec.tap(&[0.0; 2], &[], 2, false);
        assert!(rec.stop().unwrap().path.unwrap().ends_with("Take (2).wav"));
        assert_eq!(read(Path::new(&first)).len(), 400);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_long_recording_goes_on_in_another_file() {
        let dir = temp("long");
        let rec = Recorder::default();
        rec.start_limited(&dir, "Take", 48000, false, WavFormat::Int24, 1000).unwrap();
        rec.tap(&[0.5; 5000], &[], 2, true);
        rec.device_rate(48000);
        assert!(rec.status().recording);
        rec.device_rate(44100);
        assert!(!rec.status().recording, "another sample rate ends it");
        let lens = ["Take.wav", "Take (2).wav", "Take (3).wav"].map(|f| read(&dir.join(f)).len() / 2);
        assert_eq!(lens, [1000, 1000, 500]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_late_disk_loses_frames_without_stopping_the_audio() {
        let progress = Arc::new(Progress::default());
        let (_free_tx, free) = bounded::<Vec<f32>>(1);
        let (full, _full_rx) = bounded(1);
        let mut sink = Sink { free, full, block: None, progress: Arc::clone(&progress) };
        sink.push(&[0.1; 64], &[], 2, true);
        assert_eq!((progress.frames.load(Ordering::Relaxed), progress.lost.load(Ordering::Relaxed)), (0, 32));
    }

    #[test]
    fn the_name_has_what_is_known() {
        let info = |category: &str, key: &str, scale: &str| PerfInfo { category: category.into(), key: key.into(), scale: scale.into(), ..PerfInfo::default() };
        assert_eq!(file_name("Neon Parade", &info("EDM", "F", "minor"), 126.0), "Neon Parade - EDM - 126 BPM - F minor");
        assert_eq!(file_name("", &info("", "", ""), 120.46), "Performance - 120.5 BPM");
        assert_eq!(file_name("A: b?", &info("Drum / Bass", "D", ""), 174.0), "A b - Drum Bass - 174 BPM - D");
    }

    #[test]
    fn outputs_are_summed() {
        assert_eq!(stereo(&[0.5]), (0.5, 0.5));
        assert_eq!(stereo(&[0.5, 0.25]), (0.5, 0.25));
        assert_eq!(stereo(&[0.5, 0.25, 0.25, 0.125]), (0.75, 0.375));
    }
}
