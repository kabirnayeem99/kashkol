//! The header with the search field and the dots, and what is shown before
//! there is any book.

use ui::icons::{self, Icon};
use ui::widgets::{Kind, Node, corner};

use super::areas::{folder_search, menu_area, none_buttons, search_area};
use super::grid::group_name;
use super::{rounded, theirs, words};
use crate::canvas::{BLACK, Canvas, Rect};
use crate::screens::{Context, components, draw_status_bar, draw_with_ui, page_head};
use crate::text::Placing;

/// The design's search box, with a glass and the word.
fn draw_search(canvas: &mut Canvas, context: &mut Context) {
    let metrics = context.metrics;
    let area = search_area(&metrics);
    let (border, side) = (metrics.scale(4).max(1), metrics.scale(56));
    let radius = metrics.scale(corner::BUTTON);
    let left = area.x + metrics.scale(40);
    draw_with_ui(canvas, context.fonts, |c, _| {
        c.round_frame(theirs(area), radius, border, BLACK);
        let y = area.y + (area.h - side) / 2;
        icons::Painter::default().draw(c, Icon(&icons::SEARCH), left, y, side);
    });
    let after = left + side + metrics.scale(22);
    words(canvas, context, "Search", context.style(40), after, area);
}

/// Before there is any book.
fn draw_none(canvas: &mut Canvas, context: &mut Context) {
    let metrics = context.metrics;
    let s = |v| metrics.scale(v);
    let middle = metrics.screen.width / 2;
    let side = s(128);
    draw_with_ui(canvas, context.fonts, |c, _| {
        icons::Painter::default().draw(c, Icon(&icons::BOOKS), middle - side / 2, s(420), side);
    });
    let style = context.style(60).bold();
    context
        .fonts
        .label_centred(canvas, "No books yet", style, middle, s(636));
    let nodes = none_buttons(&metrics)
        .into_iter()
        .zip(["Get books", "Connect to computer"])
        .map(|(area, label)| {
            let kind = Kind::Strong {
                label: label.into(),
                filled: false,
                px: 36,
            };
            Node::new(theirs(area), kind)
        })
        .collect();
    components(canvas, context, nodes);
}

/// The name of a group or folder, or the status and the search field, and the
/// three dots.
pub(super) fn draw_header(canvas: &mut Canvas, context: &mut Context) {
    let metrics = context.metrics;
    let folder = context.covers.library.filter.folder.clone();
    if let Some(group) = context.covers.library.filter.group.clone() {
        page_head(canvas, context, &group_name(&group));
    } else if folder.as_os_str().is_empty() {
        draw_status_bar(canvas, context);
        draw_search(canvas, context);
    } else {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        page_head(canvas, context, &name);
        let area = folder_search(&metrics);
        let side = metrics.scale(56);
        draw_with_ui(canvas, context.fonts, |c, _| {
            let (x, y) = (area.x + (area.w - side) / 2, area.y + (area.h - side) / 2);
            icons::Painter::default().draw(c, Icon(&icons::SEARCH), x, y, side);
        });
    }
    let menu = menu_area(&metrics);
    for at in -1..=1 {
        let (x, y) = (
            menu.x + menu.w / 2,
            menu.y + menu.h / 2 + at * metrics.scale(19),
        );
        let radius = metrics.scale(5).max(1);
        let dot = Rect::new(x - radius, y - radius, 2 * radius, 2 * radius);
        rounded(canvas, context, dot, radius, BLACK);
    }
}

/// What is shown with no books at all: the two ways to a first one, or why
/// there are none. False if there are books.
pub(super) fn draw_no_books(canvas: &mut Canvas, context: &mut Context) -> bool {
    let metrics = context.metrics;
    if context.covers.books.is_empty() && context.covers.error.is_none() {
        draw_none(canvas, context);
        return true;
    }
    if context.covers.books.is_empty() {
        let message = context.covers.error.unwrap_or_default();
        let style = context.style(60).bold();
        context.fonts.label_centred(
            canvas,
            message,
            style,
            metrics.screen.width / 2,
            metrics.scale(640),
        );
        return true;
    }
    false
}
