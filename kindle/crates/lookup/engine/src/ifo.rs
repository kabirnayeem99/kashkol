//! The `.ifo` description file, parsed the way the original does it.

use std::io::Read;
use std::path::Path;

use crate::source::{Damage, damage, open_file};

const MAGIC: &[u8] = b"StarDict's dict ifo file";
const MAX_SIZE: u64 = 64 * 1024;

#[derive(Clone)]
pub struct Info {
    pub name: Vec<u8>,
    pub words: u32,
    pub synonyms: u32,
    pub idx_size: u64,
    pub sequence: Vec<u8>,
    /// Width of the article offsets in the `.idx`.
    pub offset_bytes: usize,
}

/// `atol` on a 32-bit system, kept in an unsigned 32-bit field.
fn number(text: &[u8]) -> u32 {
    const DECIMAL: i32 = 10;
    let text = text.trim_ascii_start();
    let (negative, digits) = match text.first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let value =
        digits
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .fold(0_i32, |value, &digit| {
                value
                    .saturating_mul(DECIMAL)
                    .saturating_add(i32::from(digit - b'0'))
            });
    (if negative { -value } else { value }) as u32
}

fn parse(mut text: &[u8]) -> Result<Info, Damage> {
    text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
    let Some(mut text) = text.strip_prefix(MAGIC) else {
        return damage("not a StarDict .ifo file");
    };
    let is_space = |byte: &u8| byte.is_ascii_whitespace();
    let mut pairs: Vec<(&[u8], &[u8])> = Vec::new();
    while let Some(start) = text.iter().position(|byte| !is_space(byte)) {
        let Some(equals) = text[start..].iter().position(|&byte| byte == b'=') else {
            return damage("line without '=' in .ifo file");
        };
        let key = &text[start..start + equals];
        let rest = &text[start + equals + 1..];
        let Some(value) = rest.iter().position(|byte| !is_space(byte)) else {
            pairs.push((key, b""));
            break;
        };
        let rest = &rest[value..];
        let end = rest
            .iter()
            .position(|&byte| byte == b'\r' || byte == b'\n')
            .unwrap_or(rest.len());
        pairs.push((key, &rest[..end]));
        text = rest.get(end + 1..).unwrap_or_default();
    }
    // The first of repeated keys wins.
    let get = |key: &str| {
        pairs
            .iter()
            .find(|pair| pair.0 == key.as_bytes())
            .map(|pair| pair.1)
    };
    let need = |key: &str| get(key).ok_or_else(|| Damage(format!("no {key} in .ifo file")));
    let words = number(need("wordcount")?);
    let idx_size = u64::from(number(need("idxfilesize")?));
    let name = need("bookname")?;
    let name = name.split(|&byte| byte == 0).next().unwrap_or_default();
    let offset_bytes = match get("idxoffsetbits") {
        None | Some(b"32") => size_of::<u32>(),
        Some(b"64") => size_of::<u64>(),
        Some(_) => return damage("unsupported idxoffsetbits"),
    };
    Ok(Info {
        name: name.to_vec(),
        words,
        synonyms: get("synwordcount").map_or(0, number),
        idx_size,
        sequence: get("sametypesequence").unwrap_or_default().to_vec(),
        offset_bytes,
    })
}

pub fn load(path: &Path) -> Result<Info, Damage> {
    let (file, length) = open_file(path)?;
    if length > MAX_SIZE {
        return damage(".ifo file is too large");
    }
    let mut text = Vec::new();
    file.take(MAX_SIZE).read_to_end(&mut text)?;
    parse(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_fields() {
        let info = parse(
            b"\xef\xbb\xbfStarDict's dict ifo file\r\nversion=3.0.0\r\nbookname=A (b) \r\n\
              wordcount=12\nidxfilesize=340\nidxoffsetbits=64\nsametypesequence=h",
        )
        .unwrap();
        assert_eq!(info.name, b"A (b) ");
        assert_eq!((info.words, info.idx_size, info.synonyms), (12, 340, 0));
        assert_eq!(
            (info.offset_bytes, info.sequence.as_slice()),
            (8, &b"h"[..])
        );
    }

    #[test]
    fn refuses_other_files() {
        assert!(parse(b"\0\0\0\0").is_err());
        assert!(parse(b"StarDict's dict ifo file\nwordcount=1").is_err());
        assert!(parse(b"StarDict's dict ifo file\n\0\0\0\0").is_err());
    }
}
