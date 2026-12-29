//! The library: its grid, menu, orders, subjects and search.

use crate::common::{fonts_folder, golden};
use std::fs;
use std::sync::mpsc;
use std::time::Instant;

use kashkol::app::{Ended, Limits};
use kashkol::canvas::Canvas;
use kashkol::cover_cache::{CachedCover, CoverCache};
use kashkol::device::events::Event;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::screens::head_back_area;
use kashkol::screens::library::{
    SORTS, cover_area, menu_area, menu_entries, menu_row, none_buttons,
};
use kashkol::screens::untested::continue_area;
use kashkol::view::Sort;
use ui::data::{Data, Key as Key_, Purpose, Value};
use ui::widgets::{Act, ScreenSize};
use ui::{keyboard::Press, screens::ScreenId, ui::Ui};

use crate::books::*;

#[test]
fn golden_pictures() {
    if !urdu_font() {
        return;
    }
    let folder = BooksFolder::new("golden");
    folder.made_up();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let shot = |name: &str, gestures: &[Gesture]| {
        let mut app = folder.app(ScreenShape::PW4);
        let (_, last) = drive(&mut app, gestures);
        let mut canvas = Canvas::new(last.size.0, last.size.1);
        canvas.pixels = last.picture;
        golden(name, &canvas);
    };
    shot("library", &[]);
    shot("details-english", &[hold(centre(cover_area(&metrics, 0)))]);
    shot("details-urdu", &[hold(centre(cover_area(&metrics, 2)))]);

    // The test page shows measured times, so it is drawn with fixed ones.
    let mut app = folder.app(ScreenShape::PW4);
    app.facts.memory = "made up".into();
    app.facts.touch = Some((500, 1200));
    let mut context = kashkol::screens::Context {
        fonts: &mut app.fonts,
        covers: &mut app.covers,
        facts: &app.facts,
        metrics,
        shared: &mut app.shared,
        book: None,
    };
    use kashkol::screens::Screen;
    kashkol::screens::test_page::TestPage.draw(&mut app.canvas, &mut context);
    golden("test-page", &app.canvas);

    let mut context = kashkol::screens::Context {
        fonts: &mut app.fonts,
        covers: &mut app.covers,
        facts: &app.facts,
        metrics,
        shared: &mut app.shared,
        book: None,
    };
    let mut busy = kashkol::screens::busy::Busy {
        message: "Reading your books".into(),
        detail: "216 books found".into(),
        close: false,
    };
    app.canvas.clear();
    busy.draw(&mut app.canvas, &mut context);
    golden("reading", &app.canvas);
}

#[test]
fn a_book_being_read_and_a_folder() {
    if !urdu_font() {
        return;
    }
    let folder = BooksFolder::new("reading-now");
    folder.made_up();
    let books = folder.0.join("books");
    fs::create_dir(books.join("Stories")).unwrap();
    for name in ["0.epub", "1.epub"] {
        fs::copy(books.join(name), books.join("Stories").join(name)).unwrap();
    }
    // A third row, to scroll to.
    for name in ["x.epub", "y.epub", "z.epub"] {
        fs::copy(books.join("2.epub"), books.join(name)).unwrap();
    }
    let data = folder.0.join("data");
    for (book, kept) in [
        ("1.epub", r#"return { ["percent_finished"] = 0.4 }"#),
        (
            "4.epub",
            r#"return { ["percent_finished"] = 1, ["summary"] = { ["status"] = "complete" } }"#,
        ),
    ] {
        let records = reading_data::RecordFolders::own(&data)
            .own_folder(books.join(book).to_str().unwrap())
            .unwrap();
        fs::create_dir_all(&records).unwrap();
        fs::write(records.join("metadata.epub.lua"), kept).unwrap();
    }
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let open = || {
        let mut app = folder.app(ScreenShape::PW4);
        app.covers = CoverCache::open_own(
            &books,
            Some(folder.0.join("cache")),
            Some(data.clone()),
            &Default::default(),
        );
        app
    };
    let shot = |name: &str, gestures: &[Gesture]| {
        let mut app = open();
        let (_, last) = drive(&mut app, gestures);
        let mut canvas = Canvas::new(last.size.0, last.size.1);
        canvas.pixels = last.picture;
        golden(name, &canvas);
    };
    let mut first = open();
    first
        .covers
        .library
        .set_time_left(&"1.epub".into(), Some(5 * 3600));
    drop(first);
    shot("library-reading", &[]);
    // What was shown can be had again without opening the book.
    let mut app = open();
    drive(&mut app, &[]);
    let size = (214, 321);
    let book = books.join("1.epub");
    let kept = app.covers.cached_cover(&book, &metrics, size);
    assert!(matches!(&kept, CachedCover::Cover(pixels) if pixels.len() == 214 * 321));
    shot(
        "library-scrolled",
        &[Gesture::Swipe {
            x: 500,
            y: 1200,
            dy: -600,
        }],
    );
    // The tops of the third row's covers show at the foot, and take a tap.
    shot(
        "library-scrolled",
        &[tap((metrics.margin() + 20, metrics.screen.height - 30))],
    );
    shot(
        "library-folder",
        &[tap((metrics.margin() + 20, metrics.scale(700)))],
    );
    shot("library-menu", &[tap(centre(menu_area(&metrics)))]);
}

#[test]
fn every_entry_of_the_menu_opens_a_screen() {
    let folder = BooksFolder::new("menu");
    folder.made_up();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let picture = |gestures: &[Gesture]| {
        let mut app = folder.app(ScreenShape::PW4);
        app.shared.sources.fonts = fonts_folder();
        drive(&mut app, gestures).1.picture
    };
    let covers = picture(&[]);
    let menu = picture(&[tap(centre(menu_area(&metrics)))]);
    assert_ne!(covers, menu);
    for (at, label) in menu_entries().into_iter().enumerate() {
        let gestures = [
            tap(centre(menu_area(&metrics))),
            tap(centre(menu_row(&metrics, at))),
        ];
        let opened = picture(&gestures);
        assert!(opened != covers && opened != menu, "{label} does nothing");
    }
}

#[test]
fn a_book_is_found_by_typing() {
    struct Nothing;
    impl Data for Nothing {
        fn get(&self, _: Key_) -> Value<'_> {
            Value::None
        }
        fn set(&mut self, _: Key_, _: Value<'_>) {}
    }
    let folder = BooksFolder::new("search");
    folder.made_up();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    // Where the keys are, as the search screen lays them.
    let shape = ScreenShape::PW4;
    let mut ui = Ui::new(ScreenSize::new(shape.width, shape.height, shape.dpi));
    ui.open(ScreenId::TextEntry(Purpose::Search));
    let mut canvas = ui::canvas::Canvas::new(shape.width as u32, shape.height as u32);
    let mut fonts = ui::text::Fonts::open(&fonts_folder()).unwrap();
    ui.render(&mut canvas, &mut fonts, &Nothing);
    let key = |c: char| {
        let node = ui
            .nodes()
            .iter()
            .find(|n| n.act == Some(Act::Key(Press::Char(c))))
            .unwrap();
        let a = node.area;
        tap((a.x + a.w / 2, a.y + a.h / 2))
    };
    let picture = |gestures: &[Gesture]| {
        let mut app = folder.app(ScreenShape::PW4);
        app.shared.sources.fonts = fonts_folder();
        drive(&mut app, gestures).1.picture
    };
    let open = tap((metrics.scale(200), metrics.header() / 2));
    let typed = [open, key('l'), key('i'), key('g')];
    assert_ne!(picture(&[open]), picture(&typed));
}

#[test]
fn the_sort_button_offers_the_orders_and_the_choice_is_kept() {
    let folder = BooksFolder::new("orders");
    folder.made_up();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let data = folder.0.join("data");
    let app = || {
        let mut app = folder.app(ScreenShape::PW4);
        app.shared.sources.fonts = fonts_folder();
        app.covers = CoverCache::open_own(
            &folder.0.join("books"),
            None,
            Some(data.clone()),
            &Default::default(),
        );
        app
    };
    let first = app().covers.library.items.clone();
    for (at, (sort, ..)) in SORTS.iter().enumerate().rev() {
        let mut chosen = app();
        let picked = [sort_button(&metrics), sort_row(&metrics, at)];
        drive(&mut chosen, &picked);
        assert_eq!(chosen.covers.library.sort, *sort);
        assert_eq!(app().covers.library.sort, *sort, "kept");
        // The grid on the screen is in that order.
        let mut fresh = app();
        drive(&mut fresh, &[]);
        assert_eq!(chosen.canvas.pixels, fresh.canvas.pixels, "{sort:?}");
    }
    assert_eq!(app().covers.library.items, first);
    // Open, and closed by a tap beside it.
    let mut open = app();
    drive(&mut open, &[sort_button(&metrics)]);
    golden("sort-popup", &open.canvas);
    let mut closed = app();
    drive(&mut closed, &[sort_button(&metrics), tap((60, 1300))]);
    assert_eq!(closed.covers.library.sort, Sort::Recent);
    let mut plain = app();
    drive(&mut plain, &[]);
    assert_eq!(closed.canvas.pixels, plain.canvas.pixels);
}

#[test]
fn subjects_are_chips_and_the_sheet_is_behind_more() {
    let folder = BooksFolder::new("sheet");
    for (at, subject) in [
        "Poetry", "Poetry", "Poetry", "History", "History", "History", "Travel", "Travel", "Travel",
    ]
    .iter()
    .enumerate()
    {
        let subject =
            format!("</dc:description><dc:subject>{subject}</dc:subject><dc:description>");
        let name = format!("{at}.epub");
        folder.add(&name, &epub(&name, "Nobody", &subject, None), at as u64);
    }
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let shot = |gestures: &[Gesture]| {
        let mut app = folder.app(ScreenShape::PW4);
        app.covers = CoverCache::open(&folder.0.join("books"), None);
        app.shared.sources.fonts = fonts_folder();
        drive(&mut app, gestures);
        app.canvas
    };
    golden("library-categories", &shot(&[]));
    let more = tap((600, metrics.scale(260)));
    golden("sort-sheet", &shot(&[more]));
}

#[test]
fn with_no_books_there_are_two_ways_to_one() {
    let folder = BooksFolder::new("none");
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let shot = |gestures: &[Gesture]| {
        let mut app = folder.app(ScreenShape::PW4);
        app.covers = CoverCache::open(&folder.0.join("books"), None);
        app.shared.sources.fonts = fonts_folder();
        drive(&mut app, gestures);
        app.canvas
    };
    let none = shot(&[]);
    golden("library-none", &none);
    for button in none_buttons(&metrics) {
        assert_ne!(shot(&[tap(centre(button))]).pixels, none.pixels);
    }
}

#[test]
fn every_screen_size_can_be_used() {
    let folder = BooksFolder::new("sizes");
    folder.made_up();
    for (width, height, dpi) in [
        (1072, 1448, 300),
        (1236, 1648, 300),
        (1264, 1680, 300),
        (600, 800, 167),
    ] {
        let shape = ScreenShape {
            width,
            height,
            dpi,
            rotation: 0,
        };
        let metrics = ScreenMetrics::compute(shape);
        let mut app = folder.app(shape);
        app.warn_untested();
        let mut gestures = vec![
            // Anywhere else does nothing.
            tap((5, height / 2)),
            tap(centre(continue_area(&metrics))),
            hold(centre(cover_area(&metrics, 1))),
            tap(centre(head_back_area(&metrics))),
        ];
        gestures.extend(leave(&metrics));
        let (ended, last) = drive(&mut app, &gestures);
        assert_eq!(ended, Ended::Exit, "{width}x{height}");
        assert_eq!(last.size, (width, height));
        assert_eq!(last.picture.len(), (width * height) as usize);
    }
}

#[test]
fn a_thousand_books() {
    let folder = BooksFolder::new("thousand");
    let data = epub("A Title", "An Author", "Words.", Some(1));
    for i in 0..1000 {
        folder.add(&format!("{i:04}.epub"), &data, i);
    }
    let started = Instant::now();
    let mut app = folder.app(ScreenShape::PW4);
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let listing = started.elapsed();
    assert_eq!(app.covers.books.len(), 1000);
    let (sender, receiver) = mpsc::channel();
    for _ in 0..130 {
        sender
            .send(Event::Touch(Gesture::Swipe {
                x: 0,
                y: 1400,
                dy: -1400,
            }))
            .unwrap();
    }
    for gesture in leave(&metrics) {
        sender.send(Event::Touch(gesture)).unwrap();
    }
    let mut device = Last::default();
    let ended = app
        .run(
            &mut device,
            &receiver,
            Limits::default(),
            Instant::now(),
            None,
        )
        .unwrap();
    assert_eq!(ended, Ended::Exit);
    // 250 rows of four, three on screen.
    assert_eq!(app.top_row(), 247);
    eprintln!(
        "1000 books: listed in {listing:?}, 130 scrolls in {:?}, {}",
        started.elapsed() - listing,
        kashkol::app::memory()
    );
}
