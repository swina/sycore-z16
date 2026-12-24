//! Minimal ZIP reader: lists the entries of a .zip and extracts them (stored or deflate).
//! Enough for sample libraries packed as zip; ZIP64 and encrypted entries are reported as
//! errors.

use flate2::read::DeflateDecoder;
use std::fs;
use std::io::Read;
use std::path::Path;

pub struct ZipEntry {
    /// Path inside the archive ("/" separated)
    pub name: String,
    method: u16,
    flags: u16,
    compressed_size: usize,
    size: usize,
    local_header: usize,
}

pub struct ZipArchive {
    data: Vec<u8>,
    pub entries: Vec<ZipEntry>,
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

impl ZipArchive {
    pub fn open(path: &Path) -> Result<Self, String> {
        let data = fs::read(path).map_err(|e| format!("Failed to read '{}': {}", path.display(), e))?;
        Self::from_bytes(data).map_err(|e| format!("'{}': {e}", path.display()))
    }

    pub fn from_bytes(data: Vec<u8>) -> Result<Self, String> {
        // End Of Central Directory: last 22 bytes + up to 64 KB of comment
        let min = data.len().saturating_sub(22 + 65_535);
        let eocd = (min..data.len().saturating_sub(21))
            .rev()
            .find(|&i| data[i..i + 4] == [0x50, 0x4B, 0x05, 0x06])
            .ok_or("not a zip archive")?;
        let count = u16_at(&data, eocd + 10) as usize;
        let cd_offset = u32_at(&data, eocd + 16) as usize;
        if count == 0xFFFF || cd_offset == 0xFFFF_FFFF {
            return Err("ZIP64 archives are not supported".to_string());
        }
        let mut entries = Vec::with_capacity(count);
        let mut p = cd_offset;
        for _ in 0..count {
            if p + 46 > data.len() || data[p..p + 4] != [0x50, 0x4B, 0x01, 0x02] {
                return Err("Corrupt zip central directory".to_string());
            }
            let flags = u16_at(&data, p + 8);
            let method = u16_at(&data, p + 10);
            let compressed_size = u32_at(&data, p + 20) as usize;
            let size = u32_at(&data, p + 24) as usize;
            let name_len = u16_at(&data, p + 28) as usize;
            let extra_len = u16_at(&data, p + 30) as usize;
            let comment_len = u16_at(&data, p + 32) as usize;
            let local_header = u32_at(&data, p + 42) as usize;
            let name_end = (p + 46 + name_len).min(data.len());
            let name = String::from_utf8_lossy(&data[p + 46..name_end]).replace('\\', "/");
            entries.push(ZipEntry { name, method, flags, compressed_size, size, local_header });
            p = name_end + extra_len + comment_len;
        }
        Ok(Self { data, entries })
    }

    pub fn read(&self, e: &ZipEntry) -> Result<Vec<u8>, String> {
        if e.flags & 1 != 0 {
            return Err(format!("'{}' is encrypted", e.name));
        }
        let h = e.local_header;
        if h + 30 > self.data.len() || self.data[h..h + 4] != [0x50, 0x4B, 0x03, 0x04] {
            return Err(format!("'{}': bad local header", e.name));
        }
        let start = h + 30 + u16_at(&self.data, h + 26) as usize + u16_at(&self.data, h + 28) as usize;
        let end = start.checked_add(e.compressed_size).filter(|&x| x <= self.data.len())
            .ok_or_else(|| format!("'{}' is truncated", e.name))?;
        let raw = &self.data[start..end];
        match e.method {
            0 => Ok(raw.to_vec()),
            8 => {
                let mut out = Vec::with_capacity(e.size);
                DeflateDecoder::new(raw)
                    .read_to_end(&mut out)
                    .map_err(|err| format!("'{}': {}", e.name, err))?;
                Ok(out)
            }
            m => Err(format!("'{}': compression method {} not supported", e.name, m)),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use flate2::write::DeflateEncoder;
    use flate2::Compression;
    use std::io::Write;

    /// A zip with the given (name, data, deflate?) entries.
    pub fn build_zip(items: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut zip = Vec::new();
        let mut central = Vec::new();
        for &(name, data, deflate) in items {
            let payload = if deflate {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
                enc.write_all(data).unwrap();
                enc.finish().unwrap()
            } else {
                data.to_vec()
            };
            let method: u16 = if deflate { 8 } else { 0 };
            let off = zip.len() as u32;
            zip.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04, 20, 0, 0, 0]);
            zip.extend_from_slice(&method.to_le_bytes());
            zip.extend_from_slice(&[0; 8]);
            zip.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            zip.extend_from_slice(&(data.len() as u32).to_le_bytes());
            zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
            zip.extend_from_slice(&0u16.to_le_bytes());
            zip.extend_from_slice(name.as_bytes());
            zip.extend_from_slice(&payload);
            central.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02, 20, 0, 20, 0, 0, 0]);
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&[0; 8]);
            central.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0; 12]);
            central.extend_from_slice(&off.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let cd_off = zip.len() as u32;
        let n = items.len() as u16;
        zip.extend_from_slice(&central);
        zip.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06, 0, 0, 0, 0]);
        zip.extend_from_slice(&n.to_le_bytes());
        zip.extend_from_slice(&n.to_le_bytes());
        zip.extend_from_slice(&(central.len() as u32).to_le_bytes());
        zip.extend_from_slice(&cd_off.to_le_bytes());
        zip.extend_from_slice(&[0, 0]);
        zip
    }

    #[test]
    fn reads_stored_and_deflated_entries() {
        let a = b"hello stored".to_vec();
        let b: Vec<u8> = (0..5000u32).map(|i| (i % 7) as u8).collect();
        let zip = build_zip(&[("a.txt", &a, false), ("dir/b.sf2", &b, true)]);
        let path = std::env::temp_dir().join("sycore_zip_reader_test.zip");
        fs::write(&path, &zip).unwrap();
        let z = ZipArchive::open(&path).unwrap();
        assert_eq!(z.entries.len(), 2);
        assert_eq!(z.read(&z.entries[0]).unwrap(), a);
        assert_eq!(z.entries[1].name, "dir/b.sf2");
        assert_eq!(z.read(&z.entries[1]).unwrap(), b);
        let _ = fs::remove_file(path);
    }
}
