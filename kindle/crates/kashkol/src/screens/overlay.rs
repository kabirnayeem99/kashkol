//! The menu under the three dots and the question before leaving, as the `ui`
//! crate draws them over the library.

use ui::data::{Action, Data, Key, Value};
use ui::ui::{Reply, Ui};
use ui::widgets::Look;

use crate::canvas::{Canvas, Rect};
use crate::layout::Layout;
use crate::screens::{Context, Outcome, Place, Refresh, Screen, registry, with_ui};
use ui::screens::Page;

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
    page: Page,
}

/// `Page::Menu` or `Page::Exit` over what is on the screen.
pub fn open(layout: &Layout, page: Page) -> Overlay {
    let key = layout.key;
    let mut ui = Ui::new(Look::new(key.width, key.height, key.dpi));
    ui.open(page);
    Overlay { ui, page }
}

impl Screen for Overlay {
    // All of it takes taps: one beside the box closes it.
    fn area(&self, layout: &Layout) -> Option<Rect> {
        Some(Rect::new(0, 0, layout.key.width, layout.key.height))
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.ui.forget();
        let ui = &mut self.ui;
        with_ui(canvas, context.fonts, |c, fonts| {
            ui.render(c, fonts, &Facts);
        });
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        match self.ui.tap(x, y, &mut Facts) {
            Reply::Closed(_) => Outcome::Back,
            Reply::Do(Action::Exit) => Outcome::Exit,
            Reply::Do(Action::Highlights) => {
                registry::open(Place::Highlights, context).map_or(Outcome::Back, Outcome::Replace)
            }
            Reply::Do(Action::Statistics) => {
                registry::open(Place::Statistics, context).map_or(Outcome::Back, Outcome::Replace)
            }
            _ => match self.ui.page() {
                Some(Page::Catalogues) => {
                    registry::open(Place::Calibre, context).map_or(Outcome::Back, Outcome::Replace)
                }
                // The question takes the menu's place, over the library.
                Some(Page::Exit) if self.page != Page::Exit => {
                    Outcome::Replace(Box::new(open(&context.layout, Page::Exit)))
                }
                Some(_) => Outcome::Update(Refresh::Partial),
                None => Outcome::Back,
            },
        }
    }
}
