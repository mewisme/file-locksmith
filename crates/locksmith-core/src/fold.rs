//! Case folding used for Windows path comparison.
//!
//! NTFS compares names with its `$UpCase` table, a simple (1:1, BMP) uppercase
//! mapping. [`fold_unit`] approximates it with the Unicode simple uppercase
//! mapping: if a code unit's uppercase is a single BMP scalar it is used,
//! otherwise the unit is kept. Surrogates are left untouched.

/// Folds one UTF-16 code unit.
#[inline]
pub fn fold_unit(u: u16) -> u16 {
    if u < 0x80 {
        // ASCII fast path.
        return if (b'a' as u16..=b'z' as u16).contains(&u) { u - 32 } else { u };
    }
    fold_non_ascii(u)
}

#[cold]
fn fold_non_ascii(u: u16) -> u16 {
    let Some(c) = char::from_u32(u as u32) else {
        return u; // lone surrogate
    };
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(first), None) if (first as u32) <= 0xFFFF => first as u16,
        _ => u,
    }
}

/// Folds `src` into `dst` (cleared first).
pub fn fold_into(src: &[u16], dst: &mut Vec<u16>) {
    dst.clear();
    dst.extend(src.iter().map(|&u| fold_unit(u)));
}

/// Case-insensitive equality of two UTF-16 slices.
pub fn eq_ignore_case(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| x == y || fold_unit(x) == fold_unit(y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn ascii_and_unicode() {
        assert_eq!(fold_unit(b'a' as u16), b'A' as u16);
        assert_eq!(fold_unit(b'Z' as u16), b'Z' as u16);
        assert_eq!(fold_unit(b'_' as u16), b'_' as u16);
        assert!(eq_ignore_case(&w("Straße"), &w("STRAßE")));
        assert!(eq_ignore_case(&w("é"), &w("É")));
        assert!(eq_ignore_case(&w("файл"), &w("ФАЙЛ")));
        assert!(!eq_ignore_case(&w("a"), &w("b")));
    }

    #[test]
    fn surrogates_untouched() {
        let s = w("😀");
        assert!(eq_ignore_case(&s, &s));
        assert_eq!(fold_unit(s[0]), s[0]);
    }
}
