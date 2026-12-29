//! WAV files of `record_demos` to MP3 at 192 kbps, for the *Listen* section of the site, with what its
//! `src/data/listen.ts` wants to know: seconds and shape of the sound.
//!   cargo run --release --example site_audio -- <folder for the MP3 files> <wav>...

#[allow(dead_code)]
#[path = "../src/mp3.rs"]
mod mp3;

use std::path::Path;

const SHAPE: usize = 120;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let to = Path::new(args.first().expect("a folder"));
    for wav in &args[1..] {
        let wav = Path::new(wav);
        let mut r = hound::WavReader::open(wav).expect("a WAV");
        let rate = r.spec().sample_rate;
        let x: Vec<f32> = r.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
        let out = to.join(wav.with_extension("mp3").file_name().unwrap());
        let mut w = mp3::Writer::new(&out, "", "", rate, 192).unwrap();
        x.chunks_exact(2).for_each(|f| w.push([f[0], f[1]]).unwrap());
        w.end().unwrap();
        let rms: Vec<f32> = x.chunks(x.len().div_ceil(SHAPE)).map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt()).collect();
        let max = rms.iter().cloned().fold(1e-9, f32::max);
        let shape: Vec<u32> = rms.iter().map(|v| ((v / max * 100.0).round() as u32).max(4)).collect();
        println!("{}\n    seconds: {:.1},\n    peaks: {shape:?},", out.display(), x.len() as f32 / 2.0 / rate as f32);
    }
}
