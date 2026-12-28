//! Runs the connection to KOReader on its own thread, and tells the app about
//! every change in one plain [`DeviceState`].

use crate::backup::{self, Backup};
use crate::earlier::{copies_sent, replace_earlier};
use crate::identify::{identify, Hashes};
use crate::sync::{sync_reading, SyncReport};
use crate::{Error, Result};
use kashkol_koreader::{
    partial_md5_of, BookToSend, DeviceBook, DeviceInfo, Link, Server, ServerConfig, SshConfig,
    SshDevice, SshStopper, Stopper,
};
use kashkol_library::{Book, BookFile, Library, SentCopy};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// KOReader disconnects after 5 minutes without a message. It is also how we
/// notice that it went away.
const KEEP_ALIVE: Duration = Duration::from_secs(20);
/// Between two tries to reach an e-reader over SSH
const TRY_AGAIN: Duration = Duration::from_secs(15);
/// How long books that are being sent wait for an e-reader that fell asleep
const PATIENCE: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceSettings {
    pub port: Option<u16>,
    pub password: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevicePhase {
    #[default]
    Off,
    Waiting,
    Connected,
    Busy,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OnDevice {
    pub path: String,
    pub title: String,
    pub authors: Vec<String>,
    pub size: Option<u64>,
    pub book_id: Option<i64>,
    pub cover: Option<PathBuf>,
}

/// Books on their way to the device
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Sending {
    /// The book that is going now
    pub title: String,
    pub cover: Option<PathBuf>,
    pub total: u32,
    /// Books the device has read to the end
    pub sent: u32,
    pub failed: u32,
    /// How much of the book that is going has left, 0 to 1
    pub part: f64,
    pub finished: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DeviceState {
    pub phase: DevicePhase,
    pub port: Option<u16>,
    pub over_ssh: bool,
    pub other_program: bool,
    pub device: Option<DeviceInfo>,
    pub free_space: Option<u64>,
    pub books: Vec<OnDevice>,
    pub activity: String,
    /// 0 to 1
    pub progress: Option<f64>,
    pub sending: Option<Sending>,
    pub last_sync: Option<SyncReport>,
    pub last_backup: Option<Backup>,
    pub error: Option<String>,
}

pub trait DeviceListener: Send + Sync {
    fn device_changed(&self, state: DeviceState);
    fn library_changed(&self);
}

enum Command {
    Send(Vec<i64>),
    Delete(Vec<String>),
    Sync,
    BackUp,
    Eject,
    Stop,
}

struct Shared {
    state: Mutex<DeviceState>,
    listener: Arc<dyn DeviceListener>,
    stopping: AtomicBool,
}

impl Shared {
    fn state(&self) -> DeviceState {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn change(&self, change: impl FnOnce(&mut DeviceState)) {
        let state = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            change(&mut state);
            state.clone()
        };
        self.listener.device_changed(state);
    }

    fn busy(&self, activity: String, progress: Option<f64>) {
        self.change(|s| {
            s.phase = DevicePhase::Busy;
            s.activity = activity;
            s.progress = progress;
        });
    }
}

/// Where devices come from
enum Source {
    /// They connect to us
    Wireless(Server),
    /// We connect to one
    Ssh(SshConfig, SshStopper),
}

enum SourceStopper {
    Wireless(Stopper),
    Ssh(SshStopper),
}

pub struct DeviceService {
    shared: Arc<Shared>,
    commands: Sender<Command>,
    stopper: SourceStopper,
    thread: Option<JoinHandle<()>>,
}

impl DeviceService {
    pub fn start(
        library: Library,
        settings: DeviceSettings,
        listener: Arc<dyn DeviceListener>,
    ) -> Result<Self> {
        let name = library
            .folder()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Kashkol".into());
        let server = Server::start(ServerConfig {
            port: settings.port,
            password: settings.password,
            library_name: name,
            library_uuid: library.uuid()?,
            discoverable: true,
        })?;
        let state = DeviceState {
            phase: DevicePhase::Waiting,
            port: Some(server.port()),
            other_program: !server.is_first_to_be_found(),
            ..DeviceState::default()
        };
        let stopper = SourceStopper::Wireless(server.stopper());
        let source = Source::Wireless(server);
        Ok(Self::run(library, source, stopper, None, state, listener))
    }

    /// Connects over SSH, and again whenever the connection is lost. What
    /// KOReader keeps is copied to the folder `backups` once a day.
    pub fn start_ssh(
        library: Library,
        config: SshConfig,
        backups: PathBuf,
        listener: Arc<dyn DeviceListener>,
    ) -> Self {
        let state = DeviceState {
            phase: DevicePhase::Waiting,
            over_ssh: true,
            ..DeviceState::default()
        };
        let stopper = SshStopper::default();
        let source = Source::Ssh(config, stopper.clone());
        Self::run(
            library,
            source,
            SourceStopper::Ssh(stopper),
            Some(backups),
            state,
            listener,
        )
    }

    fn run(
        library: Library,
        source: Source,
        stopper: SourceStopper,
        backups: Option<PathBuf>,
        state: DeviceState,
        listener: Arc<dyn DeviceListener>,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            listener,
            stopping: AtomicBool::new(false),
        });
        shared.change(|s| *s = state);
        let (commands, receiver) = channel();
        let worker = Worker {
            library,
            backups,
            shared: shared.clone(),
            commands: receiver,
            hashes: Mutex::default(),
        };
        let thread = std::thread::spawn(move || worker.run(&source));
        Self {
            shared,
            commands,
            stopper,
            thread: Some(thread),
        }
    }

    pub fn state(&self) -> DeviceState {
        self.shared.state()
    }

    fn command(&self, command: Command) -> Result<()> {
        if self.state().device.is_none() {
            return Err(Error::NotConnected);
        }
        self.commands.send(command).map_err(|_| Error::NotConnected)
    }

    pub fn send_books(&self, book_ids: Vec<i64>) -> Result<()> {
        self.command(Command::Send(book_ids))
    }

    pub fn delete_books(&self, paths: Vec<String>) -> Result<()> {
        self.command(Command::Delete(paths))
    }

    pub fn sync_reading(&self) -> Result<()> {
        self.command(Command::Sync)
    }

    pub fn back_up(&self) -> Result<()> {
        self.command(Command::BackUp)
    }

    pub fn eject(&self) -> Result<()> {
        self.command(Command::Eject)
    }
}

impl Drop for DeviceService {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        match &self.stopper {
            SourceStopper::Wireless(stopper) => stopper.stop(),
            SourceStopper::Ssh(stopper) => stopper.stop(),
        }
        let _ = self.commands.send(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.shared.change(|s| *s = DeviceState::default());
    }
}

struct Worker {
    library: Library,
    backups: Option<PathBuf>,
    shared: Arc<Shared>,
    commands: Receiver<Command>,
    hashes: Mutex<Hashes>,
}

impl Worker {
    fn stopping(&self) -> bool {
        self.shared.stopping.load(Ordering::SeqCst)
    }

    fn run(&self, source: &Source) {
        while !self.stopping() {
            let ended = match self.next(source) {
                Ok(mut device) => self.session(device.as_mut()),
                Err(kashkol_koreader::Error::Stopped) => return,
                Err(e) => Err(e.into()),
            };
            if self.stopping() {
                return;
            }
            while self.commands.try_recv().is_ok() {}
            let mut pause = match (&ended, source) {
                (Ok(()), Source::Ssh(..)) => {
                    return self.shared.change(|s| *s = DeviceState::default())
                }
                (Err(_), Source::Wireless(_)) => Some(Duration::from_millis(500)),
                (Err(Error::Device(kashkol_koreader::Error::Disconnected)), Source::Ssh(..)) => {
                    Some(Duration::from_secs(1))
                }
                (Err(_), Source::Ssh(..)) => Some(TRY_AGAIN),
                (Ok(()), Source::Wireless(_)) => None,
            };
            if let Err(Error::Device(e)) = &ended {
                if e.is_lasting() {
                    pause = Some(Duration::MAX);
                }
            }
            self.shared.change(|s| {
                s.phase = DevicePhase::Waiting;
                s.device = None;
                s.free_space = None;
                s.books.clear();
                s.activity.clear();
                s.progress = None;
                s.sending = None;
                s.error = match ended {
                    Ok(()) | Err(Error::Device(kashkol_koreader::Error::Disconnected)) => None,
                    Err(e) => Some(e.to_string()),
                };
            });
            // Only a stop comes while there is no device
            match pause {
                Some(Duration::MAX) => {
                    let _ = self.commands.recv();
                }
                Some(pause) => {
                    let _ = self.commands.recv_timeout(pause);
                }
                None => {}
            }
        }
    }

    fn next(&self, source: &Source) -> kashkol_koreader::Result<Box<dyn Link>> {
        match source {
            Source::Wireless(server) => {
                let mut device = server.accept()?;
                device.ensure_uuid()?;
                Ok(Box::new(device))
            }
            Source::Ssh(config, stopper) => Ok(Box::new(SshDevice::connect(
                config.clone(),
                stopper.clone(),
            )?)),
        }
    }

    fn session(&self, device: &mut dyn Link) -> Result<()> {
        use kashkol_koreader::Error as E;
        self.shared.change(|s| {
            s.phase = DevicePhase::Busy;
            s.device = Some(device.info().clone());
            s.activity = "Reading the list of books".into();
            s.error = None;
        });
        let mut books = self.refresh(device)?;
        self.sync(device, &books)?;
        if let Some(backups) = &self.backups {
            let latest = backup::latest(backups, &device.info().name);
            let is_due = backup::is_due(latest.as_ref());
            self.shared.change(|s| s.last_backup = latest);
            if is_due {
                self.back_up(device)?;
            }
        }
        loop {
            self.shared.change(|s| {
                s.phase = DevicePhase::Connected;
                s.activity.clear();
                s.progress = None;
                s.sending = None;
            });
            let command = match self.commands.recv_timeout(KEEP_ALIVE) {
                Ok(command) => command,
                Err(RecvTimeoutError::Timeout) => {
                    device.keep_alive()?;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => Command::Stop,
            };
            self.shared.change(|s| s.error = None);
            let mut ans = self.obey(device, &mut books, &command);
            let is_lost = matches!(ans, Err(Error::Device(E::Disconnected)));
            if is_lost && device.can_return() && !matches!(command, Command::Send(_)) {
                ans = match device.reconnect() {
                    Ok(()) => self.obey(device, &mut books, &command),
                    Err(e) => Err(e.into()),
                };
            }
            match ans {
                Ok(true) => {}
                Ok(false) => return Ok(()),
                // Only what was asked did not work, not the connection
                Err(Error::Device(
                    e @ (E::Protocol(_) | E::InvalidBook { .. } | E::Refused { .. }),
                )) if device.can_return() => {
                    self.shared.change(|s| s.error = Some(e.to_string()));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// False if that was the end
    fn obey(
        &self,
        device: &mut dyn Link,
        books: &mut Vec<DeviceBook>,
        command: &Command,
    ) -> Result<bool> {
        match command {
            Command::Send(ids) => {
                self.send(device, books, ids)?;
                *books = self.refresh(device)?;
            }
            Command::Delete(paths) => {
                self.shared.busy("Removing books".into(), None);
                device.delete_books(paths)?;
                *books = self.refresh(device)?;
            }
            Command::Sync => self.sync(device, books)?,
            Command::BackUp => self.back_up(device)?,
            Command::Eject | Command::Stop => {
                device.eject()?;
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn refresh(&self, device: &mut dyn Link) -> Result<Vec<DeviceBook>> {
        self.shared.busy("Reading the list of books".into(), None);
        let books = device.books()?;
        let free = device.free_space()?;
        let found = identify(&self.library, device, &books, &mut self.hashes())?;
        let mut list = Vec::with_capacity(books.len());
        for (book, known) in books.iter().zip(found) {
            list.push(OnDevice {
                path: book.path.clone(),
                title: book.title.clone(),
                authors: book.authors.clone(),
                size: book.size,
                book_id: known.as_ref().map(|b| b.id),
                cover: known.and_then(|b| b.cover),
            });
        }
        self.shared.change(|s| {
            s.books = list;
            s.free_space = Some(free);
        });
        Ok(books)
    }

    fn sync(&self, device: &mut dyn Link, books: &[DeviceBook]) -> Result<()> {
        let mut progress = |done: usize, total: usize| {
            self.shared.busy(
                format!("Reading progress and highlights, {done} of {total} books"),
                Some(done as f64 / total.max(1) as f64),
            );
        };
        let hashes = &mut self.hashes();
        let report = sync_reading(&self.library, device, books, hashes, &mut progress)?;
        let changed = !report.updated.is_empty();
        self.shared.change(|s| s.last_sync = Some(report));
        if changed {
            self.shared.listener.library_changed();
        }
        Ok(())
    }

    /// An error only when the connection is lost
    fn back_up(&self, device: &mut dyn Link) -> Result<()> {
        use kashkol_koreader::Error as E;
        let Some(backups) = &self.backups else {
            return Ok(());
        };
        self.shared.busy("Backing up KOReader".into(), None);
        let ans = backup::back_up(device, backups, &mut |done, total| {
            self.shared.busy(
                "Backing up KOReader".into(),
                Some(done as f64 / total.max(1) as f64),
            );
        });
        match ans {
            Ok(backup) => self.shared.change(|s| s.last_backup = Some(backup)),
            Err(Error::Device(e @ (E::Disconnected | E::Stopped))) => return Err(e.into()),
            Err(e) => self
                .shared
                .change(|s| s.error = Some(format!("KOReader was not backed up: {e}"))),
        }
        Ok(())
    }

    fn send(&self, device: &mut dyn Link, on_device: &[DeviceBook], ids: &[i64]) -> Result<()> {
        let mut failed = Vec::new();
        let mut sending = Sending {
            total: ids.len() as u32,
            ..Sending::default()
        };
        self.shared.change(|s| s.sending = Some(sending.clone()));
        let mut ended = Ok(());
        for (i, id) in ids.iter().enumerate() {
            if self.stopping() {
                break;
            }
            let prepared = self
                .library
                .book(*id)
                .map_err(Error::from)
                .and_then(|book| {
                    prepare(&book, on_device, &device.info().accepted_extensions)
                        .map(|to_send| (book, to_send))
                });
            let (book, mut to_send) = match prepared {
                Ok(ans) => ans,
                Err(e) => {
                    failed.push(e.to_string());
                    sending.failed += 1;
                    continue;
                }
            };
            let activity = format!("Sending “{}”", book.title);
            sending.title = book.title.clone();
            sending.cover = book.cover.clone();
            sending.part = 0.0;
            self.shared.change(|s| s.sending = Some(sending.clone()));
            let mut shown = -1.0;
            let mut progress = |sent: u64, total: u64| {
                let part = sent as f64 / total.max(1) as f64;
                let all = (i as f64 + part) / ids.len() as f64;
                if all - shown >= 0.01 {
                    shown = all;
                    self.shared.change(|s| {
                        s.phase = DevicePhase::Busy;
                        s.activity = activity.clone();
                        s.progress = Some(all);
                        s.sending = Some(Sending {
                            part,
                            ..sending.clone()
                        });
                    });
                }
            };
            use kashkol_koreader::Error as E;
            let sent = copies_sent(&self.library, book.id, on_device, &to_send)?;
            match self.send_patiently(device, &sent, &mut to_send, &mut progress) {
                Ok(()) => {
                    sending.sent += 1;
                    if let Err(e) = self.remember_sent(book.id, &to_send) {
                        failed.push(format!("“{}” was sent, but not noted: {e}", book.title));
                    }
                }
                Err(e @ (E::Refused { .. } | E::NoSpace { .. })) => {
                    failed.push(format!("“{}”: {e}", book.title));
                    sending.failed += 1;
                }
                Err(e) => {
                    ended = Err(e.into());
                    break;
                }
            }
        }
        if ended.is_ok() {
            device.finish_sending()?;
        }
        sending.part = 0.0;
        sending.finished = true;
        self.shared.change(|s| s.sending = Some(sending));
        if !failed.is_empty() {
            self.shared.change(|s| s.error = Some(failed.join("\n")));
        }
        ended
    }
}

impl Worker {
    fn remember_sent(&self, book_id: i64, sent: &BookToSend) -> Result<()> {
        let md5 = partial_md5_of(&sent.file).map_err(|source| Error::Io {
            path: sent.file.clone(),
            source,
        })?;
        let copy = SentCopy {
            book_id,
            path: sent.path_on_device.clone(),
            md5,
        };
        Ok(self.library.remember_sent(&copy)?)
    }

    fn hashes(&self) -> MutexGuard<'_, Hashes> {
        self.hashes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for a device that went away while a book was on its way, and
    /// begins that book again
    fn send_patiently(
        &self,
        device: &mut dyn Link,
        sent: &[SentCopy],
        book: &mut BookToSend,
        progress: &mut dyn FnMut(u64, u64),
    ) -> kashkol_koreader::Result<()> {
        use kashkol_koreader::Error as E;
        let mut tries = 0;
        loop {
            let replaced = replace_earlier(device, sent, book);
            match replaced.and_then(|()| device.send_book(book, progress)) {
                Err(E::Disconnected) if device.can_return() && tries < 5 => tries += 1,
                other => return other,
            }
            let since = Instant::now();
            loop {
                self.shared
                    .change(|s| s.activity = "Waiting for the e-reader to wake up".into());
                match device.reconnect() {
                    Ok(()) => break,
                    Err(e @ E::Stopped) => return Err(e),
                    Err(e) if e.is_lasting() || since.elapsed() > PATIENCE => return Err(e),
                    Err(_) => {}
                }
                for _ in 0..20 {
                    if self.stopping() {
                        return Err(E::Stopped);
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }
}

fn best_file<'a>(book: &'a Book, accepted: &[String]) -> Option<&'a BookFile> {
    let mut usable = book
        .files
        .iter()
        .filter(|f| !f.missing && accepted.contains(&f.format));
    let first = usable.clone().next();
    usable.find(|f| f.format == "epub").or(first)
}

fn prepare(book: &Book, on_device: &[DeviceBook], accepted: &[String]) -> Result<BookToSend> {
    let file = best_file(book, accepted).ok_or_else(|| Error::Missing {
        title: book.title.clone(),
        what: "file that KOReader can open".into(),
    })?;
    // Sending a book again must not change its path, as KOReader finds its
    // progress and highlights by it
    let suffix = format!(".{}", file.format);
    let same = on_device.iter().find(|b| {
        b.uuid.as_deref() == Some(&book.uuid) && b.path.to_lowercase().ends_with(&suffix)
    });
    Ok(BookToSend {
        file: file.path.clone(),
        path_on_device: same.map_or_else(|| file.name.clone(), |b| b.path.clone()),
        uuid: book.uuid.clone(),
        title: book.title.clone(),
        authors: if book.authors.is_empty() {
            vec!["Unknown".into()]
        } else {
            book.authors.clone()
        },
        tags: book.tags.clone(),
        series: book.series.clone(),
        series_index: book.series_index,
        last_modified: None,
    })
}
