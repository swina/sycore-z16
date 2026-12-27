//! An MP3 file, made by LAME: constant bit rate, joint stereo.

use mp3lame_encoder::{max_required_buffer_size, Bitrate, Builder, Encoder, FlushGap, InterleavedPcm, Mode, Quality};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use z16_core::mastering::Frame;

/// Frames given to the encoder at a time
const BLOCK: usize = 4096;

/// The rate for a sound at `rate`: an MP3 has few.
pub fn rate_for(rate: u32) -> u32 {
    match rate {
        44_100 | 48_000 => rate,
        r if r % 11_025 == 0 => 44_100,
        _ => 48_000,
    }
}

pub struct Writer {
    encoder: Encoder,
    file: BufWriter<File>,
    /// Where the sound begins, after title and artist
    start: u64,
    pcm: Vec<f32>,
    out: Vec<u8>,
}

fn lame(e: impl std::fmt::Display) -> String {
    format!("Can't make the MP3: {e}")
}

fn disk(e: std::io::Error) -> String {
    format!("The disk refused the MP3: {e}")
}

/// ID3v2.3 with title and artist (empty: left out), in UTF-16: the one of LAME has no accents.
fn tag(title: &str, artist: &str) -> Vec<u8> {
    let mut frames = Vec::new();
    for (id, text) in [(b"TIT2", title.trim()), (b"TPE1", artist.trim())] {
        if text.is_empty() {
            continue;
        }
        let mut body = vec![1, 0xFF, 0xFE];
        body.extend(text.chars().take(200).collect::<String>().encode_utf16().flat_map(u16::to_le_bytes));
        frames.extend(id);
        frames.extend((body.len() as u32).to_be_bytes());
        frames.extend([0, 0]);
        frames.extend(body);
    }
    if frames.is_empty() {
        return frames;
    }
    let mut tag = b"ID3\x03\0\0".to_vec();
    tag.extend([21, 14, 7, 0].map(|s| (frames.len() >> s) as u8 & 0x7F));
    tag.extend(frames);
    tag
}

impl Writer {
    pub fn new(path: &Path, title: &str, artist: &str, rate: u32, kbps: u32) -> Result<Self, String> {
        let bitrate = match kbps {
            128 => Bitrate::Kbps128,
            192 => Bitrate::Kbps192,
            256 => Bitrate::Kbps256,
            320 => Bitrate::Kbps320,
            k => return Err(format!("{k} kbps: only 128, 192, 256 or 320")),
        };
        let mut b = Builder::new().ok_or_else(|| lame("no memory"))?;
        b.set_num_channels(2).map_err(lame)?;
        b.set_sample_rate(rate).map_err(lame)?;
        b.set_output_sample_rate(std::num::NonZeroU32::new(rate)).map_err(lame)?;
        b.set_brate(bitrate).map_err(lame)?;
        b.set_mode(Mode::JointStereo).map_err(lame)?;
        b.set_quality(Quality::NearBest).map_err(lame)?;
        // in the first frame: how many samples there are, so that nothing is added at the ends
        b.set_to_write_vbr_tag(true).map_err(lame)?;
        let encoder = b.build().map_err(lame)?;
        let mut file = BufWriter::new(File::create(path).map_err(disk)?);
        let tag = tag(title, artist);
        file.write_all(&tag).map_err(disk)?;
        Ok(Self { encoder, file, start: tag.len() as u64, pcm: Vec::with_capacity(BLOCK * 2), out: Vec::new() })
    }

    pub fn push(&mut self, f: Frame) -> Result<(), String> {
        self.pcm.extend(f);
        if self.pcm.len() < BLOCK * 2 {
            return Ok(());
        }
        self.encode()
    }

    fn encode(&mut self) -> Result<(), String> {
        self.out.clear();
        self.out.reserve(max_required_buffer_size(self.pcm.len() / 2));
        self.encoder.encode_to_vec(InterleavedPcm(&self.pcm), &mut self.out).map_err(lame)?;
        self.pcm.clear();
        self.file.write_all(&self.out).map_err(disk)
    }

    pub fn end(mut self) -> Result<(), String> {
        if !self.pcm.is_empty() {
            self.encode()?;
        }
        self.out.clear();
        self.out.reserve(max_required_buffer_size(0));
        // the other one leaves the last samples out
        self.encoder.flush_to_vec::<FlushGap>(&mut self.out).map_err(lame)?;
        self.file.write_all(&self.out).map_err(disk)?;
        // the first frame was left empty for this
        self.out.clear();
        self.out.reserve(self.encoder.lame_tag_size());
        if self.encoder.lame_tag_encode_to_vec(&mut self.out).is_some() {
            self.file.seek(SeekFrom::Start(self.start)).map_err(disk)?;
            self.file.write_all(&self.out).map_err(disk)?;
        }
        self.file.flush().map_err(disk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia::core::{formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};

    #[test]
    fn title_and_artist_are_read_as_they_were_written() {
        let path = std::env::temp_dir().join(format!("sycore_mp3_tag_{}.mp3", std::process::id()));
        for (title, artist) in [("Perché no", "Zoë & 春"), ("Solo", " ")] {
            let mut w = Writer::new(&path, title, artist, 44_100, 128).unwrap();
            (0..5000).for_each(|_| w.push([0.1; 2]).unwrap());
            w.end().unwrap();
            let stream = MediaSourceStream::new(Box::new(File::open(&path).unwrap()), Default::default());
            let mut p = symphonia::default::get_probe().format(&Hint::new(), stream, &FormatOptions::default(), &MetadataOptions::default()).unwrap();
            let meta = p.metadata.get().unwrap();
            let tags: Vec<(String, String)> = meta.current().unwrap().tags().iter().map(|t| (t.key.clone(), t.value.to_string())).collect();
            let mut wanted = vec![("TIT2".to_string(), title.to_string())];
            if !artist.trim().is_empty() {
                wanted.push(("TPE1".to_string(), artist.to_string()));
            }
            assert_eq!(tags, wanted);
        }
        std::fs::remove_file(&path).unwrap();
    }
}
