//! Messages are `<length>[opcode, {argument}]`, with books as bare bytes
//! between them.

use crate::{Error, Result};
use serde_json::Value;
use std::io::{ErrorKind, Read, Write};

/// A cover or a list of thousands of paths is far below this; parsed, it must
/// still fit in the memory of an e-reader
pub(crate) const MAX_MESSAGE: usize = 4 << 20;

pub(crate) mod op {
    pub const OK: u64 = 0;
    pub const SET_CALIBRE_DEVICE_INFO: u64 = 1;
    pub const SET_CALIBRE_DEVICE_NAME: u64 = 2;
    pub const GET_DEVICE_INFORMATION: u64 = 3;
    pub const TOTAL_SPACE: u64 = 4;
    pub const FREE_SPACE: u64 = 5;
    pub const GET_BOOK_COUNT: u64 = 6;
    pub const SEND_BOOK: u64 = 8;
    pub const GET_INITIALIZATION_INFO: u64 = 9;
    pub const NOOP: u64 = 12;
    pub const DELETE_BOOK: u64 = 13;
    pub const GET_BOOK_FILE_SEGMENT: u64 = 14;
    pub const SEND_BOOK_METADATA: u64 = 16;
    pub const DISPLAY_MESSAGE: u64 = 17;
    pub const SET_LIBRARY_INFO: u64 = 19;
    pub const ERROR: u64 = 20;
}

pub(crate) fn network(e: std::io::Error) -> Error {
    match e.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => Error::Timeout,
        _ => Error::Disconnected,
    }
}

pub(crate) fn write(to: &mut impl Write, opcode: u64, argument: &Value) -> Result<()> {
    let json = Value::Array(vec![opcode.into(), argument.clone()]).to_string();
    let message = format!("{}{json}", json.len());
    to.write_all(message.as_bytes())
        .and_then(|()| to.flush())
        .map_err(network)
}

pub(crate) fn read(from: &mut impl Read) -> Result<(u64, Value)> {
    let mut length = 0usize;
    let mut byte = [0u8];
    loop {
        from.read_exact(&mut byte).map_err(network)?;
        match byte[0] {
            digit @ b'0'..=b'9' => {
                const DECIMAL: usize = 10;
                length = length * DECIMAL + usize::from(digit - b'0');
                if length > MAX_MESSAGE {
                    return Err(Error::Protocol);
                }
            }
            b'[' if length >= 2 => break,
            _ => return Err(Error::Protocol),
        }
    }
    let mut json = vec![0; length];
    json[0] = b'[';
    from.read_exact(&mut json[1..]).map_err(network)?;
    serde_json::from_slice(&json).map_err(|_| Error::Protocol)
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
