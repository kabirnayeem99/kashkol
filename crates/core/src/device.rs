//! Runs the connection to KOReader on its own thread, and tells the app about
//! every change in one plain [`DeviceState`].

use crate::sync::{find_book, sync_reading, SyncReport};
use crate::{Error, Result};
use kashkol_koreader::{BookToSend, Device, DeviceBook, DeviceInfo, Server, ServerConfig, Stopper};
use kashkol_library::{Book, BookFile, Library};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

/// KOReader disconnects after 5 minutes without a message. It is also how we
/// notice that it went away.
const KEEP_ALIVE: Duration = Duration::from_secs(20);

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

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DeviceState {
    pub phase: DevicePhase,
    pub port: Option<u16>,
    pub other_program: bool,
    pub device: Option<DeviceInfo>,
    pub free_space: Option<u64>,
    pub books: Vec<OnDevice>,
    pub activity: String,
    /// 0 to 1
    pub progress: Option<f64>,
    pub last_sync: Option<SyncReport>,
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

pub struct DeviceService {
    shared: Arc<Shared>,
    commands: Sender<Command>,
    stopper: Stopper,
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
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            listener,
            stopping: AtomicBool::new(false),
        });
        shared.change(|s| {
            s.phase = DevicePhase::Waiting;
            s.port = Some(server.port());
            s.other_program = !server.is_first_to_be_found();
        });
        let (commands, receiver) = channel();
        let stopper = server.stopper();
        let worker = Worker {
            library,
            shared: shared.clone(),
            commands: receiver,
        };
        let thread = std::thread::spawn(move || worker.run(&server));
        Ok(Self {
            shared,
            commands,
            stopper,
            thread: Some(thread),
        })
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

    pub fn eject(&self) -> Result<()> {
        self.command(Command::Eject)
    }
}

impl Drop for DeviceService {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        self.stopper.stop();
        let _ = self.commands.send(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.shared.change(|s| *s = DeviceState::default());
    }
}

struct Worker {
    library: Library,
    shared: Arc<Shared>,
    commands: Receiver<Command>,
}

impl Worker {
    fn stopping(&self) -> bool {
        self.shared.stopping.load(Ordering::SeqCst)
    }

    fn run(&self, server: &Server) {
        while !self.stopping() {
            let ended = match server.accept() {
                Ok(device) => self.session(device),
                Err(kashkol_koreader::Error::Stopped) => return,
                Err(e) => {
                    std::thread::sleep(Duration::from_millis(500));
                    Err(e.into())
                }
            };
            while self.commands.try_recv().is_ok() {}
            self.shared.change(|s| {
                s.phase = DevicePhase::Waiting;
                s.device = None;
                s.free_space = None;
                s.books.clear();
                s.activity.clear();
                s.progress = None;
                s.error = match ended {
                    Ok(()) | Err(Error::Device(kashkol_koreader::Error::Disconnected)) => None,
                    Err(e) => Some(e.to_string()),
                };
            });
        }
    }

    fn session(&self, mut device: Device) -> Result<()> {
        device.ensure_uuid()?;
        self.shared.change(|s| {
            s.phase = DevicePhase::Busy;
            s.device = Some(device.info().clone());
            s.activity = "Reading the list of books".into();
            s.error = None;
        });
        let mut books = self.refresh(&mut device)?;
        self.sync(&mut device, &books)?;
        loop {
            self.shared.change(|s| {
                s.phase = DevicePhase::Connected;
                s.activity.clear();
                s.progress = None;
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
            match command {
                Command::Send(ids) => {
                    self.send(&mut device, &books, &ids)?;
                    books = self.refresh(&mut device)?;
                }
                Command::Delete(paths) => {
                    self.shared.busy("Removing books".into(), None);
                    device.delete_books(&paths)?;
                    books = self.refresh(&mut device)?;
                }
                Command::Sync => self.sync(&mut device, &books)?,
                Command::Eject | Command::Stop => {
                    device.eject()?;
                    return Ok(());
                }
            }
        }
    }

    fn refresh(&self, device: &mut Device) -> Result<Vec<DeviceBook>> {
        self.shared.busy("Reading the list of books".into(), None);
        let books = device.books()?;
        let free = device.free_space()?;
        let mut list = Vec::with_capacity(books.len());
        for book in &books {
            let known = find_book(&self.library, book)?;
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

    fn sync(&self, device: &mut Device, books: &[DeviceBook]) -> Result<()> {
        let report = sync_reading(&self.library, device, books, &mut |done, total| {
            self.shared.busy(
                format!("Reading progress and highlights, {done} of {total} books"),
                Some(done as f64 / total.max(1) as f64),
            );
        })?;
        let changed = !report.updated.is_empty();
        self.shared.change(|s| s.last_sync = Some(report));
        if changed {
            self.shared.listener.library_changed();
        }
        Ok(())
    }

    fn send(&self, device: &mut Device, on_device: &[DeviceBook], ids: &[i64]) -> Result<()> {
        let mut failed = Vec::new();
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
            let (book, to_send) = match prepared {
                Ok(ans) => ans,
                Err(e) => {
                    failed.push(e.to_string());
                    continue;
                }
            };
            let activity = format!("Sending “{}”", book.title);
            let mut shown = -1.0;
            let mut progress = |sent: u64, total: u64| {
                let part = sent as f64 / total.max(1) as f64;
                let all = (i as f64 + part) / ids.len() as f64;
                if all - shown >= 0.01 {
                    shown = all;
                    self.shared.busy(activity.clone(), Some(all));
                }
            };
            use kashkol_koreader::Error as E;
            match device.send_book(&to_send, &mut progress) {
                Ok(()) => {}
                Err(e @ (E::Refused { .. } | E::NoSpace { .. })) => {
                    failed.push(format!("“{}”: {e}", book.title));
                }
                Err(e) => return Err(e.into()),
            }
        }
        if !failed.is_empty() {
            self.shared.change(|s| s.error = Some(failed.join("\n")));
        }
        Ok(())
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
