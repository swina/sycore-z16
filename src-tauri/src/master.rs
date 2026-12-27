//! MASTER: a recording (or any WAV, FLAC, MP3) brought to a loudness, under a true-peak ceiling, in
//! a new WAV: a temporary one, to be listened to, that [`save`] puts beside the recording. The file is gone through more than once and never held in memory, so that
//! a concert of hours is no problem.

use crate::mp3;
use crate::player::{Resampler, Source};
use crate::recorder::{self, WavFormat, MAX_FILE_BYTES};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use z16_core::master_tone::{Chain, LevelMeter, Levels, Shape, Tone};
use z16_core::mastering::{Dither, Frame, Limiter, Measures, Meter, Spectrum, Speed};

const CANCELLED: &str = "Cancelled";
/// Times the limiter is tried before the file is written
const TRIES: usize = 6;
/// Left under the ceiling, dB: the peaks are not measured better than this
const MARGIN: f64 = 0.2;
/// Gain, dB, that may be added to make up for what the limiter takes away
const MAKE_UP: f64 = 12.0;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// LUFS, integrated
    pub loudness: f64,
    /// dBTP
    pub ceiling: f64,
    /// 16 or 24
    pub bits: u8,
    /// `None`: the one of the file
    pub rate: Option<u32>,
    #[serde(default)]
    pub tone: Tone,
    pub limiter: Speed,
}

#[derive(Debug, Clone, Serialize)]
pub struct Analysis {
    pub path: String,
    pub name: String,
    pub seconds: f64,
    pub rate: u32,
    pub measures: Measures,
    pub spectrum: Vec<f64>,
    /// For the compressor
    pub levels: Levels,
}

#[derive(Debug, Clone, Serialize)]
pub struct Done {
    pub path: String,
    pub before: Measures,
    pub after: Measures,
    pub spectrum: Vec<f64>,
    /// dB
    pub gain: f64,
    /// The most that the limiter took away, dB
    pub reduction: f64,
    /// And the compressor, from lows, mids and highs
    pub compressed: [f64; 3],
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub busy: bool,
    /// Times the file was gone through, this one included
    pub pass: u32,
    /// Of this time, 0..=1
    pub progress: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct Mp3 {
    pub path: String,
    /// Of the MP3, decoded
    pub measures: Measures,
    /// dB that it is below the master, for its peaks not to distort
    pub lowered: f64,
}

/// The work in progress: one at a time.
#[derive(Default)]
pub struct Job {
    busy: AtomicBool,
    cancel: AtomicBool,
    pass: AtomicU32,
    permille: AtomicU32,
}

struct Busy<'a>(&'a Job);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::Release);
    }
}

impl Job {
    fn begin(&self) -> Result<Busy<'_>, String> {
        if self.busy.swap(true, Ordering::AcqRel) {
            return Err("MASTER is already at work".to_string());
        }
        self.cancel.store(false, Ordering::Relaxed);
        self.pass.store(0, Ordering::Relaxed);
        self.permille.store(0, Ordering::Relaxed);
        Ok(Busy(self))
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn status(&self) -> Status {
        Status {
            busy: self.busy.load(Ordering::Acquire),
            pass: self.pass.load(Ordering::Relaxed),
            progress: self.permille.load(Ordering::Relaxed) as f32 / 1000.0,
        }
    }

    pub fn analyze(&self, path: &Path) -> Result<Analysis, String> {
        let _busy = self.begin()?;
        let rate = Source::open(path)?.rate;
        let (mut spectrum, mut levels) = (Spectrum::new(rate), LevelMeter::new(rate));
        let (measures, frames) = self.measure(path, rate, |f| {
            spectrum.push(f);
            levels.push(f);
            f
        })?;
        Ok(Analysis {
            path: path.to_string_lossy().into_owned(),
            name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            seconds: frames as f64 / rate as f64,
            rate,
            measures,
            spectrum: spectrum.end(),
            levels: levels.end(),
        })
    }

    /// The master goes in `dir`.
    pub fn run(&self, path: &Path, s: Settings, dir: &Path) -> Result<Done, String> {
        let _busy = self.begin()?;
        if !(-40.0..=-5.0).contains(&s.loudness) || !(-12.0..=0.0).contains(&s.ceiling) {
            return Err("Loudness goes from -40 to -5 LUFS, the ceiling from -12 to 0 dBTP".to_string());
        }
        let format = match s.bits {
            16 => WavFormat::Int16,
            24 => WavFormat::Int24,
            b => return Err(format!("{b} bits: only 16 or 24")),
        };
        let rate = s.rate.unwrap_or(Source::open(path)?.rate);
        if !(8000..=192_000).contains(&rate) {
            return Err(format!("{rate} Hz: this sample rate can't be written"));
        }
        let mut levels = LevelMeter::new(rate);
        let (before, frames) = self.measure(path, rate, |f| {
            levels.push(f);
            f
        })?;
        before.loudness.ok_or("There is only silence in this file")?;
        if frames > MAX_FILE_BYTES / format.frame_bytes() {
            return Err("Too long for a WAV file (4 GB): choose 16 bit, or a lower sample rate".to_string());
        }

        // the limiter comes after: it has to do with what the rest makes of the recording
        let shape = Shape::new(&s.tone, &levels.end());
        let toned = if shape.idle() {
            before
        } else {
            let mut chain = Chain::new(rate, shape);
            self.measure(path, rate, |f| chain.push(f))?.0
        };
        let first = s.loudness - toned.loudness.ok_or("With this equalizer nothing is left to hear")?;
        let (mut gain, mut ceiling) = (first, s.ceiling - MARGIN);
        if toned.true_peak + gain > ceiling {
            let highest = ceiling;
            // what the limiter takes away is given back, until the loudness is the one wanted
            let mut last: Option<(f64, f64)> = None;
            for n in 1..=TRIES {
                let (got, ..) = self.limit(path, rate, shape, (gain, ceiling, s.limiter), |_| Ok(()))?;
                let Some(l) = got.loudness else { break };
                let (missing, over) = (s.loudness - l, got.true_peak - highest - 0.02);
                let next = (gain + missing / slope(last, (gain, l))).clamp(first - 1.0, first + MAKE_UP);
                let there = missing.abs() < 0.1 || (next - gain).abs() < 0.05;
                if n == TRIES || (there && over <= 0.0) {
                    break;
                }
                last = Some((gain, l));
                if !there {
                    gain = next;
                }
                if over > 0.0 {
                    ceiling -= over + 0.02;
                }
            }
        }

        std::fs::create_dir_all(dir).map_err(|e| format!("Can't make the folder {}: {e}", dir.display()))?;
        let name = format!("{} - Master", path.file_stem().unwrap_or_default().to_string_lossy());
        let (out, mut wav) = recorder::create(dir, &name, rate, format)?;
        let (mut dither, mut spectrum) = (Dither::default(), Spectrum::new(rate));
        let written = self
            .limit(path, rate, shape, (gain, ceiling, s.limiter), |f| {
                spectrum.push(f);
                f.into_iter().try_for_each(|x| recorder::write_sample(&mut wav, format, if s.bits == 16 { dither.add(x) } else { x }))
            })
            .and_then(|r| wav.finalize().map(|_| r).map_err(|e| format!("Can't write {}: {e}", out.display())));
        match written {
            Ok((after, reduction, compressed)) => Ok(Done { path: out.to_string_lossy().into_owned(), before, after, spectrum: spectrum.end(), gain, reduction, compressed }),
            Err(e) => {
                let _ = std::fs::remove_file(&out); // made above, and not complete
                Err(e)
            }
        }
    }

    /// An MP3 of a master, beside its recording. Its peaks are higher than those of the master: if they
    /// go over the top it is made again, a little lower.
    pub fn mp3(&self, made: &Path, original: &Path, kind: &str, artist: &str, kbps: u32) -> Result<Mp3, String> {
        let _busy = self.begin()?;
        let source = Source::open(made).map_err(|_| "The master is not there any more: make it again".to_string())?.rate;
        let rate = mp3::rate_for(source);
        let title = original.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let tmp = made.with_extension("mp3");
        let work = || {
            let mut lowered = 0.0;
            loop {
                let gain = 10f32.powf(-lowered as f32 / 20.0);
                let mut out = mp3::Writer::new(&tmp, &title, artist, rate, kbps)?;
                self.read(made, rate, |f| out.push(f.map(|x| x * gain)))?;
                out.end()?;
                let (measures, _) = self.measure(&tmp, rate, |f| f)?;
                if measures.true_peak <= 0.0 || lowered > 3.0 {
                    return Ok(Mp3 { path: save(&tmp, original, kind)?.to_string_lossy().into_owned(), measures, lowered });
                }
                lowered += measures.true_peak + 0.1;
            }
        };
        let done = work();
        let _ = std::fs::remove_file(&tmp);
        done
    }

    /// The measures of the file at `rate`, and how many frames it has; what is measured is what `to`
    /// makes of each.
    fn measure(&self, path: &Path, rate: u32, mut to: impl FnMut(Frame) -> Frame) -> Result<(Measures, u64), String> {
        let (mut meter, mut n) = (Meter::new(rate), 0);
        self.read(path, rate, |f| {
            meter.push(to(f));
            n += 1;
            Ok(())
        })?;
        Ok((meter.end(), n))
    }

    /// The file through all of it, each frame to `to`; the measures, and the most that limiter and
    /// compressor took away.
    fn limit(&self, path: &Path, rate: u32, shape: Shape, (gain, ceiling, speed): (f64, f64, Speed), mut to: impl FnMut(Frame) -> hound::Result<()>) -> Result<(Measures, f64, [f64; 3]), String> {
        let (mut meter, mut limiter) = (Meter::new(rate), Limiter::new(rate, gain, ceiling, speed));
        let mut chain = Chain::new(rate, shape);
        let mut out = |f: Frame| {
            meter.push(f);
            to(f).map_err(|e| format!("The disk refused the master: {e}"))
        };
        self.read(path, rate, |f| limiter.push(chain.push(f)).map_or(Ok(()), &mut out))?;
        limiter.end().into_iter().try_for_each(&mut out)?;
        Ok((meter.end(), limiter.reduction(), chain.reduction()))
    }

    /// Every frame of the file, brought to `rate`.
    fn read(&self, path: &Path, rate: u32, mut to: impl FnMut(Frame) -> Result<(), String>) -> Result<(), String> {
        let mut source = Source::open(path)?;
        let mut resampler = (source.rate != rate).then(|| Resampler::new(source.rate, rate));
        let total = source.frames.unwrap_or(0);
        self.permille.store(0, Ordering::Relaxed);
        self.pass.fetch_add(1, Ordering::Relaxed);
        let (mut raw, mut out, mut done, mut more) = (Vec::new(), Vec::new(), 0u64, true);
        while more {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.to_string());
            }
            raw.clear();
            more = source.read(&mut raw);
            raw.iter_mut().filter(|s| !s.is_finite()).for_each(|s| *s = 0.0);
            done += raw.len() as u64 / 2;
            let ready = if let Some(r) = &mut resampler {
                out.clear();
                r.push(&raw, &mut out);
                if !more {
                    r.end(&mut out);
                }
                &out
            } else {
                &raw
            };
            for f in ready.chunks_exact(2) {
                to([f[0], f[1]])?;
            }
            if total > 0 {
                self.permille.store((done * 1000 / total).min(1000) as u32, Ordering::Relaxed);
            }
        }
        if !source.mp3 && done < total {
            return Err("The file is damaged: it ends before it should".to_string());
        }
        Ok(())
    }
}

const TEMPORARY: &str = "sycore-z16-master-";

/// Where this app keeps the masters not saved.
pub fn temporary() -> PathBuf {
    std::env::temp_dir().join(format!("{TEMPORARY}{}", std::process::id()))
}

/// Takes away the masters not saved but `keep`; one that is playing goes when it ends.
pub fn forget(keep: Option<&Path>) {
    for f in std::fs::read_dir(temporary()).into_iter().flatten().flatten().map(|f| f.path()) {
        if Some(f.as_path()) != keep {
            let _ = std::fs::remove_file(f);
        }
    }
    let _ = std::fs::remove_dir(temporary()); // only if it is empty
}

/// Those of an app that didn't close as it should. Of a day ago: another one may be open.
pub fn forget_old() {
    for d in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        let old = d.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > Duration::from_secs(24 * 3600)));
        if old && d.file_name().to_string_lossy().starts_with(TEMPORARY) && d.path() != temporary() {
            let _ = std::fs::remove_dir_all(d.path());
        }
    }
}

/// Puts a master (or its MP3) beside its recording, `Name - Master CD.wav`: never over a file that exists.
pub fn save(made: &Path, original: &Path, kind: &str) -> Result<PathBuf, String> {
    let kind: String = kind.chars().filter(|c| c.is_alphanumeric() || *c == ' ').take(20).collect();
    let name = format!("{} - Master {}", original.file_stem().unwrap_or_default().to_string_lossy(), kind);
    let name = name.trim_end();
    let mut from = std::fs::File::open(made).map_err(|_| "The master is not there any more: make it again".to_string())?;
    let dir = original.parent().unwrap_or(Path::new("."));
    let (out, mut to) = recorder::new_file(dir, name, &made.extension().unwrap_or_default().to_string_lossy())?;
    match std::io::copy(&mut from, &mut to).and_then(|_| to.sync_all()) {
        Ok(()) => Ok(out),
        Err(e) => {
            drop(to);
            let _ = std::fs::remove_file(&out); // made above, and not complete
            Err(format!("Can't write {}: {e}", out.display()))
        }
    }
}

/// How much the loudness goes up for a dB of gain: less than one, with the limiter at work.
fn slope(last: Option<(f64, f64)>, now: (f64, f64)) -> f64 {
    match last {
        Some((g, l)) if (now.0 - g).abs() > 0.01 => ((now.1 - l) / (now.0 - g)).clamp(0.25, 1.0),
        _ => 0.8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;
    use std::path::PathBuf;

    /// Bass, a drum on each beat, loud and quiet parts; over 0 dBFS, as a recording for a master may be.
    fn take(name: &str, format: WavFormat, level: f64) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sycore_master_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (path, mut wav) = recorder::create(&dir, "Take", 48_000, format).unwrap();
        for i in 0..48_000 * 3 {
            let t = i as f64 / 48_000.0;
            let part = if t < 1.0 { 0.4 } else { 1.0 };
            let x = part * (0.3 * (TAU * 55.0 * t).sin() + 0.15 * (TAU * 880.0 * t).sin() + (-(t * 2.0).fract() * 12.0).exp() * (TAU * 180.0 * t).sin());
            recorder::write_sample(&mut wav, format, (x * level) as f32).unwrap();
            recorder::write_sample(&mut wav, format, (x * level * 0.8) as f32).unwrap();
        }
        wav.finalize().unwrap();
        path
    }

    #[test]
    fn the_mp3_is_the_master_from_the_first_sample_to_the_last_and_doesnt_distort() {
        let path = take("mp3 perché", WavFormat::Float32, 0.8);
        let job = Job::default();
        // at the top: the MP3 goes over it
        let s = Settings { loudness: -9.0, ceiling: 0.0, bits: 24, rate: None, tone: Tone::default(), limiter: Speed::Loud };
        let made = PathBuf::from(job.run(&path, s, &path.parent().unwrap().join("tmp")).unwrap().path);
        let frames = |p: &Path| {
            let (mut s, mut v) = (Source::open(p).unwrap(), Vec::new());
            while s.read(&mut v) {}
            v.chunks_exact(2).map(|f| f[0] as f64).collect::<Vec<f64>>()
        };
        let a = frames(&made);
        for kbps in [320, 128] {
            let m = job.mp3(&made, &path, "Club", "Me", kbps).unwrap();
            let name = Path::new(&m.path).file_name().unwrap().to_string_lossy().into_owned();
            assert!(name.starts_with("Take - Master Club") && name.ends_with(".mp3"), "{name}");
            assert!(m.measures.true_peak <= 0.0 && m.lowered < 3.0, "{m:?}");
            let b = frames(Path::new(&m.path));
            assert_eq!(a.len(), b.len());
            // the same sound at the same moment: what is left between them is little
            let g = 10f64.powf(m.lowered / 20.0);
            let (left, all) = a.iter().zip(&b).fold((0.0, 0.0), |(d, e), (x, y)| (d + (x - y * g).powi(2), e + x * x));
            assert!(10.0 * (left / all).log10() < -20.0, "{kbps}: {}", 10.0 * (left / all).log10());
        }
        assert!(!made.with_extension("mp3").exists() && made.exists());
        assert!(job.mp3(&made, &path, "Club", "", 100).is_err());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    fn end(path: &Path) {
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_master_has_the_loudness_and_the_ceiling_wanted() {
        let path = take("loud", WavFormat::Float32, 1.5);
        let original = std::fs::read(&path).unwrap();
        let job = Job::default();
        let a = job.analyze(&path).unwrap();
        assert!((a.seconds, a.rate) == (3.0, 48_000) && a.measures.true_peak > 2.0, "{a:?}");
        for (loudness, ceiling, bits, rate) in [(-14.0, -1.0, 24, None), (-10.0, -1.0, 16, Some(44_100))] {
            let d = job.run(&path, Settings { loudness, ceiling, bits, rate, tone: Tone::default(), limiter: Speed::Clean }, path.parent().unwrap()).unwrap();
            assert!((d.after.loudness.unwrap() - loudness).abs() < 0.2 && d.after.true_peak <= ceiling + 0.02, "{d:?}");
            // the file is what was said, read again
            let again = job.analyze(Path::new(&d.path)).unwrap();
            assert_eq!(again.rate, rate.unwrap_or(48_000));
            assert!((again.seconds - 3.0).abs() < 0.001, "{again:?}");
            assert!((again.measures.loudness.unwrap() - loudness).abs() < 0.2 && again.measures.true_peak <= ceiling + 0.05, "{again:?}");
            assert_eq!(hound::WavReader::open(&d.path).unwrap().spec().bits_per_sample, bits as u16);
        }
        assert!(std::fs::read(&path).unwrap() == original);
        // saved with what it is for, and once more without touching the first
        let made = path.with_file_name("Take - Master.wav");
        for name in ["Take - Master CD.wav", "Take - Master CD (2).wav"] {
            let saved = save(&made, &path, "CD").unwrap();
            assert_eq!(saved, path.with_file_name(name));
            assert!(std::fs::read(&saved).unwrap() == std::fs::read(&made).unwrap());
        }
        assert_eq!(save(&made, &path, "../:x").unwrap(), path.with_file_name("Take - Master x.wav"));
        assert!(save(&path.with_file_name("gone.wav"), &path, "CD").is_err());
        assert!(path.with_file_name("Take - Master (2).wav").exists());
        end(&path);
    }

    #[test]
    fn equalizer_and_compressor_are_in_the_file_that_is_made() {
        let path = take("tone", WavFormat::Int24, 0.5);
        let mut tone = Tone { comp: [0.6; 3], ..Default::default() };
        tone.eq[1].gain = -6.0;
        let job = Job::default();
        let d = job.run(&path, Settings { loudness: -16.0, ceiling: -1.0, bits: 24, rate: None, tone, limiter: Speed::Loud }, path.parent().unwrap()).unwrap();
        assert!((d.after.loudness.unwrap() + 16.0).abs() < 0.2 && d.after.true_peak <= -1.0, "{d:?}");
        let a = job.analyze(&path).unwrap();
        // the 55 Hz against the 880 Hz
        let bass = |s: &[f64]| s[18] - s[66];
        assert!(bass(&a.spectrum) - bass(&d.spectrum) > 3.0 && d.compressed.iter().any(|c| *c > 1.0), "{:?}", d.compressed);
        end(&path);
    }

    #[test]
    fn with_room_enough_it_is_only_gain() {
        let path = take("quiet", WavFormat::Int24, 0.05);
        let d = Job::default().run(&path, Settings { loudness: -25.0, ceiling: -1.0, bits: 24, rate: None, tone: Tone::default(), limiter: Speed::Clean }, path.parent().unwrap()).unwrap();
        assert!((d.after.loudness.unwrap() + 25.0).abs() < 0.05 && d.reduction < 1e-6, "{d:?}");
        assert!((d.after.range - d.before.range).abs() < 0.05);
        let before = Job::default().analyze(&path).unwrap().spectrum;
        assert!(before.iter().zip(&d.spectrum).all(|(b, a)| *b < -90.0 || (a - b - d.gain).abs() < 0.05));
        end(&path);
    }

    #[test]
    fn nothing_is_left_of_what_cant_be_done() {
        let path = take("none", WavFormat::Int16, 0.0);
        let s = Settings { loudness: -14.0, ceiling: -1.0, bits: 24, rate: None, tone: Tone::default(), limiter: Speed::Clean };
        let job = Job::default();
        assert!(job.run(&path, s, path.parent().unwrap()).unwrap_err().contains("silence"));
        assert!(job.run(&path, Settings { loudness: 3.0, ..s }, path.parent().unwrap()).is_err());
        assert!(!job.status().busy);
        let busy = job.begin().unwrap();
        assert!(job.run(&path, s, path.parent().unwrap()).is_err());
        drop(busy);
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        end(&path);
    }
}
