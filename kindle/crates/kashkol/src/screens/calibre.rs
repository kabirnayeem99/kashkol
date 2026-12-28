//! Receiving books from calibre over Wi-Fi. Nothing is connected until the
//! user taps Connect, a removal calibre asks for is carried out only after a
//! yes, and leaving the screen closes the connection.

use std::any::Any;
use std::io::ErrorKind;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use kashkol_services::calibre::{
    Config, DISCOVERY_PORT, EXTENSIONS, End, Error, Result as Ended, Server,
};
use kashkol_services::{Connection, DeleteRequest, TransferEvent};
use ui::canvas::{Rect as Area, WHITE};
use ui::draw::Retained;
use ui::icons::{self, Icon};
use ui::widgets::{Kind, Node, ScreenSize};

use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::nodes::{self, Build};
use crate::screens::{Context, Refresh, Screen, ScreenName, ScreenRequest, WorkerAnswered};

/// Progress is drawn no more often than this.
const PACE: Duration = Duration::from_secs(1);
/// Minutes a connection keeps the Kindle awake after the last touch or book.
const WAITS: u32 = 30;

/// How many titles of a removal are named.
const NAMED: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tap {
    Back,
    Connect,
    Disconnect,
    Panel,
    Answer(bool),
}

#[derive(Debug, PartialEq, Eq)]
enum State {
    Idle,
    Searching,
    Connected,
    /// The connection has ended, and why.
    Ended(&'static str),
}

/// Lets calibre's answer to the search through the Kindle's firewall, for as
/// long as this lives. `iptables` may have to wait for another program, so it
/// runs on a thread of its own.
struct Firewall {
    close: Option<Sender<()>>,
    closed: Receiver<()>,
}

/// How long leaving waits for the rule to be taken out.
const LEAVING: Duration = Duration::from_millis(500);

impl Firewall {
    fn open(program: &'static str) -> Firewall {
        let (close, wait) = channel::<()>();
        let (done, closed) = channel();
        thread::spawn(move || {
            // One left by an earlier run is taken out first.
            rule(program, "-D");
            rule(program, "-I");
            // Until the other end is gone.
            let _ = wait.recv();
            rule(program, "-D");
            let _ = done.send(());
        });
        Firewall {
            close: Some(close),
            closed,
        }
    }
}

impl Drop for Firewall {
    fn drop(&mut self) {
        self.close = None;
        let _ = self.closed.recv_timeout(LEAVING);
    }
}

fn rule(program: &str, change: &str) {
    // Without the rule calibre is only not found.
    let _ = Command::new(program)
        .args([change, "INPUT", "-i", "wlan0", "-p", "udp", "--dport"])
        .arg(DISCOVERY_PORT.to_string())
        .args(["-j", "ACCEPT"])
        .stderr(Stdio::null())
        .status();
}

/// Only the Kindle has this firewall.
const IPTABLES: &str = if cfg!(target_os = "linux") {
    "iptables"
} else {
    "true"
};

struct Calibre {
    server: Server,
    state: State,
    connection: Option<(Connection, Firewall)>,
    /// The file arriving: its title, the bytes here and in all.
    arriving: Option<(String, u64, u64)>,
    received: u32,
    removed: u32,
    /// When a book last came or went.
    moved: Option<Instant>,
    refused: Option<(String, &'static str)>,
    ask: Option<DeleteRequest>,
    drawn: Instant,
    screen: Retained,
    taps: Vec<(Area, Tap)>,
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
        .take(200)
        .collect()
}

fn size(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / f64::from(1 << 20))
}

fn counted(n: u32, what: &str) -> String {
    if n == 1 {
        format!("1 book {what}")
    } else {
        format!("{n} books {what}")
    }
}

impl Calibre {
    fn build(&self, metrics: ScreenMetrics, wifi: bool) -> Build<Tap> {
        let shape = metrics.screen;
        let screen = ScreenSize::new(shape.width, shape.height, shape.dpi);
        let mut b = Build::new(screen, 0);
        let white = Area::new(0, 0, shape.width, shape.height);
        b.nodes.push(Node::new(white, Kind::Fill(WHITE)));
        let back = b.area(12, 30, 120, 110);
        b.nodes.push(Node::new(
            back,
            Kind::Icon(Icon(&icons::PREVP), screen.s(64)),
        ));
        b.taps.push((back, Tap::Back));
        b.text(
            "Get books from calibre",
            (150, 30, 900, 110),
            56,
            true,
            false,
        );

        if let Some(ask) = &self.ask {
            removal(&mut b, &ask.titles);
            return b;
        }
        let (heading, words) = match self.state {
            _ if !wifi && self.connection.is_none() => (
                "Wi-Fi is off",
                "Turn Wi-Fi on in the quick panel, then come back here.",
            ),
            State::Idle => (
                "Not connected",
                "On your computer, open calibre and choose Connect/share, then Start wireless \
                 device connection. Then tap Connect here.",
            ),
            State::Searching => ("Looking for calibre…", ""),
            State::Connected => ("Connected", "Send books from calibre."),
            State::Ended(why) => ("Not connected", why),
        };
        b.text(heading, (60, 200, 952, 80), 48, true, false);
        note(&mut b, words, (60, 300, 952, 200));
        if let Some((title, done, all)) = &self.arriving {
            b.text("Receiving", (60, 520, 952, 60), 34, false, false);
            b.text(title, (60, 590, 952, 70), 40, true, false);
            let percent = done.saturating_mul(100) / (*all).max(1);
            let line = format!("{} of {} · {percent}%", size(*done), size(*all));
            b.text(&line, (60, 670, 952, 60), 40, false, false);
        }
        if self.received > 0 {
            let line = counted(self.received, "received");
            b.text(&line, (60, 760, 952, 60), 40, false, false);
        }
        if self.removed > 0 {
            let line = counted(self.removed, "removed");
            b.text(&line, (60, 830, 952, 60), 40, false, false);
        }
        if let Some((title, reason)) = &self.refused {
            let line = format!("Not taken: {title}: {reason}.");
            note(&mut b, &line, (60, 910, 952, 160));
        }
        if self.connection.is_some() {
            b.button("Disconnect", false, (286, 1120, 500), Tap::Disconnect);
        } else if wifi {
            b.button("Connect", true, (286, 1120, 500), Tap::Connect);
        } else {
            b.button("Quick panel", true, (286, 1120, 500), Tap::Panel);
        }
        b
    }

    fn render(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let built = self.build(context.metrics, context.shared.wifi);
        self.taps = built.taps;
        self.drawn = Instant::now();
        nodes::render(
            &mut self.screen,
            canvas,
            context.fonts,
            built.screen,
            built.nodes,
        )
    }

    fn connect(&mut self, context: &mut Context) {
        context.shared.network_in_use();
        let folder = context.covers.library.folder();
        let Some(workers) = &context.shared.workers else {
            self.state = State::Ended("calibre cannot be used at this start of Kashkol.");
            return;
        };
        let config = Config {
            folder: folder.to_owned(),
            password: None,
            device_model: "Kindle Paperwhite 4".into(),
            app_version: env!("CARGO_PKG_VERSION").into(),
            cover_height: context.metrics.scale(450).max(1) as u32,
            extensions: EXTENSIONS.iter().map(|&e| e.to_owned()).collect(),
            may_delete: None,
        };
        let firewall = Firewall::open(IPTABLES);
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

    fn close(&mut self, why: &'static str) {
        // Dropping the request says no, and dropping the connection ends it.
        self.ask = None;
        self.arriving = None;
        if self.connection.take().is_some() {
            self.state = State::Ended(why);
        }
    }

    /// Takes what the connection has to tell. True if it is to be shown now.
    fn listen(&mut self, context: &mut Context) -> bool {
        let mut now = false;
        let mut later = false;
        while let Some(notice) = self.connection.as_ref().and_then(|c| c.0.try_next()) {
            context.shared.network_in_use();
            match notice {
                TransferEvent::Searching => {
                    self.state = State::Searching;
                    now = true;
                }
                TransferEvent::Connected => {
                    self.state = State::Connected;
                    now = true;
                }
                TransferEvent::Progress { title, done, size } => {
                    self.arriving = Some((plain(&title), done, size));
                    self.moved = Some(Instant::now());
                    later = true;
                }
                TransferEvent::Received { .. } => {
                    self.received += 1;
                    self.moved = Some(Instant::now());
                    self.arriving = None;
                    context.covers.library.check(false);
                    later = true;
                }
                TransferEvent::Refused { title, reason } => {
                    self.refused = Some((plain(&title), reason));
                    later = true;
                }
                TransferEvent::ConfirmDelete(mut ask) => {
                    ask.titles.iter_mut().for_each(|t| *t = plain(t));
                    self.ask = Some(ask);
                    now = true;
                }
                TransferEvent::Deleted { .. } => {
                    self.removed += 1;
                    self.moved = Some(Instant::now());
                    context.covers.library.check(false);
                    later = true;
                }
                TransferEvent::Done(end) => {
                    context.covers.library.check(false);
                    self.close(words(&end));
                    now = true;
                }
            }
        }
        now || later && self.drawn.elapsed() >= PACE
    }
}

/// Until when a connection keeps the Kindle awake: one that is forgotten
/// ends with sleep.
fn waits_until(touched: Instant, moved: Option<Instant>, minute: Duration) -> Instant {
    moved.map_or(touched, |moved| moved.max(touched)) + minute * WAITS
}

/// Words over several lines, in dark grey.
fn note(b: &mut Build<Tap>, words: &str, (x, y, w, h): (i32, i32, i32, i32)) {
    if !words.is_empty() {
        let kind = Kind::Note {
            text: words.into(),
            centred: false,
        };
        let area = b.area(x, y, w, h);
        b.nodes.push(Node::new(area, kind));
    }
}

/// The question before books are removed.
fn removal(b: &mut Build<Tap>, titles: &[String]) {
    let heading = if titles.len() == 1 {
        "calibre asks to delete 1 book".to_owned()
    } else {
        format!("calibre asks to delete {} books", titles.len())
    };
    b.text(&heading, (60, 200, 952, 80), 48, true, false);
    for (i, title) in titles.iter().take(NAMED).enumerate() {
        b.text(title, (60, 320 + 90 * i as i32, 952, 80), 40, false, false);
    }
    if titles.len() > NAMED {
        let more = format!("and {} more", titles.len() - NAMED);
        b.text(
            &more,
            (60, 320 + 90 * NAMED as i32, 952, 80),
            40,
            false,
            false,
        );
    }
    b.button("Keep", true, (60, 1120, 461), Tap::Answer(false));
    b.button("Delete", false, (551, 1120, 461), Tap::Answer(true));
}

impl Screen for Calibre {
    fn stays_awake(&self, touched: Instant, minute: Duration) -> Option<Instant> {
        self.connection.as_ref()?;
        Some(waits_until(touched, self.moved, minute))
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        // What came while another screen was in front.
        self.listen(context);
        self.screen.forget();
        self.render(canvas, context);
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.render(canvas, context)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let tap = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        let Some(&(_, tap)) = tap else {
            return ScreenRequest::Nothing;
        };
        match tap {
            Tap::Back => {
                self.close("Disconnected.");
                return ScreenRequest::Back;
            }
            Tap::Connect if context.shared.wifi => self.connect(context),
            Tap::Connect => {}
            Tap::Disconnect => {
                // What was done so far is still looked for in the library.
                context.covers.library.check(false);
                self.close("Disconnected.");
            }
            Tap::Panel => return ScreenRequest::Open(ScreenName::QuickPanel),
            Tap::Answer(delete) => {
                if let Some(ask) = self.ask.take() {
                    ask.answer(delete);
                }
            }
        }
        ScreenRequest::Update(Refresh::Partial)
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        if event.is::<WorkerAnswered>() && self.listen(context) {
            ScreenRequest::Update(Refresh::Partial)
        } else {
            ScreenRequest::Nothing
        }
    }

    fn save_now(&mut self) {
        self.close("Disconnected, as the Kindle went to sleep.");
    }

    fn free_memory(&mut self) {
        self.screen.forget();
    }
}

/// The screen for one server.
pub fn screen(server: Server) -> Box<dyn Screen> {
    Box::new(Calibre {
        server,
        state: State::Idle,
        connection: None,
        arriving: None,
        received: 0,
        removed: 0,
        moved: None,
        refused: None,
        ask: None,
        drawn: Instant::now(),
        screen: Retained::default(),
        taps: Vec::new(),
    })
}

/// Looks for calibre on the local network, once Connect is tapped.
pub fn open(_context: &mut Context) -> Option<Box<dyn Screen>> {
    Some(screen(Server::Discover))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_firewall_holds_up_neither_opening_nor_leaving() {
        use std::os::unix::fs::PermissionsExt;
        let file = std::env::temp_dir().join(format!("kashkol-slow-{}", std::process::id()));
        std::fs::write(&file, "#!/bin/sh\nexec sleep 3\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        let program: &'static str = file.to_str().unwrap().to_owned().leak();
        let start = Instant::now();
        let firewall = Firewall::open(program);
        assert!(start.elapsed() < LEAVING);
        drop(firewall);
        assert!(start.elapsed() < LEAVING * 3);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn a_connection_waits_from_the_last_touch_or_book() {
        let (minute, now) = (Duration::from_secs(60), Instant::now());
        let later = now + minute * 20;
        assert_eq!(waits_until(now, None, minute), now + minute * 30);
        assert_eq!(waits_until(now, Some(later), minute), later + minute * 30);
        assert_eq!(waits_until(later, Some(now), minute), later + minute * 30);
        // Not connected, it asks for nothing.
        assert!(screen(Server::Discover).stays_awake(now, minute).is_none());
    }

    #[test]
    fn a_removal_is_asked_about_by_name() {
        let metrics = ScreenMetrics::compute(crate::layout::ScreenShape::PW4);
        let screen = ScreenSize::new(
            metrics.screen.width,
            metrics.screen.height,
            metrics.screen.dpi,
        );
        let mut b = Build::new(screen, 0);
        removal(&mut b, &vec!["A book".to_owned(); 9]);
        let taps: Vec<Tap> = b.taps.iter().map(|t| t.1).collect();
        assert_eq!(taps, [Tap::Answer(false), Tap::Answer(true)]);
        let said = format!("{:?}", b.nodes);
        assert!(said.contains("delete 9 books") && said.contains("and 3 more"));
    }

    #[test]
    fn endings_are_said_in_plain_words_and_titles_kept_to_a_line() {
        let full = Error::Files(std::io::Error::from(ErrorKind::StorageFull));
        assert_eq!(words(&Err(full)), "The Kindle’s storage is full.");
        assert_eq!(words(&Ok(End::Ejected)), "calibre ejected the Kindle.");
        assert_eq!(plain("a\nb\u{1}"), "ab");
        assert_eq!(counted(1, "received"), "1 book received");
    }
}
