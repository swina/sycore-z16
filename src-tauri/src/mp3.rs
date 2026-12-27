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
    /// Where the sound begins, after the title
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

/// ID3v2.3 with the title, in UTF-16: the one of LAME has no accents.
fn title_tag(title: &str) -> Vec<u8> {
    let mut text = vec![1, 0xFF, 0xFE];
    text.extend(title.encode_utf16().take(200).flat_map(u16::to_le_bytes));
    let mut frame = b"TIT2".to_vec();
    frame.extend((text.len() as u32).to_be_bytes());
    frame.extend([0, 0]);
    frame.extend(text);
    let size = frame.len() as u32;
    let mut tag = b"ID3\x03\0\0".to_vec();
    tag.extend([21, 14, 7, 0].map(|s| (size >> s) as u8 & 0x7F));
    tag.extend(frame);
    tag
}

impl Writer {
    pub fn new(path: &Path, title: &str, rate: u32, kbps: u32) -> Result<Self, String> {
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
        let tag = title_tag(title);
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
