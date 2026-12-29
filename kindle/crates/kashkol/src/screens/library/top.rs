//! The header with the search field and the dots, and what is shown before
//! there is any book.

use ui::icons::{self, Icon};
use ui::parts::{Build, sign};
use ui::size::{self, text};
use ui::widgets::{Kind, Node, corner};

use super::areas::{folder_search, menu_area, none_buttons, screen_size, search_area};
use super::grid::group_name;
use super::{theirs, words};
use crate::canvas::{BLACK, Canvas};
use crate::screens::{Context, components, draw_status_bar, draw_with_ui, page_head};
use crate::text::Placing;

/// Where the icon of the page without books stands, in design pixels.
const NONE_TOP: i32 = 420;
/// The size of the message in place of the books, and where it stands.
const MESSAGE_PX: i32 = text::BIG;
const MESSAGE_TOP: i32 = 640;
/// The glass and the word in the search box: from its left, and between them.
const GLASS_LEFT: i32 = 40;
const GLASS_GAP: i32 = 22;

/// The design's search box, with a glass and the word.
fn draw_search(canvas: &mut Canvas, context: &mut Context) {
    let metrics = context.metrics;
    let area = search_area(&metrics);
    let border = metrics.scale(size::line::RULE).max(1);
    let side = metrics.scale(size::icon::CONTROL);
    let radius = metrics.scale(corner::BUTTON);
    let left = area.x + metrics.scale(GLASS_LEFT);
    draw_with_ui(canvas, context.fonts, |c, _| {
        c.round_frame(theirs(area), radius, border, BLACK);
        let y = area.y + (area.h - side) / 2;
        icons::Painter::default().draw(c, Icon(&icons::SEARCH), left, y, side);
    });
    let after = left + side + metrics.scale(GLASS_GAP);
    words(
        canvas,
        context,
        "Search",
        context.style(text::BODY),
        after,
        area,
    );
}

/// Before there is any book.
fn draw_none(canvas: &mut Canvas, context: &mut Context) {
    let metrics = context.metrics;
    let mut b = Build::<()>::new(screen_size(&metrics), 0);
    b.empty(Some(Icon(&icons::BOOKS)), "No books yet", "", NONE_TOP);
    components(canvas, context, b.nodes);
    let nodes = none_buttons(&metrics)
        .into_iter()
        .zip([
            ("Get books", sign("Get books")),
            ("Connect to computer", Some(Icon(&icons::USB))),
        ])
        .map(|(area, (label, icon))| {
            let kind = Kind::Strong {
                label: label.into(),
                filled: false,
                px: text::MINOR,
            };
            let mut node = Node::new(theirs(area), kind);
            node.icon = icon;
            node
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
        let side = metrics.scale(size::icon::CONTROL);
        draw_with_ui(canvas, context.fonts, |c, _| {
            let (x, y) = (area.x + (area.w - side) / 2, area.y + (area.h - side) / 2);
            icons::Painter::default().draw(c, Icon(&icons::SEARCH), x, y, side);
        });
    }
    let menu = menu_area(&metrics);
    let dots = Kind::Icon(Icon(&icons::DOTS), metrics.scale(size::icon::ARROW));
    components(canvas, context, vec![Node::new(theirs(menu), dots)]);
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
        let style = context.style(MESSAGE_PX).bold();
        context.fonts.label_centred(
            canvas,
            message,
            style,
            metrics.screen.width / 2,
            metrics.scale(MESSAGE_TOP),
        );
        return true;
    }
    false
}
