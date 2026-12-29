//! The wireless device connection, this side being the device: KOReader's
//! `wireless.lua`.

use crate::proto::{self, network, op};
use crate::{path, CalibreList, Error, ListedBook, Result};
use serde_json::{json, Map, Value};
use sha1::{Digest, Sha1};
use std::fs::{self, File};
use std::io::{BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Where calibre listens for those looking for it
const BROADCAST_PORTS: [u16; 5] = [54982, 48123, 39001, 44044, 59678];
/// The port calibre's own companion app asks from
/// Where calibre's answer to the search arrives
pub const DISCOVERY_PORT: u16 = 8134;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// As KOReader: calibre is gone if it is silent this long
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
const WRITE_TIMEOUT: Duration = Duration::from_secs(90);
const PACKET: usize = 4096;
/// Room to leave free, for the book list and reading data
const SPARE_SPACE: u64 = 4 << 20;
/// The largest file FAT can hold
const MAX_BOOK: u64 = u32::MAX as u64;
const MAX_COVER: usize = 1 << 20;
/// A cover with a longer side than this is not taken.
const MAX_COVER_SIDE: u32 = 4096;
/// How a JPEG file starts.
const JPEG_START: [u8; 2] = [0xFF, 0xD8];
/// How often a search for calibre looks whether it was cancelled.
const SEARCH_POLL: Duration = Duration::from_millis(100);
/// Calibre's answer to the search is shorter than this.
const REPLY_BYTES: usize = 512;
/// Where a book is put while it arrives; there is one at a time
const PART_FILE: &str = ".kashkol-transfer.part";

#[derive(Clone)]
pub struct Config {
    /// The books folder
    pub folder: PathBuf,
    /// The password set in calibre's wireless device settings
    pub password: Option<String>,
    /// What calibre shows, such as `Kindle Paperwhite 4`
    pub device_model: String,
    pub app_version: String,
    /// The height of the covers wanted, in pixels
    pub cover_height: u32,
    /// See [`crate::EXTENSIONS`]
    pub extensions: Vec<String>,
    /// Asked before calibre's request to delete books is carried out, with
    /// the listed books it names; all of them go or all stay. `None` keeps
    /// them. It runs on the connection's thread and may wait for the user;
    /// calibre waits too. It must return once [`Cancel::cancel`] is called.
    ///
    /// The password does not prove calibre to the Kindle, so anything on the
    /// network can send the request.
    pub may_delete: Option<MayDelete>,
}

/// See [`Config::may_delete`]
pub type MayDelete = Arc<dyn Fn(&[ListedBook]) -> bool + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Server {
    /// Looked for on the local network
    Discover,
    At {
        host: String,
        port: u16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Calibre ejected the device
    Ejected,
    /// [`Cancel::cancel`]: the user disconnected, sleep or exit
    Cancelled,
}

/// What the app may show. Paths are relative to the books folder.
#[derive(Debug, Clone, PartialEq)]
pub enum Event<'a> {
    Searching,
    Connecting(SocketAddr),
    Connected,
    Receiving {
        lpath: &'a str,
        title: &'a str,
        /// From 1
        book: u64,
        books: u64,
        done: u64,
        size: u64,
    },
    Received {
        lpath: &'a str,
        title: &'a str,
    },
    /// Calibre was told why
    Refused {
        title: &'a str,
        reason: &'static str,
    },
    Deleted {
        lpath: &'a str,
        title: &'a str,
    },
    Sending {
        lpath: &'a str,
        done: u64,
        size: u64,
    },
    /// The book list has new details
    MetadataUpdated {
        lpath: &'a str,
    },
    /// A JPEG from calibre
    Cover {
        lpath: &'a str,
        width: u32,
        height: u32,
        jpeg: &'a [u8],
    },
}

/// Ends a connection from another thread; take a new one for each
#[derive(Clone, Default)]
pub struct Cancel(Arc<Shared>);

#[derive(Default)]
struct Shared {
    cancelled: AtomicBool,
    socket: Mutex<Option<TcpStream>>,
}

impl Cancel {
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
        let socket = self.0.socket.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(socket) = socket.as_ref() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }

    fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::SeqCst)
    }

    fn watch(&self, stream: Option<&TcpStream>) -> Result<()> {
        let mut socket = self.0.socket.lock().unwrap_or_else(PoisonError::into_inner);
        // Without its own handle a silent connection could not be cancelled
        *socket = stream.map(TcpStream::try_clone).transpose()?;
        if self.is_cancelled() {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

/// `calibre wireless device client (on NAME);8080,9090`, the last number the
/// port to connect to
fn reply_port(reply: &[u8]) -> Option<u16> {
    let reply = std::str::from_utf8(reply).ok()?;
    let rest = reply.strip_prefix("calibre wireless device client (on ")?;
    let (_, ports) = rest.rsplit_once(");")?;
    ports
        .split_once(',')?
        .1
        .trim()
        .parse()
        .ok()
        .filter(|p| *p > 0)
}

/// Asks the local network for calibre
pub fn find(cancel: &Cancel) -> Result<SocketAddr> {
    let targets = BROADCAST_PORTS.map(|port| SocketAddr::from((Ipv4Addr::BROADCAST, port)));
    find_at(&targets, cancel)
}

pub(crate) fn find_at(targets: &[SocketAddr], cancel: &Cancel) -> Result<SocketAddr> {
    let socket = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT))
        .or_else(|_| UdpSocket::bind(("0.0.0.0", 0)))?;
    socket.set_broadcast(true)?;
    socket.set_read_timeout(Some(SEARCH_POLL))?;
    for target in targets {
        // Fails without a network
        if socket.send_to(b"hello", target).is_err() {
            continue;
        }
        let until = Instant::now() + Duration::from_secs(1);
        let mut buffer = [0; REPLY_BYTES];
        while Instant::now() < until {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if let Ok((length, from)) = socket.recv_from(&mut buffer) {
                if let Some(port) = reply_port(&buffer[..length]) {
                    return Ok(SocketAddr::new(from.ip(), port));
                }
            }
        }
    }
    Err(Error::NotFound)
}

fn open(address: &[SocketAddr]) -> Result<TcpStream> {
    address
        .iter()
        .find_map(|a| TcpStream::connect_timeout(a, CONNECT_TIMEOUT).ok())
        .ok_or(Error::Unreachable)
}

/// Connects and serves calibre until one side ends it. Run this on its own
/// thread, only when the user asks. All is closed when it returns.
pub fn connect(
    config: &Config,
    server: &Server,
    cancel: &Cancel,
    events: &mut dyn FnMut(Event),
) -> Result<End> {
    let result = run(config, server, cancel, events);
    let _ = cancel.watch(None);
    let _ = fs::remove_file(config.folder.join(PART_FILE));
    // Whatever the failure of a cancelled connection looks like
    if cancel.is_cancelled() {
        return Ok(End::Cancelled);
    }
    result
}

fn run(
    config: &Config,
    server: &Server,
    cancel: &Cancel,
    events: &mut dyn FnMut(Event),
) -> Result<End> {
    cancel.watch(None)?;
    fs::create_dir_all(&config.folder)?;
    let addresses = match server {
        Server::Discover => {
            events(Event::Searching);
            vec![find(cancel)?]
        }
        Server::At { host, port } => (host.as_str(), *port)
            .to_socket_addrs()
            .map_err(|_| Error::Unreachable)?
            .collect(),
    };
    if let Some(first) = addresses.first() {
        events(Event::Connecting(*first));
    }
    cancel.watch(None)?;
    let stream = open(&addresses)?;
    cancel.watch(Some(&stream))?;
    stream.set_read_timeout(Some(IDLE_TIMEOUT))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;

    // Left by a transfer that power loss cut off
    let _ = fs::remove_file(config.folder.join(PART_FILE));
    let mut books = CalibreList::open(&config.folder)?;
    books.prune();
    books.save()?;

    let mut session = Session {
        stream: BufReader::new(stream),
        config,
        books,
        events,
        greeted: false,
        connected: false,
    };
    let result = session.serve();
    // Also after a lost connection: what was received stays listed
    let saved = session.books.save();
    let end = result?;
    saved?;
    Ok(end)
}

struct Session<'a> {
    stream: BufReader<TcpStream>,
    config: &'a Config,
    books: CalibreList,
    events: &'a mut dyn FnMut(Event),
    greeted: bool,
    connected: bool,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn number(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn title<'a>(metadata: &'a Value, lpath: &'a str) -> &'a str {
    metadata
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or(lpath)
}

impl Session<'_> {
    fn send(&mut self, opcode: u64, argument: &Value) -> Result<()> {
        proto::write(self.stream.get_mut(), opcode, argument)
    }

    fn ok(&mut self, argument: Value) -> Result<()> {
        self.send(op::OK, &argument)
    }

    fn serve(&mut self) -> Result<End> {
        loop {
            let (opcode, argument) = proto::read(&mut self.stream)?;
            // Nothing is done before the greeting. The password proves the
            // device to calibre, never calibre to the device.
            if !self.greeted && !matches!(opcode, op::GET_INITIALIZATION_INFO | op::NOOP) {
                return Err(Error::Protocol);
            }
            match opcode {
                op::GET_INITIALIZATION_INFO => self.greet(&argument)?,
                op::GET_DEVICE_INFORMATION => self.device_information()?,
                op::SET_CALIBRE_DEVICE_INFO => {
                    let Value::Object(info) = argument else {
                        return Err(Error::Protocol);
                    };
                    self.books.set_drive_info(info)?;
                    self.ok(json!({}))?;
                }
                op::SET_CALIBRE_DEVICE_NAME | op::SET_LIBRARY_INFO => self.ok(json!({}))?,
                op::TOTAL_SPACE => {
                    let total = self.space()?.1;
                    self.ok(json!({ "total_space_on_device": total }))?;
                }
                op::FREE_SPACE => {
                    let free = self.space()?.0;
                    self.ok(json!({ "free_space_on_device": free }))?;
                }
                op::GET_BOOK_COUNT => self.list()?,
                op::SEND_BOOK => self.receive(&argument)?,
                op::SEND_BOOK_METADATA => self.update(&argument)?,
                op::DELETE_BOOK => self.delete(&argument)?,
                op::GET_BOOK_FILE_SEGMENT => self.send_back(&argument)?,
                op::DISPLAY_MESSAGE => {
                    if number(&argument, "messageKind") == 1 {
                        return Err(Error::WrongPassword);
                    }
                }
                op::NOOP => {
                    if argument.get("ejecting").and_then(Value::as_bool) == Some(true) {
                        self.ok(json!({}))?;
                        return Ok(End::Ejected);
                    }
                    if let Some(key) = argument.get("priKey").and_then(Value::as_u64) {
                        // Keys are the places in the list, from 1
                        let record = usize::try_from(key)
                            .ok()
                            .and_then(|k| self.books.record(k.checked_sub(1)?));
                        self.ok(record.unwrap_or_else(|| json!({})))?;
                    } else if argument.get("count").is_none() {
                        // A count only announces those requests
                        self.ok(json!({}))?;
                    }
                }
                // As KOReader, others such as the booklists are not answered
                _ => {}
            }
        }
    }

    fn greet(&mut self, argument: &Value) -> Result<()> {
        self.greeted = true;
        let challenge = argument
            .get("passwordChallenge")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let hash = match &self.config.password {
            Some(password) if !challenge.is_empty() => {
                hex(&Sha1::digest(format!("{password}{challenge}")))
            }
            _ => String::new(),
        };
        let extensions = &self.config.extensions;
        // Calibre's limit on path lengths, the number KOReader gives
        const PATH_LENGTH_LIMIT: u64 = 37;
        let lengths: Map<String, Value> = extensions
            .iter()
            .map(|e| (e.clone(), PATH_LENGTH_LIMIT.into()))
            .collect();
        self.ok(json!({
            "appName": "Kashkol",
            "acceptedExtensions": extensions,
            "cacheUsesLpaths": true,
            "canAcceptLibraryInfo": true,
            "canDeleteMultipleBooks": true,
            "canReceiveBookBinary": true,
            "canSendOkToSendbook": true,
            "canStreamBooks": true,
            "canStreamMetadata": true,
            "canUseCachedMetadata": true,
            "ccVersionNumber": self.config.app_version,
            "coverHeight": self.config.cover_height,
            "deviceKind": self.config.device_model,
            "deviceName": format!("Kashkol ({})", self.config.device_model),
            "extensionPathLengths": lengths,
            "passwordHash": hash,
            "maxBookContentPacketLen": PACKET,
            "useUuidFileNames": false,
            "versionOK": true,
        }))
    }

    fn device_information(&mut self) -> Result<()> {
        let drive = self.books.drive_info()?;
        self.ok(json!({
            "device_info": {
                "device_store_uuid": drive.get("device_store_uuid"),
                "device_name": format!("Kashkol ({})", self.config.device_model),
            },
            "version": self.config.app_version,
            "device_version": self.config.app_version,
        }))?;
        // Calibre asks this only if the password was right
        if !self.connected {
            self.connected = true;
            (self.events)(Event::Connected);
        }
        Ok(())
    }

    /// Free and total bytes
    fn space(&self) -> Result<(u64, u64)> {
        let stat = rustix::fs::statvfs(&self.config.folder).map_err(std::io::Error::from)?;
        Ok((
            stat.f_bavail.saturating_mul(stat.f_frsize),
            stat.f_blocks.saturating_mul(stat.f_frsize),
        ))
    }

    fn list(&mut self) -> Result<()> {
        let count = self.books.len();
        self.ok(json!({ "willStream": true, "willScan": true, "count": count }))?;
        for index in self.books.places() {
            let record = self.books.record(index).unwrap_or_default();
            self.ok(json!({
                "priKey": index + 1,
                "uuid": record.get("uuid"),
                "lpath": record.get("lpath"),
                "last_modified": record.get("last_modified"),
            }))?;
        }
        Ok(())
    }

    /// The path to save a book under, or why not
    fn place(
        &self,
        lpath: &str,
        size: u64,
        metadata: &Value,
    ) -> Result<std::result::Result<String, &'static str>> {
        let Some(mut safe) = path::safe(lpath, &self.config.extensions) else {
            return Ok(Err("the file name or type cannot be used"));
        };
        if size > MAX_BOOK {
            return Ok(Err("the file is too large"));
        }
        if size.saturating_add(SPARE_SPACE) > self.space()?.0 {
            return Ok(Err("there is not enough free space on the device"));
        }
        let uuid = metadata.get("uuid").and_then(Value::as_str);
        if let Some(old) = self.books.same_file(&safe) {
            if old.uuid.as_deref() == uuid || safe == lpath {
                safe = old.lpath;
            }
        }
        // Never over a file that is not in the list, and a changed name never
        // over another book
        let original = safe.clone();
        /// The numbered names tried stop before this one.
        const COPIES_END: u32 = 100;
        for copy in 2..COPIES_END {
            let listed = self.books.same_file(&safe);
            let ours = listed
                .as_ref()
                .is_some_and(|b| uuid.is_some() && b.uuid.as_deref() == uuid);
            let free = match path::inside(&self.config.folder, &safe) {
                Some(file) if file.is_dir() => false,
                Some(file) => !file.exists() || ours || (listed.is_some() && safe == lpath),
                None => return Ok(Err("the file cannot be written there")),
            };
            if free {
                return Ok(Ok(safe));
            }
            safe = path::numbered(&original, copy);
        }
        Ok(Err("there are too many files of this name"))
    }

    fn receive(&mut self, argument: &Value) -> Result<()> {
        let empty = Value::Null;
        let metadata = argument.get("metadata").unwrap_or(&empty);
        let wanted = argument
            .get("lpath")
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?;
        let size = argument
            .get("length")
            .and_then(Value::as_u64)
            .ok_or(Error::Protocol)?;
        let (book, books) = (
            number(argument, "thisBook") + 1,
            number(argument, "totalBooks"),
        );
        let waits = argument
            .get("wantsSendOkToSendbook")
            .and_then(Value::as_bool)
            == Some(true);
        let name = title(metadata, wanted);

        let lpath = match self.place(wanted, size, metadata)? {
            Ok(lpath) => lpath,
            Err(reason) => {
                (self.events)(Event::Refused {
                    title: name,
                    reason,
                });
                if !waits {
                    // It comes anyway
                    let got =
                        std::io::copy(&mut (&mut self.stream).take(size), &mut std::io::sink())
                            .map_err(network)?;
                    return if got == size {
                        Ok(())
                    } else {
                        Err(Error::Disconnected)
                    };
                }
                return self.send(op::ERROR, &json!({ "message": reason }));
            }
        };
        let target = path::inside(&self.config.folder, &lpath).ok_or(Error::Protocol)?;
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder)?;
        }
        let part = self.config.folder.join(PART_FILE);
        let mut file = File::create(&part)?;
        if waits {
            let answer = if lpath == wanted {
                json!({})
            } else {
                json!({ "lpath": lpath })
            };
            self.ok(answer)?;
        }

        let mut buffer = [0; PACKET];
        let mut done = 0;
        while done < size {
            let want = usize::try_from(size - done).map_or(PACKET, |left| left.min(PACKET));
            let got = match self.stream.read(&mut buffer[..want]) {
                Ok(0) => return Err(Error::Disconnected),
                Ok(got) => got,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(network(e)),
            };
            file.write_all(&buffer[..got])?;
            done += got as u64;
            (self.events)(Event::Receiving {
                lpath: &lpath,
                title: name,
                book,
                books,
                done,
                size,
            });
        }
        file.sync_all()?;
        if file.metadata()?.len() != size {
            return Err(Error::Disconnected);
        }
        drop(file);
        fs::rename(&part, &target)?;
        // Some filesystems cannot; the file itself is synced already
        let _ = replace_file::sync_folder(&target);

        let mut record = metadata.clone();
        if let Value::Object(record) = &mut record {
            record.insert("size".to_owned(), size.into());
        }
        self.books.put(&lpath, &record);
        self.books.save()?;
        (self.events)(Event::Received {
            lpath: &lpath,
            title: name,
        });
        self.cover(&lpath, metadata);
        Ok(())
    }

    /// `thumbnail` is `[width, height, base64]`
    fn cover(&mut self, lpath: &str, metadata: &Value) {
        let Some([width, height, data]) = metadata
            .get("thumbnail")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
        else {
            return;
        };
        let size = |v: &Value| {
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n <= MAX_COVER_SIDE)
        };
        let jpeg = data
            .as_str()
            .filter(|d| d.len() <= MAX_COVER)
            .and_then(proto::base64)
            .filter(|d| d.starts_with(&JPEG_START));
        if let (Some(width), Some(height), Some(jpeg)) = (size(width), size(height), jpeg) {
            (self.events)(Event::Cover {
                lpath,
                width,
                height,
                jpeg: &jpeg,
            });
        }
    }

    fn update(&mut self, argument: &Value) -> Result<()> {
        let data = argument.get("data").ok_or(Error::Protocol)?;
        // Only for books that are here
        if let Some(lpath) = data.get("lpath").and_then(Value::as_str) {
            if self.books.get(lpath).is_some() {
                self.books.put(lpath, data);
                (self.events)(Event::MetadataUpdated { lpath });
                self.cover(lpath, data);
            }
        }
        if number(argument, "index") + 1 >= number(argument, "count") {
            self.books.save()?;
        }
        Ok(())
    }

    fn delete(&mut self, argument: &Value) -> Result<()> {
        let paths = argument
            .get("lpaths")
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        let named: Vec<ListedBook> = paths
            .iter()
            .filter_map(|lpath| self.books.get(lpath.as_str()?))
            .collect();
        let allowed = !named.is_empty()
            && self
                .config
                .may_delete
                .as_ref()
                .is_some_and(|ask| ask(&named));
        // Calibre takes one answer for each path and drops them all from its
        // own list; a book that stays is found again at the next connection
        self.ok(json!({}))?;
        for lpath in paths {
            let lpath = lpath.as_str().unwrap_or_default();
            let mut uuid = None;
            // Only a book in the list, and only its own file: the reading data
            // beside it stays
            if let Some(book) = self.books.get(lpath).filter(|_| allowed) {
                let gone = path::inside(&self.config.folder, lpath).is_some_and(|file| {
                    match fs::remove_file(file) {
                        Ok(()) => true,
                        Err(e) => e.kind() == ErrorKind::NotFound,
                    }
                });
                if gone {
                    self.books.remove(lpath);
                    uuid = book.uuid;
                    (self.events)(Event::Deleted {
                        lpath,
                        title: &book.title,
                    });
                }
            }
            self.ok(json!({ "uuid": uuid.as_deref().unwrap_or("none") }))?;
        }
        self.books.save()
    }

    /// A listed book, or the reading data of one, which syncs progress
    fn readable(&self, lpath: &str) -> Option<PathBuf> {
        let is_sidecar = || {
            self.books.lpaths().any(|book| {
                book.rsplit_once('.').is_some_and(|(stem, extension)| {
                    lpath == format!("{stem}.sdr/metadata.{extension}.lua")
                })
            })
        };
        (self.books.get(lpath).is_some() || is_sidecar())
            .then(|| path::inside(&self.config.folder, lpath))
            .flatten()
    }

    fn send_back(&mut self, argument: &Value) -> Result<()> {
        let lpath = argument
            .get("lpath")
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?;
        let file = self
            .readable(lpath)
            .and_then(|path| File::open(path).ok())
            .and_then(|file| {
                Some((
                    file.metadata().ok().filter(fs::Metadata::is_file)?.len(),
                    file,
                ))
            });
        let Some((size, mut file)) = file else {
            return self.send(op::NOOP, &json!({}));
        };
        self.ok(json!({ "fileLength": size }))?;
        let mut buffer = [0; PACKET];
        let mut done = 0;
        while done < size {
            let want = usize::try_from(size - done).map_or(PACKET, |left| left.min(PACKET));
            // A file that shrinks leaves nothing to send but the end
            file.read_exact(&mut buffer[..want])?;
            self.stream
                .get_mut()
                .write_all(&buffer[..want])
                .map_err(network)?;
            done += want as u64;
            (self.events)(Event::Sending { lpath, done, size });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
