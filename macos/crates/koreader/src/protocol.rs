//! Follows calibre's `devices/smart_device_app/driver.py` by Kovid Goyal, GPL v3.

use crate::{Error, Result};
use serde_json::Value;
use std::io::{ErrorKind, Read, Write};

const MAX_MESSAGE: usize = 32 * 1024 * 1024;
const MAX_LENGTH_DIGITS: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Opcode {
    Ok = 0,
    SetCalibreDeviceInfo = 1,
    GetDeviceInformation = 3,
    FreeSpace = 5,
    GetBookCount = 6,
    SendBook = 8,
    GetInitializationInfo = 9,
    Noop = 12,
    DeleteBook = 13,
    GetBookFileSegment = 14,
    DisplayMessage = 17,
    SetLibraryInfo = 19,
    Error = 20,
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
    let json = serde_json::to_vec(&(op as u8, arg)).map_err(|e| Error::Protocol(e.to_string()))?;
    let mut message = json.len().to_string().into_bytes();
    message.extend_from_slice(&json);
    out.write_all(&message)
        .and_then(|()| out.flush())
        .map_err(net_error)
}

pub fn read_message(input: &mut impl Read) -> Result<(Opcode, Value)> {
    let mut digits = String::new();
    let mut byte = [0u8];
    loop {
        input.read_exact(&mut byte).map_err(net_error)?;
        match byte[0] {
            b'0'..=b'9' if digits.len() < MAX_LENGTH_DIGITS => digits.push(byte[0] as char),
            b'[' => break,
            other => {
                return Err(Error::Protocol(format!(
                    "byte {other:#x} in a message length"
                )))
            }
        }
    }
    let length: usize = digits
        .parse()
        .map_err(|_| Error::Protocol("message without a length".into()))?;
    if length == 0 || length > MAX_MESSAGE {
        return Err(Error::Protocol(format!("message of {length} bytes")));
    }
    let mut json = vec![0u8; length];
    json[0] = b'[';
    input.read_exact(&mut json[1..]).map_err(net_error)?;
    let (number, arg): (u64, Value) =
        serde_json::from_slice(&json).map_err(|e| Error::Protocol(e.to_string()))?;
    let op = Opcode::from_number(number)
        .ok_or_else(|| Error::Protocol(format!("unknown opcode {number}")))?;
    Ok((op, arg))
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
