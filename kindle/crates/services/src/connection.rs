//! The wireless connection to calibre, on its own thread.

use crate::lane::{Wake, lock};
use kashkol_calibre::{Cancel, Config, End, Event, ListedBook, Server, connect};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// The least time between two [`TransferEvent::Progress`].
const PROGRESS_EVERY: Duration = Duration::from_secs(1);

/// Takes the cover calibre sent for the book at this path: width, height and
/// JPEG. Called on the connection's thread.
pub type CoverSink = Arc<dyn Fn(&Path, u32, u32, &[u8]) + Send + Sync>;

/// What a connection has to tell.
pub enum TransferEvent {
    Searching,
    Connected,
    /// At most once a second.
    Progress {
        title: String,
        /// Bytes of this file.
        done: u64,
        size: u64,
    },
    Received {
        title: String,
    },
    Refused {
        title: String,
        reason: &'static str,
    },
    /// The user must see this and answer.
    ConfirmDelete(DeleteRequest),
    Deleted {
        title: String,
    },
    /// The last one, however it ended. The library's quick update runs now.
    Done(kashkol_calibre::Result<End>),
}

/// Calibre, or whoever answers as calibre, asks to delete these books.
/// Dropping it says no.
pub struct DeleteRequest {
    pub titles: Vec<String>,
    answer: SyncSender<bool>,
}

impl DeleteRequest {
    pub fn answer(self, delete: bool) {
        let _ = self.answer.send(delete);
    }
}

#[derive(Clone, Default)]
struct Control {
    cancel: Cancel,
    stopped: Arc<AtomicBool>,
}

impl Control {
    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.cancel.cancel();
    }
}

/// An open connection. Dropping it disconnects.
pub struct Connection {
    notices: Receiver<TransferEvent>,
    control: Control,
}

impl Connection {
    pub fn try_next(&self) -> Option<TransferEvent> {
        self.notices.try_recv().ok()
    }

    /// The next notice; `None` after the last.
    pub fn wait(&self) -> Option<TransferEvent> {
        self.notices.recv().ok()
    }

    /// Ends the connection; [`TransferEvent::Done`] still follows.
    pub fn disconnect(&self) {
        self.control.stop();
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.control.stop();
    }
}

struct Active {
    control: Control,
    thread: JoinHandle<()>,
}

/// Starts connections, one at a time.
pub struct Calibre {
    covers: CoverSink,
    wake: Wake,
    active: Mutex<Option<Active>>,
}

struct Outbox {
    notices: Sender<TransferEvent>,
    wake: Wake,
}

impl Outbox {
    fn send(&self, notice: TransferEvent) {
        // Nobody listening means the connection is being dropped
        let _ = self.notices.send(notice);
        (self.wake)();
    }

    /// Asks the user and waits, until the connection is stopped.
    fn confirm(&self, books: &[ListedBook], stopped: &AtomicBool) -> bool {
        let (answer, answered) = sync_channel(1);
        self.send(TransferEvent::ConfirmDelete(DeleteRequest {
            titles: books.iter().map(|book| book.title.clone()).collect(),
            answer,
        }));
        /// How often a waiting question looks whether to give up.
        const STOP_POLL: Duration = Duration::from_millis(100);
        while !stopped.load(Ordering::SeqCst) {
            match answered.recv_timeout(STOP_POLL) {
                Ok(delete) => return delete && !stopped.load(Ordering::SeqCst),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        false
    }
}

/// Turns the crate's events into notices.
struct Relay {
    folder: PathBuf,
    covers: CoverSink,
    outbox: Arc<Outbox>,
    last_progress: Option<Instant>,
}

impl Relay {
    fn progress(&mut self, title: &str, done: u64, size: u64) {
        if self
            .last_progress
            .is_none_or(|last| last.elapsed() >= PROGRESS_EVERY)
        {
            self.last_progress = Some(Instant::now());
            self.outbox.send(TransferEvent::Progress {
                title: title.to_owned(),
                done,
                size,
            });
        }
    }

    fn event(&mut self, event: Event) {
        let notice = match event {
            Event::Searching => TransferEvent::Searching,
            Event::Connected => TransferEvent::Connected,
            Event::Receiving {
                title, done, size, ..
            } => return self.progress(title, done, size),
            Event::Sending { lpath, done, size } => return self.progress(lpath, done, size),
            Event::Received { title, .. } => TransferEvent::Received {
                title: title.to_owned(),
            },
            Event::Refused { title, reason } => TransferEvent::Refused {
                title: title.to_owned(),
                reason,
            },
            Event::Deleted { title, .. } => TransferEvent::Deleted {
                title: title.to_owned(),
            },
            Event::Cover {
                lpath,
                width,
                height,
                jpeg,
            } => return (self.covers)(&self.folder.join(lpath), width, height, jpeg),
            // The quick update at the end reads the list
            Event::Connecting(_) | Event::MetadataUpdated { .. } => return,
        };
        self.outbox.send(notice);
    }
}

impl Calibre {
    pub(crate) fn new(covers: CoverSink, wake: Wake) -> Self {
        Self {
            covers,
            wake,
            active: Mutex::new(None),
        }
    }

    /// Connects. Only for the user's tap on Connect. `config.may_delete` is
    /// replaced: the question comes as [`TransferEvent::ConfirmDelete`]. `None`
    /// while a connection is open, or if no thread can be had.
    pub fn connect(&self, mut config: Config, server: Server) -> Option<Connection> {
        let mut active = lock(&self.active);
        if active.as_ref().is_some_and(|a| !a.thread.is_finished()) {
            return None;
        }
        let control = Control::default();
        let (notices, receiver) = channel();
        let outbox = Arc::new(Outbox {
            notices,
            wake: Arc::clone(&self.wake),
        });

        let (ask, stopped) = (Arc::clone(&outbox), Arc::clone(&control.stopped));
        config.may_delete = Some(Arc::new(move |books: &[ListedBook]| {
            ask.confirm(books, &stopped)
        }));
        let mut relay = Relay {
            folder: config.folder.clone(),
            covers: Arc::clone(&self.covers),
            outbox: Arc::clone(&outbox),
            last_progress: None,
        };
        let cancel = control.cancel.clone();
        let thread = thread::Builder::new()
            .spawn(move || {
                let result = connect(&config, &server, &cancel, &mut |event| relay.event(event));
                outbox.send(TransferEvent::Done(result));
            })
            .ok()?;
        *active = Some(Active {
            control: control.clone(),
            thread,
        });
        Some(Connection {
            notices: receiver,
            control,
        })
    }

    /// Disconnects and waits until all is closed.
    pub(crate) fn close(&self) {
        if let Some(active) = lock(&self.active).take() {
            active.control.stop();
            let _ = active.thread.join();
        }
    }
}
