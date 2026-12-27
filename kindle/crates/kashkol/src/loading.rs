//! Reading the book list on its own thread, so that a slow one can be shown
//! and left.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use crate::app::Event;
use crate::library::Library;
use crate::screens::busy::Busy;

/// Work shorter than this is not announced.
pub const UNNOTICED: Duration = Duration::from_millis(500);
/// The least time between two changes of the text.
const BETWEEN: Duration = Duration::from_secs(1);

pub struct Loading {
    done: Receiver<Library>,
    found: Arc<AtomicUsize>,
    pub screen: Busy,
    /// When the text is next looked at.
    pub due: Instant,
    pub shown: bool,
}

/// Starts listing. `fresh` forgets the kept covers, for a changed layout.
/// `events` is told when the list is there.
pub fn start(
    books: PathBuf,
    cache: Option<PathBuf>,
    fresh: bool,
    events: Sender<Event>,
) -> Loading {
    let (sender, done) = mpsc::channel();
    let found = Arc::new(AtomicUsize::new(0));
    let counter = found.clone();
    std::thread::spawn(move || {
        let library = Library::open_counting(&books, cache, &counter);
        if fresh {
            library.clear_cache();
        }
        if sender.send(library).is_ok() {
            let _ = events.send(Event::Listed);
        }
    });
    Loading::new(done, found)
}

impl Loading {
    pub fn new(done: Receiver<Library>, found: Arc<AtomicUsize>) -> Loading {
        Loading {
            done,
            found,
            screen: Busy {
                message: "Reading your books".into(),
                detail: String::new(),
            },
            due: Instant::now() + UNNOTICED,
            shown: false,
        }
    }

    /// The list, if it arrives within `wait`.
    pub fn take(&self, wait: Duration) -> Option<Library> {
        self.done.recv_timeout(wait).ok()
    }

    /// Looks at the count. True if the text has changed or was never shown.
    pub fn update(&mut self) -> bool {
        self.due = Instant::now() + BETWEEN;
        let detail = match self.found.load(Ordering::Relaxed) {
            0 => String::new(),
            1 => "1 book found".into(),
            found => format!("{found} books found"),
        };
        let changed = detail != self.screen.detail;
        self.screen.detail = detail;
        changed || !self.shown
    }
}
