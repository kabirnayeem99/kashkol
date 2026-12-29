use std::path::Path;

use super::*;
use crate::cover_cache::CoverCache;
use crate::description;
use crate::layout::ScreenShape;
use crate::screens::{Shared, Sources, TestPageFacts};
use crate::text::Fonts;

/// A page of one book, with a description as given.
struct Page {
    folder: PathBuf,
    fonts: Fonts,
    covers: CoverCache,
    facts: TestPageFacts,
    shared: Shared,
    canvas: Canvas,
    screen: BookDetailsScreen,
}

impl Page {
    fn new(name: &str, html: &str) -> Page {
        let folder =
            std::env::temp_dir().join(format!("kashkol-about-{}-{name}", std::process::id()));
        let books = folder.join("books");
        std::fs::create_dir_all(&books).unwrap();
        std::fs::write(books.join("a.epub"), "x").unwrap();
        let fonts_folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
        let fonts = Fonts::open(&fonts_folder).unwrap();
        let covers = CoverCache::open(&books, None);
        let mut screen = BookDetailsScreen::new(covers.books[0].clone());
        screen.about = Some(description::paragraphs(html));
        let mut page = Page {
            folder,
            fonts,
            covers,
            facts: TestPageFacts::default(),
            shared: Shared::new(Sources {
                fonts: fonts_folder,
                ..Sources::default()
            }),
            canvas: Canvas::new(ScreenShape::PW4.width, ScreenShape::PW4.height),
            screen,
        };
        page.draw();
        page
    }

    fn with<R>(
        &mut self,
        act: impl FnOnce(&mut BookDetailsScreen, &mut Canvas, &mut Context) -> R,
    ) -> R {
        let mut context = Context {
            fonts: &mut self.fonts,
            covers: &mut self.covers,
            facts: &self.facts,
            metrics: ScreenMetrics::compute(ScreenShape::PW4),
            shared: &mut self.shared,
            book: None,
        };
        act(&mut self.screen, &mut self.canvas, &mut context)
    }

    fn draw(&mut self) {
        self.canvas.clear();
        self.with(|screen, canvas, context| screen.draw(canvas, context));
    }

    /// A tap, and what it leads to drawn. False if nothing happened.
    fn tap(&mut self, x: i32, y: i32) -> bool {
        match self.with(|screen, _, context| screen.tap(x, y, context)) {
            ScreenRequest::Nothing => false,
            ScreenRequest::Redraw(_) => {
                self.draw();
                true
            }
            _ => panic!("a tap at {x} {y} opened another screen"),
        }
    }

    fn swipe(&mut self, dy: i32) -> bool {
        let request = self.with(|screen, _, context| screen.swipe(dy, context));
        let moved = matches!(request, ScreenRequest::Redraw(_));
        if moved {
            self.draw();
        }
        moved
    }

    fn shown_to(&self) -> usize {
        let view = body(&ScreenMetrics::compute(ScreenShape::PW4)).h;
        self.screen.top + ui::scroll::shown(&self.screen.heights, view, self.screen.top)
    }

    /// The first "Read more".
    fn more(&mut self) {
        let more = self.screen.taps.iter().find(|t| t.1 == Action::More);
        let area = more.expect("cut short").0;
        assert!(self.tap(area.x + 100, area.y + 40));
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn long() -> String {
    let english = "<p>A made-up story about a lighthouse and its keeper, who counts \
        ships that never arrive, and writes each one into a ledger.</p>";
    let urdu = "<p>پرانے شہر کی گلیوں میں ایک لڑکا اپنی گم شدہ کتاب ڈھونڈتا ہے۔ \
        یہ ایک فرضی کہانی ہے۔</p>";
    let list = "<ul><li>The first ship</li><li>The second ship</li></ul>";
    [english, urdu, list].concat().repeat(12)
}

/// The right edge, just above the foot and just under the page's head.
const DOWN: (i32, i32) = (1062, 1438);
const UP: (i32, i32) = (1000, 200);

#[test]
fn the_triangles_turn_the_page_and_nothing_under_them_answers() {
    let mut page = Page::new("triangles", &long());
    page.more();
    let view = body(&ScreenMetrics::compute(ScreenShape::PW4)).h;
    assert!(page.screen.heights.iter().sum::<i32>() > 3 * view);
    while page.tap(DOWN.0, DOWN.1) {}
    assert_eq!(page.shown_to(), page.screen.heights.len());
    // At the end "Delete from this Kindle" is beside the dead triangle.
    assert!(!page.tap(DOWN.0, DOWN.1));
    while page.tap(UP.0, UP.1) {}
    assert_eq!(page.screen.top, 0);
}

#[test]
fn swipes_reach_the_very_end_and_come_back() {
    let mut page = Page::new("swipes", &long());
    page.more();
    let mut seen = page.shown_to();
    while page.swipe(-300) {
        assert!(page.screen.top <= seen, "lines are skipped");
        seen = page.shown_to();
    }
    assert_eq!(seen, page.screen.heights.len());
    while page.swipe(300) {}
    assert_eq!(page.screen.top, 0);
}

#[test]
fn the_description_is_laid_out_once() {
    let mut page = Page::new("once", &long());
    page.more();
    let heights = page.screen.heights.clone();
    page.screen.about = Some(description::paragraphs("<p>Other words.</p>"));
    assert!(page.swipe(-300));
    assert_eq!(page.screen.heights, heights);
}
