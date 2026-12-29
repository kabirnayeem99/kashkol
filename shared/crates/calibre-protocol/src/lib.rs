//! A message of calibre's wireless connection is `<length>[command,{argument}]`,
//! with books as bare bytes between messages. Follows calibre's
//! `devices/smart_device_app/driver.py` by Kovid Goyal (GPL v3) and KOReader's
//! `calibre.koplugin/wireless.lua` (AGPL-3.0).
//!
//! Who asks and who answers, and what a failure means, is each side's own.

use serde_json::Value;
use std::io::{self, Read, Write};

/// The commands, by calibre's names
pub mod command {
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

/// The shortest message there is room for after its first `[`
const SHORTEST: usize = 2;
const DECIMAL: usize = 10;

/// What a side takes of a message's length
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub bytes: usize,
    /// Zeros in front would otherwise count without end
    pub digits: usize,
}

/// Why no message was read
#[derive(Debug)]
pub enum ReadError {
    Io(io::Error),
    /// Not a digit, where the length is
    Byte(u8),
    /// More than the limit, as far as it was read
    TooLong(usize),
    /// A length too small for a message
    TooShort {
        length: usize,
        digits: usize,
    },
    Json(serde_json::Error),
}

/// Writes a message and sends it off
pub fn write(to: &mut impl Write, command: u64, argument: &Value) -> io::Result<()> {
    let json = Value::Array(vec![command.into(), argument.clone()]).to_string();
    let message = format!("{}{json}", json.len());
    to.write_all(message.as_bytes()).and_then(|()| to.flush())
}

/// The next message: its command, known or not, and the argument
pub fn read(from: &mut impl Read, limits: Limits) -> Result<(u64, Value), ReadError> {
    let mut length = 0usize;
    let mut digits = 0;
    let mut byte = [0u8];
    loop {
        from.read_exact(&mut byte).map_err(ReadError::Io)?;
        match byte[0] {
            digit @ b'0'..=b'9' if digits < limits.digits => {
                digits += 1;
                length = length * DECIMAL + usize::from(digit - b'0');
                if length > limits.bytes {
                    return Err(ReadError::TooLong(length));
                }
            }
            b'[' if length >= SHORTEST => break,
            b'[' => return Err(ReadError::TooShort { length, digits }),
            other => return Err(ReadError::Byte(other)),
        }
    }
    let mut json = vec![0; length];
    json[0] = b'[';
    from.read_exact(&mut json[1..]).map_err(ReadError::Io)?;
    serde_json::from_slice(&json).map_err(ReadError::Json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const LIMITS: Limits = Limits {
        bytes: 100,
        digits: 4,
    };

    #[test]
    fn packs_and_reads_by_byte_lengths() {
        let mut packed = Vec::new();
        write(&mut packed, command::OK, &json!({"title": "کشکول"})).unwrap();
        write(&mut packed, command::NOOP, &json!({})).unwrap();
        assert_eq!(packed, "26[0,{\"title\":\"کشکول\"}]7[12,{}]".as_bytes());
        let mut input = packed.as_slice();
        assert_eq!(
            read(&mut input, LIMITS).unwrap(),
            (command::OK, json!({"title": "کشکول"}))
        );
        assert_eq!(
            read(&mut input, LIMITS).unwrap(),
            (command::NOOP, json!({}))
        );
        assert!(matches!(read(&mut input, LIMITS), Err(ReadError::Io(_))));
    }

    #[test]
    fn refuses_bad_lengths() {
        let failure = |message: &str| read(&mut message.as_bytes(), LIMITS).unwrap_err();
        assert!(matches!(failure("x"), ReadError::Byte(b'x')));
        assert!(matches!(failure("00007[12,{}]"), ReadError::Byte(b'7')));
        assert!(matches!(failure("101["), ReadError::TooLong(101)));
        assert!(matches!(
            failure("[0,{}]"),
            ReadError::TooShort {
                length: 0,
                digits: 0
            }
        ));
        assert!(matches!(
            failure("1["),
            ReadError::TooShort {
                length: 1,
                digits: 1
            }
        ));
        assert!(matches!(failure("3[0]"), ReadError::Json(_)));
        assert!(matches!(failure("9[0,{}]"), ReadError::Io(_)));
    }
}
