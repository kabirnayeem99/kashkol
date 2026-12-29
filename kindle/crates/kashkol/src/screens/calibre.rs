//! Receiving books from calibre over Wi-Fi. Nothing is connected until the
//! user taps Connect, a removal calibre asks for is carried out only after a
//! yes, and leaving the screen closes the connection.

use std::any::Any;
use std::time::{Duration, Instant};

use kashkol_services::calibre::Server;
use ui::canvas::Rect as Area;
use ui::draw::Retained;
use ui::icons::{self, Icon};
use ui::parts::Lead;
use ui::size::{self, text};
use ui::widgets::ScreenSize;

use crate::calibre_transfer::{COVER_HIGH, State, Transfer};
use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::nodes::{self, Build};
use crate::screens::{Context, Refresh, Screen, ScreenName, ScreenRequest, WorkerAnswered};

/// Progress is drawn no more often than this.
const PACE: Duration = Duration::from_secs(1);
/// How many titles of a removal are named.
const NAMED: usize = 6;
const BYTES_A_MB: u64 = 1 << 20;
const PER_CENT: u64 = 100;
/// Down the page: what the connection does and how to go on.
const STATE: i32 = 204;
const EXPLAIN: i32 = 300;
const EXPLAIN_HIGH: i32 = 180;
/// The file arriving, then what has come and gone.
const RECEIVING: i32 = 520;
const ARRIVING: i32 = 595;
const SO_FAR: i32 = 670;
const RECEIVED: i32 = 760;
const REMOVED: i32 = 830;
const REFUSED: i32 = 910;
/// The titles asked about, each this far under the one before.
const NAMES: i32 = 320;
const NAME_APART: i32 = 90;
/// The buttons, and the width of one that stands alone.
const BUTTONS: i32 = 1120;
const ONE_BUTTON: i32 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tap {
    Back,
    Connect,
    Disconnect,
    Panel,
    Answer(bool),
}

struct Calibre {
    transfer: Transfer,
    drawn: Instant,
    screen: Retained,
    taps: Vec<(Area, Tap)>,
}

fn size(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / BYTES_A_MB as f64)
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
        let mut b = Build::page(screen);
        b.title_bar("Get books from calibre", Lead::Back(Tap::Back));
        let transfer = &self.transfer;
        if let Some(ask) = &transfer.ask {
            removal(&mut b, &ask.titles);
            return b;
        }
        let (heading, words) = match transfer.state {
            _ if !wifi && !transfer.connected() => (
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
        line(&mut b, heading, STATE, text::TITLE, true);
        b.note(
            words,
            (size::MARGIN, EXPLAIN, size::INSIDE, EXPLAIN_HIGH),
            false,
        );
        if let Some((title, done, all)) = &transfer.arriving {
            line(&mut b, "Receiving", RECEIVING, text::MINOR, false);
            line(&mut b, title, ARRIVING, text::BODY, true);
            let percent = done.saturating_mul(PER_CENT) / (*all).max(1);
            let so_far = format!("{} of {} · {percent}%", size(*done), size(*all));
            line(&mut b, &so_far, SO_FAR, text::BODY, false);
        }
        if transfer.received > 0 {
            let said = counted(transfer.received, "received");
            line(&mut b, &said, RECEIVED, text::BODY, false);
        }
        if transfer.removed > 0 {
            let said = counted(transfer.removed, "removed");
            line(&mut b, &said, REMOVED, text::BODY, false);
        }
        if let Some((title, reason)) = &transfer.refused {
            let said = format!("Not taken: {title}: {reason}.");
            b.note(
                &said,
                (size::MARGIN, REFUSED, size::INSIDE, EXPLAIN_HIGH),
                false,
            );
        }
        let x = (size::PAGE - ONE_BUTTON) / 2;
        let at = (x, BUTTONS, ONE_BUTTON);
        if transfer.connected() {
            b.button("Disconnect", false, at, Tap::Disconnect);
            b.with_icon(Icon(&icons::PLUG_OFF));
        } else if wifi {
            b.button("Connect", true, at, Tap::Connect);
            b.with_icon(Icon(&icons::PLUG));
        } else {
            b.button("Quick panel", true, at, Tap::Panel);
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

    /// True if what was heard is to be shown now.
    fn listen(&mut self, context: &mut Context) -> bool {
        let heard = self
            .transfer
            .listen(context.shared, &mut context.covers.library);
        heard.now || heard.later && self.drawn.elapsed() >= PACE
    }
}

/// One line between the margins.
fn line(b: &mut Build<Tap>, words: &str, y: i32, px: i32, bold: bool) {
    let area = (size::MARGIN, y, size::INSIDE, text::line(px));
    b.text(words, area, px, bold, false);
}

/// The question before books are removed.
fn removal(b: &mut Build<Tap>, titles: &[String]) {
    let heading = if titles.len() == 1 {
        "calibre asks to delete 1 book".to_owned()
    } else {
        format!("calibre asks to delete {} books", titles.len())
    };
    line(b, &heading, STATE, text::TITLE, true);
    let row = |i: usize| NAMES + NAME_APART * i as i32;
    for (i, title) in titles.iter().take(NAMED).enumerate() {
        line(b, title, row(i), text::BODY, false);
    }
    if titles.len() > NAMED {
        let more = format!("and {} more", titles.len() - NAMED);
        line(b, &more, row(NAMED), text::BODY, false);
    }
    b.button_pair(
        BUTTONS,
        [
            ("Keep", true, Tap::Answer(false)),
            ("Delete", false, Tap::Answer(true)),
        ],
    );
    b.last_icons(&[Icon(&icons::CHECK), Icon(&icons::TRASH)]);
}

impl Screen for Calibre {
    fn stays_awake(&self, touched: Instant, minute: Duration) -> Option<Instant> {
        self.transfer.stays_awake(touched, minute)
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
                self.transfer.close("Disconnected.");
                return ScreenRequest::Back;
            }
            Tap::Connect if context.shared.wifi => {
                let cover = context.metrics.scale(COVER_HIGH).max(1) as u32;
                let library = &context.covers.library;
                self.transfer.connect(context.shared, library, cover);
            }
            Tap::Connect => {}
            Tap::Disconnect => {
                // What was done so far is still looked for in the library.
                context.covers.library.check(false);
                self.transfer.close("Disconnected.");
            }
            Tap::Panel => return ScreenRequest::Open(ScreenName::QuickPanel),
            Tap::Answer(delete) => self.transfer.answer(delete),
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
        self.transfer
            .close("Disconnected, as the Kindle went to sleep.");
    }

    fn free_memory(&mut self) {
        self.screen.forget();
    }
}

/// The screen for one server.
pub fn screen(server: Server) -> Box<dyn Screen> {
    Box::new(Calibre {
        transfer: Transfer::new(server),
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
    fn one_book_is_counted_as_one() {
        assert_eq!(counted(1, "received"), "1 book received");
    }
}
