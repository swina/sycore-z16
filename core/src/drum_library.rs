//! The library of the Drum Machine's patterns: those of the factory (of the demos), of the saved
//! performances and drum presets; and patterns as files, a `.json` or MIDI. The page keeps the user's.

use crate::drum_kit;
use crate::drum_machine::{DmPattern, DmStep, DmSteps, DrumConfig, DM_STEPS, DM_TRACKS};
use crate::midi_file::{self, MidiNote};
use crate::zip_reader::ZipArchive;
use crate::{factory, performance_store, seq_library};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const PPQ: u16 = 480;
/// Bars taken from a MIDI file at most: a song would fill the library
const MAX_BARS: usize = 64;
const DRUM_CHANNEL: u8 = 9;

/// A pattern as the library keeps it: only the steps that play.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Packed {
    /// Track, step, velocity, accent (0 / 1), ratchet, tie
    pub hits: Vec<[u8; 6]>,
    pub lengths: [u8; DM_TRACKS],
}

impl Packed {
    pub fn new(steps: &DmSteps, lengths: [u8; DM_TRACKS]) -> Self {
        let hits = steps
            .iter()
            .enumerate()
            .flat_map(|(t, row)| row.iter().enumerate().filter(|(_, s)| s.on).map(move |(i, s)| [t as u8, i as u8, s.vel, s.accent as u8, s.ratchet, s.tie]))
            .collect();
        Self { hits, lengths }
    }

    pub fn pattern(&self) -> DmPattern {
        let mut p = DmPattern { lengths: self.lengths.map(|l| l.clamp(1, DM_STEPS as u8)), ..DmPattern::default() };
        for &[t, i, vel, accent, ratchet, tie] in &self.hits {
            if let Some(s) = p.steps.get_mut(t as usize).and_then(|r| r.get_mut(i as usize)) {
                *s = DmStep { on: true, vel: vel.clamp(1, 127), accent: accent != 0, ratchet: ratchet.clamp(1, 4), tie: tie.min(16) };
            }
        }
        p
    }
}

/// A pattern that is not the user's own.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub category: &'static str,
    pub style: String,
    /// The performance, or the drum preset, that has it
    pub from: String,
    pub bpm: Option<f32>,
    pub swing: f32,
    pub pattern: Packed,
}

pub const GROOVE: &str = "Groove";
pub const FILL: &str = "Fill";

/// The patterns of a Drum Machine that have something in them, and its fill.
fn of_config(drum: &DrumConfig, kind: &str, from: &str, style: &str, bpm: Option<f32>) -> Vec<Entry> {
    let letters = drum.patterns.iter().enumerate().map(|(i, p)| {
        let letter = (b'A' + i as u8) as char;
        let name = if p.name.trim().is_empty() { format!("{from} {letter}") } else { p.name.trim().to_string() };
        (letter, name, GROOVE, Packed::new(&p.steps, p.lengths))
    });
    letters
        .chain([('F', format!("{from} fill"), FILL, Packed::new(&drum.fill, [DM_STEPS as u8; DM_TRACKS]))])
        .filter(|e| !e.3.hits.is_empty())
        .map(|(letter, name, category, pattern)| Entry {
            // `F` is also the sixth pattern
            id: format!("{kind}:{from}:{}{letter}", if category == FILL { "fill-" } else { "" }),
            name,
            category,
            style: style.to_string(),
            from: from.to_string(),
            bpm,
            swing: drum.swing,
            pattern,
        })
        .collect()
}

fn of_performance(json: &str, kind: &str, name: &str) -> Option<Vec<Entry>> {
    // only what is needed of the file
    #[derive(Deserialize)]
    struct File {
        multi: Multi,
        drum: DrumConfig,
    }
    #[derive(Deserialize)]
    struct Multi {
        bpm: f32,
        performance: Option<crate::performance::PerfConfig>,
    }
    let f: File = serde_json::from_str(json).ok()?;
    let style = f.multi.performance.map(|p| p.info.category).unwrap_or_default();
    Some(of_config(&f.drum, kind, name, &style, Some(f.multi.bpm)))
}

/// Those of the demos, read from the pack inside the program.
pub fn factory_patterns() -> Result<Vec<Entry>, String> {
    let pack = ZipArchive::from_bytes(factory::DEMOS.to_vec())?;
    let mut out = Vec::new();
    for entry in &pack.entries {
        let json = String::from_utf8(pack.read(entry)?).map_err(|e| e.to_string())?;
        out.extend(of_performance(&json, "factory", entry.name.trim_end_matches(".json")).unwrap_or_default());
    }
    Ok(out)
}

/// Those of the performances and of the drum presets of the user. What can't be read is skipped.
pub fn saved_patterns(app_dir: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    for name in performance_store::list(app_dir) {
        let text = performance_store::path(app_dir, &name).ok().and_then(|p| std::fs::read_to_string(p).ok());
        out.extend(text.and_then(|t| of_performance(&t, "perf", &name)).unwrap_or_default());
    }
    let mut presets: Vec<PathBuf> = std::fs::read_dir(app_dir.join("drum_presets")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    presets.sort();
    for p in presets {
        let drum = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<DrumConfig>(&t).ok());
        if let Some(d) = drum {
            out.extend(of_config(&d, "preset", &p.file_stem().unwrap_or_default().to_string_lossy(), &d.style, None));
        }
    }
    out
}

// ---------------------------------------------------------------- files

pub fn to_json(entries: &[Value]) -> Result<String, String> {
    serde_json::to_string_pretty(&json!({ "format": "sycore-z16-drum-patterns", "version": 1, "entries": entries })).map_err(|e| e.to_string())
}

/// The patterns of some `.json` and `.mid` files, and what went wrong with the others.
pub fn read_files(paths: &[PathBuf], notes: &[u8; DM_TRACKS]) -> Value {
    seq_library::read_files_with(paths, |bytes, stem| from_midi(bytes, stem, notes))
}

/// A bar to a pattern; the same bar again, and those that are empty, are left out.
fn from_midi(bytes: &[u8], file: &str, track_notes: &[u8; DM_TRACKS]) -> Result<Vec<Value>, String> {
    let song = midi_file::read(bytes)?;
    // a whole song: only its drums, if it says which they are
    let drums = song.tracks.iter().any(|t| t.channel == DRUM_CHANNEL);
    let mut notes: Vec<(u64, u8, u8)> = song.tracks.iter().filter(|t| !drums || t.channel == DRUM_CHANNEL).flat_map(|t| &t.notes).map(|n| (n.start, n.note, n.vel)).collect();
    notes.sort_by_key(|n| n.0);
    let mut seen: Vec<Packed> = Vec::new();
    for steps in bars(song.ppq, &notes, track_notes) {
        let p = Packed::new(&steps, [DM_STEPS as u8; DM_TRACKS]);
        if !p.hits.is_empty() && !seen.contains(&p) {
            seen.push(p);
        }
    }
    if seen.is_empty() {
        return Err("no notes in it".to_string());
    }
    let many = seen.len() > 1;
    Ok(seen.into_iter().enumerate().map(|(i, p)| json!({ "name": if many { format!("{file} {}", i + 1) } else { file.to_string() }, "bpm": song.bpm, "pattern": p })).collect())
}

/// The notes on 16ths; two to four hits of a sound that divide a 16th are one step with a ratchet.
fn bars(ppq: u16, notes: &[(u64, u8, u8)], track_notes: &[u8; DM_TRACKS]) -> Vec<DmSteps> {
    let mut hits: [Vec<(f64, u8)>; DM_TRACKS] = Default::default();
    for &(tick, note, vel) in notes {
        hits[drum_kit::track_for_note(note, track_notes)].push((tick as f64 / (ppq as f64 / 4.0), vel));
    }
    let mut out: Vec<DmSteps> = Vec::new();
    for (t, hits) in hits.iter().enumerate() {
        let mut i = 0;
        while i < hits.len() {
            let (at, vel) = hits[i];
            let near = |x: f64, y: f64| (x - y).abs() < 0.04;
            let on_grid = near(at, at.round());
            let ratchet = (2..=4usize).rev().find(|&n| on_grid && (1..n).all(|k| hits.get(i + k).is_some_and(|h| near(h.0, at + k as f64 / n as f64)))).unwrap_or(1);
            i += ratchet;
            // half way (all the swing there may be) is late, not early
            let step = (at - 0.02).round().max(0.0) as usize;
            let bar = step / DM_STEPS;
            if bar >= MAX_BARS {
                break;
            }
            if out.len() <= bar {
                out.resize(bar + 1, [[DmStep::default(); DM_STEPS]; DM_TRACKS]);
            }
            let s = &mut out[bar][t][step % DM_STEPS];
            if !s.on || vel > s.vel {
                *s = DmStep { ratchet: ratchet as u8, ..DmStep::hit(vel.max(1)) };
            }
        }
    }
    out
}

/// An entry as a MIDI file of one bar, on channel 10: its name and the bytes.
pub fn to_midi(entry: &Value, bpm: f32, track_notes: &[u8; DM_TRACKS]) -> Result<(String, Vec<u8>), String> {
    let name = entry["name"].as_str().unwrap_or("Pattern").trim().to_string();
    let p = serde_json::from_value::<Packed>(entry["pattern"].clone()).map_err(|e| format!("{name}: {e}"))?.pattern();
    let bpm = entry["bpm"].as_f64().map_or(bpm, |b| b as f32);
    let swing = entry["swing"].as_f64().unwrap_or(0.0).clamp(0.0, 0.5);
    let step = PPQ as f64 / 4.0;
    let at = |i: usize| i as f64 * step + if i % 2 == 1 { swing * step } else { 0.0 };
    let end = (DM_STEPS as f64 * step) as u64;
    let mut notes = Vec::new();
    for t in 0..DM_TRACKS {
        let first = notes.len();
        for i in 0..DM_STEPS {
            // a shorter track goes round in the bar
            let s = p.steps[t][i % p.lengths[t] as usize];
            if !s.on {
                continue;
            }
            let hits = s.ratchet.clamp(1, 4) as usize;
            let sub = (at(i + 1) - at(i)) / hits as f64;
            for k in 0..hits {
                let start = (at(i) + sub * k as f64).round() as u64;
                let held = if s.tie > 0 && k + 1 == hits { s.tie as f64 * step } else { sub * 0.85 };
                let vel = (s.vel as f32 + if s.accent { 32.0 } else { 0.0 }).min(127.0) * if k > 0 { 0.82 } else { 1.0 };
                notes.push(MidiNote { start, end: (start + (held as u64).max(1)).min(end - 1).max(start + 1), note: track_notes[t].min(127), vel: vel.round().clamp(1.0, 127.0) as u8 });
            }
        }
        // the same sound again ends the one held
        for n in first..notes.len().saturating_sub(1) {
            notes[n].end = notes[n].end.min(notes[n + 1].start).max(notes[n].start + 1);
        }
    }
    let bytes = midi_file::write(PPQ, bpm, &name, DRUM_CHANNEL, &notes, end);
    Ok((name, bytes))
}

pub fn midi_to_folder(dir: &Path, entries: &[Value], bpm: f32, track_notes: &[u8; DM_TRACKS]) -> Result<usize, String> {
    seq_library::files_to_folder(dir, entries.iter().map(|e| to_midi(e, bpm, track_notes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drum_machine::DM_TRACK_NOTES;

    #[test]
    fn a_pattern_is_the_same_after_being_packed() {
        let mut p = DmPattern { lengths: [16, 16, 12, 16, 16, 16, 16, 16, 7, 16, 16], ..DmPattern::default() };
        p.steps[0][0] = DmStep { on: true, vel: 111, accent: true, ratchet: 3, tie: 4 };
        p.steps[10][15] = DmStep::hit(1);
        let packed = Packed::new(&p.steps, p.lengths);
        assert_eq!(packed.hits, [[0, 0, 111, 1, 3, 4], [10, 15, 1, 0, 1, 0]]);
        assert_eq!(packed.pattern(), p);
        // whatever a file may say
        let bad = Packed { hits: vec![[99, 0, 1, 1, 1, 1], [0, 200, 1, 1, 1, 1], [1, 1, 0, 9, 77, 99]], lengths: [0; DM_TRACKS] }.pattern();
        assert_eq!((bad.lengths[0], bad.steps[1][1]), (1, DmStep { on: true, vel: 1, accent: true, ratchet: 4, tie: 16 }));
    }

    #[test]
    fn the_factory_patterns_are_many_and_survive_midi() {
        let all = factory_patterns().unwrap();
        let ids: std::collections::HashSet<_> = all.iter().map(|e| &e.id).collect();
        assert!(all.len() > 100 && ids.len() == all.len(), "{}", all.len());
        assert!(all.iter().all(|e| !e.name.is_empty() && !e.style.is_empty() && e.bpm.is_some()));
        for e in &all {
            let v = json!({ "name": e.name, "bpm": e.bpm, "swing": 0.0, "pattern": e.pattern });
            let (_, bytes) = to_midi(&v, 120.0, &DM_TRACK_NOTES).unwrap();
            let back = from_midi(&bytes, "x", &DM_TRACK_NOTES).unwrap();
            assert_eq!(back.len(), 1, "{}", e.id);
            let got: Packed = serde_json::from_value(back[0]["pattern"].clone()).unwrap();
            // every step and its ratchet
            let p = e.pattern.pattern();
            let played: Vec<_> = (0..DM_TRACKS).flat_map(|t| (0..DM_STEPS).map(move |i| (t, i))).map(|(t, i)| (t as u8, i as u8, p.steps[t][i % p.lengths[t] as usize])).filter(|(.., s)| s.on).map(|(t, i, s)| (t, i, s.ratchet)).collect();
            assert_eq!(got.hits.iter().map(|h| (h[0], h[1], h[4])).collect::<Vec<_>>(), played, "{}", e.id);
            // with all the swing there may be too
            let v = json!({ "name": e.name, "swing": 0.5, "pattern": e.pattern });
            let back = from_midi(&to_midi(&v, 120.0, &DM_TRACK_NOTES).unwrap().1, "x", &DM_TRACK_NOTES).unwrap();
            let got: Packed = serde_json::from_value(back[0]["pattern"].clone()).unwrap();
            if played.iter().all(|h| h.2 == 1) {
                assert_eq!(got.hits.iter().map(|h| (h[0], h[1], h[4])).collect::<Vec<_>>(), played, "swing {}", e.id);
            }
        }
    }

    #[test]
    fn files_go_out_and_come_in() {
        let dir = std::env::temp_dir().join(format!("sycore_drumlib_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("drum_presets")).unwrap();
        let one = json!({ "name": "Beat: 1/2", "pattern": { "hits": [[0, 0, 100, 0, 1, 0], [1, 4, 90, 0, 1, 0]], "lengths": vec![16; DM_TRACKS] } });
        assert_eq!(midi_to_folder(&dir, &[one.clone(), one.clone()], 100.0, &DM_TRACK_NOTES), Ok(2));
        std::fs::write(dir.join("a.json"), to_json(&[one.clone()]).unwrap()).unwrap();
        std::fs::write(dir.join("b.txt"), "no").unwrap();
        let got = read_files(&["Beat- 1-2.mid", "Beat- 1-2 (2).mid", "a.json", "b.txt"].map(|f| dir.join(f)), &DM_TRACK_NOTES);
        let e = got["entries"].as_array().unwrap();
        assert_eq!((e.len(), got["errors"].as_array().unwrap().len()), (3, 1));
        assert!(e.iter().all(|x| x["pattern"] == one["pattern"]), "{got}");
        // a drum preset of the user, with a fill
        let mut d = DrumConfig::default();
        d.patterns[2].name = "Verse".into();
        d.patterns[2].steps[0][0] = DmStep::hit(100);
        d.fill[1][15] = DmStep::hit(100);
        std::fs::write(dir.join("drum_presets").join("Mine.json"), serde_json::to_string(&d).unwrap()).unwrap();
        let saved = saved_patterns(&dir);
        let has = |name: &str, category: &str| saved.iter().any(|e| e.name == name && e.category == category && e.from == "Mine");
        assert!(has("Verse", GROOVE) && has("Mine fill", FILL), "{saved:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
