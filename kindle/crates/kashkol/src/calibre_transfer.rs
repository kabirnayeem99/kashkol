//! The connection with calibre: connecting, what arrives and leaves, and why
//! it ended. The Kindle's firewall lets calibre's answer through while it
//! is open.

use std::io::ErrorKind;
use std::time::{Duration, Instant};

use kashkol_services::calibre::{
    Config, DISCOVERY_PORT, EXTENSIONS, End, Error, Result as Ended, Server,
};
use kashkol_services::firewall::{Firewall, IPTABLES, Rule};
use kashkol_services::{Connection, DeleteRequest, TransferEvent};

use crate::library::Library;
use crate::screens::Shared;

/// Minutes a connection keeps the Kindle awake after the last touch or book.
const WAITS: u32 = 30;
/// The longest title shown, as it comes from the network.
const TITLE_MOST: usize = 200;
/// The height of the covers asked of calibre, for 300 ppi.
pub const COVER_HIGH: i32 = 450;

#[derive(Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Searching,
    Connected,
    /// The connection has ended, and why.
    Ended(&'static str),
}

/// What [`Transfer::listen`] heard: whether it is to be shown at once, or when
/// the next drawing is due.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heard {
    pub now: bool,
    pub later: bool,
}

pub struct Transfer {
    server: Server,
    pub state: State,
    connection: Option<(Connection, Firewall)>,
    /// The file arriving: its title, the bytes here and in all.
    pub arriving: Option<(String, u64, u64)>,
    pub received: u32,
    pub removed: u32,
    /// When a book last came or went.
    moved: Option<Instant>,
    pub refused: Option<(String, &'static str)>,
    /// The books calibre asks to delete.
    pub ask: Option<DeleteRequest>,
}

/// Lets calibre's answer to the search through the Kindle's firewall.
fn discovery() -> Rule {
    let words = ["INPUT", "-i", "wlan0", "-p", "udp", "--dport"];
    let port = DISCOVERY_PORT.to_string();
    let rest = [port.as_str(), "-j", "ACCEPT"];
    Rule(words.into_iter().chain(rest).map(str::to_owned).collect())
}

/// Why a connection ended, in words for the screen.
fn words(end: &Ended<End>) -> &'static str {
    match end {
        Ok(End::Ejected) => "calibre ejected the Kindle.",
        Ok(End::Cancelled) | Err(Error::Cancelled) => "Disconnected.",
        Err(Error::NotFound) => {
            "No calibre was found. In calibre, start the wireless device connection, \
             and use the same Wi-Fi."
        }
        Err(Error::Unreachable) => "calibre was found but could not be reached.",
        Err(Error::WrongPassword) => {
            "calibre asks for a password, which Kashkol cannot enter yet. Remove it in \
             calibre’s wireless device settings."
        }
        Err(Error::Timeout) => "calibre stopped answering.",
        Err(Error::Disconnected) => "The connection to calibre was lost.",
        Err(Error::Protocol) => "calibre sent something Kashkol does not understand.",
        Err(Error::TooLarge) => "The list of calibre’s books on the Kindle is too large to read.",
        Err(Error::Files(e)) if e.kind() == ErrorKind::StorageFull => {
            "The Kindle’s storage is full."
        }
        Err(Error::Files(_)) => "A file could not be written on the Kindle.",
    }
}

/// A title from the network, as one plain line.
fn plain(title: &str) -> String {
    title
        .chars()
        .filter(|c| !c.is_control())
        .take(TITLE_MOST)
        .collect()
}

/// Until when a connection keeps the Kindle awake: one that is forgotten
/// ends with sleep.
fn waits_until(touched: Instant, moved: Option<Instant>, minute: Duration) -> Instant {
    moved.map_or(touched, |moved| moved.max(touched)) + minute * WAITS
}

impl Transfer {
    pub fn new(server: Server) -> Transfer {
        Transfer {
            server,
            state: State::Idle,
            connection: None,
            arriving: None,
            received: 0,
            removed: 0,
            moved: None,
            refused: None,
            ask: None,
        }
    }

    pub fn connected(&self) -> bool {
        self.connection.is_some()
    }

    pub fn stays_awake(&self, touched: Instant, minute: Duration) -> Option<Instant> {
        self.connection.as_ref()?;
        Some(waits_until(touched, self.moved, minute))
    }

    /// Connects, taking books into the library's folder, with covers
    /// `cover_height` screen pixels high.
    pub fn connect(&mut self, shared: &mut Shared, library: &Library, cover_height: u32) {
        shared.network_in_use();
        let Some(workers) = &shared.workers else {
            self.state = State::Ended("calibre cannot be used at this start of Kashkol.");
            return;
        };
        let config = Config {
            folder: library.folder().to_owned(),
            password: None,
            device_model: "Kindle Paperwhite 4".into(),
            app_version: env!("CARGO_PKG_VERSION").into(),
            cover_height,
            extensions: EXTENSIONS.iter().map(|&e| e.to_owned()).collect(),
            may_delete: None,
        };
        let firewall = Firewall::open(IPTABLES, vec![discovery()]);
        self.received = 0;
        self.removed = 0;
        self.refused = None;
        match workers.calibre.connect(config, self.server.clone()) {
            Some(connection) => {
                self.connection = Some((connection, firewall));
                self.state = State::Searching;
            }
            None => {
                self.state = State::Ended("The last connection is still closing. Try again.");
            }
        }
    }

    /// Ends the connection, saying why.
    pub fn close(&mut self, why: &'static str) {
        // Dropping the request says no, and dropping the connection ends it.
        self.ask = None;
        self.arriving = None;
        if self.connection.take().is_some() {
            self.state = State::Ended(why);
        }
    }

    /// Says yes or no to the books calibre asks to delete.
    pub fn answer(&mut self, delete: bool) {
        if let Some(ask) = self.ask.take() {
            ask.answer(delete);
        }
    }

    /// Takes what the connection has to tell.
    pub fn listen(&mut self, shared: &mut Shared, library: &mut Library) -> Heard {
        let mut heard = Heard::default();
        while let Some(notice) = self.connection.as_ref().and_then(|c| c.0.try_next()) {
            shared.network_in_use();
            match notice {
                TransferEvent::Searching => {
                    self.state = State::Searching;
                    heard.now = true;
                }
                TransferEvent::Connected => {
                    self.state = State::Connected;
                    heard.now = true;
                }
                TransferEvent::Progress { title, done, size } => {
                    self.arriving = Some((plain(&title), done, size));
                    self.moved = Some(Instant::now());
                    heard.later = true;
                }
                TransferEvent::Received { .. } => {
                    self.received += 1;
                    self.moved = Some(Instant::now());
                    self.arriving = None;
                    library.check(false);
                    heard.later = true;
                }
                TransferEvent::Refused { title, reason } => {
                    self.refused = Some((plain(&title), reason));
                    heard.later = true;
                }
                TransferEvent::ConfirmDelete(mut ask) => {
                    ask.titles.iter_mut().for_each(|t| *t = plain(t));
                    self.ask = Some(ask);
                    heard.now = true;
                }
                TransferEvent::Deleted { .. } => {
                    self.removed += 1;
                    self.moved = Some(Instant::now());
                    library.check(false);
                    heard.later = true;
                }
                TransferEvent::Done(end) => {
                    library.check(false);
                    self.close(words(&end));
                    heard.now = true;
                }
            }
        }
        heard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_waits_from_the_last_touch_or_book() {
        let (minute, now) = (Duration::from_secs(60), Instant::now());
        let later = now + minute * 20;
        assert_eq!(waits_until(now, None, minute), now + minute * 30);
        assert_eq!(waits_until(now, Some(later), minute), later + minute * 30);
        assert_eq!(waits_until(later, Some(now), minute), later + minute * 30);
        // Not connected, it asks for nothing.
        let idle = Transfer::new(Server::Discover);
        assert!(idle.stays_awake(now, minute).is_none());
    }

    #[test]
    fn endings_are_said_in_plain_words_and_titles_kept_to_a_line() {
        let full = Error::Files(std::io::Error::from(ErrorKind::StorageFull));
        assert_eq!(words(&Err(full)), "The Kindle’s storage is full.");
        assert_eq!(words(&Ok(End::Ejected)), "calibre ejected the Kindle.");
        assert_eq!(plain("a\nb\u{1}"), "ab");
    }
}
