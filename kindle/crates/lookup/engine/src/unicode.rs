//! The GLib string functions that the original's results depend on, working on
//! bytes so that damaged UTF-8 never panics.

use std::cmp::Ordering;

use crate::unicode_tables::{LETTERS, LOWER, MARKS, UPPER};

/// Order of `.idx` and `.syn` files: ASCII-case-insensitive, then bytewise.
pub fn stardict_cmp(a: &[u8], b: &[u8]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        let order = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
        if order != Ordering::Equal {
            return order;
        }
    }
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// Decodes the first character like `g_utf8_get_char`, never reading past the
/// end. Returns the code point and the number of bytes it took.
pub fn decode(s: &[u8]) -> (u32, usize) {
    // The lead bytes of UTF-8 by the length they announce, and the bits of the
    // lead that are part of the code point.
    const LAST_CONTINUATION: u8 = 0xbf;
    const FIRST_OF_TWO: u8 = 0xc0;
    const LAST_OF_TWO: u8 = 0xdf;
    const MASK_OF_TWO: u8 = 0x1f;
    const FIRST_OF_THREE: u8 = 0xe0;
    const LAST_OF_THREE: u8 = 0xef;
    const MASK_OF_THREE: u8 = 0x0f;
    const THREE: usize = 3;
    const FIRST_OF_FOUR: u8 = 0xf0;
    const LAST_OF_FOUR: u8 = 0xf7;
    const MASK_OF_FOUR: u8 = 0x07;
    const FOUR: usize = 4;
    const CONTINUATION_BITS: u32 = 6;
    const CONTINUATION_MASK: u8 = 0x3f;
    let lead = s[0];
    let (length, mask) = match lead {
        0..=LAST_CONTINUATION => (1, u8::MAX),
        FIRST_OF_TWO..=LAST_OF_TWO => (2, MASK_OF_TWO),
        FIRST_OF_THREE..=LAST_OF_THREE => (THREE, MASK_OF_THREE),
        FIRST_OF_FOUR..=LAST_OF_FOUR => (FOUR, MASK_OF_FOUR),
        _ => (1, u8::MAX),
    };
    let length = length.min(s.len());
    let code = s[1..length]
        .iter()
        .fold(u32::from(lead & mask), |code, &byte| {
            (code << CONTINUATION_BITS) | u32::from(byte & CONTINUATION_MASK)
        });
    (code, length)
}

pub fn chars(mut s: &[u8]) -> impl Iterator<Item = u32> + '_ {
    std::iter::from_fn(move || {
        if s.is_empty() {
            return None;
        }
        let (code, length) = decode(s);
        s = &s[length..];
        Some(code)
    })
}

fn mapping(table: &'static [(u32, &'static str)], code: u32) -> Option<&'static str> {
    table
        .binary_search_by_key(&code, |entry| entry.0)
        .ok()
        .map(|at| table[at].1)
}

fn in_ranges(ranges: &[(u32, u32)], code: u32) -> bool {
    let after = ranges.partition_point(|range| range.0 <= code);
    after > 0 && code <= ranges[after - 1].1
}

/// `g_unichar_tolower`.
pub fn lower_char(code: u32) -> u32 {
    // Most of what a fuzzy search compares; skip the table for it.
    if let Some(byte) = u8::try_from(code).ok().filter(u8::is_ascii) {
        return u32::from(byte.to_ascii_lowercase());
    }
    match mapping(LOWER, code).and_then(|s| s.chars().next()) {
        Some(lower) => u32::from(lower),
        None => code,
    }
}

/// `g_utf8_strup` of the first `limit` bytes, in a non-Turkic locale.
pub fn upper(s: &[u8], limit: usize) -> Vec<u8> {
    const YPOGEGRAMMI: u32 = 0x345;
    let mut out = Vec::with_capacity(limit.min(s.len()));
    let mut at = 0;
    while at < limit.min(s.len()) {
        let (code, length) = decode(&s[at..]);
        let own = at..at + length;
        at = own.end;
        if code == YPOGEGRAMMI {
            // GLib moves it behind the marks that follow and makes it an iota.
            while at < s.len() {
                let (mark, length) = decode(&s[at..]);
                if !in_ranges(MARKS, mark) {
                    break;
                }
                out.extend_from_slice(&s[at..at + length]);
                at += length;
            }
            out.extend_from_slice("\u{399}".as_bytes());
        } else if let Some(mapped) = mapping(UPPER, code) {
            out.extend_from_slice(mapped.as_bytes());
        } else {
            out.extend_from_slice(&s[own]);
        }
    }
    out
}

/// `g_utf8_strdown` in a non-Turkic locale.
pub fn lower(s: &[u8]) -> Vec<u8> {
    const SIGMA: u32 = 0x3a3;
    let mut out = Vec::with_capacity(s.len());
    let mut at = 0;
    while at < s.len() {
        let (code, length) = decode(&s[at..]);
        let own = at..at + length;
        at = own.end;
        if code == SIGMA {
            // Final form unless a letter follows.
            let inside_word = at < s.len() && in_ranges(LETTERS, decode(&s[at..]).0);
            let sigma = if inside_word { "\u{3c3}" } else { "\u{3c2}" };
            out.extend_from_slice(sigma.as_bytes());
        } else if let Some(mapped) = mapping(LOWER, code) {
            out.extend_from_slice(mapped.as_bytes());
        } else {
            out.extend_from_slice(&s[own]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_mapping_follows_glib() {
        assert_eq!(upper("straße".as_bytes(), usize::MAX), b"STRASSE");
        assert_eq!(lower("ΟΔΟΣ".as_bytes()), "οδος".as_bytes());
        assert_eq!(lower("İ".as_bytes()), "i\u{307}".as_bytes());
        assert_eq!(lower_char(0x130), u32::from('i'));
        assert_eq!(
            upper("\u{1c5}".as_bytes(), usize::MAX),
            "\u{1c4}".as_bytes()
        );
    }

    #[test]
    fn scripts_without_case_are_unchanged() {
        for word in ["کتاب", "বাংলা", "क्‍ष"] {
            assert_eq!(lower(word.as_bytes()), word.as_bytes());
            assert_eq!(upper(word.as_bytes(), usize::MAX), word.as_bytes());
        }
    }

    #[test]
    fn invalid_utf8_is_copied() {
        let damaged = [b'a', 0xff, 0xe0, 0x80];
        assert_eq!(lower(&damaged), damaged);
        assert_eq!(chars(&damaged).count(), 3);
    }

    #[test]
    fn order_ignores_ascii_case_first() {
        assert_eq!(stardict_cmp(b"Apple", b"apple"), Ordering::Less);
        assert_eq!(stardict_cmp(b"apple", b"Banana"), Ordering::Less);
        assert_eq!(stardict_cmp(b"ab", b"AB c"), Ordering::Less);
    }
}
