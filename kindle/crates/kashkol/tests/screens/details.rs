//! A book's details, its mark and its removal.

use crate::common::{fonts_folder, golden};
use std::fs;

use kashkol::catalogue::ReadingStatus;
use kashkol::cover_cache::CoverCache;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::screens::details::Delete;
use kashkol::screens::library::cover_area;

use crate::books::*;

#[test]
fn a_book_is_marked_and_deleted() {
    let folder = BooksFolder::new("actions");
    folder.add("0.epub", &epub("Plain", "Nobody", "", None), 0);
    folder.add("1.epub", &epub("Other", "Nobody", "", None), 1);
    let books = folder.0.join("books");
    let data = folder.0.join("data");
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let app = || {
        let mut app = folder.app(ScreenShape::PW4);
        app.shared.sources.fonts = fonts_folder();
        app.shared.sources.data = Some(data.clone());
        app.covers = CoverCache::open_own(&books, None, Some(data.clone()), &Default::default());
        app
    };
    // Without a description the rows are File, Finished and Delete.
    let row = |n: i32| (500, metrics.scale(826 + 110 * (n - 1) + 55));
    let details = hold(centre(cover_area(&metrics, 0)));
    let mut first = app();
    drive(&mut first, &[details, tap(row(1))]);
    let kept = reading_data::RecordFolders::own(&data)
        .open(books.join("0.epub").to_str().unwrap())
        .unwrap();
    assert_eq!(kept.status(), Some(reading_data::ReadingStatus::Finished));
    let shown = &first.covers.library.catalogue.books;
    assert!(shown.iter().any(|b| b.status == ReadingStatus::Finished));
    let mut fonts = ui::text::Fonts::open(&fonts_folder()).unwrap();
    let [cancel, delete] =
        Delete::choice_areas(&metrics, &mut fonts, "Plain").map(|a| tap(centre(a)));
    drive(&mut app(), &[details, tap(row(2)), cancel]);
    assert!(books.join("0.epub").is_file(), "Cancel removes nothing");
    let mut last = app();
    drive(&mut last, &[details, tap(row(2)), delete]);
    assert!(!books.join("0.epub").exists());
    assert_eq!(last.covers.books.len(), 1);
}

/// The longest head: a title of two lines, a series and a book begun.
#[test]
fn details_of_a_book_in_a_series() {
    let folder = BooksFolder::new("series");
    let series = r#"</dc:description><meta name="calibre:series" content="Harbour Tales"/><meta name="calibre:series_index" content="22"/><dc:description>"#;
    let title = "The Keeper Who Counted Ships That Never Arrive";
    folder.add("0.epub", &epub(title, "Ada Nobody", series, Some(1)), 0);
    let mut app = folder.app(ScreenShape::PW4);
    app.shared.sources.fonts = fonts_folder();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    drive(&mut app, &[hold(centre(cover_area(&metrics, 0)))]);
    golden("details-series", &app.canvas);
}

#[test]
fn the_delete_question() {
    let folder = BooksFolder::new("questions");
    folder.made_up();
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let shot = |name: &str, gestures: &[Gesture]| {
        let mut app = folder.app(ScreenShape::PW4);
        app.shared.sources.fonts = fonts_folder();
        drive(&mut app, gestures);
        golden(name, &app.canvas);
    };
    // Delete is the last row of the details.
    let details = hold(centre(cover_area(&metrics, 1)));
    let row = (500, metrics.scale(920));
    shot("delete-question", &[details, tap(row)]);
}

#[test]
fn the_users_custom_cover_and_details_come_first() {
    let folder = BooksFolder::new("custom");
    folder.add(
        "Book.epub",
        &epub("Own Title", "Own Author", "Own words.", Some(1)),
        0,
    );
    let data = folder.0.join("data");
    let book = folder.0.join("books/Book.epub");
    let sdr = reading_data::RecordFolders::own(&data)
        .own_folder(book.to_str().unwrap())
        .unwrap();
    fs::create_dir_all(&sdr).unwrap();
    fs::write(sdr.join("cover.png"), picture(9)).unwrap();
    let metadata = "return {\n    [\"custom_props\"] = {\n        [\"title\"] = \"Changed Title\",\n        [\"description\"] = \"<p>Changed words.</p>\",\n    },\n}\n";
    fs::write(sdr.join("custom_metadata.lua"), metadata).unwrap();
    let before: Vec<_> = fs::read_dir(&sdr)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();

    let mut app = folder.app(ScreenShape::PW4);
    app.covers = CoverCache::open_own(
        &folder.0.join("books"),
        Some(folder.0.join("cache")),
        Some(data),
        &Default::default(),
    );
    let card = app.covers.preview(0, (20, 30)).unwrap();
    assert_eq!(card.titles.title, "Changed Title");
    assert_eq!(card.titles.authors, "Own Author");
    assert_eq!(app.covers.description(0).as_deref(), Some("Changed words."));
    let custom = card.cover.unwrap();
    fs::remove_file(sdr.join("cover.png")).unwrap();
    let own = app.covers.preview(0, (20, 30)).unwrap().cover.unwrap();
    assert_ne!(custom, own, "the kept cover must follow the custom one");
    assert_eq!(before.len(), 2);
}
