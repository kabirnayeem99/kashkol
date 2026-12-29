//! The pages of Wikipedia a word may mean, on the card.

use kashkol_services::wiki::Match;
use ui::canvas::{PALE, Rect};
use ui::icons;
use ui::widgets::{Kind, Node, ScreenSize};

use super::{BORDER, icon, line};

/// One of several pages of Wikipedia to choose from: its title, what it is
/// about, the sign that it opens and a rule under all but the last.
pub(super) fn match_nodes(
    screen_size: ScreenSize,
    place: Rect,
    found: &Match,
    ruled: bool,
    nodes: &mut Vec<Node>,
) {
    const CHEVRON: i32 = 40;
    /// Between the words and the chevron.
    const GAP: i32 = 28;
    const LINE_HEIGHT: i32 = 60;
    let (side, high) = (screen_size.s(CHEVRON), screen_size.s(LINE_HEIGHT));
    let wide = place.w - side - screen_size.s(GAP);
    let top = place.y + (place.h - 2 * high) / 2;
    let title = Rect::new(place.x, top, wide, high);
    nodes.push(line(title, &found.title, true));
    let about = Rect::new(place.x, title.bottom(), wide, high);
    nodes.push(line(about, &found.description, false));
    let chevron = Rect::new(place.right() - side, place.y, side, place.h);
    nodes.push(icon(chevron, &icons::NEXTP, side));
    if ruled {
        let thick = screen_size.s(BORDER).max(1);
        let rule = Rect::new(place.x, place.bottom() - thick, place.w, thick);
        nodes.push(Node::new(rule, Kind::Fill(PALE)));
    }
}
