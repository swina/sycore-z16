//! Minimal ZIP writer (deflate, CRC32, no ZIP64): used for `.z16` sound packs.
//! The output opens with any standard unzip tool and with `zip_reader`.

use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

/// Writes `items` (name inside the archive, "/" separated; file on disk) to `dest`.
pub fn write_zip(dest: &Path, items: &[(String, std::path::PathBuf)]) -> Result<(), String> {
    let file = File::create(dest).map_err(|e| format!("Failed to create '{}': {}", dest.display(), e))?;
    let mut out = BufWriter::new(file);
    let mut central: Vec<u8> = Vec::new();
    let mut offset: u64 = 0;
    let too_big = || "Pack is larger than 4 GB (ZIP64 not supported)".to_string();

    for (name, src) in items {
        let data = std::fs::read(src).map_err(|e| format!("Failed to read '{}': {}", src.display(), e))?;
        let mut crc = Crc::new();
        crc.update(&data);
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&data).map_err(|e| e.to_string())?;
        let deflated = enc.finish().map_err(|e| e.to_string())?;
        // keep it stored when deflate does not help (WAV noise, already compressed data)
        let (method, payload): (u16, &[u8]) =
            if deflated.len() < data.len() { (8, &deflated) } else { (0, &data) };
        if data.len() > u32::MAX as usize || offset > u32::MAX as u64 || items.len() > 0xFFFE {
            return Err(too_big());
        }
        let name_b = name.as_bytes();
        // general purpose flag bit 11 = file name is UTF-8
        let flags: u16 = 0x0800;
        let mut local = Vec::with_capacity(30 + name_b.len());
        local.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        local.extend_from_slice(&20u16.to_le_bytes());
        local.extend_from_slice(&flags.to_le_bytes());
        local.extend_from_slice(&method.to_le_bytes());
        local.extend_from_slice(&[0, 0, 0x21, 0]); // mod time / date (1980-01-01)
        local.extend_from_slice(&crc.sum().to_le_bytes());
        local.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(name_b);
        out.write_all(&local).map_err(|e| format!("Failed to write pack: {}", e))?;
        out.write_all(payload).map_err(|e| format!("Failed to write pack: {}", e))?;

        central.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
        central.extend_from_slice(&20u16.to_le_bytes()); // made by
        central.extend_from_slice(&20u16.to_le_bytes()); // needed
        central.extend_from_slice(&flags.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&[0, 0, 0x21, 0]);
        central.extend_from_slice(&crc.sum().to_le_bytes());
        central.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0; 12]); // extra, comment, disk, int attr, ext attr
        central.extend_from_slice(&(offset as u32).to_le_bytes());
        central.extend_from_slice(name_b);

        offset += (local.len() + payload.len()) as u64;
    }
    if offset > u32::MAX as u64 {
        return Err(too_big());
    }
    let n = items.len() as u16;
    let mut eocd = Vec::with_capacity(22);
    eocd.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06, 0, 0, 0, 0]);
    eocd.extend_from_slice(&n.to_le_bytes());
    eocd.extend_from_slice(&n.to_le_bytes());
    eocd.extend_from_slice(&(central.len() as u32).to_le_bytes());
    eocd.extend_from_slice(&(offset as u32).to_le_bytes());
    eocd.extend_from_slice(&[0, 0]);
    out.write_all(&central).map_err(|e| format!("Failed to write pack: {}", e))?;
    out.write_all(&eocd).map_err(|e| format!("Failed to write pack: {}", e))?;
    out.flush().map_err(|e| format!("Failed to write pack: {}", e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip_reader::ZipArchive;

    #[test]
    fn round_trip_with_reader() {
        let dir = std::env::temp_dir().join(format!("sycore_zip_writer_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.json");
        let b = dir.join("b.wav");
        std::fs::write(&a, b"{\"hello\":\"world\"}".repeat(50)).unwrap();
        let noise: Vec<u8> = (0..3000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        std::fs::write(&b, &noise).unwrap();
        let zip = dir.join("t.z16");
        write_zip(&zip, &[("a.json".into(), a.clone()), ("s/b.wav".into(), b.clone())]).unwrap();
        let z = ZipArchive::open(&zip).unwrap();
        assert_eq!(z.entries.len(), 2);
        assert_eq!(z.read(&z.entries[0]).unwrap(), std::fs::read(&a).unwrap());
        assert_eq!(z.entries[1].name, "s/b.wav");
        assert_eq!(z.read(&z.entries[1]).unwrap(), noise);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
