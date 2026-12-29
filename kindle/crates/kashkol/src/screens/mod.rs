//! The frame's interface to a screen. The library is the first screen; others
//! are pushed onto it and popped again, and what a popped one holds is freed by
//! dropping it.
//!
//! A screen that names an [`Screen::area`] is drawn over what is below it, which
//! is kept and put back when it closes, without being drawn again. It gets every
//! touch, also those outside its area; a tap there that it answers with
//! `Nothing` closes it.

pub mod appearance;
pub mod book_search;
use crate::bookmarks;
pub mod busy;
pub mod calibre;
pub mod chooser;
pub mod collections;
pub mod contents;
pub mod details;
pub use crate::hardware;
pub mod highlights;
mod inbook;
pub mod library;
use crate::library_update;
pub mod links;
pub mod logo;
mod nodes;
pub mod note;
pub mod opening;
pub mod overlay;
pub mod pages;
pub mod panel;
pub mod preparing;
pub mod reading;
pub mod registry;
mod rows;
pub mod search;
pub mod settings;
pub use crate::settings_data;
mod shared;
pub mod sleep;
use crate::ssh_switch as ssh;
pub mod statistics;
pub mod test_page;
pub mod toolbar;
pub mod untested;
mod view_sheet;
pub mod wifi;
pub mod words;

use std::any::Any;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub use registry::ScreenName;
pub(crate) use shared::draw_with_ui;
pub use shared::{Fixed, LayoutState, Message, Post, Shared, ShownBook, Sources, WorkerAnswered};

use ui::icons::{self, Icon};
use ui::parts::{TitleButton, title_nodes};
use ui::size::{self, line, text};
use ui::widgets::{Kind, Node, ScreenSize, StatusBar};

use crate::canvas::{BLACK, Canvas, Rect};
use crate::cover_cache::CoverCache;
use crate::gesture_actions::{Action, InFront};
use crate::layout::ScreenMetrics;
use crate::screens::settings::{battery, clock_and_date, now};
use crate::text::{Fonts, Style};

/// How the panel should show a new picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// Quick, for the interface.
    Partial,
    /// A turned page.
    Page,
    /// Flashing, clears ghosts.
    Full,
    /// DU: quick, but it can only show black and white, and grey comes out
    /// broken. Never for an area with grey in it, so never for one with text,
    /// whose edges are grey.
    Fast,
}

/// What a touch or an event asks for.
pub enum ScreenRequest {
    Nothing,
    /// Everything visible is drawn again.
    Redraw(Refresh),
    /// Only this screen changed: [`Screen::update`] draws it.
    Update(Refresh),
    /// Another screen over this one.
    Push(Box<dyn Screen>),
    /// Another screen instead of this one.
    Replace(Box<dyn Screen>),
    /// A screen by name.
    Open(ScreenName),
    /// Read this book.
    Read(PathBuf),
    /// Read this book from a place in it, without moving the saved one.
    ReadAt(PathBuf, String),
    /// Read this book, all of it laid out before it is shown.
    ReadWhole(PathBuf),
    /// Close this screen.
    Back,
    /// Close this one too, and give the tap at this place to the one under it,
    /// with one refresh for both.
    CloseAndTap(i32, i32),
    /// Close all of them, back to the library.
    Home,
    /// End the app.
    Exit,
}

impl std::fmt::Debug for ScreenRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScreenRequest::Nothing => f.write_str("Nothing"),
            ScreenRequest::Redraw(r) => write!(f, "Redraw({r:?})"),
            ScreenRequest::Update(r) => write!(f, "Update({r:?})"),
            ScreenRequest::Push(_) => f.write_str("Push"),
            ScreenRequest::Replace(_) => f.write_str("Replace"),
            ScreenRequest::Open(p) => write!(f, "Open({p:?})"),
            ScreenRequest::Read(p) => write!(f, "Read({})", p.display()),
            ScreenRequest::ReadAt(p, at) => write!(f, "ReadAt({}, {at})", p.display()),
            ScreenRequest::ReadWhole(p) => write!(f, "ReadWhole({})", p.display()),
            ScreenRequest::Back => f.write_str("Back"),
            ScreenRequest::CloseAndTap(x, y) => write!(f, "Under({x}, {y})"),
            ScreenRequest::Home => f.write_str("Home"),
            ScreenRequest::Exit => f.write_str("Exit"),
        }
    }
}

/// A screen to be shown is equal to none.
impl PartialEq for ScreenRequest {
    fn eq(&self, other: &ScreenRequest) -> bool {
        match (self, other) {
            (ScreenRequest::Nothing, ScreenRequest::Nothing)
            | (ScreenRequest::Back, ScreenRequest::Back)
            | (ScreenRequest::Home, ScreenRequest::Home)
            | (ScreenRequest::Exit, ScreenRequest::Exit) => true,
            (ScreenRequest::CloseAndTap(a, b), ScreenRequest::CloseAndTap(c, d)) => {
                (a, b) == (c, d)
            }
            (ScreenRequest::Redraw(a), ScreenRequest::Redraw(b)) => a == b,
            (ScreenRequest::Update(a), ScreenRequest::Update(b)) => a == b,
            (ScreenRequest::Open(a), ScreenRequest::Open(b)) => a == b,
            (ScreenRequest::Read(a), ScreenRequest::Read(b))
            | (ScreenRequest::ReadWhole(a), ScreenRequest::ReadWhole(b)) => a == b,
            _ => false,
        }
    }
}

/// Facts shown on the test page.
#[derive(Clone, Debug, Default)]
pub struct TestPageFacts {
    pub mode: String,
    pub memory: String,
    pub screen: String,
    pub start_ms: Option<u64>,
    pub first_screen_ms: Option<u64>,
    pub scroll_ms: Option<u64>,
    pub full_ms: Option<u64>,
    pub touch: Option<(i32, i32)>,
}

pub struct Context<'a> {
    pub fonts: &'a mut Fonts,
    pub covers: &'a mut CoverCache,
    pub facts: &'a TestPageFacts,
    pub metrics: ScreenMetrics,
    pub shared: &'a mut Shared,
    /// The open book, for a screen over its pages.
    pub book: Option<&'a mut dyn ShownBook>,
}

impl Context<'_> {
    /// A text style whose size is given for 300 ppi.
    pub fn style(&self, px: i32) -> Style {
        Style::own(self.metrics.scale(px) as f32)
    }

    pub fn whole(&self) -> Rect {
        Rect::new(0, 0, self.metrics.screen.width, self.metrics.screen.height)
    }
}

pub trait Screen {
    /// Draws the screen. The canvas is white, or, for a screen with an area,
    /// holds what is below.
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context);

    /// The part of the screen it covers, if not all of it.
    fn area(&self, _layout: &ScreenMetrics) -> Option<Rect> {
        None
    }

    /// Draws what changed since it was last drawn, and says where.
    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.draw(canvas, context);
        vec![
            self.area(&context.metrics)
                .unwrap_or_else(|| context.whole()),
        ]
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest;

    /// How long the finger must rest before [`Screen::rested`], if something
    /// was left to draw, so that it does not hold up what is typed.
    fn resting(&self) -> Option<std::time::Duration> {
        None
    }

    fn rested(&mut self, _canvas: &mut Canvas, _context: &mut Context) -> Vec<Rect> {
        Vec::new()
    }

    /// A finger held still, and still down.
    fn hold(&mut self, _x: i32, _y: i32, _context: &mut Context) -> ScreenRequest {
        ScreenRequest::Nothing
    }

    /// It moves, after a hold.
    fn drag(&mut self, _x: i32, _y: i32, _context: &mut Context) -> ScreenRequest {
        ScreenRequest::Nothing
    }

    /// It is lifted, after a hold.
    fn lift(&mut self, _x: i32, _y: i32, _context: &mut Context) -> ScreenRequest {
        ScreenRequest::Nothing
    }

    /// A finger that moved and was let go, from one point to another. `None`
    /// leaves it to [`Screen::swipe`] or [`Screen::side`].
    fn slide(
        &mut self,
        _from: (i32, i32),
        _to: (i32, i32),
        _context: &mut Context,
    ) -> Option<ScreenRequest> {
        None
    }

    /// A finger still down, that came down at `from` and is now at `to`: held
    /// before it moved or not. `None` if nothing here goes along with it.
    fn follow(
        &mut self,
        _from: (i32, i32),
        _to: (i32, i32),
        _context: &mut Context,
    ) -> Option<ScreenRequest> {
        None
    }

    /// Told after every event whether the screen is in front, so that a book
    /// can count the time its pages are read.
    fn set_visible(&mut self, _visible: bool, _context: &mut Context) {}

    /// Whether something is under way that the Kindle's sleep would break.
    fn stays_awake(&self, _touched: Instant, _minute: Duration) -> Option<Instant> {
        None
    }

    /// Whether something is under way for which Wi-Fi must stay as it is.
    fn needs_wifi(&self) -> bool {
        false
    }
    fn is_quick_panel(&self) -> bool {
        false
    }

    /// What is in front, for the meaning of a gesture.
    fn in_front(&self) -> InFront {
        InFront::Other
    }

    /// Does what a gesture means. `None` if it is not this screen's to do.
    fn carry_out(&mut self, _action: Action, _context: &mut Context) -> Option<ScreenRequest> {
        None
    }

    /// A swipe up or down; negative is upwards.
    fn swipe(&mut self, _dy: i32, _context: &mut Context) -> ScreenRequest {
        ScreenRequest::Nothing
    }

    /// A sideways swipe; negative is leftwards.
    fn swipe_sideways(&mut self, _dx: i32, _context: &mut Context) -> ScreenRequest {
        ScreenRequest::Nothing
    }

    /// A result from another thread: see [`Post`] and [`WorkerAnswered`].
    /// Screens below the top one get it too, but what they ask for is ignored.
    fn event(&mut self, _event: &dyn Any, _context: &mut Context) -> ScreenRequest {
        ScreenRequest::Nothing
    }

    /// Writes what must not be lost: before sleep, before the end and when
    /// it closes.
    fn save_now(&mut self) {}

    /// Frees what can be had again, before sleep.
    fn free_memory(&mut self) {}

    /// Whether there is deferred work.
    fn has_idle_work(&self) -> bool {
        false
    }

    /// Whether what the work has drawn so far is worth showing before all of
    /// it is done.
    fn has_partial_picture(&mut self) -> bool {
        false
    }

    /// Does one small piece of deferred work and says what it drew. It is shown
    /// when the screen is no longer busy.
    fn do_idle_work(&mut self, _canvas: &mut Canvas, _context: &mut Context) -> Vec<Rect> {
        Vec::new()
    }

    /// The book, if this is the screen reading it.
    fn book(&mut self) -> Option<&mut dyn ShownBook> {
        None
    }
}

/// The Exit and Back buttons: their top, height and width, and how far from
/// their side of the screen.
const CORNER_TOP: i32 = 18;
const CORNER_HIGH: i32 = 74;
const EXIT_WIDE: i32 = 156;
const EXIT_FROM_RIGHT: i32 = 180;
const BACK_WIDE: i32 = 120;
const BACK_LEFT: i32 = 12;
/// The title of the bar at the top of the screens without a status line.
const BAR_TITLE: i32 = 46;
/// The arrow beside a page's title, under the status line.
const HEAD_BACK_DOWN: i32 = 3;

/// The Exit button, at the top right of every screen.
pub fn exit_area(metrics: &ScreenMetrics) -> Rect {
    let s = |v| metrics.scale(v);
    let x = metrics.screen.width - s(EXIT_FROM_RIGHT);
    Rect::new(x, s(CORNER_TOP), s(EXIT_WIDE), s(CORNER_HIGH))
}

/// The Back button, at the top left.
pub fn back_area(metrics: &ScreenMetrics) -> Rect {
    let s = |v| metrics.scale(v);
    Rect::new(s(BACK_LEFT), s(CORNER_TOP), s(BACK_WIDE), s(CORNER_HIGH))
}

fn theirs(area: Rect) -> ui::canvas::Rect {
    ui::canvas::Rect::new(area.x, area.y, area.w, area.h)
}

/// Draws components of the `ui` crate over what is on the canvas.
pub fn components(canvas: &mut Canvas, context: &mut Context, nodes: Vec<Node>) {
    let shape = context.metrics.screen;
    let screen = ScreenSize::new(shape.width, shape.height, shape.dpi);
    nodes::render(
        &mut Default::default(),
        canvas,
        context.fonts,
        screen,
        nodes,
    );
}

/// A button as the app's own screens have them: bold, the filled one larger.
pub fn button_node(area: Rect, label: &str, filled: bool) -> Node {
    let kind = Kind::Strong {
        label: label.into(),
        filled,
        px: if filled { text::BODY } else { text::CHIP },
    };
    Node::new(theirs(area), kind)
}

/// The bar at the top of a screen: the title from `left` and the way out of it,
/// which is the arrow at [`back_area`] with `back`, and else Exit.
pub fn top_bar(canvas: &mut Canvas, context: &mut Context, title: &str, left: i32, back: bool) {
    let metrics = context.metrics;
    let exit = exit_area(&metrics);
    let foot = metrics.header() - line::RULE;
    let mut nodes = vec![Node::new(
        ui::canvas::Rect::new(0, foot, metrics.screen.width, line::THIN),
        Kind::Fill(BLACK),
    )];
    if !title.is_empty() {
        let area = ui::canvas::Rect::new(left, 0, exit.x - left, foot);
        let kind = Kind::Text {
            text: title.into(),
            px: BAR_TITLE,
            bold: true,
            centred: false,
            lines: 1,
        };
        nodes.push(Node::new(area, kind));
    }
    if !back {
        nodes.push(button_node(exit, "Exit", false));
    }
    if back {
        let arrow = Kind::Icon(Icon(&icons::PREVP), metrics.scale(size::icon::ARROW));
        nodes.push(Node::new(theirs(back_area(&metrics)), arrow));
    }
    components(canvas, context, nodes);
}

/// The status line at the top: a tap or a swipe down on it opens the panel.
pub const STATUS: i32 = size::height::STATUS;

pub fn draw_status_bar(canvas: &mut Canvas, context: &mut Context) {
    let metrics = context.metrics;
    let (now, charge) = match context.shared.fixed {
        Some(fixed) => (fixed.time, fixed.battery),
        None => (now(), battery()),
    };
    let (time, _) = clock_and_date(now, &context.shared.settings);
    let (percent, charging) = charge.unwrap_or((0, false));
    let status = StatusBar {
        time,
        date: None,
        wifi: icons::wifi(
            context.shared.wifi,
            false,
            false,
            context.shared.bars().into(),
        ),
        battery: charge.map_or_else(String::new, |(p, _)| format!("{p}%")),
        battery_icon: icons::battery(i64::from(percent), charging),
    };
    let area = Rect::new(0, 0, metrics.screen.width, metrics.scale(STATUS));
    components(
        canvas,
        context,
        vec![Node::new(theirs(area), Kind::Status(status))],
    );
}

/// The way back of a page with a status line: beside its title, under it.
pub fn head_back_area(metrics: &ScreenMetrics) -> Rect {
    let s = |v| metrics.scale(v);
    let side = s(size::height::TOUCH);
    Rect::new(s(size::EDGE), s(STATUS + HEAD_BACK_DOWN), side, side)
}

/// The status line, the arrow back and the title of a page. What the page
/// holds starts at [`PAGE_TOP`].
pub fn page_head(canvas: &mut Canvas, context: &mut Context, title: &str) {
    draw_status_bar(canvas, context);
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let shape = metrics.screen;
    let screen = ScreenSize::new(shape.width, shape.height, shape.dpi);
    let (back, words) = title_nodes(screen, s(STATUS), title, Some(TitleButton::Back), 0);
    let nodes = back.into_iter().chain([words]).collect();
    components(canvas, context, nodes);
}

/// Where a page's own things start.
pub const PAGE_TOP: i32 = STATUS + size::height::TITLE_BAR;
