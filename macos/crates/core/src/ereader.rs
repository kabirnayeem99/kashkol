//! Runs the connection to KOReader on its own thread, and tells the app about
//! every change in one plain [`ConnectionState`].

use crate::backup::{self, Backup};
use crate::earlier::{copies_sent, replace_earlier};
use crate::identify::{identify, Hashes};
use crate::progress::{read_progress, ProgressReport};
use crate::{Error, Result};
use kashkol_koreader::{
    partial_md5_of, BookToSend, DeviceInfo, EReaderBook, EReaderConnection, ServerConfig,
    SshConfig, SshDevice, SshStopper, WirelessServer, WirelessStopper,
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
pub struct WirelessSettings {
    pub port: Option<u16>,
    pub password: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionPhase {
    #[default]
    Off,
    Waiting,
    Connected,
    Busy,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EReaderListing {
    pub path: String,
    pub title: String,
    pub authors: Vec<String>,
    pub size: Option<u64>,
    pub book_id: Option<i64>,
    pub cover: Option<PathBuf>,
}

/// Books on their way to the e-reader
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Sending {
    /// The book that is going now
    pub title: String,
    pub cover: Option<PathBuf>,
    pub total: u32,
    /// Books the e-reader has read to the end
    pub sent: u32,
    pub failed: u32,
    /// How much of the book that is going has left, 0 to 1
    pub progress: f64,
    pub finished: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ConnectionState {
    pub phase: ConnectionPhase,
    pub port: Option<u16>,
    pub over_ssh: bool,
    pub other_program: bool,
    #[serde(rename = "device")]
    pub ereader: Option<DeviceInfo>,
    pub free_space: Option<u64>,
    pub books: Vec<EReaderListing>,
    pub activity: String,
    /// 0 to 1
    pub progress: Option<f64>,
    pub sending: Option<Sending>,
    #[serde(rename = "last_sync")]
    pub last_progress_report: Option<ProgressReport>,
    pub last_backup: Option<Backup>,
    pub error: Option<String>,
}

pub trait EReaderListener: Send + Sync {
    fn ereader_changed(&self, state: ConnectionState);
    fn library_changed(&self);
}

enum EReaderCommand {
    Send(Vec<i64>),
    Delete(Vec<String>),
    ReadProgress,
    BackUp,
    Eject,
    Stop,
}

struct Shared {
    state: Mutex<ConnectionState>,
    listener: Arc<dyn EReaderListener>,
    stopping: AtomicBool,
}

impl Shared {
    fn state(&self) -> ConnectionState {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn change(&self, change: impl FnOnce(&mut ConnectionState)) {
        let state = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            change(&mut state);
            state.clone()
        };
        self.listener.ereader_changed(state);
    }

    fn busy(&self, activity: String, progress: Option<f64>) {
        self.change(|s| {
            s.phase = ConnectionPhase::Busy;
            s.activity = activity;
            s.progress = progress;
        });
    }
}

/// Where e-readers come from
enum Connection {
    /// They connect to us
    Wireless(WirelessServer),
    /// We connect to one
    Ssh(SshConfig, SshStopper),
}

enum ConnectionStopper {
    Wireless(WirelessStopper),
    Ssh(SshStopper),
}

pub struct EReaderService {
    shared: Arc<Shared>,
    commands: Sender<EReaderCommand>,
    stopper: ConnectionStopper,
    thread: Option<JoinHandle<()>>,
}

impl EReaderService {
    pub fn start(
        library: Library,
        settings: WirelessSettings,
        listener: Arc<dyn EReaderListener>,
    ) -> Result<Self> {
        let name = library
            .folder()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Kashkol".into());
        let server = WirelessServer::start(ServerConfig {
            port: settings.port,
            password: settings.password,
            library_name: name,
            library_uuid: library.uuid()?,
            discoverable: true,
        })?;
        let state = ConnectionState {
            phase: ConnectionPhase::Waiting,
            port: Some(server.port()),
            other_program: !server.is_first_to_be_found(),
            ..ConnectionState::default()
        };
        let stopper = ConnectionStopper::Wireless(server.stopper());
        let connection = Connection::Wireless(server);
        Ok(Self::run(
            library, connection, stopper, None, state, listener,
        ))
    }

    /// Connects over SSH, and again whenever the connection is lost. What
    /// KOReader keeps is copied to the folder `backups` once a day.
    pub fn start_ssh(
        library: Library,
        config: SshConfig,
        backups: PathBuf,
        listener: Arc<dyn EReaderListener>,
    ) -> Self {
        let state = ConnectionState {
            phase: ConnectionPhase::Waiting,
            over_ssh: true,
            ..ConnectionState::default()
        };
        let stopper = SshStopper::default();
        let connection = Connection::Ssh(config, stopper.clone());
        Self::run(
            library,
            connection,
            ConnectionStopper::Ssh(stopper),
            Some(backups),
            state,
            listener,
        )
    }

    fn run(
        library: Library,
        connection: Connection,
        stopper: ConnectionStopper,
        backups: Option<PathBuf>,
        state: ConnectionState,
        listener: Arc<dyn EReaderListener>,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            listener,
            stopping: AtomicBool::new(false),
        });
        shared.change(|s| *s = state);
        let (commands, receiver) = channel();
        let worker = EReaderTask {
            library,
            backups,
            shared: shared.clone(),
            commands: receiver,
            hashes: Mutex::default(),
        };
        let thread = std::thread::spawn(move || worker.run(&connection));
        Self {
            shared,
            commands,
            stopper,
            thread: Some(thread),
        }
    }

    pub fn state(&self) -> ConnectionState {
        self.shared.state()
    }

    fn command(&self, command: EReaderCommand) -> Result<()> {
        if self.state().ereader.is_none() {
            return Err(Error::NotConnected);
        }
        self.commands.send(command).map_err(|_| Error::NotConnected)
    }

    pub fn send_books(&self, book_ids: Vec<i64>) -> Result<()> {
        self.command(EReaderCommand::Send(book_ids))
    }

    pub fn delete_books(&self, paths: Vec<String>) -> Result<()> {
        self.command(EReaderCommand::Delete(paths))
    }

    pub fn read_progress(&self) -> Result<()> {
        self.command(EReaderCommand::ReadProgress)
    }

    pub fn back_up(&self) -> Result<()> {
        self.command(EReaderCommand::BackUp)
    }

    pub fn eject(&self) -> Result<()> {
        self.command(EReaderCommand::Eject)
    }
}

impl Drop for EReaderService {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        match &self.stopper {
            ConnectionStopper::Wireless(stopper) => stopper.stop(),
            ConnectionStopper::Ssh(stopper) => stopper.stop(),
        }
        let _ = self.commands.send(EReaderCommand::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.shared.change(|s| *s = ConnectionState::default());
    }
}

struct EReaderTask {
    library: Library,
    backups: Option<PathBuf>,
    shared: Arc<Shared>,
    commands: Receiver<EReaderCommand>,
    hashes: Mutex<Hashes>,
}

impl EReaderTask {
    fn stopping(&self) -> bool {
        self.shared.stopping.load(Ordering::SeqCst)
    }

    fn run(&self, connection: &Connection) {
        while !self.stopping() {
            let ended = match self.next(connection) {
                Ok(mut ereader) => self.serve_connection(ereader.as_mut()),
                Err(kashkol_koreader::Error::Stopped) => return,
                Err(e) => Err(e.into()),
            };
            if self.stopping() {
                return;
            }
            while self.commands.try_recv().is_ok() {}
            let mut pause = match (&ended, connection) {
                (Ok(()), Connection::Ssh(..)) => {
                    return self.shared.change(|s| *s = ConnectionState::default())
                }
                (Err(_), Connection::Wireless(_)) => Some(Duration::from_millis(500)),
                (
                    Err(Error::EReader(kashkol_koreader::Error::Disconnected)),
                    Connection::Ssh(..),
                ) => Some(Duration::from_secs(1)),
                (Err(_), Connection::Ssh(..)) => Some(TRY_AGAIN),
                (Ok(()), Connection::Wireless(_)) => None,
            };
            if let Err(Error::EReader(e)) = &ended {
                if e.is_lasting() {
                    pause = Some(Duration::MAX);
                }
            }
            self.shared.change(|s| {
                s.phase = ConnectionPhase::Waiting;
                s.ereader = None;
                s.free_space = None;
                s.books.clear();
                s.activity.clear();
                s.progress = None;
                s.sending = None;
                s.error = match ended {
                    Ok(()) | Err(Error::EReader(kashkol_koreader::Error::Disconnected)) => None,
                    Err(e) => Some(e.to_string()),
                };
            });
            // Only a stop comes while there is no e-reader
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

    fn next(
        &self,
        connection: &Connection,
    ) -> kashkol_koreader::Result<Box<dyn EReaderConnection>> {
        match connection {
            Connection::Wireless(server) => {
                let mut ereader = server.accept()?;
                ereader.ensure_uuid()?;
                Ok(Box::new(ereader))
            }
            Connection::Ssh(config, stopper) => Ok(Box::new(SshDevice::connect(
                config.clone(),
                stopper.clone(),
            )?)),
        }
    }

    fn serve_connection(&self, ereader: &mut dyn EReaderConnection) -> Result<()> {
        use kashkol_koreader::Error as E;
        self.shared.change(|s| {
            s.phase = ConnectionPhase::Busy;
            s.ereader = Some(ereader.info().clone());
            s.activity = "Reading the list of books".into();
            s.error = None;
        });
        let mut books = self.list_books(ereader)?;
        self.take_progress(ereader, &books)?;
        if let Some(backups) = &self.backups {
            let latest = backup::latest(backups, &ereader.info().name);
            let is_due = backup::is_due(latest.as_ref());
            self.shared.change(|s| s.last_backup = latest);
            if is_due {
                self.back_up(ereader)?;
            }
        }
        loop {
            self.shared.change(|s| {
                s.phase = ConnectionPhase::Connected;
                s.activity.clear();
                s.progress = None;
                s.sending = None;
            });
            let command = match self.commands.recv_timeout(KEEP_ALIVE) {
                Ok(command) => command,
                Err(RecvTimeoutError::Timeout) => {
                    ereader.keep_alive()?;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => EReaderCommand::Stop,
            };
            self.shared.change(|s| s.error = None);
            let mut ans = self.run_command(ereader, &mut books, &command);
            let is_lost = matches!(ans, Err(Error::EReader(E::Disconnected)));
            if is_lost && ereader.can_return() && !matches!(command, EReaderCommand::Send(_)) {
                ans = match ereader.reconnect() {
                    Ok(()) => self.run_command(ereader, &mut books, &command),
                    Err(e) => Err(e.into()),
                };
            }
            match ans {
                Ok(true) => {}
                Ok(false) => return Ok(()),
                // Only what was asked did not work, not the connection
                Err(Error::EReader(
                    e @ (E::Protocol(_) | E::InvalidBook { .. } | E::Refused { .. }),
                )) if ereader.can_return() => {
                    self.shared.change(|s| s.error = Some(e.to_string()));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// False if that was the end
    fn run_command(
        &self,
        ereader: &mut dyn EReaderConnection,
        books: &mut Vec<EReaderBook>,
        command: &EReaderCommand,
    ) -> Result<bool> {
        match command {
            EReaderCommand::Send(ids) => {
                self.send(ereader, books, ids)?;
                *books = self.list_books(ereader)?;
            }
            EReaderCommand::Delete(paths) => {
                self.shared.busy("Removing books".into(), None);
                ereader.delete_books(paths)?;
                *books = self.list_books(ereader)?;
            }
            EReaderCommand::ReadProgress => self.take_progress(ereader, books)?,
            EReaderCommand::BackUp => self.back_up(ereader)?,
            EReaderCommand::Eject | EReaderCommand::Stop => {
                ereader.eject()?;
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn list_books(&self, ereader: &mut dyn EReaderConnection) -> Result<Vec<EReaderBook>> {
        self.shared.busy("Reading the list of books".into(), None);
        let books = ereader.books()?;
        let free = ereader.free_space()?;
        let found = identify(&self.library, ereader, &books, &mut self.hashes())?;
        let mut list = Vec::with_capacity(books.len());
        for (book, known) in books.iter().zip(found) {
            list.push(EReaderListing {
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

    fn take_progress(
        &self,
        ereader: &mut dyn EReaderConnection,
        books: &[EReaderBook],
    ) -> Result<()> {
        let mut progress = |done: usize, total: usize| {
            self.shared.busy(
                format!("Reading progress and highlights, {done} of {total} books"),
                Some(done as f64 / total.max(1) as f64),
            );
        };
        let hashes = &mut self.hashes();
        let report = read_progress(&self.library, ereader, books, hashes, &mut progress)?;
        let changed = !report.updated.is_empty();
        self.shared
            .change(|s| s.last_progress_report = Some(report));
        if changed {
            self.shared.listener.library_changed();
        }
        Ok(())
    }

    /// An error only when the connection is lost
    fn back_up(&self, ereader: &mut dyn EReaderConnection) -> Result<()> {
        use kashkol_koreader::Error as E;
        let Some(backups) = &self.backups else {
            return Ok(());
        };
        self.shared.busy("Backing up KOReader".into(), None);
        let ans = backup::back_up(ereader, backups, &mut |done, total| {
            self.shared.busy(
                "Backing up KOReader".into(),
                Some(done as f64 / total.max(1) as f64),
            );
        });
        match ans {
            Ok(backup) => self.shared.change(|s| s.last_backup = Some(backup)),
            Err(Error::EReader(e @ (E::Disconnected | E::Stopped))) => return Err(e.into()),
            Err(e) => self
                .shared
                .change(|s| s.error = Some(format!("KOReader was not backed up: {e}"))),
        }
        Ok(())
    }

    fn send(
        &self,
        ereader: &mut dyn EReaderConnection,
        on_ereader: &[EReaderBook],
        ids: &[i64],
    ) -> Result<()> {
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
                    book_to_send(&book, on_ereader, &ereader.info().accepted_extensions)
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
            sending.progress = 0.0;
            self.shared.change(|s| s.sending = Some(sending.clone()));
            let mut shown = -1.0;
            let mut progress = |sent: u64, total: u64| {
                let book_progress = sent as f64 / total.max(1) as f64;
                let progress = (i as f64 + book_progress) / ids.len() as f64;
                if progress - shown >= 0.01 {
                    shown = progress;
                    self.shared.change(|s| {
                        s.phase = ConnectionPhase::Busy;
                        s.activity = activity.clone();
                        s.progress = Some(progress);
                        s.sending = Some(Sending {
                            progress: book_progress,
                            ..sending.clone()
                        });
                    });
                }
            };
            use kashkol_koreader::Error as E;
            let sent = copies_sent(&self.library, book.id, on_ereader, &to_send)?;
            match self.send_patiently(ereader, &sent, &mut to_send, &mut progress) {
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
            ereader.finish_sending()?;
        }
        sending.progress = 0.0;
        sending.finished = true;
        self.shared.change(|s| s.sending = Some(sending));
        if !failed.is_empty() {
            self.shared.change(|s| s.error = Some(failed.join("\n")));
        }
        ended
    }
}

impl EReaderTask {
    fn remember_sent(&self, book_id: i64, sent: &BookToSend) -> Result<()> {
        let md5 = partial_md5_of(&sent.file).map_err(|source| Error::Io {
            path: sent.file.clone(),
            source,
        })?;
        let copy = SentCopy {
            book_id,
            path: sent.path_on_ereader.clone(),
            md5,
        };
        Ok(self.library.remember_sent(&copy)?)
    }

    fn hashes(&self) -> MutexGuard<'_, Hashes> {
        self.hashes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for an e-reader that went away while a book was on its way, and
    /// begins that book again
    fn send_patiently(
        &self,
        ereader: &mut dyn EReaderConnection,
        sent: &[SentCopy],
        book: &mut BookToSend,
        progress: &mut dyn FnMut(u64, u64),
    ) -> kashkol_koreader::Result<()> {
        use kashkol_koreader::Error as E;
        let mut tries = 0;
        loop {
            let replaced = replace_earlier(ereader, sent, book);
            match replaced.and_then(|()| ereader.send_book(book, progress)) {
                Err(E::Disconnected) if ereader.can_return() && tries < 5 => tries += 1,
                other => return other,
            }
            let since = Instant::now();
            loop {
                self.shared
                    .change(|s| s.activity = "Waiting for the e-reader to wake up".into());
                match ereader.reconnect() {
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

fn best_format<'a>(book: &'a Book, accepted: &[String]) -> Option<&'a BookFile> {
    let mut usable = book
        .files
        .iter()
        .filter(|f| !f.missing && accepted.contains(&f.format));
    let first = usable.clone().next();
    usable.find(|f| f.format == "epub").or(first)
}

fn book_to_send(
    book: &Book,
    on_ereader: &[EReaderBook],
    accepted: &[String],
) -> Result<BookToSend> {
    let file = best_format(book, accepted).ok_or_else(|| Error::Missing {
        title: book.title.clone(),
        what: "file that KOReader can open".into(),
    })?;
    // Sending a book again must not change its path, as KOReader finds its
    // progress and highlights by it
    let suffix = format!(".{}", file.format);
    let same = on_ereader.iter().find(|b| {
        b.uuid.as_deref() == Some(&book.uuid) && b.path.to_lowercase().ends_with(&suffix)
    });
    Ok(BookToSend {
        file: file.path.clone(),
        path_on_ereader: same.map_or_else(|| file.name.clone(), |b| b.path.clone()),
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
