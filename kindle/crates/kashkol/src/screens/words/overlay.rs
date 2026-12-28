//! What lies over the page while words are selected: the bar with what can be
//! done with them, and the question before a highlight is deleted.

use ui::data::{Data, Key, Value};
use ui::ui::Retained;
use ui::widgets::{Kind, Node};

use crate::canvas::{Canvas, Rect};
use crate::layout::Layout;
use crate::screens::Context;

struct NoData;

impl Data for NoData {
    fn get(&self, _: Key) -> Value<'_> {
        Value::None
    }

    fn set(&mut self, _: Key, _: Value<'_>) {}
}

pub fn look(layout: &Layout) -> ui::widgets::Look {
    let key = layout.key;
    ui::widgets::Look::new(key.width, key.height, key.dpi)
}

/// Draws nodes of the `ui` crate over what is on the canvas.
pub fn render(
    canvas: &mut Canvas,
    context: &mut Context,
    nodes: impl FnOnce(&mut Fonts) -> Vec<Node>,
) {
    let look = look(&context.layout);
    context.shared.with_ui(canvas, |canvas, fonts| {
        let nodes = nodes(fonts);
        Retained::default().render(look, canvas, fonts, &NoData, nodes, ui::ui::Refresh::Normal);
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
    Dictionary,
    Search,
    Copy,
}

/// The bar as it is drawn.
pub fn bar(layout: &Layout, page: Rect, selected: &[Rect]) -> Rect {
    let s = |v| layout.scale(v);
    let width = layout.key.width - 2 * s(20);
    let top = Rect::new(s(20), page.y + s(32), width, s(110));
    // With room for the handle under the last line
    let covered = selected.iter().any(|b| b.y < top.y + top.h + s(28));
    if !covered {
        return top;
    }
    Rect::new(top.x, page.y + page.h - s(32) - top.h, top.w, top.h)
}

/// Where a finger counts as on the bar: somewhat more than is drawn.
pub fn touch(layout: &Layout, bar: Rect) -> Rect {
    let more = layout.scale(20);
    Rect::new(bar.x, bar.y - more, bar.w, bar.h + 2 * more)
}

pub fn choice(bar: Rect, x: i32) -> Choice {
    match (x - bar.x) * 4 / bar.w.max(1) {
        0 => Choice::Highlight,
        1 => Choice::Dictionary,
        2 => Choice::Search,
        _ => Choice::Copy,
    }
}

/// What the four cells of the bar say.
pub fn labels(highlighted: bool) -> [&'static str; 4] {
    let first = if highlighted { "Remove" } else { "Highlight" };
    [first, "Dictionary", "Search", "Copy"]
}

pub const LABEL_PX: i32 = 42;

pub fn draw_bar(canvas: &mut Canvas, context: &mut Context, bar: Rect, highlighted: bool) {
    let layout = context.layout;
    let s = |v| layout.scale(v);
    let panel = Kind::Panel {
        radius: s(24),
        border: s(4).max(1),
        ink: ui::canvas::BLACK,
    };
    let mut nodes = vec![Node::new(theirs(bar), panel)];
    let each = bar.w / 4;
    for (i, label) in (0..).zip(labels(highlighted)) {
        let x = bar.x + i * each;
        if i > 0 {
            let line = Rect::new(x, bar.y + s(24), s(3).max(1), bar.h - s(48));
            nodes.push(Node::new(theirs(line), Kind::Fill(ui::canvas::PALE)));
        }
        let cell = Rect::new(x + s(4), bar.y, each - s(8), bar.h);
        nodes.push(text(cell, label, LABEL_PX, true));
    }
    render(canvas, context, |_| nodes);
}

pub fn question_area(layout: &Layout, page: Rect) -> Rect {
    let s = |v| layout.scale(v);
    Rect::new(s(90), page.y + page.h / 2 - s(190), s(892), s(380))
}

fn cancel_button(layout: &Layout, page: Rect) -> Rect {
    let s = |v| layout.scale(v);
    let area = question_area(layout, page);
    Rect::new(area.x + s(50), area.y + area.h - s(150), s(371), s(106))
}

pub fn delete_button(layout: &Layout, page: Rect) -> Rect {
    let area = question_area(layout, page);
    let cancel = cancel_button(layout, page);
    Rect::new(
        area.x + area.w - (cancel.x - area.x) - cancel.w,
        cancel.y,
        cancel.w,
        cancel.h,
    )
}

pub fn question(canvas: &mut Canvas, context: &mut Context, page: Rect, has_note: bool) {
    let layout = context.layout;
    let s = |v| layout.scale(v);
    let area = question_area(&layout, page);
    let panel = Kind::Panel {
        radius: s(24),
        border: s(6).max(1),
        ink: ui::canvas::BLACK,
    };
    let line = |y, high| Rect::new(area.x + s(30), area.y + y, area.w - s(60), high);
    let button = |area: Rect, label: &str, filled| {
        let kind = Kind::Button {
            label: label.to_owned(),
            filled,
            icon: None,
        };
        Node::new(theirs(area), kind)
    };
    let mut nodes = vec![
        Node::new(theirs(area), panel),
        text(line(s(60), s(70)), "Delete this highlight?", 46, true),
        button(cancel_button(&layout, page), "Cancel", false),
        button(delete_button(&layout, page), "Delete", true),
    ];
    if has_note {
        nodes.push(text(
            line(s(140), s(60)),
            "Its note is deleted too.",
            36,
            false,
        ));
    }
    render(canvas, context, |_| nodes);
}
