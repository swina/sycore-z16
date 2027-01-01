//! Profiles of MIDI keyboards: a table from what a control sends to what it does (`surface::Action`), a
//! `.json` for each. The ready ones are in `src-tauri/keyboards`; the user's, in the folder `keyboards` of
//! the data, come before a ready one with the same id. A profile can also say that the input speaks
//! Mackie Control, the protocol that many keyboards have on a second port.

use crate::surface::{Action, FADERS};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use z16_core::perf_controls::{KnobPage, KNOBS};
use z16_core::rack_control::PADS;

const FORMAT: &str = "sycore-z16-keyboard";
/// Of a file to import
const MAX_BYTES: u64 = 256 * 1024;

const READY: [(&str, &str); 8] = [
    ("arturia-keylab-daw", include_str!("../keyboards/arturia-keylab-daw.json")),
    ("arturia-keylab-pads", include_str!("../keyboards/arturia-keylab-pads.json")),
    ("m-audio-oxygen-pro-daw", include_str!("../keyboards/m-audio-oxygen-pro-daw.json")),
    ("m-audio-oxygen-pads", include_str!("../keyboards/m-audio-oxygen-pads.json")),
    ("m-audio-keystation-daw", include_str!("../keyboards/m-audio-keystation-daw.json")),
    ("m-audio-keystation", include_str!("../keyboards/m-audio-keystation.json")),
    ("nektar-impact-lx", include_str!("../keyboards/nektar-impact-lx.json")),
    ("mackie-control", include_str!("../keyboards/mackie-control.json")),
];

/// How an encoder says its movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Encoders {
    /// Its position: a pot
    #[default]
    Absolute,
    /// Relative, 1.. up and 65.. down (Mackie Control)
    Signed,
    /// Relative, 1.. up and 127, 126... down
    Twos,
    /// Relative, 65.. up and 63.. down
    Offset,
}

impl Encoders {
    fn steps(self, v: u8) -> i32 {
        let v = v as i32;
        match self {
            Encoders::Absolute => 0,
            Encoders::Signed => if v >= 64 { 64 - v } else { v },
            Encoders::Twos => if v >= 64 { v - 128 } else { v },
            Encoders::Offset => v - 64,
        }
    }
}

/// A control of the keyboard: a note or a controller, and what it does (`Does`, as text).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Control {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cc: Option<u8>,
    /// 1..=16; `None`: any
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<u8>,
    pub does: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub format: String,
    pub version: u32,
    pub name: String,
    /// Parts of the names of the inputs it is for
    #[serde(default)]
    pub matches: Vec<String>,
    /// What to set on the keyboard
    #[serde(default)]
    pub setup: String,
    /// The input speaks Mackie Control; `controls` come before it
    #[serde(default)]
    pub mackie: bool,
    #[serde(default)]
    pub encoders: Encoders,
    /// The buttons change value at each press, instead of 127 and then 0
    #[serde(default)]
    pub toggle: bool,
    #[serde(default)]
    pub controls: Vec<Control>,
}

/// A profile, for the page.
#[derive(Debug, Clone, Serialize)]
pub struct Listed {
    pub id: String,
    /// Made or changed by the user
    pub own: bool,
    /// There is a ready one with this id: without the user's, it is back
    pub ready: bool,
    pub profile: Profile,
}

/// What a control does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Does {
    Pad(usize),
    Fader(usize),
    Knob(usize),
    Button(usize),
    /// Pressed: this
    Press(Action),
    /// What the encoders move: this, or the next
    Page(Option<KnobPage>),
}

impl Does {
    fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let (what, arg) = (words.next()?, words.next());
        let nth = |max: usize| arg?.parse::<usize>().ok().filter(|n| (1..=max).contains(n)).map(|n| n - 1);
        let by = || match arg? {
            "+" => Some(1),
            "-" => Some(-1),
            _ => None,
        };
        Some(match what {
            "pad" => Does::Pad(nth(PADS)?),
            "fader" => Does::Fader(nth(FADERS)?),
            "knob" => Does::Knob(nth(KNOBS)?),
            "button" => Does::Button(nth(FADERS)?),
            "play" => Does::Press(Action::Play),
            "stop" => Does::Press(Action::Stop),
            "rec" => Does::Press(Action::Rec),
            "track" => Does::Press(Action::Track(by()?)),
            "preset" => Does::Press(Action::Preset(by()?)),
            "arrow" => Does::Press(Action::Arrow(by()?)),
            "switch" => Does::Press(Action::Switch),
            "page" => Does::Page(None),
            _ => return None,
        })
    }
}

impl Profile {
    pub fn parse(text: &str) -> Result<Self, String> {
        let p: Profile = serde_json::from_str(text).map_err(|e| format!("Not a keyboard profile: {e}"))?;
        if p.format != FORMAT {
            return Err("Not a keyboard profile".into());
        }
        if p.version != 1 {
            return Err("Made with a newer version of SY.CORE Z-16".into());
        }
        if p.name.trim().is_empty() {
            return Err("The profile has no name".into());
        }
        for c in &p.controls {
            let number = match (c.note, c.cc) {
                (Some(n), None) | (None, Some(n)) => n,
                _ => return Err(format!("\"{}\": one of note and cc is needed", c.does)),
            };
            if number > 127 || c.channel.is_some_and(|ch| !(1..=16).contains(&ch)) {
                return Err(format!("\"{}\": number or channel out of range", c.does));
            }
            if Does::parse(&c.does).is_none() {
                return Err(format!("\"{}\" is not something that a control can do", c.does));
            }
        }
        Ok(p)
    }
}

fn dir(data: &Path) -> PathBuf {
    data.join("keyboards")
}

/// Ids are names of files: nothing else gets in.
fn file(data: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        return Err("Invalid profile".into());
    }
    Ok(dir(data).join(format!("{id}.json")))
}

pub fn id_of(name: &str) -> String {
    let id: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let id = id.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
    let id = id[..id.len().min(56)].trim_matches('-').to_string();
    if id.is_empty() { "keyboard".into() } else { id }
}

/// The user's first, then the ready ones not changed.
pub fn list(data: &Path) -> Vec<Listed> {
    let ready = |id: &str| READY.iter().any(|(r, _)| *r == id);
    let mut all: Vec<Listed> = std::fs::read_dir(dir(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| f.path().file_name()?.to_str()?.strip_suffix(".json").map(String::from))
        .filter_map(|id| Some(Listed { own: true, ready: ready(&id), profile: read(data, &id)?, id }))
        .collect();
    all.sort_by(|a, b| a.profile.name.cmp(&b.profile.name));
    for (id, text) in READY {
        if !all.iter().any(|l| l.id == id) {
            all.extend(Profile::parse(text).ok().map(|profile| Listed { id: id.into(), own: false, ready: true, profile }));
        }
    }
    all
}

fn read(data: &Path, id: &str) -> Option<Profile> {
    std::fs::read_to_string(file(data, id).ok()?).ok().and_then(|t| Profile::parse(&t).ok())
}

pub fn get(data: &Path, id: &str) -> Option<Profile> {
    read(data, id).or_else(|| READY.iter().find(|(r, _)| *r == id).and_then(|(_, t)| Profile::parse(t).ok()))
}

pub fn save(data: &Path, id: &str, profile: &Profile) -> Result<(), String> {
    let path = file(data, id)?;
    let text = to_json(profile)?;
    Profile::parse(&text)?;
    std::fs::create_dir_all(dir(data)).and_then(|_| std::fs::write(&path, text)).map_err(|e| format!("Failed to write '{}': {e}", path.display()))
}

pub fn to_json(profile: &Profile) -> Result<String, String> {
    serde_json::to_string_pretty(profile).map_err(|e| e.to_string())
}

/// The user's file: a ready one comes back as it was.
pub fn remove(data: &Path, id: &str) -> Result<(), String> {
    let path = file(data, id)?;
    std::fs::remove_file(&path).map_err(|e| format!("Failed to delete '{}': {e}", path.display()))
}

/// An id that no profile has.
pub fn free_id(data: &Path, name: &str) -> String {
    let base = id_of(name);
    let taken = |id: &str| READY.iter().any(|(r, _)| *r == id) || file(data, id).is_ok_and(|p| p.exists());
    std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}-{n}"))).find(|id| !taken(id)).unwrap_or(base)
}

/// From a file of another user; returns its id.
pub fn import(data: &Path, from: &Path) -> Result<String, String> {
    let fail = |e: std::io::Error| format!("Failed to read '{}': {e}", from.display());
    if std::fs::metadata(from).map_err(fail)?.len() > MAX_BYTES {
        return Err("Not a keyboard profile".into());
    }
    let profile = Profile::parse(&std::fs::read_to_string(from).map_err(fail)?)?;
    let id = free_id(data, &profile.name);
    save(data, &id, &profile)?;
    Ok(id)
}

/// What a message of the keyboard asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    /// Not in the profile: it is played as always
    NotOurs,
    /// Ours, and nothing to do (a button let go)
    Nothing,
    Do(Action),
    Page(Option<KnobPage>),
}

/// Reads the messages of an input with its profile.
pub struct Reader {
    /// Note or CC, number, channel (`None`: any)
    table: Vec<(bool, u8, Option<u8>, Does)>,
    mackie: bool,
    encoders: Encoders,
    toggle: bool,
    /// Last value of the buttons that are controllers, for each number and channel
    last: std::collections::HashMap<(u8, u8), u8>,
}

impl Reader {
    pub fn new(p: &Profile) -> Self {
        let table = p.controls.iter().filter_map(|c| Some((c.note.is_some(), c.note.or(c.cc)?, c.channel, Does::parse(&c.does)?))).collect();
        Self { table, mackie: p.mackie, encoders: p.encoders, toggle: p.toggle, last: Default::default() }
    }

    pub fn read(&mut self, msg: &[u8]) -> Said {
        let &[status, a, b] = msg else {
            // of a Mackie Control nothing is to be played: what isn't for a channel (clock) goes on
            return if self.mackie && msg.first().is_some_and(|s| *s < 0xF0) { Said::Nothing } else { Said::NotOurs };
        };
        let (kind, channel) = (status & 0xF0, status & 0x0F);
        let note = matches!(kind, 0x80 | 0x90);
        if note || kind == 0xB0 {
            let found = self.table.iter().filter(|t| t.0 == note && t.1 == a && t.2.map_or(true, |c| c == channel + 1)).max_by_key(|t| t.2.is_some());
            if let Some(&(.., does)) = found {
                return if note { self.note(does, if kind == 0x90 { b } else { 0 }) } else { self.controller(does, (channel, a), b) };
            }
        }
        if self.mackie && status < 0xF0 { mackie(kind, channel, a, b) } else { Said::NotOurs }
    }

    fn note(&self, does: Does, velocity: u8) -> Said {
        match does {
            Does::Pad(i) if velocity == 0 => Said::Do(Action::PadUp(i)),
            Does::Pad(i) => Said::Do(Action::Pad(i, velocity)),
            _ if velocity == 0 && !self.toggle => Said::Nothing,
            _ => pressed(does),
        }
    }

    fn controller(&mut self, does: Does, which: (u8, u8), v: u8) -> Said {
        match does {
            Does::Fader(i) => return Said::Do(Action::Fader(i, v)),
            Does::Knob(i) if self.encoders == Encoders::Absolute => return Said::Do(Action::Pot(i, v)),
            Does::Knob(i) => return Said::Do(Action::Turn(i, self.encoders.steps(v))),
            Does::Pad(i) if v == 0 => return Said::Do(Action::PadUp(i)),
            // pressure after the first value is not another press
            Does::Pad(i) => {
                let was = self.last.insert(which, v).unwrap_or(0);
                return if was == 0 || was == v { Said::Do(Action::Pad(i, v)) } else { Said::Nothing };
            }
            _ => {}
        }
        let was = self.last.insert(which, v);
        // a keyboard that never says "let go" sends the same value again
        let press = if self.toggle { was != Some(v) } else { v >= 64 && was.map_or(true, |w| w < 64 || w == v) };
        if press { pressed(does) } else { Said::Nothing }
    }
}

fn pressed(does: Does) -> Said {
    match does {
        Does::Button(n) => Said::Do(Action::Button(n)),
        Does::Press(a) => Said::Do(a),
        Does::Page(p) => Said::Page(p),
        Does::Pad(_) | Does::Fader(_) | Does::Knob(_) => Said::Nothing,
    }
}

/// Mackie Control: the faders are pitch bends on channels 1-9, the encoders relative controllers, all the
/// rest notes on channel 1, at 127 and then 0.
fn mackie(kind: u8, channel: u8, a: u8, b: u8) -> Said {
    match (kind, a) {
        (0xE0, _) if (channel as usize) < FADERS => Said::Do(Action::Fader(channel as usize, b)),
        (0xB0, 16..=23) if channel == 0 => Said::Do(Action::Turn(a as usize - 16, Encoders::Signed.steps(b))),
        // the wheel: a preset at a time, however fast
        (0xB0, 60) if channel == 0 => Said::Do(Action::Preset(Encoders::Signed.steps(b).signum())),
        (0x90, _) if channel == 0 && b > 0 => match a {
            // MUTE and SELECT, whichever the keyboard has
            16..=23 | 24..=31 => Said::Do(Action::Button(a as usize % 8)),
            80 => Said::Do(Action::Button(FADERS - 1)), // SAVE: STORE
            40 | 43 => Said::Page(Some(KnobPage::Part)), // TRACK, PLUG-IN
            41 => Said::Page(Some(KnobPage::Reverb)),    // SEND
            42 => Said::Page(Some(KnobPage::Pan)),
            46 => Said::Do(Action::Arrow(-1)), // BANK
            47 => Said::Do(Action::Arrow(1)),
            48 | 96 => Said::Do(Action::Track(-1)), // CHANNEL, up and down
            49 | 97 => Said::Do(Action::Track(1)),
            91 | 98 => Said::Do(Action::Preset(-1)), // REWIND and FORWARD, left and right
            92 | 99 => Said::Do(Action::Preset(1)),
            93 => Said::Do(Action::Stop),
            94 => Said::Do(Action::Play),
            95 => Said::Do(Action::Rec),
            _ => Said::Nothing,
        },
        _ => Said::Nothing,
    }
}

/// A control moved while the page asks which one it is. Not the touch of a fader, which comes before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Caught {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cc: Option<u8>,
    pub channel: u8,
}

pub fn catch(msg: &[u8]) -> Option<Caught> {
    let &[status, a, b] = msg else { return None };
    let channel = (status & 0x0F) + 1;
    match status & 0xF0 {
        0x90 if b > 0 => Some(Caught { note: Some(a), cc: None, channel }),
        0xB0 if a < 120 => Some(Caught { note: None, cc: Some(a), channel }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(encoders: Encoders, toggle: bool, controls: &[(bool, u8, Option<u8>, &str)]) -> Profile {
        let controls = controls.iter().map(|&(note, n, channel, does)| Control { note: note.then_some(n), cc: (!note).then_some(n), channel, does: does.into() }).collect();
        Profile { format: FORMAT.into(), version: 1, name: "Test".into(), matches: vec![], setup: String::new(), mackie: false, encoders, toggle, controls }
    }

    #[test]
    fn the_ready_profiles_can_be_read_and_say_how_to_set_the_keyboard() {
        for (id, text) in READY {
            let p = Profile::parse(text).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert!(id_of(id) == id && !p.setup.is_empty() && (p.mackie || !p.controls.is_empty()), "{id}");
            let mut does: Vec<_> = p.controls.iter().map(|c| &c.does).collect();
            does.sort();
            does.dedup();
            assert_eq!(does.len(), p.controls.len(), "{id}: a control twice");
        }
    }

    #[test]
    fn two_faders_with_the_same_number_on_two_channels() {
        let mut r = Reader::new(&profile(Encoders::Absolute, false, &[(false, 7, Some(1), "fader 1"), (false, 7, Some(2), "fader 2"), (true, 36, Some(10), "pad 1"), (false, 20, None, "knob 3")]));
        assert_eq!([r.read(&[0xB0, 7, 9]), r.read(&[0xB1, 7, 10]), r.read(&[0xB2, 7, 11])], [Said::Do(Action::Fader(0, 9)), Said::Do(Action::Fader(1, 10)), Said::NotOurs]);
        assert_eq!([r.read(&[0x99, 36, 80]), r.read(&[0x99, 36, 0]), r.read(&[0x89, 36, 5])], [Said::Do(Action::Pad(0, 80)), Said::Do(Action::PadUp(0)), Said::Do(Action::PadUp(0))]);
        assert_eq!(r.read(&[0x90, 36, 80]), Said::NotOurs, "the same note on the keys");
        assert_eq!(r.read(&[0xB6, 20, 5]), Said::Do(Action::Pot(2, 5)));
        assert_eq!([r.read(&[0xF8]), r.read(&[0xD0, 5]), r.read(&[0xE0, 0, 64])], [Said::NotOurs; 3]);
    }

    #[test]
    fn an_encoder_turns_in_each_of_the_ways() {
        for (e, up, down) in [(Encoders::Signed, 2, 66), (Encoders::Twos, 2, 126), (Encoders::Offset, 66, 62)] {
            let mut r = Reader::new(&profile(e, false, &[(false, 20, None, "knob 1")]));
            assert_eq!([r.read(&[0xB0, 20, up]), r.read(&[0xB0, 20, down])], [Said::Do(Action::Turn(0, 2)), Said::Do(Action::Turn(0, -2))], "{e:?}");
        }
    }

    #[test]
    fn a_button_is_pressed_once_whatever_it_sends() {
        let press = Said::Do(Action::Button(1));
        let read = |toggle, values: &[u8]| {
            let mut r = Reader::new(&profile(Encoders::Absolute, toggle, &[(false, 66, None, "button 2")]));
            values.iter().filter(|v| r.read(&[0xB0, 66, **v]) == press).count()
        };
        assert_eq!(read(false, &[127, 0, 127, 0]), 2, "let go");
        assert_eq!(read(false, &[127, 127, 127]), 3, "never let go");
        assert_eq!(read(false, &[10, 60, 70, 90, 127]), 1, "a pot in its place");
        assert_eq!(read(true, &[127, 0, 127]), 3);
    }

    #[test]
    fn mackie_control_plays_nothing_by_itself() {
        let p = get(Path::new("nowhere"), "arturia-keylab-daw").unwrap();
        let mut r = Reader::new(&p);
        let mut got = |m: &[u8]| r.read(m);
        assert_eq!(got(&[0xE8, 0, 100]), Said::Do(Action::Fader(8, 100)));
        assert_eq!([got(&[0xB0, 16, 3]), got(&[0xB0, 23, 0x43])], [Said::Do(Action::Turn(0, 3)), Said::Do(Action::Turn(7, -3))]);
        assert_eq!([got(&[0x90, 94, 127]), got(&[0x90, 94, 0]), got(&[0x80, 94, 0])], [Said::Do(Action::Play), Said::Nothing, Said::Nothing]);
        assert_eq!([got(&[0x90, 26, 127]), got(&[0x90, 18, 127]), got(&[0x90, 42, 127])], [Said::Do(Action::Button(2)), Said::Do(Action::Button(2)), Said::Page(Some(KnobPage::Pan))]);
        assert_eq!([got(&[0x90, 104, 127]), got(&[0xD0, 5])], [Said::Nothing; 2], "the touch of a fader; the meters");
        assert_eq!(got(&[0xF8]), Said::NotOurs, "the clock goes on");
    }

    #[test]
    fn a_changed_profile_hides_the_ready_one_until_it_is_removed() {
        let data = std::env::temp_dir().join(format!("z16-keyboards-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let mut p = get(&data, "nektar-impact-lx").unwrap();
        p.controls.push(Control { note: None, cc: Some(20), channel: None, does: "play".into() });
        save(&data, "nektar-impact-lx", &p).unwrap();
        assert_eq!(get(&data, "nektar-impact-lx").unwrap(), p);
        let all = list(&data);
        assert_eq!((all.len(), all[0].own, all[0].ready), (READY.len(), true, true));
        // to another user and back: beside the ready one
        let sent = data.join("sent.json");
        std::fs::write(&sent, to_json(&p).unwrap()).unwrap();
        let id = import(&data, &sent).unwrap();
        assert_eq!((id.as_str(), get(&data, &id).unwrap()), ("nektar-impact-lx49-lx61", p.clone()));
        remove(&data, "nektar-impact-lx").unwrap();
        assert_ne!(get(&data, "nektar-impact-lx").unwrap(), p);
        // what isn't a profile, or isn't a name
        std::fs::write(&sent, "{\"format\":\"other\"}").unwrap();
        assert!(import(&data, &sent).is_err() && save(&data, "../x", &p).is_err());
        p.controls[0].does = "fader 12".into();
        assert!(save(&data, "x", &p).is_err());
        let _ = std::fs::remove_dir_all(&data);
    }
}
