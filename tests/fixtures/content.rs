use sha2::{Digest, Sha256};

/// Offset-оос хамаарсан, давтагдашгүй мэт (pseudo-random) агуулга.
#[derive(Clone, Copy, Debug)]
pub struct Content {
    pub size: u64,
    pub seed: u64,
}

#[inline]
fn splitmix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Content {
    pub fn new(size: u64, seed: u64) -> Self {
        Content { size, seed }
    }

    /// `[offset, offset+buf.len())` хэсгийн агуулгыг `buf`-д бичнэ.
    pub fn fill(&self, offset: u64, buf: &mut [u8]) {
        let mut i = 0usize;
        let mut off = offset;
        while i < buf.len() {
            let word = splitmix64((off / 8) ^ self.seed).to_le_bytes();
            let start = (off % 8) as usize;
            let n = (8 - start).min(buf.len() - i);
            buf[i..i + n].copy_from_slice(&word[start..start + n]);
            i += n;
            off += n as u64;
        }
    }

    pub fn range(&self, start: u64, end: u64) -> Vec<u8> {
        let mut v = vec![0u8; (end - start) as usize];
        self.fill(start, &mut v);
        v
    }

    /// Бүтэн агуулгын SHA-256 (hex).
    pub fn sha256(&self) -> String {
        let mut h = Sha256::new();
        let mut buf = vec![0u8; 4 * 1024 * 1024];
        let mut off = 0;
        while off < self.size {
            let n = ((self.size - off) as usize).min(buf.len());
            self.fill(off, &mut buf[..n]);
            h.update(&buf[..n]);
            off += n as u64;
        }
        hex::encode(h.finalize())
    }
}

/// Файлын SHA-256 (hex).
pub fn file_sha256(path: &std::path::Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fill_is_consistent_across_offsets() {
        let c = Content::new(1000, 42);
        let whole = c.range(0, 1000);
        assert_eq!(&whole[13..517], &c.range(13, 517)[..]);
        assert_ne!(whole[0..8], whole[8..16]);
    }
}
