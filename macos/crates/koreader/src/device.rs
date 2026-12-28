//! Follows calibre's `devices/smart_device_app/driver.py` by Kovid Goyal, GPL v3.

use crate::protocol::{net_error, read_message, write_message, Opcode};
use crate::server::ServerConfig;
use crate::sidecar::{parse_sidecar, sidecar_path, ReadingState};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha1::{Digest, Sha1};
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::net::{IpAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

/// The version of calibre we act as: from 4.18 KOReader reports errors when
/// receiving books
const CALIBRE_VERSION: [u32; 3] = [9, 20, 0];
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const TIMEOUT: Duration = Duration::from_secs(90);
const SIDECAR_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_SIDECAR: u64 = 32 * 1024 * 1024;
const MAX_BOOKS: u64 = 200_000;
/// KOReader refuses books that would leave less than this free
pub(crate) const SPARE_SPACE: u64 = 128 * 1024;
const MESSAGE_PASSWORD_ERROR: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub name: String,
    pub model: String,
    pub app_version: String,
    pub uuid: Option<String>,
    pub address: String,
    pub accepted_extensions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceBook {
    pub path: String,
    pub uuid: Option<String>,
    pub title: String,
    pub authors: Vec<String>,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BookToSend {
    pub file: PathBuf,
    pub path_on_device: String,
    pub uuid: String,
    pub title: String,
    pub authors: Vec<String>,
    pub tags: Vec<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    /// ISO 8601
    pub last_modified: Option<String>,
}

pub struct Device {
    reader: BufReader<TcpStream>,
    info: DeviceInfo,
    device_info: Map<String, Value>,
    packet_size: usize,
    broken: bool,
}

fn string(arg: &Value, key: &str) -> Option<String> {
    match arg.get(key)? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn strings(arg: &Value, key: &str) -> Vec<String> {
    arg.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

fn capable(arg: &Value, key: &str) -> bool {
    arg.get(key).and_then(Value::as_bool) == Some(true)
}

pub(crate) fn random_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn password_hash(password: &str, challenge: &str) -> String {
    let digest = Sha1::digest(format!("{password}{challenge}"));
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn check_path(
    path: &str,
    extensions: &[String],
) -> std::result::Result<(), &'static str> {
    if path.is_empty() || path.starts_with('/') || path.contains(['\\', '\0']) {
        return Err("the path is not a relative path");
    }
    if path.as_bytes().get(1) == Some(&b':') {
        return Err("the path is not a relative path");
    }
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err("the path has an invalid folder name");
        }
        if part.len() > 255 {
            return Err("the file name is too long");
        }
    }
    match path.rsplit('/').next().and_then(|n| n.rsplit_once('.')) {
        Some((_, ext)) if extensions.contains(&ext.to_lowercase()) => Ok(()),
        _ => Err("KOReader does not support this file type"),
    }
}

impl Device {
    pub(crate) fn open(stream: TcpStream, config: &ServerConfig) -> Result<Self> {
        let address: IpAddr = stream.peer_addr().map_err(net_error)?.ip();
        stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        stream.set_nodelay(true)?;
        let mut device = Self {
            reader: BufReader::new(stream),
            info: DeviceInfo {
                name: String::new(),
                model: String::new(),
                app_version: String::new(),
                uuid: None,
                address: address.to_string(),
                accepted_extensions: Vec::new(),
            },
            device_info: Map::new(),
            packet_size: 4096,
            broken: false,
        };
        device.handshake(config)?;
        device.reader.get_ref().set_read_timeout(Some(TIMEOUT))?;
        Ok(device)
    }

    fn handshake(&mut self, config: &ServerConfig) -> Result<()> {
        let challenge = if config.password.is_empty() {
            String::new()
        } else {
            random_id()?
        };
        let init = self.call(
            Opcode::GetInitializationInfo,
            &json!({
                "serverProtocolVersion": 1,
                "validExtensions": [],
                "passwordChallenge": challenge,
                "currentLibraryName": config.library_name,
                "currentLibraryUUID": config.library_uuid,
                "calibre_version": CALIBRE_VERSION,
                "canSupportUpdateBooks": true,
                "canSupportLpathChanges": true,
            }),
        )?;
        let needed = [
            "versionOK",
            "canStreamBooks",
            "canStreamMetadata",
            "canReceiveBookBinary",
            "canDeleteMultipleBooks",
            "canUseCachedMetadata",
            "canSendOkToSendbook",
        ];
        if let Some(missing) = needed.iter().find(|key| !capable(&init, key)) {
            return Err(Error::Protocol(format!("the app does not have {missing}")));
        }
        if !config.password.is_empty()
            && string(&init, "passwordHash") != Some(password_hash(&config.password, &challenge))
        {
            self.send(
                Opcode::DisplayMessage,
                &json!({"messageKind": MESSAGE_PASSWORD_ERROR}),
            )?;
            return Err(Error::WrongPassword);
        }
        self.info.model = string(&init, "deviceKind").unwrap_or_default();
        self.info.app_version = string(&init, "ccVersionNumber").unwrap_or_default();
        self.info.accepted_extensions = strings(&init, "acceptedExtensions")
            .into_iter()
            .map(|e| e.to_lowercase())
            .collect();
        if let Some(size) = init.get("maxBookContentPacketLen").and_then(Value::as_u64) {
            self.packet_size = usize::try_from(size).unwrap_or(4096).clamp(512, 1 << 16);
        }

        let info = self.call(Opcode::GetDeviceInformation, &json!({}))?;
        if let Some(Value::Object(map)) = info.get("device_info") {
            self.device_info = map.clone();
        }
        let stored = Value::Object(self.device_info.clone());
        self.info.uuid = string(&stored, "device_store_uuid");
        self.info.name = string(&stored, "device_name")
            .or_else(|| string(&init, "deviceName"))
            .unwrap_or_else(|| "KOReader".into());

        self.call(
            Opcode::SetLibraryInfo,
            &json!({
                "libraryName": config.library_name,
                "libraryUuid": config.library_uuid,
                "fieldMetadata": {},
                "otherInfo": {},
            }),
        )?;
        Ok(())
    }

    pub fn info(&self) -> &DeviceInfo {
        &self.info
    }

    pub fn ensure_uuid(&mut self) -> Result<()> {
        if self.info.uuid.is_some() {
            return Ok(());
        }
        let uuid = random_id()?;
        let mut info = self.device_info.clone();
        info.insert("device_store_uuid".into(), uuid.clone().into());
        info.entry("device_name")
            .or_insert_with(|| self.info.name.clone().into());
        self.call(Opcode::SetCalibreDeviceInfo, &Value::Object(info.clone()))?;
        self.device_info = info;
        self.info.uuid = Some(uuid);
        Ok(())
    }

    pub fn free_space(&mut self) -> Result<u64> {
        let ans = self.call(Opcode::FreeSpace, &json!({}))?;
        ans.get("free_space_on_device")
            .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)))
            .ok_or_else(|| self.unexpected("no free space in the answer"))
    }

    pub fn books(&mut self) -> Result<Vec<DeviceBook>> {
        let ans = self.call(
            Opcode::GetBookCount,
            &json!({
                "canStream": true,
                "canScan": true,
                "willUseCachedMetadata": true,
                "supportsSync": false,
                "canSupportBookFormatSync": true,
            }),
        )?;
        let count = ans
            .get("count")
            .and_then(Value::as_u64)
            .filter(|c| *c <= MAX_BOOKS)
            .ok_or_else(|| self.unexpected("bad number of books"))?;
        let mut keys = Vec::new();
        for _ in 0..count {
            let book = self.receive_ok()?;
            let key = book.get("priKey").cloned();
            keys.push(key.ok_or_else(|| self.unexpected("a book without a key"))?);
        }
        // KOReader needs the number of requests first, and does not answer it
        self.send(Opcode::Noop, &json!({ "count": count }))?;
        let mut books = Vec::with_capacity(keys.len());
        for key in keys {
            let book = self.call(Opcode::Noop, &json!({ "priKey": key }))?;
            let Some(path) = string(&book, "lpath") else {
                continue;
            };
            books.push(DeviceBook {
                uuid: string(&book, "uuid"),
                title: string(&book, "title").unwrap_or_else(|| path.clone()),
                authors: strings(&book, "authors"),
                size: book.get("size").and_then(Value::as_u64),
                path,
            });
        }
        Ok(books)
    }

    pub fn send_book(
        &mut self,
        book: &BookToSend,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<()> {
        let invalid = |reason: &str| Error::InvalidBook {
            path: book.path_on_device.clone(),
            reason: reason.into(),
        };
        check_path(&book.path_on_device, &self.info.accepted_extensions).map_err(invalid)?;
        let mut file = File::open(&book.file)?;
        let size = file.metadata()?.len();
        if size == 0 {
            return Err(invalid("the file is empty"));
        }
        let free = self.free_space()?;
        if free < size + SPARE_SPACE {
            return Err(Error::NoSpace { needed: size, free });
        }
        self.send(
            Opcode::SendBook,
            &json!({
                "lpath": book.path_on_device,
                "length": size,
                "metadata": {
                    "uuid": book.uuid,
                    "lpath": book.path_on_device,
                    "title": book.title,
                    "authors": book.authors,
                    "tags": book.tags,
                    "series": book.series,
                    "series_index": book.series_index,
                    "last_modified": book.last_modified,
                    "size": size,
                },
                "thisBook": 0,
                "totalBooks": 1,
                "willStreamBooks": true,
                "willStreamBinary": true,
                "wantsSendOkToSendbook": true,
                "canSupportLpathChanges": true,
            }),
        )?;
        let (op, answer) = self.receive()?;
        match op {
            Opcode::Ok => {}
            Opcode::Error => {
                return Err(Error::Refused {
                    path: book.path_on_device.clone(),
                    message: string(&answer, "message").unwrap_or_default(),
                })
            }
            other => return Err(self.unexpected(&format!("{other:?} when sending a book"))),
        }

        // The device now takes exactly this many bytes as the book, whatever happens
        self.broken = true;
        let mut buf = vec![0u8; self.packet_size];
        let mut sent = 0;
        while sent < size {
            let want = usize::try_from(size - sent).map_or(buf.len(), |left| left.min(buf.len()));
            let got = file.read(&mut buf[..want])?;
            if got == 0 {
                return Err(invalid("the file changed while it was being sent"));
            }
            self.reader
                .get_mut()
                .write_all(&buf[..got])
                .map_err(net_error)?;
            sent += got as u64;
            progress(sent, size);
        }
        self.broken = false;
        // KOReader does not confirm the book, but answers this only after it
        // has read all of it
        self.free_space()?;
        Ok(())
    }

    pub fn delete_books(&mut self, paths: &[String]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.call(Opcode::DeleteBook, &json!({ "lpaths": paths }))?;
        for _ in paths {
            self.receive_ok()?;
        }
        Ok(())
    }

    /// The reading state of a book, None if it was never opened
    pub fn reading_state(&mut self, book_path: &str) -> Result<Option<ReadingState>> {
        self.reading_states(&[book_path])?.remove(0)
    }

    pub fn reading_states(
        &mut self,
        book_paths: &[&str],
    ) -> Result<Vec<Result<Option<ReadingState>>>> {
        self.reader
            .get_ref()
            .set_read_timeout(Some(SIDECAR_TIMEOUT))?;
        let ans = self.sidecars(book_paths);
        self.broken |= ans.is_err();
        self.reader.get_ref().set_read_timeout(Some(TIMEOUT))?;
        ans
    }

    fn sidecars(&mut self, book_paths: &[&str]) -> Result<Vec<Result<Option<ReadingState>>>> {
        for path in book_paths {
            self.request_file(&sidecar_path(path))?;
        }
        book_paths
            .iter()
            .map(|_| {
                let contents = self.receive_file(MAX_SIDECAR)?;
                Ok(contents.map(|c| parse_sidecar(&c)).transpose())
            })
            .collect()
    }

    fn request_file(&mut self, path: &str) -> Result<()> {
        self.send(
            Opcode::GetBookFileSegment,
            &json!({
                "lpath": path,
                "position": 0,
                "thisBook": 0,
                "totalBooks": 1,
                "canStream": true,
                "canStreamBinary": true,
            }),
        )
    }

    fn receive_file(&mut self, max_size: u64) -> Result<Option<Vec<u8>>> {
        let (op, answer) = self.receive()?;
        if op == Opcode::Noop {
            return Ok(None);
        }
        let size = answer
            .get("fileLength")
            .and_then(Value::as_u64)
            .filter(|_| op == Opcode::Ok)
            .ok_or_else(|| self.unexpected("no file length"))?;
        if size > max_size {
            return Err(self.unexpected("the file is too large"));
        }
        self.broken = true;
        let mut contents = Vec::new();
        let got = (&mut self.reader)
            .take(size)
            .read_to_end(&mut contents)
            .map_err(net_error)?;
        if got as u64 != size {
            return Err(Error::Disconnected);
        }
        self.broken = false;
        Ok(Some(contents))
    }

    /// Must be called at least every 5 minutes, or KOReader disconnects
    pub fn keep_alive(&mut self) -> Result<()> {
        self.call(Opcode::Noop, &json!({})).map(|_| ())
    }

    pub fn eject(&mut self) -> Result<()> {
        self.call(Opcode::Noop, &json!({ "ejecting": true }))
            .map(|_| ())
    }

    fn unexpected(&mut self, what: &str) -> Error {
        self.broken = true;
        Error::Protocol(what.into())
    }

    fn send(&mut self, op: Opcode, arg: &Value) -> Result<()> {
        if self.broken {
            return Err(Error::Disconnected);
        }
        let ans = write_message(self.reader.get_mut(), op, arg);
        self.broken = ans.is_err();
        ans
    }

    fn receive(&mut self) -> Result<(Opcode, Value)> {
        let ans = read_message(&mut self.reader);
        self.broken = ans.is_err();
        ans
    }

    fn receive_ok(&mut self) -> Result<Value> {
        match self.receive()? {
            (Opcode::Ok, arg) => Ok(arg),
            (Opcode::Noop, _) => {
                self.broken = true;
                Err(Error::Disconnected)
            }
            (op, _) => Err(self.unexpected(&format!("{op:?} instead of OK"))),
        }
    }

    fn call(&mut self, op: Opcode, arg: &Value) -> Result<Value> {
        self.send(op, arg)?;
        self.receive_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_that_can_be_sent() {
        let exts = ["epub".to_string(), "pdf".to_string()];
        for ok in ["کشکول - سعدی.epub", "a/b.PDF", "x..y.epub"] {
            assert_eq!(check_path(ok, &exts), Ok(()), "{ok}");
        }
        for bad in [
            "",
            "/a.epub",
            "../a.epub",
            "a/../b.epub",
            "a\\b.epub",
            "C:a.epub",
            "a//b.epub",
            "a.exe",
            "epub",
            "a.epub/",
            "a\0.epub",
        ] {
            assert!(check_path(bad, &exts).is_err(), "{bad}");
        }
        assert!(check_path(&format!("{}.epub", "ک".repeat(130)), &exts).is_err());
    }

    #[test]
    fn password_hash_is_the_same_as_in_koreader() {
        assert_eq!(
            password_hash("a", "bc"),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }
}
