//! Follows calibre's `devices/smart_device_app/driver.py` by Kovid Goyal, GPL v3.

use crate::{Error, Result};
use calibre_protocol::{command, Limits, ReadError};
use serde_json::Value;
use std::io::{ErrorKind, Read, Write};

const LIMITS: Limits = Limits {
    bytes: 32 * 1024 * 1024,
    digits: 9,
};

/// The commands the Mac sends and reads, a part of calibre's
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u64)]
pub enum Opcode {
    Ok = command::OK,
    SetCalibreDeviceInfo = command::SET_CALIBRE_DEVICE_INFO,
    GetDeviceInformation = command::GET_DEVICE_INFORMATION,
    FreeSpace = command::FREE_SPACE,
    GetBookCount = command::GET_BOOK_COUNT,
    SendBook = command::SEND_BOOK,
    GetInitializationInfo = command::GET_INITIALIZATION_INFO,
    Noop = command::NOOP,
    DeleteBook = command::DELETE_BOOK,
    GetBookFileSegment = command::GET_BOOK_FILE_SEGMENT,
    DisplayMessage = command::DISPLAY_MESSAGE,
    SetLibraryInfo = command::SET_LIBRARY_INFO,
    Error = command::ERROR,
}

impl Opcode {
    fn from_number(number: u64) -> Option<Self> {
        use Opcode::*;
        [
            Ok,
            SetCalibreDeviceInfo,
            GetDeviceInformation,
            FreeSpace,
            GetBookCount,
            SendBook,
            GetInitializationInfo,
            Noop,
            DeleteBook,
            GetBookFileSegment,
            DisplayMessage,
            SetLibraryInfo,
            Error,
        ]
        .into_iter()
        .find(|op| *op as u64 == number)
    }
}

pub fn net_error(err: std::io::Error) -> Error {
    match err.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => Error::Timeout,
        ErrorKind::UnexpectedEof
        | ErrorKind::ConnectionReset
        | ErrorKind::ConnectionAborted
        | ErrorKind::BrokenPipe => Error::Disconnected,
        _ => Error::Io(err),
    }
}

pub fn write_message(out: &mut impl Write, op: Opcode, arg: &Value) -> Result<()> {
    calibre_protocol::write(out, op as u64, arg).map_err(net_error)
}

pub fn read_message(input: &mut impl Read) -> Result<(Opcode, Value)> {
    let (number, arg) = calibre_protocol::read(input, LIMITS).map_err(failure)?;
    let op = Opcode::from_number(number)
        .ok_or_else(|| Error::Protocol(format!("unknown opcode {number}")))?;
    Ok((op, arg))
}

fn failure(failure: ReadError) -> Error {
    match failure {
        ReadError::Io(e) => net_error(e),
        ReadError::Byte(other) => Error::Protocol(format!("byte {other:#x} in a message length")),
        ReadError::TooShort { digits: 0, .. } => Error::Protocol("message without a length".into()),
        ReadError::TooLong(length) | ReadError::TooShort { length, .. } => {
            Error::Protocol(format!("message of {length} bytes"))
        }
        ReadError::Json(e) => Error::Protocol(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn round_trip_uses_byte_lengths() {
        let mut buf = Vec::new();
        write_message(&mut buf, Opcode::Ok, &json!({"title": "کشکول"})).unwrap();
        write_message(&mut buf, Opcode::Noop, &json!({})).unwrap();
        let mut input = buf.as_slice();
        assert_eq!(
            read_message(&mut input).unwrap(),
            (Opcode::Ok, json!({"title": "کشکول"}))
        );
        assert_eq!(read_message(&mut input).unwrap(), (Opcode::Noop, json!({})));
        assert!(matches!(read_message(&mut input), Err(Error::Disconnected)));
    }

    #[test]
    fn rejects_bad_messages() {
        for bad in [
            "[0,{}]",
            "x",
            "9999999999[",
            "999999999[",
            "5[99,{}]",
            "3[0]",
        ] {
            assert!(
                matches!(
                    read_message(&mut bad.as_bytes()),
                    Err(Error::Protocol(_) | Error::Disconnected)
                ),
                "{bad}"
            );
        }
    }
}
