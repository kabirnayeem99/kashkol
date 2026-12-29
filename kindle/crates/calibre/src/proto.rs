//! Messages as `calibre_protocol` packs them, with this side's limit and what
//! a failure means here, and the base64 of covers.

use crate::{Error, Result};
use calibre_protocol::{Limits, ReadError};
use serde_json::Value;
use std::io::{ErrorKind, Read, Write};

pub(crate) use calibre_protocol::command as op;

/// A cover or a list of thousands of paths is far below this; parsed, it must
/// still fit in the memory of an e-reader
pub(crate) const MAX_MESSAGE: usize = 4 << 20;

const LIMITS: Limits = Limits {
    bytes: MAX_MESSAGE,
    // A length beyond this is over the limit, leading zeros included
    digits: 9,
};

pub(crate) fn network(e: std::io::Error) -> Error {
    match e.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => Error::Timeout,
        _ => Error::Disconnected,
    }
}

pub(crate) fn write(to: &mut impl Write, opcode: u64, argument: &Value) -> Result<()> {
    calibre_protocol::write(to, opcode, argument).map_err(network)
}

pub(crate) fn read(from: &mut impl Read) -> Result<(u64, Value)> {
    calibre_protocol::read(from, LIMITS).map_err(|failure| match failure {
        ReadError::Io(e) => network(e),
        _ => Error::Protocol,
    })
}

/// For covers. `None` if it is not base64.
pub(crate) fn base64(text: &str) -> Option<Vec<u8>> {
    // As in RFC 4648: four characters of six bits are three bytes, and where
    // in the alphabet each run starts.
    const GROUP_CHARS: usize = 4;
    const GROUP_BYTES: usize = 3;
    const CHAR_BITS: u32 = 6;
    const SMALL_LETTERS: u8 = 26;
    const DIGITS: u8 = 52;
    const PLUS: u8 = 62;
    const SLASH: u8 = 63;
    let mut out = Vec::with_capacity(text.len() / GROUP_CHARS * GROUP_BYTES);
    let (mut bits, mut count) = (0u32, 0);
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + SMALL_LETTERS,
            b'0'..=b'9' => c - b'0' + DIGITS,
            b'+' => PLUS,
            b'/' => SLASH,
            b'=' | b'\r' | b'\n' => continue,
            _ => return None,
        };
        bits = (bits << CHAR_BITS) | u32::from(value);
        count += CHAR_BITS;
        if count >= u8::BITS {
            count -= u8::BITS;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(out)
}
