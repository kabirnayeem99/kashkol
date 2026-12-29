//! What lies over the page while words are selected: the bar with what can be
//! done with them, and the question before a highlight is deleted.

use ui::data::{Data, Key, Value};
use ui::ui::Retained;
use ui::widgets::{Kind, Node, corner};

use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::screens::{Context, draw_with_ui};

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
    let width = metrics.screen.width - 2 * s(20);
    let high = if highlighted { s(220) } else { s(110) };
    let top = Rect::new(s(20), page.y + s(32), width, high);
    // With room for the handle under the last line
    let covered = selected.iter().any(|b| b.y < top.y + top.h + s(28));
    if !covered {
        return top;
    }
    Rect::new(top.x, page.y + page.h - s(32) - top.h, top.w, top.h)
}

/// Where a finger counts as on the bar: somewhat more than is drawn.
pub fn touch(metrics: &ScreenMetrics, bar: Rect) -> Rect {
    let more = metrics.scale(20);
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

fn panel(metrics: &ScreenMetrics, area: Rect, border: i32) -> Node {
    let kind = Kind::Box {
        radius: metrics.scale(corner::BOX),
        border: metrics.scale(border).max(1),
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
    let mut nodes = vec![panel(&metrics, bar, 4)];
    if highlighted {
        let line = Rect::new(bar.x + s(24), bar.y + bar.h / 2, bar.w - s(48), s(3).max(1));
        nodes.push(divider(line));
    }
    for (_, label, cell) in cells(bar, highlighted, note) {
        if cell.x > bar.x {
            let line = Rect::new(cell.x, cell.y + s(24), s(3).max(1), cell.h - s(48));
            nodes.push(divider(line));
        }
        let inside = Rect::new(cell.x + s(4), cell.y, cell.w - s(8), cell.h);
        nodes.push(text(inside, label, LABEL_PX, true));
    }
    render(canvas, context, |_| nodes);
}

/// The offer of a note on words just highlighted: where it is drawn, and its
/// cross.
pub fn offer(metrics: &ScreenMetrics, bar: Rect) -> (Rect, Rect) {
    let s = |v| metrics.scale(v);
    let area = Rect::new(bar.x + (bar.w - s(440)) / 2, bar.y, s(440), s(110));
    let cross = Rect::new(area.x + area.w - s(120), area.y, s(120), area.h);
    (area, cross)
}

pub fn draw_offer(canvas: &mut Canvas, context: &mut Context, bar: Rect) {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let (area, cross) = offer(&metrics, bar);
    let words = Rect::new(area.x + s(4), area.y, area.w - cross.w - s(4), area.h);
    let line = Rect::new(cross.x, area.y + s(24), s(3).max(1), area.h - s(48));
    let close = Kind::Icon(ui::icons::Icon(&ui::icons::CLOSE), s(48));
    let nodes = vec![
        panel(&metrics, area, 4),
        text(words, "Add note", LABEL_PX, true),
        divider(line),
        Node::new(theirs(cross), close),
    ];
    render(canvas, context, |_| nodes);
}

pub fn question_area(metrics: &ScreenMetrics, page: Rect) -> Rect {
    let s = |v| metrics.scale(v);
    Rect::new(s(90), page.y + page.h / 2 - s(190), s(892), s(380))
}

fn cancel_button(metrics: &ScreenMetrics, page: Rect) -> Rect {
    let s = |v| metrics.scale(v);
    let area = question_area(metrics, page);
    Rect::new(area.x + s(50), area.y + area.h - s(150), s(371), s(106))
}

pub fn delete_button(metrics: &ScreenMetrics, page: Rect) -> Rect {
    let area = question_area(metrics, page);
    let cancel = cancel_button(metrics, page);
    Rect::new(
        area.x + area.w - (cancel.x - area.x) - cancel.w,
        cancel.y,
        cancel.w,
        cancel.h,
    )
}

/// The three buttons of the question that also offers the note: cancel, note
/// and delete.
pub fn three_buttons(metrics: &ScreenMetrics, page: Rect) -> [Rect; 3] {
    let s = |v| metrics.scale(v);
    let area = question_area(metrics, page);
    let y = cancel_button(metrics, page).y;
    [0, 1, 2].map(|i| Rect::new(area.x + s(30) + i * s(284), y, s(264), s(106)))
}

fn dialog(
    canvas: &mut Canvas,
    context: &mut Context,
    page: Rect,
    title: &str,
    under: Option<&str>,
    buttons: &[(Rect, &str, bool)],
) {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let area = question_area(&metrics, page);
    let line = |y, high| Rect::new(area.x + s(30), area.y + y, area.w - s(60), high);
    let mut nodes = vec![
        panel(&metrics, area, 6),
        text(line(s(60), s(70)), title, 46, true),
    ];
    for &(at, label, filled) in buttons {
        let kind = Kind::Button {
            label: label.to_owned(),
            filled,
            icon: None,
        };
        nodes.push(Node::new(theirs(at), kind));
    }
    if let Some(under) = under {
        nodes.push(text(line(s(140), s(60)), under, 36, false));
    }
    render(canvas, context, |_| nodes);
}

pub fn question(canvas: &mut Canvas, context: &mut Context, page: Rect, has_note: bool) {
    let metrics = context.metrics;
    let buttons = [
        (cancel_button(&metrics, page), "Cancel", false),
        (delete_button(&metrics, page), "Delete", true),
    ];
    let under = has_note.then_some("Its note is deleted too.");
    dialog(
        canvas,
        context,
        page,
        "Delete this highlight?",
        under,
        &buttons,
    );
}

/// What a held row of the list asks: the note, or away with the highlight.
pub fn choose_for(canvas: &mut Canvas, context: &mut Context, page: Rect, has_note: bool) {
    let [cancel, note, delete] = three_buttons(&context.metrics, page);
    let write = if has_note { "Edit note" } else { "Add note" };
    let buttons = [
        (cancel, "Cancel", false),
        (note, write, false),
        (delete, "Delete", true),
    ];
    let under = has_note.then_some("Delete takes its note too.");
    dialog(canvas, context, page, "This highlight", under, &buttons);
}

/// "Discard" is where [`delete_button`] is.
pub fn ask_to_discard(canvas: &mut Canvas, context: &mut Context, page: Rect) {
    let metrics = context.metrics;
    let buttons = [
        (cancel_button(&metrics, page), "Keep writing", false),
        (delete_button(&metrics, page), "Discard", true),
    ];
    dialog(canvas, context, page, "Discard changes?", None, &buttons);
}
