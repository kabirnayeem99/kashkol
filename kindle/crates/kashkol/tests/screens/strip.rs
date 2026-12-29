//! The strip of the book being read.

use crate::common::fonts_folder;
use std::fs;

use kashkol::app::App;
use kashkol::cover_cache::CoverCache;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::screens::library::cover_area;
use kashkol::view::Item;

use crate::books::*;

/// Opened books come first at once, and after a start, with no check run.
#[test]
fn the_book_opened_last_is_in_front() {
    let folder = BooksFolder::new("recent");
    for (i, name) in ["a.epub", "b.epub", "c.epub"].iter().enumerate() {
        folder.add(name, &epub(name, "Nobody", "", None), 10 * i as u64);
    }
    let books = folder.0.join("books");
    let data = folder.0.join("data");
    let open = || CoverCache::open_own(&books, None, Some(data.clone()), &Default::default());
    let order = |covers: &CoverCache| -> Vec<String> {
        let library = &covers.library;
        let path = |item: &Item| match item {
            Item::Book(i) => library.catalogue.books[*i as usize]
                .path
                .display()
                .to_string(),
            Item::Folder { name, .. } => name.clone(),
            Item::Group { group, .. } => format!("{group:?}"),
        };
        library.items.iter().map(path).collect()
    };
    let front = |covers: &CoverCache| {
        let catalogue = &covers.library.catalogue;
        let current = catalogue.current()?;
        Some(catalogue.books[current].path.display().to_string())
    };
    let mut covers = open();
    // Never opened: the newest first.
    assert_eq!(order(&covers), ["a.epub", "b.epub", "c.epub"]);
    assert_eq!(front(&covers), None);
    let read = |name: &str, now| {
        let path = books.join(name);
        reading_data::note_read(&data, path.to_str().unwrap(), now).unwrap();
    };
    read("c.epub", 2_000_000_000);
    covers.library.notice_reading();
    assert_eq!(order(&covers), ["c.epub", "a.epub", "b.epub"]);
    assert_eq!(front(&covers).as_deref(), Some("c.epub"));
    // The clock was set back, as by an empty battery.
    read("b.epub", 100);
    // The start after that: the saved list is older than the record.
    let after = open();
    assert_eq!(order(&after), ["b.epub", "c.epub", "a.epub"]);
    assert_eq!(front(&after).as_deref(), Some("b.epub"));
    fs::remove_file(books.join("b.epub")).unwrap();
    let mut gone = open();
    gone.library.check(false);
    gone.library.finish();
    assert_eq!(order(&gone), ["c.epub", "a.epub"]);
    assert_eq!(front(&gone).as_deref(), Some("c.epub"));
}

/// A book deleted or renamed behind the app's back leaves the strip.
#[test]
fn a_book_gone_from_the_folder_leaves_the_strip() {
    let folder = BooksFolder::new("gone");
    for (i, name) in ["a.epub", "b.epub"].iter().enumerate() {
        folder.add(name, &epub(name, "Nobody", "", None), i as u64);
    }
    let books = folder.0.join("books");
    let data = folder.0.join("data");
    let path = books.join("b.epub");
    reading_data::note_read(&data, path.to_str().unwrap(), 2_000_000_000).unwrap();
    let mut app = folder.app(ScreenShape::PW4);
    app.shared.sources.fonts = fonts_folder();
    app.covers = CoverCache::open_own(&books, None, Some(data.clone()), &Default::default());
    drive(&mut app, &[]);
    fs::rename(&path, books.join("c.epub")).unwrap();
    // A tap on the strip, which finds it gone.
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    drive(&mut app, &[tap((500, metrics.scale(310)))]);
    app.covers.library.finish();
    app.covers.follow_library();
    let books = &app.covers.books;
    assert!(!books.contains(&path), "{books:?}");
    assert!(books.iter().any(|b| b.ends_with("c.epub")), "{books:?}");
    assert!(app.covers.library.catalogue.current().is_none());
}

/// The book opened last is in the strip as soon as the library is back,
/// whatever its mark, unless it is finished and was only looked at.
#[test]
fn the_book_read_from_the_search_is_in_the_strip() {
    use reading_data::{ReadingStatus, RecordFolders};
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let search = [tap((400, metrics.scale(135))), letter('z'), tap((500, 272))];
    let page = tap((900, 900));
    let leave_book = [tap((536, 724)), tap((86, 125))];
    let leave_search = tap((80, 153));
    // Bangla, Urdu, and a letter with its accent apart.
    let names = [
        "\u{9ac}\u{987} cafe\u{301}.epub",
        "\u{6a9}\u{62a}\u{627}\u{628}.epub",
        "plain.epub",
    ];
    let marks = [
        None,
        Some(ReadingStatus::Reading),
        Some(ReadingStatus::SetAside),
        Some(ReadingStatus::Finished),
    ];
    for (case, mark) in marks.into_iter().enumerate() {
        let name = names[case % names.len()];
        let folder = BooksFolder::new(&format!("strip-{case}"));
        folder.add(name, &long("Zeta"), 100);
        folder.add("other.epub", &long("Other"), 0);
        let books = folder.0.join("books");
        let data = folder.0.join("data");
        let target = books.join(name);
        // Books are only recorded once KOReader's data has been taken over.
        fs::create_dir_all(data.join("store")).unwrap();
        fs::write(data.join("store/done"), "version 1\n").unwrap();
        reading_data::note_read(&data, books.join("other.epub").to_str().unwrap(), 1_000).unwrap();
        if let Some(mark) = mark {
            let mut kept = RecordFolders::own(&data)
                .open(target.to_str().unwrap())
                .unwrap();
            kept.set_status(mark, "2026-12-01");
            kept.save().unwrap();
        }
        let app = || {
            let mut app = folder.app(ScreenShape::PW4);
            app.shared.sources.fonts = fonts_folder();
            app.shared.sources.data = Some(data.clone());
            let cache = Some(folder.0.join("cache"));
            app.covers =
                CoverCache::open_own(&books, cache, Some(data.clone()), &Default::default());
            app
        };
        let strip = |app: &App| {
            let catalogue = &app.covers.library.catalogue;
            let book = &catalogue.books[catalogue.current().expect("a strip")];
            (book.path.display().to_string(), book.progress)
        };
        let status = || {
            RecordFolders::own(&data)
                .open(target.to_str().unwrap())
                .unwrap()
                .status()
        };
        let finished = mark == Some(ReadingStatus::Finished);
        // Only looked at.
        let mut first = app();
        let gestures = [&search[..], &leave_book, &[leave_search]].concat();
        drive(&mut first, &gestures);
        assert!(data.join("store/history.lua").is_file());
        let wanted = if finished { "other.epub" } else { name };
        assert_eq!(strip(&first).0, wanted, "looked at, {mark:?}");
        // Read on.
        let mut second = app();
        let gestures = [
            &search[..],
            &[page, page, page],
            &leave_book,
            &[leave_search],
        ]
        .concat();
        drive(&mut second, &gestures);
        let (path, permille) = strip(&second);
        assert_eq!(path, name, "read, {mark:?}");
        assert!(permille.0 > 0, "{mark:?}");
        let now = mark.or(Some(ReadingStatus::Reading));
        assert_eq!(status(), now, "the mark stays, {mark:?}");
        assert_eq!(
            strip(&app()),
            (path.clone(), permille),
            "next start, {mark:?}"
        );
        // Killed before anything more was saved of the list.
        let saved = fs::read(folder.0.join("cache/library.kki"));
        let mut third = app();
        let gestures = [&search[..], &[page, page, page], &leave_book].concat();
        drive(&mut third, &gestures);
        if let Ok(saved) = saved {
            fs::write(folder.0.join("cache/library.kki"), saved).unwrap();
        }
        assert!(strip(&app()).1 > permille, "after a kill, {mark:?}");
    }
}

/// The other ways to a book, and marking it finished afterwards.
#[test]
fn the_strip_follows_the_grid_a_folder_and_details() {
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    // The first cover of the grid under the strip, and "Read" in the details.
    let (first, read) = ((167, 708), (510, 326));
    let page = tap((900, 900));
    let leave_book = [tap((536, 724)), tap((86, 125))];
    let back = tap((80, 153));
    for (case, name) in ["z.epub", "f/z.epub", "z.epub"].into_iter().enumerate() {
        let folder = BooksFolder::new(&format!("routes-{case}"));
        let books = folder.0.join("books");
        let data = folder.0.join("data");
        fs::create_dir_all(books.join("f")).unwrap();
        fs::create_dir_all(data.join("store")).unwrap();
        fs::write(data.join("store/done"), "version 1\n").unwrap();
        folder.add(name, &long("Zeta"), 100);
        folder.add("other.epub", &long("Other"), 0);
        reading_data::note_read(&data, books.join("other.epub").to_str().unwrap(), 1_000).unwrap();
        let mut app = folder.app(ScreenShape::PW4);
        app.shared.sources.fonts = fonts_folder();
        app.shared.sources.data = Some(data.clone());
        app.covers = CoverCache::open_own(&books, None, Some(data.clone()), &Default::default());
        let way = match case {
            0 => vec![tap(first)],
            1 => vec![tap(first), tap(centre(cover_area(&metrics, 0)))],
            _ => vec![hold(first), tap(read)],
        };
        let mut gestures = [&way[..], &[page, page], &leave_book].concat();
        if case > 0 {
            gestures.push(back);
        }
        drive(&mut app, &gestures);
        let catalogue = &app.covers.library.catalogue;
        let book = &catalogue.books[catalogue.current().unwrap()];
        assert_eq!(book.path.to_str(), Some(name), "case {case}");
        assert!(book.progress.0 > 0, "case {case}");
        if case == 2 {
            // Marked finished after it was read: the next one has its place.
            let field = tap((400, metrics.scale(135)));
            let find = [field, letter('z'), hold((500, 272))];
            let finish = tap((500, metrics.scale(881)));
            drive(&mut app, &[&find[..], &[finish, back, back]].concat());
            let catalogue = &app.covers.library.catalogue;
            let book = &catalogue.books[catalogue.current().unwrap()];
            assert_eq!(book.path.to_str(), Some("other.epub"), "finished");
        }
    }
}
