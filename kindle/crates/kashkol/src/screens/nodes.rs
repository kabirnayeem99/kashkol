//! For screens that lay out their own `ui` nodes: what draws them on the
//! app's canvas. The builder and the parts are in `ui::parts`.

use ui::data::{Data, Key, Value};
use ui::widgets::{Node, ScreenSize};

use crate::canvas::Canvas;
use crate::canvas::Rect;
use crate::screens::draw_with_ui;
use crate::text::Fonts;
use ui::draw::{Refresh, Retained};

pub(super) use ui::parts::{Build, Flat};

/// Such screens draw no pictures and read no keys.
pub(super) struct NoData;

impl Data for NoData {
    fn get(&self, _: Key) -> Value<'_> {
        Value::None
    }

    fn set(&mut self, _: Key, _: Value<'_>) {}
}

/// Draws what changed of `nodes` and says where.
pub(super) fn render(
    screen: &mut Retained,
    canvas: &mut Canvas,
    fonts: &mut Fonts,
    size: ScreenSize,
    nodes: Vec<Node>,
) -> Vec<Rect> {
    draw_with_ui(canvas, fonts, |c, fonts| {
        fonts.start_screen();
        let damage = screen.render(size, c, fonts, &NoData, nodes, Refresh::Normal);
        fonts.end_screen();
        damage
            .iter()
            .map(|d| Rect::new(d.area.x, d.area.y, d.area.w, d.area.h))
            .collect()
    })
}
