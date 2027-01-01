//! Standard MIDI Files: the notes of a file by track and channel, and a file with one track.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiNote {
    pub start: u64,
    pub end: u64,
    pub note: u8,
    pub vel: u8,
}

/// The notes of one channel of one track, by start.
#[derive(Debug, Clone, Default)]
pub struct MidiTrack {
    pub name: String,
    pub channel: u8,
    pub notes: Vec<MidiNote>,
    /// Its controllers, pitch bend and pressure as they are in the file: when, and the message
    pub other: Vec<(u64, [u8; 3])>,
    /// Where the track ends
    pub end: u64,
}

#[derive(Debug, Clone)]
pub struct MidiSong {
    pub ppq: u16,
    /// The first tempo of the file
    pub bpm: Option<f32>,
    pub tracks: Vec<MidiTrack>,
}

pub fn read(bytes: &[u8]) -> Result<MidiSong, String> {
    let rd32 = |i: usize| u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
    if bytes.len() < 14 || &bytes[0..4] != b"MThd" {
        return Err("Not a MIDI file (no MThd)".to_string());
    }
    let ntrk = u16::from_be_bytes([bytes[10], bytes[11]]);
    let division = u16::from_be_bytes([bytes[12], bytes[13]]);
    if division & 0x8000 != 0 {
        return Err("SMPTE-timed MIDI files are not supported".to_string());
    }
    let mut song = MidiSong { ppq: division.max(1), bpm: None, tracks: Vec::new() };
    let mut pos = 8 + rd32(4);
    for _ in 0..ntrk {
        if pos + 8 > bytes.len() {
            break;
        }
        let start = pos + 8;
        let end = (start + rd32(pos + 4)).min(bytes.len());
        let is_track = &bytes[pos..pos + 4] == b"MTrk";
        pos = end;
        if is_track {
            read_track(&bytes[start..end], &mut song);
        }
    }
    Ok(song)
}

fn read_track(b: &[u8], song: &mut MidiSong) {
    let vlq = |i: &mut usize| -> u64 {
        let mut v = 0u64;
        while *i < b.len() {
            let x = b[*i];
            *i += 1;
            v = (v << 7) | (x & 0x7F) as u64;
            if x & 0x80 == 0 {
                break;
            }
        }
        v
    };
    let (mut i, mut tick, mut running, mut name) = (0usize, 0u64, 0u8, String::new());
    let mut channels: BTreeMap<u8, Vec<MidiNote>> = BTreeMap::new();
    let mut others: Vec<(u64, [u8; 3])> = Vec::new();
    // index of the notes still held, by channel and note
    let mut held: BTreeMap<(u8, u8), usize> = BTreeMap::new();
    while i < b.len() {
        tick = tick.saturating_add(vlq(&mut i));
        if i >= b.len() {
            break;
        }
        let mut status = b[i];
        if status < 0x80 {
            status = running; // running status: the byte is data
        } else {
            i += 1;
        }
        match status {
            0xFF | 0xF0 | 0xF7 => {
                let kind = if status == 0xFF { b.get(i).copied() } else { None };
                i += usize::from(status == 0xFF);
                let len = vlq(&mut i) as usize;
                let stop = i.saturating_add(len).min(b.len());
                let data = b.get(i..stop).unwrap_or_default();
                match kind {
                    Some(0x03) if name.is_empty() => name = String::from_utf8_lossy(data).trim().trim_matches('\0').to_string(),
                    Some(0x51) if data.len() == 3 && song.bpm.is_none() => {
                        let us = u32::from_be_bytes([0, data[0], data[1], data[2]]);
                        song.bpm = (us > 0).then(|| 60e6 / us as f32);
                    }
                    Some(0x2F) => break,
                    _ => {}
                }
                i = stop;
            }
            s if s >= 0x80 => {
                running = s;
                let (kind, ch) = (s & 0xF0, s & 0x0F);
                let len = if kind == 0xC0 || kind == 0xD0 { 1 } else { 2 };
                if i + len > b.len() {
                    break;
                }
                if kind == 0x80 || kind == 0x90 {
                    let (note, vel) = (b[i] & 0x7F, b[i + 1] & 0x7F);
                    let notes = channels.entry(ch).or_default();
                    if let Some(k) = held.remove(&(ch, note)) {
                        notes[k].end = tick;
                    }
                    if kind == 0x90 && vel > 0 {
                        held.insert((ch, note), notes.len());
                        notes.push(MidiNote { start: tick, end: u64::MAX, note, vel });
                    }
                }
                if matches!(kind, 0xB0 | 0xD0 | 0xE0) {
                    others.push((tick, [s, b[i] & 0x7F, if len == 2 { b[i + 1] & 0x7F } else { 0 }]));
                }
                i += len;
            }
            _ => break,
        }
    }
    for (channel, mut notes) in channels.into_iter().filter(|(_, n)| !n.is_empty()) {
        notes.iter_mut().filter(|n| n.end == u64::MAX).for_each(|n| n.end = tick);
        let other = others.iter().filter(|o| o.1[0] & 0x0F == channel).copied().collect();
        song.tracks.push(MidiTrack { name: name.clone(), channel, notes, other, end: tick });
    }
}

fn push_vlq(out: &mut Vec<u8>, v: u64) {
    let mut shift = 63;
    while shift > 0 && v >> shift == 0 {
        shift -= 7;
    }
    while shift > 0 {
        out.push(((v >> shift) & 0x7F) as u8 | 0x80);
        shift -= 7;
    }
    out.push((v & 0x7F) as u8);
}

/// A file (format 0) with these notes on `channel` (0..=15), `end` ticks long.
pub fn write(ppq: u16, bpm: f32, name: &str, channel: u8, notes: &[MidiNote], end: u64) -> Vec<u8> {
    write_with(ppq, bpm, name, channel, notes, &[], end)
}

/// The same, with other messages (`MidiTrack::other`; their channel is not looked at).
pub fn write_with(ppq: u16, bpm: f32, name: &str, channel: u8, notes: &[MidiNote], other: &[(u64, [u8; 3])], end: u64) -> Vec<u8> {
    let mut trk = Vec::new();
    let mut meta = |kind: u8, data: &[u8]| {
        trk.extend([0, 0xFF, kind]);
        push_vlq(&mut trk, data.len() as u64);
        trk.extend(data);
    };
    meta(0x03, name.as_bytes());
    meta(0x51, &((60e6 / bpm.clamp(20.0, 400.0)).round() as u32).to_be_bytes()[1..]);
    meta(0x58, &[4, 2, 24, 8]);
    // at the same tick the notes that end come first
    let mut events: Vec<(u64, u8, [u8; 3])> = notes.iter().flat_map(|n| [(n.start, 2, [0x90, n.note, n.vel]), (n.end, 0, [0x80, n.note, 0])]).collect();
    events.extend(other.iter().map(|&(at, m)| (at, 1, [m[0] & 0xF0, m[1], m[2]])));
    events.sort_unstable_by_key(|e| (e.0, e.1, e.2[1]));
    let mut at = 0;
    for (tick, _, [kind, a, b]) in events {
        push_vlq(&mut trk, tick - at);
        trk.extend([kind | channel.min(15), a]);
        if !matches!(kind, 0xC0 | 0xD0) {
            trk.push(b);
        }
        at = tick;
    }
    push_vlq(&mut trk, end.max(at) - at);
    trk.extend([0xFF, 0x2F, 0]);

    let mut out = b"MThd\0\0\0\x06\0\0\0\x01".to_vec();
    out.extend(ppq.to_be_bytes());
    out.extend(b"MTrk");
    out.extend((trk.len() as u32).to_be_bytes());
    out.extend(trk);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_back() {
        let notes = [
            MidiNote { start: 0, end: 480, note: 60, vel: 100 },
            MidiNote { start: 0, end: 100, note: 64, vel: 1 },
            MidiNote { start: 480, end: 40_000, note: 60, vel: 127 },
        ];
        let song = read(&write(480, 97.5, "Pioggia è", 0, &notes, 3_000_000)).unwrap();
        assert_eq!((song.ppq, song.tracks.len()), (480, 1));
        assert!((song.bpm.unwrap() - 97.5).abs() < 0.01);
        let t = &song.tracks[0];
        assert_eq!((t.name.as_str(), t.channel, t.end, t.notes.as_slice()), ("Pioggia è", 0, 3_000_000, &notes[..]));
    }

    #[test]
    fn a_broken_file_is_not_a_crash() {
        let notes = [MidiNote { start: 0, end: 480, note: 60, vel: 100 }, MidiNote { start: 480, end: 960, note: 62, vel: 100 }];
        let good = write(480, 120.0, "x", 0, &notes, 960);
        for n in 0..good.len() {
            let _ = read(&good[..n]);
            for x in [0, 0x7F, 0x80, 0xFF] {
                let mut bad = good.clone();
                bad[n] = x;
                let _ = read(&bad);
            }
        }
    }
}
