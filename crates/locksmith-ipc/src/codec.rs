//! Wire format: `"FLSK"`, `u32` version (1), `u32` path count, then per path `u32` length in
//! UTF-16 code units followed by the units (little endian). Nothing may follow the last path.

pub const MAGIC: [u8; 4] = *b"FLSK";
pub const VERSION: u32 = 1;
/// Hard limits applied to untrusted input.
pub const MAX_PATHS: usize = 100_000;
pub const MAX_PATH_UNITS: usize = 32_768;
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum DecodeError {
    TooShort,
    BadMagic,
    BadVersion(u32),
    TooManyPaths(usize),
    PathTooLong(usize),
    MessageTooLarge,
    EmbeddedNul,
    TrailingBytes,
    InvalidUtf16,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid request: {self:?}")
    }
}
impl std::error::Error for DecodeError {}

/// Serializes `paths`. Returns `None` if the request would exceed the limits.
pub fn encode<S: AsRef<str>>(paths: &[S]) -> Option<Vec<u8>> {
    if paths.len() > MAX_PATHS {
        return None;
    }
    let mut out = Vec::with_capacity(12 + paths.iter().map(|p| 4 + p.as_ref().len() * 2).sum::<usize>());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(paths.len() as u32).to_le_bytes());
    for p in paths {
        let units: Vec<u16> = p.as_ref().encode_utf16().collect();
        if units.len() > MAX_PATH_UNITS || units.contains(&0) {
            return None;
        }
        out.extend_from_slice(&(units.len() as u32).to_le_bytes());
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
        if out.len() > MAX_MESSAGE_BYTES {
            return None;
        }
    }
    Some(out)
}

/// Parses and validates a message.
pub fn decode(bytes: &[u8]) -> Result<Vec<String>, DecodeError> {
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err(DecodeError::MessageTooLarge);
    }
    let mut r = Reader { b: bytes, pos: 0 };
    if r.take(4)? != MAGIC {
        return Err(DecodeError::BadMagic);
    }
    let version = r.u32()?;
    if version != VERSION {
        return Err(DecodeError::BadVersion(version));
    }
    let count = r.u32()? as usize;
    if count > MAX_PATHS {
        return Err(DecodeError::TooManyPaths(count));
    }
    // Every path needs at least its 4-byte length: reject absurd counts before allocating.
    if count > (bytes.len() - r.pos) / 4 {
        return Err(DecodeError::TooShort);
    }
    let mut paths = Vec::with_capacity(count);
    for _ in 0..count {
        let len = r.u32()? as usize;
        if len > MAX_PATH_UNITS {
            return Err(DecodeError::PathTooLong(len));
        }
        let raw = r.take(len * 2)?;
        let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        if units.contains(&0) {
            return Err(DecodeError::EmbeddedNul);
        }
        paths.push(String::from_utf16(&units).map_err(|_| DecodeError::InvalidUtf16)?);
    }
    if r.pos != bytes.len() {
        return Err(DecodeError::TrailingBytes);
    }
    Ok(paths)
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.pos.checked_add(n).ok_or(DecodeError::TooShort)?;
        let s = self.b.get(self.pos..end).ok_or(DecodeError::TooShort)?;
        self.pos = end;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32, DecodeError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_preserves_order_unicode_and_empty() {
        let paths = vec![r"C:\a\b.txt".to_string(), "C:\\файл-😀.txt".into(), String::new(), r"\\?\C:\x".into()];
        let enc = encode(&paths).unwrap();
        assert_eq!(decode(&enc).unwrap(), paths);
        assert_eq!(decode(&encode::<&str>(&[]).unwrap()).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn rejects_malformed() {
        let good = encode(&["a", "bc"]).unwrap();
        assert_eq!(decode(&good[..3]), Err(DecodeError::TooShort));
        let mut bad = good.clone();
        bad[0] = b'X';
        assert_eq!(decode(&bad), Err(DecodeError::BadMagic));
        let mut bad = good.clone();
        bad[4] = 2;
        assert_eq!(decode(&bad), Err(DecodeError::BadVersion(2)));
        assert_eq!(decode(&good[..good.len() - 1]), Err(DecodeError::TooShort));
        let mut trailing = good.clone();
        trailing.push(0);
        assert_eq!(decode(&trailing), Err(DecodeError::TrailingBytes));
    }

    #[test]
    fn rejects_lying_counts_and_lengths_without_allocating_much() {
        let mut m = Vec::new();
        m.extend_from_slice(&MAGIC);
        m.extend_from_slice(&VERSION.to_le_bytes());
        m.extend_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decode(&m), Err(DecodeError::TooManyPaths(u32::MAX as usize)));
        let mut m = Vec::new();
        m.extend_from_slice(&MAGIC);
        m.extend_from_slice(&VERSION.to_le_bytes());
        m.extend_from_slice(&1000u32.to_le_bytes());
        assert_eq!(decode(&m), Err(DecodeError::TooShort));
        let mut m = Vec::new();
        m.extend_from_slice(&MAGIC);
        m.extend_from_slice(&VERSION.to_le_bytes());
        m.extend_from_slice(&1u32.to_le_bytes());
        m.extend_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decode(&m), Err(DecodeError::PathTooLong(u32::MAX as usize)));
    }

    #[test]
    fn rejects_embedded_nul_and_bad_utf16() {
        let mut m = encode(&["ab"]).unwrap();
        m[16] = 0; // first unit low byte -> NUL
        m[17] = 0;
        assert_eq!(decode(&m), Err(DecodeError::EmbeddedNul));
        let mut m = encode(&["ab"]).unwrap();
        m[16] = 0x00;
        m[17] = 0xD8; // lone high surrogate
        assert_eq!(decode(&m), Err(DecodeError::InvalidUtf16));
    }

    #[test]
    fn encode_enforces_limits() {
        assert!(encode(&["a\0b"]).is_none());
        let long = "x".repeat(MAX_PATH_UNITS + 1);
        assert!(encode(&[long]).is_none());
        let max = "x".repeat(MAX_PATH_UNITS);
        assert!(encode(&[max]).is_some());
    }
}
