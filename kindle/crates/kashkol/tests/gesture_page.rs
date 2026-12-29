//! The Gestures page of the settings, against its picture.

mod common;

use common::{fonts_folder, golden};
use kashkol::canvas::{Canvas, Rect, WHITE};
use kashkol::cover_cache::CoverCache;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::screens::registry::{self, ScreenName};
use kashkol::screens::{Context, Shared, Sources, TestPageFacts};
use kashkol::text::Fonts;

/// Where the row that leads to the page is, on the first page of the settings.
const GESTURES_ROW: (i32, i32) = (500, 905);

#[test]
fn the_gestures_page() {
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let mut fonts = Fonts::open(&fonts_folder()).unwrap();
    let mut covers = CoverCache::empty();
    let facts = TestPageFacts::default();
    let mut shared = Shared::new(Sources {
        fonts: fonts_folder(),
        ..Sources::default()
    });
    let mut context = Context {
        fonts: &mut fonts,
        covers: &mut covers,
        facts: &facts,
        metrics,
        shared: &mut shared,
        book: None,
    };
    let mut screen = registry::open(ScreenName::Settings, &mut context).unwrap();
    let mut canvas = Canvas::new(metrics.screen.width, metrics.screen.height);
    screen.draw(&mut canvas, &mut context);
    screen.tap(GESTURES_ROW.0, GESTURES_ROW.1, &mut context);
    canvas.clear();
    screen.draw(&mut canvas, &mut context);
    // The clock at the top is left out.
    canvas.fill(Rect::new(0, 0, canvas.width, 80), WHITE);
    golden("gestures", &canvas);
}
