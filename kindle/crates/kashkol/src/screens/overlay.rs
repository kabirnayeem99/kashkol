//! The menu under the three dots and the question before leaving, as the `ui`
//! crate draws them over the library.

use ui::data::{Action, Data, Key, Value};
use ui::ui::{Reply, Ui};
use ui::widgets::ScreenSize;

use crate::canvas::{Canvas, Rect};
use crate::device::refresh::Refresh;
use crate::layout::ScreenMetrics;
use crate::screens::{Context, Screen, ScreenName, ScreenRequest, draw_with_ui, registry};
use ui::screens::ScreenId;

struct Facts;

impl Data for Facts {
    fn get(&self, key: Key) -> Value<'_> {
        match key {
            // The launcher cannot start the app again, so that is not offered.
            Key::NoRestart => Value::Bool(true),
            _ => Value::None,
        }
    }

    fn set(&mut self, _: Key, _: Value<'_>) {}
}

pub struct Overlay {
    ui: Ui,
    page: ScreenId,
}

/// `Page::Menu` or `Page::Exit` over what is on the screen.
pub fn open(metrics: &ScreenMetrics, page: ScreenId) -> Overlay {
    let shape = metrics.screen;
    let mut ui = Ui::new(ScreenSize::new(shape.width, shape.height, shape.dpi));
    ui.open(page);
    Overlay { ui, page }
}

impl Screen for Overlay {
    // All of it takes taps: one beside the box closes it.
    fn area(&self, metrics: &ScreenMetrics) -> Option<Rect> {
        Some(Rect::new(0, 0, metrics.screen.width, metrics.screen.height))
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.ui.forget();
        let ui = &mut self.ui;
        draw_with_ui(canvas, context.fonts, |c, fonts| {
            ui.render(c, fonts, &Facts);
        });
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        match self.ui.tap(x, y, &mut Facts) {
            Reply::Closed(_) => ScreenRequest::Back,
            Reply::Do(Action::Exit) => ScreenRequest::Exit,
            Reply::Do(Action::Highlights) => registry::open(ScreenName::Highlights, context)
                .map_or(ScreenRequest::Back, ScreenRequest::Replace),
            Reply::Do(Action::Statistics) => registry::open(ScreenName::Statistics, context)
                .map_or(ScreenRequest::Back, ScreenRequest::Replace),
            _ => match self.ui.page() {
                Some(ScreenId::BookSources) => registry::open(ScreenName::Calibre, context)
                    .map_or(ScreenRequest::Back, ScreenRequest::Replace),
                // The question takes the menu's place, over the library.
                Some(ScreenId::Exit) if self.page != ScreenId::Exit => {
                    ScreenRequest::Replace(Box::new(open(&context.metrics, ScreenId::Exit)))
                }
                Some(_) => ScreenRequest::Update(Refresh::Partial),
                None => ScreenRequest::Back,
            },
        }
    }
}
