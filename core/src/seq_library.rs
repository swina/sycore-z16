//! Sequences as files: a `.json` with everything they have, or MIDI. The page keeps the library itself.

use crate::midi_file::{self, MidiNote, MidiTrack};
use crate::sequencer::{SeqDirection, SeqPattern, SeqRate, SeqStep, SEQ_MAX_NOTES, SEQ_MAX_STEPS};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

const PPQ: u16 = 480;
/// A long song would fill the library: sequences made at most from one track.
const MAX_PIECES: usize = 16;

/// The export file, with the entries as the page has them.
pub fn to_json(entries: &[Value]) -> Result<String, String> {
    serde_json::to_string_pretty(&json!({ "format": "sycore-z16-seq-session", "version": 1, "entries": entries })).map_err(|e| e.to_string())
}

/// The sequences of some `.json` and `.mid` files, and what went wrong with the others.
pub fn read_files(paths: &[PathBuf]) -> Value {
    read_files_with(paths, from_midi)
}

/// `midi`: what is made of a MIDI file, from its bytes and its name.
pub fn read_files_with(paths: &[PathBuf], midi: impl Fn(&[u8], &str) -> Result<Vec<Value>, String>) -> Value {
    let (mut entries, mut errors) = (Vec::new(), Vec::new());
    for path in paths {
        match read_file(path, &midi) {
            Ok(e) => entries.extend(e),
            Err(e) => errors.push(format!("{}: {e}", path.file_name().unwrap_or_default().to_string_lossy())),
        }
    }
    json!({ "entries": entries, "errors": errors })
}

fn read_file(path: &Path, midi: impl Fn(&[u8], &str) -> Result<Vec<Value>, String>) -> Result<Vec<Value>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if bytes.starts_with(b"MThd") {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        return midi(&bytes, &stem);
    }
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| "not a MIDI file nor a .json".to_string())?;
    match v {
        Value::Array(list) => Ok(list),
        Value::Object(mut o) => match o.remove("entries") {
            Some(Value::Array(list)) => Ok(list),
            _ => Err("not a file of sequences".to_string()),
        },
        _ => Err("not a file of sequences".to_string()),
    }
}

// ---------------------------------------------------------------- to MIDI

/// One time through a sequence, as the engine plays it at full density and with every step certain.
fn notes_of(q: &SeqPattern) -> (Vec<MidiNote>, u64) {
    let len = q.length as usize;
    let order: Vec<usize> = match q.direction {
        SeqDirection::Reverse => (0..len).rev().collect(),
        SeqDirection::PingPong => (0..len).chain((1..len.max(2) - 1).rev()).collect(),
        SeqDirection::Forward | SeqDirection::Random => (0..len).collect(),
    };
    let at = |count: usize| (q.step_start_ticks(count as u64) * PPQ as f64 / 24.0).round() as u64;
    let end = (order.len() as f64 * q.rate.quarters() * PPQ as f64).round() as u64;
    let mut notes: Vec<MidiNote> = Vec::new();
    // the notes of a tie that ends where the next step begins: the same pitch goes on
    let (mut tied, mut free): (Vec<usize>, usize) = (Vec::new(), 0);
    for (n, &i) in order.iter().enumerate() {
        if n < free {
            continue;
        }
        let was = std::mem::take(&mut tied);
        let s = &q.steps[i];
        if !s.active {
            continue;
        }
        let tie = s.tie_len() as usize;
        free = n + tie.max(1);
        let start = at(n);
        let stop = if tie > 0 { at(free) } else { start + ((at(n + 1) - start) as f64 * s.gate as f64 / 100.0).round() as u64 };
        // inside the loop: the end of the track then says how long it is
        let stop = stop.min(end.saturating_sub(1)).max(start + 1);
        let vel = if s.accent { s.velocity.saturating_add(20).min(127) } else { s.velocity };
        let mut pitches: Vec<u8> = s.notes.iter().map(|&p| (p as i32 + q.transpose as i32).clamp(0, 127) as u8).collect();
        pitches.sort_unstable();
        pitches.dedup();
        for note in pitches {
            let k = match was.iter().find(|&&k| notes[k].note == note) {
                Some(&k) => {
                    notes[k].end = stop;
                    k
                }
                None => {
                    notes.push(MidiNote { start, end: stop, note, vel });
                    notes.len() - 1
                }
            };
            if tie > 0 {
                tied.push(k);
            }
        }
    }
    (notes, end)
}

/// An entry as a MIDI file: its name and the bytes. `bpm`: for one that doesn't say its tempo.
pub fn to_midi(entry: &Value, bpm: f32) -> Result<(String, Vec<u8>), String> {
    let name = entry["name"].as_str().unwrap_or("Sequence").trim().to_string();
    let mut q: SeqPattern = serde_json::from_value(entry["sequence"].clone()).map_err(|e| format!("{name}: {e}"))?;
    q.normalize();
    let bpm = entry["bpm"].as_f64().map_or(bpm, |b| b as f32);
    let (notes, end) = notes_of(&q);
    let bytes = midi_file::write(PPQ, bpm, &name, 0, &notes, end);
    Ok((name, bytes))
}

/// Writes each entry in `dir` as `<name>.mid`; a file that is there is never replaced.
pub fn midi_to_folder(dir: &Path, entries: &[Value], bpm: f32) -> Result<usize, String> {
    files_to_folder(dir, entries.iter().map(|e| to_midi(e, bpm)))
}

/// MIDI files, each with its name, in `dir`.
pub fn files_to_folder(dir: &Path, files: impl Iterator<Item = Result<(String, Vec<u8>), String>>) -> Result<usize, String> {
    let mut done = 0;
    for f in files {
        let (name, bytes) = f?;
        let name = file_stem(&name);
        let mut n = 1;
        let mut file = loop {
            let path = dir.join(if n == 1 { format!("{name}.mid") } else { format!("{name} ({n}).mid") });
            match std::fs::File::options().write(true).create_new(true).open(&path) {
                Ok(f) => break f,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(format!("Failed to write '{}': {e}", path.display())),
            }
        };
        file.write_all(&bytes).map_err(|e| format!("Failed to write '{name}.mid': {e}"))?;
        done += 1;
    }
    Ok(done)
}

/// The name of a sequence as a file can have it.
pub fn file_stem(name: &str) -> String {
    let clean: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '-' } else { c }).take(100).collect();
    let clean = clean.trim().trim_end_matches('.').trim_end();
    if clean.is_empty() { "Sequence".into() } else { clean.into() }
}

// ---------------------------------------------------------------- from MIDI

/// The steps a track is written on: their rate and swing.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Grid {
    rate: SeqRate,
    swing: f64,
}

impl Grid {
    /// Where step `n` begins, in quarters.
    fn at(&self, n: usize) -> f64 {
        (n as f64 + if n % 2 == 1 { self.swing } else { 0.0 }) * self.rate.quarters()
    }

    /// The step nearest to `t`.
    fn step(&self, t: f64) -> usize {
        let n = (t / self.rate.quarters()).floor().max(0.0) as usize;
        (n.saturating_sub(1)..=n + 1).min_by(|&a, &b| (self.at(a) - t).abs().total_cmp(&(self.at(b) - t).abs())).unwrap_or(n)
    }

    fn error(&self, t: f64) -> f64 {
        (self.at(self.step(t)) - t).abs()
    }
}

/// The largest steps that every note begins on, and that fill `end`; `tick`: the resolution of the
/// file. `None`: there are no such steps. In quarters.
fn exact_grid(starts: &[f64], end: f64, tick: f64) -> Option<Grid> {
    use SeqRate::*;
    let straight = |rate| Grid { rate, swing: 0.0 };
    let exact = |g: &Grid, off: f64| {
        let n = end / g.rate.quarters();
        (n - n.round()).abs() * g.rate.quarters() <= off && starts.iter().all(|&t| g.error(t) <= off)
    };
    let find = |rates: &[SeqRate]| rates.iter().map(|&r| straight(r)).find(|g| exact(g, tick * 0.75));
    if let Some(g) = find(&[Div1_4, Div1_4T, Div1_8, Div1_8T, Div1_16, Div1_16T]) {
        // a long and slow one still fits with longer steps
        let fits = |g: &Grid| end / g.rate.quarters() < SEQ_MAX_STEPS as f64 + 0.5;
        return if fits(&g) { Some(g) } else { find(&[Div1_2, Div1_1]).filter(fits).or(Some(g)) };
    }
    for rate in [Div1_8, Div1_16] {
        let step = rate.quarters();
        // how late the second step of each pair is
        let late: Vec<f64> = starts.iter().map(|t| t.rem_euclid(2.0 * step) / step - 1.0).filter(|l| (0.01..=0.51).contains(l)).collect();
        let g = Grid { rate, swing: late.iter().sum::<f64>() / late.len().max(1) as f64 };
        if !late.is_empty() && exact(&g, tick * 1.5) {
            return Some(g);
        }
    }
    find(&[Div1_32, Div1_32T, Div1_64])
}

/// For a track played by hand: the steps with the error that is the smallest part of a step.
fn nearest_grid(starts: &[f64]) -> Grid {
    use SeqRate::*;
    let off = |g: &Grid| starts.iter().map(|&t| g.error(t)).sum::<f64>() / g.rate.quarters();
    let grids = [Div1_8, Div1_8T, Div1_16, Div1_16T, Div1_32].map(|rate| Grid { rate, swing: 0.0 });
    grids.into_iter().min_by(|a, b| off(a).total_cmp(&off(b))).unwrap()
}

/// The sequences of a MIDI file: one for each track and channel with notes, more if it is longer
/// than 64 steps.
pub fn from_midi(bytes: &[u8], file_name: &str) -> Result<Vec<Value>, String> {
    let song = midi_file::read(bytes)?;
    if song.tracks.is_empty() {
        return Err("no notes in it".to_string());
    }
    let many = song.tracks.len() > 1;
    let mut out = Vec::new();
    for t in &song.tracks {
        let name = match t.name.as_str() {
            "" if many => format!("{file_name} · CH {}", t.channel + 1),
            "" => file_name.to_string(),
            n => n.to_string(),
        };
        let pieces = track_to_patterns(t, song.ppq);
        let n = pieces.len();
        for (i, q) in pieces.into_iter().enumerate() {
            out.push(json!({
                "name": if n > 1 { format!("{name} · {}", i + 1) } else { name.clone() },
                "category": if t.channel == 9 { "Drum/Perc" } else { "User" },
                "style": "MIDI",
                "bpm": song.bpm.map(|b| (b * 100.0).round() / 100.0),
                "sequence": q,
            }));
        }
    }
    Ok(out)
}

fn track_to_patterns(t: &MidiTrack, ppq: u16) -> Vec<SeqPattern> {
    const BAR: f64 = 4.0;
    let q = |tick: u64| tick as f64 / ppq as f64;
    let last = t.notes.iter().map(|n| n.end).max().unwrap_or(0);
    let bars = ((q(last) / BAR - 0.01).ceil().max(1.0)) * BAR;
    let starts: Vec<f64> = t.notes.iter().map(|n| q(n.start)).collect();
    let tick = 1.0 / ppq as f64;
    let whole = exact_grid(&starts, bars, tick);
    // the end of the track is the length of the loop, unless it is only where the last note ends or
    // it would need much smaller steps than the notes do
    let looped = (t.end > last).then(|| exact_grid(&starts, q(t.end), tick)).flatten();
    let looped = looped.filter(|g| whole.is_none_or(|w| w.rate.quarters() / g.rate.quarters() < 4.5));
    let bar_end = t.end > last && (q(t.end) / BAR - (q(t.end) / BAR).round()).abs() < 0.001;
    let (grid, end) = match (looped, whole) {
        (Some(g), _) => (g, q(t.end)),
        (None, Some(g)) => (g, bars),
        (None, None) => (nearest_grid(&starts), if bar_end { q(t.end) } else { bars }),
    };
    let onsets: Vec<usize> = starts.iter().map(|&s| grid.step(s)).collect();
    let total = ((end / grid.rate.quarters()).round() as usize).max(onsets.iter().max().map_or(1, |m| m + 1));

    let mut steps = vec![SeqStep::default(); total];
    let mut groups: BTreeMap<usize, Vec<&MidiNote>> = BTreeMap::new();
    onsets.iter().zip(&t.notes).for_each(|(&s, n)| groups.entry(s).or_default().push(n));
    let mut next: Option<(usize, Vec<u8>)> = None;
    for (&i, group) in groups.iter().rev() {
        let mut notes: Vec<u8> = group.iter().map(|n| n.note).collect();
        notes.sort_unstable();
        notes.dedup();
        if notes.len() > SEQ_MAX_NOTES {
            // the bass and the top of a big chord
            notes.drain(1..notes.len() - (SEQ_MAX_NOTES - 1));
        }
        let long = group.iter().map(|n| q(n.end) - q(n.start)).fold(0.0, f64::max);
        let own = grid.at(i + 1) - grid.at(i);
        let s = &mut steps[i];
        s.active = true;
        s.velocity = group.iter().map(|n| n.vel).max().unwrap_or(100).max(1);
        s.gate = ((long / own * 100.0).round() as u8).clamp(1, 100);
        if long > own * 1.02 {
            // held into the next steps, not over the next note; a note repeated has to begin again
            let until = grid.at(i) + long - 0.1 * grid.rate.quarters();
            let mut held = (1..SEQ_MAX_STEPS).find(|m| grid.at(i + m) >= until).unwrap_or(SEQ_MAX_STEPS - 1);
            if let Some((n, pitches)) = &next {
                let again = pitches.iter().any(|p| notes.contains(p));
                held = held.min(n - i - usize::from(again && held >= n - i));
            }
            s.tie_steps = held as u8;
            s.tie = held > 0;
        }
        s.notes = notes;
        next = Some((i, s.notes.clone()));
    }

    // more than a sequence holds: from the first bar with notes, a piece after the other
    let bar = ((BAR / grid.rate.quarters()).round() as usize).max(1);
    let first = if total > SEQ_MAX_STEPS { onsets.iter().min().map_or(0, |f| f / bar * bar) } else { 0 };
    // whole bars in each piece, if a bar fits
    let piece = if bar <= SEQ_MAX_STEPS { SEQ_MAX_STEPS / bar * bar } else { SEQ_MAX_STEPS };
    let piece = if total - first <= SEQ_MAX_STEPS { SEQ_MAX_STEPS } else { piece };
    steps[first..]
        .chunks(piece)
        .filter(|c| c.iter().any(|s| s.active))
        .take(MAX_PIECES)
        .map(|c| {
            let mut p = SeqPattern { length: c.len() as u8, rate: grid.rate, swing: grid.swing as f32, steps: c.to_vec(), ..SeqPattern::default() };
            p.normalize();
            p
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn back(q: &SeqPattern) -> SeqPattern {
        let (_, bytes) = to_midi(&json!({ "name": "x", "sequence": q }), 120.0).unwrap();
        let all = from_midi(&bytes, "file").unwrap();
        assert_eq!(all.len(), 1);
        serde_json::from_value(all[0]["sequence"].clone()).unwrap()
    }

    /// Every sequence of the installation goes out as MIDI and comes back sounding the same.
    #[test]
    fn the_factory_sequences_survive_midi() {
        let all = crate::factory::sequences().unwrap();
        for f in &all {
            let mut q = f.sequence.clone();
            q.normalize();
            if !q.steps[..q.length as usize].iter().any(|s| s.active) {
                continue;
            }
            let r = back(&q);
            let ((a, end_a), (b, end_b)) = (notes_of(&q), notes_of(&r));
            assert_eq!(end_a, end_b, "{} / {}: length", f.performance, f.name);
            let on = |v: &[MidiNote]| v.iter().map(|n| (n.start / 4, n.note, n.vel)).collect::<Vec<_>>();
            assert_eq!(on(&a).len(), on(&b).len(), "{} / {}", f.performance, f.name);
            for (x, y) in a.iter().zip(&b) {
                assert!(x.start.abs_diff(y.start) <= 4 && x.note == y.note, "{} / {}: {x:?} {y:?}", f.performance, f.name);
            }
        }
        assert_eq!(all.len(), 604);
    }

    #[test]
    fn swing_ties_direction_and_transpose() {
        let mut q = SeqPattern { length: 8, swing: 0.3, transpose: 12, ..SeqPattern::default() };
        q.normalize();
        for (i, note) in [(0, 48), (1, 50), (3, 52), (4, 53)] {
            (q.steps[i].active, q.steps[i].notes, q.steps[i].gate) = (true, vec![note], 50);
        }
        q.steps[4].tie_steps = 3;
        q.steps[0].accent = true;
        let r = back(&q);
        assert_eq!((r.length, r.rate), (8, SeqRate::Div1_16));
        assert!((r.swing - 0.3).abs() < 0.02, "{}", r.swing);
        assert_eq!((r.steps[0].notes[0], r.steps[0].velocity, r.steps[0].gate), (60, 120, 50));
        assert_eq!((r.steps[4].notes[0], r.steps[4].tie_len()), (65, 3));

        // the same pitch after a tie goes on: one long note
        let mut q = SeqPattern { length: 4, ..SeqPattern::default() };
        q.normalize();
        for i in [0, 1] {
            (q.steps[i].active, q.steps[i].tie, q.steps[i].gate) = (true, i == 0, 50);
        }
        assert_eq!(notes_of(&q).0, vec![MidiNote { start: 0, end: 180, note: 60, vel: 100 }]);
        (q.steps[0].tie, q.steps[1].notes, q.direction) = (false, vec![62], SeqDirection::PingPong);
        let (n, end) = notes_of(&q);
        assert_eq!((n.iter().map(|n| (n.start, n.note)).collect::<Vec<_>>(), end), (vec![(0, 60), (120, 62), (600, 62)], 720));
        q.direction = SeqDirection::Reverse;
        assert_eq!(notes_of(&q).0.iter().map(|n| (n.start, n.note)).collect::<Vec<_>>(), vec![(240, 62), (360, 60)]);
    }

    #[test]
    fn a_song_becomes_pieces_of_whole_bars() {
        // 1/16 on bars 3..=8, ends with its last note: played by hand, a little off
        let notes: Vec<MidiNote> = (32..128u64).map(|i| MidiNote { start: i * 120 + i * 7 % 11, end: i * 120 + 70, note: 40 + (i % 12) as u8, vel: 90 }).collect();
        let all = from_midi(&midi_file::write(480, 100.0, "", 0, &notes, 0), "Jam").unwrap();
        let of = |i: usize| serde_json::from_value::<SeqPattern>(all[i]["sequence"].clone()).unwrap();
        assert_eq!((all.len(), &all[0]["name"], &all[1]["name"], &all[0]["bpm"]), (2, &json!("Jam · 1"), &json!("Jam · 2"), &json!(100.0)));
        assert_eq!((of(0).length, of(1).length, of(0).rate), (64, 32, SeqRate::Div1_16));
        assert!(of(0).steps.iter().all(|s| s.active && s.tie_len() == 0));
        // a chord of six: the bass and the three on top
        let chord: Vec<MidiNote> = [36, 48, 52, 55, 60, 64].map(|note| MidiNote { start: 0, end: 1920, note, vel: 80 }).to_vec();
        let all = from_midi(&midi_file::write(480, 100.0, "Chord", 0, &chord, 1920), "x").unwrap();
        let q: SeqPattern = serde_json::from_value(all[0]["sequence"].clone()).unwrap();
        assert_eq!((q.length, q.steps[0].notes.clone(), q.steps[0].tie_len()), (4, vec![36, 55, 60, 64], 4));
    }

    #[test]
    fn files_in_a_folder() {
        let dir = std::env::temp_dir().join("sycore_seq_files_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut q = SeqPattern::default();
        q.normalize();
        q.steps[0].active = true;
        let e = json!({ "name": "A/B: C", "category": "Bass", "sequence": q });
        assert_eq!(midi_to_folder(&dir, &[e.clone(), e.clone()], 120.0), Ok(2));
        std::fs::write(dir.join("all.json"), to_json(&[e.clone()]).unwrap()).unwrap();
        std::fs::write(dir.join("bad.json"), "{}").unwrap();
        let v = read_files(&["A-B- C.mid", "A-B- C (2).mid", "all.json", "bad.json", "none.mid"].map(|n| dir.join(n)));
        assert_eq!((v["entries"].as_array().unwrap().len(), v["errors"].as_array().unwrap().len()), (3, 2));
        assert_eq!((&v["entries"][0]["name"], &v["entries"][2]), (&json!("A/B: C"), &e));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
