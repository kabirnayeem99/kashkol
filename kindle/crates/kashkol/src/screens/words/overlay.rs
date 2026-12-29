//! What lies over the page while words are selected: the bar with what can be
//! done with them, and the question before a highlight is deleted.

use ui::data::{Data, Key, Value};
use ui::parts::{self, Arrange, Choice as Choice_, DialogLayout, sign};
use ui::size::line;
use ui::ui::Retained;
use ui::widgets::{Kind, Node, corner};

use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::{Context, draw_with_ui};

/// The bar's distance from the sides of the screen, and from the top and foot
/// of the page.
const BAR_SIDE: i32 = 20;
const BAR_FROM_EDGE: i32 = 32;
/// The height of one row of words, and of two.
const BAR_ROW: i32 = 110;
const BAR_TWO_ROWS: i32 = 2 * BAR_ROW;
/// Room under the last line selected for its handle.
const HANDLE_ROOM: i32 = 28;
/// How far above and below the bar a finger still counts as on it.
const TOUCH_MORE: i32 = 20;
/// Thickness of the pale lines between words, and how far they stop short.
const DIVIDER: i32 = 3;
const DIVIDER_SHORT: i32 = 24;
/// The room between a word and the edge of its cell.
const CELL_PAD: i32 = 4;
/// The offer of a note, its cross and the cross's icon.
const OFFER_WIDE: i32 = 440;
const CROSS_WIDE: i32 = 120;
const CROSS_ICON: i32 = 48;

struct NoData;

impl Data for NoData {
    fn get(&self, _: Key) -> Value<'_> {
        Value::None
    }

    fn set(&mut self, _: Key, _: Value<'_>) {}
}

pub fn screen_size(metrics: &ScreenMetrics) -> ui::widgets::ScreenSize {
    let shape = metrics.screen;
    ui::widgets::ScreenSize::new(shape.width, shape.height, shape.dpi)
}

/// Draws nodes of the `ui` crate over what is on the canvas.
pub fn render(
    canvas: &mut Canvas,
    context: &mut Context,
    nodes: impl FnOnce(&mut Fonts) -> Vec<Node>,
) {
    let screen = screen_size(&context.metrics);
    draw_with_ui(canvas, context.fonts, |canvas, fonts| {
        let nodes = nodes(fonts);
        Retained::default().render(
            screen,
            canvas,
            fonts,
            &NoData,
            nodes,
            ui::ui::Refresh::Normal,
        );
    });
}

type Fonts = ui::text::Fonts;

pub fn theirs(r: Rect) -> ui::canvas::Rect {
    ui::canvas::Rect::new(r.x, r.y, r.w, r.h)
}

pub fn ours(r: ui::canvas::Rect) -> Rect {
    Rect::new(r.x, r.y, r.w, r.h)
}

fn text(area: Rect, text: &str, px: i32, bold: bool) -> Node {
    let kind = Kind::Text {
        text: text.to_owned(),
        px,
        bold,
        centred: true,
        lines: 1,
    };
    Node::new(theirs(area), kind)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Highlight,
    Note,
    Dictionary,
    Search,
    Copy,
}

/// The bar as it is drawn: two rows of words over a highlight, one over other
/// words.
pub fn bar(metrics: &ScreenMetrics, page: Rect, selected: &[Rect], highlighted: bool) -> Rect {
    let s = |v| metrics.scale(v);
    let width = metrics.screen.width - 2 * s(BAR_SIDE);
    let high = s(if highlighted { BAR_TWO_ROWS } else { BAR_ROW });
    let top = Rect::new(s(BAR_SIDE), page.y + s(BAR_FROM_EDGE), width, high);
    // With room for the handle under the last line
    let covered = selected
        .iter()
        .any(|b| b.y < top.y + top.h + s(HANDLE_ROOM));
    if !covered {
        return top;
    }
    Rect::new(
        top.x,
        page.y + page.h - s(BAR_FROM_EDGE) - top.h,
        top.w,
        top.h,
    )
}

/// Where a finger counts as on the bar: somewhat more than is drawn.
pub fn touch(metrics: &ScreenMetrics, bar: Rect) -> Rect {
    let more = metrics.scale(TOUCH_MORE);
    Rect::new(bar.x, bar.y - more, bar.w, bar.h + 2 * more)
}

/// The words of the bar, each with its cell.
pub fn cells(bar: Rect, highlighted: bool, note: bool) -> Vec<(Choice, &'static str, Rect)> {
    let row = |words: &[(Choice, &'static str)], y: i32, high: i32| {
        let each = bar.w / words.len() as i32;
        let cell = |(i, &(choice, word)): (i32, &(Choice, &'static str))| {
            (choice, word, Rect::new(bar.x + i * each, y, each, high))
        };
        (0..).zip(words).map(cell).collect::<Vec<_>>()
    };
    let others = [
        (Choice::Dictionary, "Dictionary"),
        (Choice::Search, "Search"),
        (Choice::Copy, "Copy"),
    ];
    if !highlighted {
        let mut all = vec![(Choice::Highlight, "Highlight")];
        all.extend(others);
        return row(&all, bar.y, bar.h);
    }
    let own = [
        (Choice::Highlight, "Remove"),
        (Choice::Note, if note { "Edit note" } else { "Add note" }),
    ];
    let half = bar.h / 2;
    let mut all = row(&own, bar.y, half);
    all.extend(row(&others, bar.y + half, bar.h - half));
    all
}

/// The word under a finger that is on the bar.
pub fn choice(bar: Rect, highlighted: bool, x: i32, y: i32) -> Choice {
    let x = x.clamp(bar.x, bar.x + bar.w - 1);
    let y = y.clamp(bar.y, bar.y + bar.h - 1);
    cells(bar, highlighted, false)
        .into_iter()
        // What rounding leaves at the right is the last word's.
        .rfind(|(_, _, c)| c.y <= y && y < c.y + c.h && c.x <= x)
        .map_or(Choice::Copy, |(choice, ..)| choice)
}

pub const LABEL_PX: i32 = 42;

fn panel(metrics: &ScreenMetrics, area: Rect) -> Node {
    let kind = Kind::Box {
        radius: metrics.scale(corner::BOX),
        border: metrics.scale(line::RULE).max(1),
        ink: ui::canvas::BLACK,
    };
    Node::new(theirs(area), kind)
}

fn divider(area: Rect) -> Node {
    Node::new(theirs(area), Kind::Fill(ui::canvas::PALE))
}

pub fn draw_bar(
    canvas: &mut Canvas,
    context: &mut Context,
    bar: Rect,
    highlighted: bool,
    note: bool,
) {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let mut nodes = vec![panel(&metrics, bar)];
    if highlighted {
        let short = s(DIVIDER_SHORT);
        let across = bar.w - 2 * short;
        let line = Rect::new(bar.x + short, bar.y + bar.h / 2, across, s(DIVIDER).max(1));
        nodes.push(divider(line));
    }
    for (_, label, cell) in cells(bar, highlighted, note) {
        if cell.x > bar.x {
            let short = s(DIVIDER_SHORT);
            let line = Rect::new(
                cell.x,
                cell.y + short,
                s(DIVIDER).max(1),
                cell.h - 2 * short,
            );
            nodes.push(divider(line));
        }
        let inside = Rect::new(
            cell.x + s(CELL_PAD),
            cell.y,
            cell.w - s(2 * CELL_PAD),
            cell.h,
        );
        nodes.push(text(inside, label, LABEL_PX, true));
    }
    render(canvas, context, |_| nodes);
}

/// The offer of a note on words just highlighted: where it is drawn, and its
/// cross.
pub fn offer(metrics: &ScreenMetrics, bar: Rect) -> (Rect, Rect) {
    let s = |v| metrics.scale(v);
    let wide = s(OFFER_WIDE);
    let area = Rect::new(bar.x + (bar.w - wide) / 2, bar.y, wide, s(BAR_ROW));
    let cross = s(CROSS_WIDE);
    let cross = Rect::new(area.x + area.w - cross, area.y, cross, area.h);
    (area, cross)
}

pub fn draw_offer(canvas: &mut Canvas, context: &mut Context, bar: Rect) {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let (area, cross) = offer(&metrics, bar);
    let pad = s(CELL_PAD);
    let words = Rect::new(area.x + pad, area.y, area.w - cross.w - pad, area.h);
    let short = s(DIVIDER_SHORT);
    let line = Rect::new(
        cross.x,
        area.y + short,
        s(DIVIDER).max(1),
        area.h - 2 * short,
    );
    let close = Kind::Icon(ui::icons::Icon(&ui::icons::CLOSE), s(CROSS_ICON));
    let mut add = text(words, "Add note", LABEL_PX, true);
    add.icon = sign("Note");
    let nodes = vec![
        panel(&metrics, area),
        add,
        divider(line),
        Node::new(theirs(cross), close),
    ];
    render(canvas, context, |_| nodes);
}

/// What is asked over the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    /// Whether a highlight is to go.
    Delete { has_note: bool },
    /// Of a held row of the list: its note, or away with the highlight.
    Held { has_note: bool },
    /// Whether typed words are to go.
    Discard,
}

fn lay(metrics: &ScreenMetrics, fonts: &mut Fonts, asked: Question) -> DialogLayout {
    let choice = |label, strong, icon| Choice_ {
        label,
        strong,
        icon,
    };
    let cancel = || choice("Cancel", false, sign("Cancel"));
    let delete = || choice("Delete", true, sign("Delete"));
    let (title, body, choices, arrange) = match asked {
        Question::Delete { has_note } => (
            "Delete this highlight?",
            if has_note {
                "Its note is deleted too."
            } else {
                ""
            },
            vec![cancel(), delete()],
            Arrange::SideBySide,
        ),
        Question::Held { has_note } => {
            let write = if has_note { "Edit note" } else { "Add note" };
            (
                "This highlight",
                if has_note {
                    "Delete takes its note too."
                } else {
                    ""
                },
                vec![cancel(), choice(write, false, sign("Note")), delete()],
                // Three do not fit beside each other with their icons.
                Arrange::Stacked,
            )
        }
        Question::Discard => (
            "Discard changes?",
            "",
            vec![
                choice("Keep writing", false, sign("Note")),
                choice("Discard", true, sign("Delete")),
            ],
            Arrange::SideBySide,
        ),
    };
    parts::dialog(screen_size(metrics), fonts, title, body, &choices, arrange)
}

/// The box of a question.
pub fn question_area(metrics: &ScreenMetrics, fonts: &mut Fonts, asked: Question) -> Rect {
    ours(lay(metrics, fonts, asked).area)
}

/// Its choices, the one that changes nothing first and the one that deletes
/// last.
pub fn buttons(metrics: &ScreenMetrics, fonts: &mut Fonts, asked: Question) -> Vec<Rect> {
    let laid = lay(metrics, fonts, asked);
    laid.choices.iter().map(|n| ours(n.area)).collect()
}

pub fn ask(canvas: &mut Canvas, context: &mut Context, asked: Question) {
    let metrics = context.metrics;
    render(canvas, context, |fonts| {
        let laid = lay(&metrics, fonts, asked);
        let mut nodes = laid.frame;
        nodes.extend(laid.choices);
        nodes
    });
}
