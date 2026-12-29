//! Reading status, progress, places and highlights of the Mac and the e-reader.

mod common;

use common::Fixture;
use kashkol_library::*;
use std::fs;

#[test]
fn reading_progress_and_highlights_are_kept() {
    let f = Fixture::new();
    let id = f.add("A - X.pdf", "a");
    assert_eq!(
        f.library.book(id).unwrap().reading,
        ReadingSummary::default()
    );
    let state = ReadingSummary {
        progress: Some(Progress(42.5)),
        status: ReadingStatus::Reading,
        koreader_stars: Some(KoreaderStars(4)),
        review: Some("اچھی".into()),
        last_read: Some("2026-12-01".into()),
    };
    let book = f.library.set_reading_summary(id, state.clone()).unwrap();
    assert_eq!(book.reading, state);
    let highlight = Highlight {
        text: "متن".into(),
        page: Some(3),
        ..Highlight::default()
    };
    f.library
        .set_highlights(id, vec![highlight.clone(); 2])
        .unwrap();
    f.library
        .set_highlights(id, vec![highlight.clone()])
        .unwrap();
    let stored = f.library.highlights(id).unwrap();
    let expected = Highlight {
        id: stored[0].id,
        ..highlight
    };
    assert_eq!(stored, [expected]);
    assert_eq!(f.library.book(id).unwrap().highlight_count, 1);
    let bad = ReadingSummary {
        progress: Some(Progress(f64::NAN)),
        ..ReadingSummary::default()
    };
    assert!(f.library.set_reading_summary(id, bad).is_err());
}

fn place_at(place: &str, percent: f64) -> Place {
    Place {
        xpointer: Some(place.into()),
        progress: Some(Progress(percent)),
        dom_version: Some(20240114),
        ..Place::default()
    }
}

#[test]
fn the_places_of_mac_and_ereader_are_kept_apart() {
    let f = Fixture::new();
    let id = f.add("A - X.epub", "a");
    let places = |format: &str| f.library.places(id, format.into()).unwrap();
    assert_eq!(places("epub"), SavedPlaces::default());
    assert!(!f.library.was_read_on_mac(id).unwrap());

    let koreader = place_at("/body/p[1]/text().0", 10.0);
    let save = |p: &Place| f.library.save_koreader_place(id, "EPUB".into(), p.clone());
    assert!(save(&koreader).unwrap());
    assert_eq!(
        f.library.book(id).unwrap().reading,
        ReadingSummary::default()
    );
    f.sql("UPDATE places SET updated_at = 5");
    // Another font size moves the progress, but not the place
    let resized = place_at("/body/p[1]/text().0", 11.0);
    assert!(!save(&resized).unwrap());
    let stored = places("epub").koreader.unwrap();
    assert_eq!(
        (stored.progress.unwrap(), stored.updated_at),
        (Progress(11.0), 5)
    );
    assert!(save(&place_at("/body/p[2]/text().0", 11.0)).unwrap());
    assert!(places("epub").koreader.unwrap().updated_at > 5);

    let mac = place_at("/body/p[3]/text().0", 30.0);
    let book = f
        .library
        .save_place(id, "epub".into(), mac.clone())
        .unwrap();
    assert_eq!(book.reading.progress, Some(Progress(30.0)));
    assert_eq!(book.reading.status, ReadingStatus::Reading);
    assert_eq!(book.reading.last_read.unwrap().len(), 10);
    let both = places("epub");
    let stored = both.mac.unwrap();
    assert_eq!(
        Place {
            updated_at: 0,
            ..stored.clone()
        },
        mac
    );
    assert!(stored.updated_at > 5);
    assert_eq!(both.koreader.unwrap().progress, Some(Progress(11.0)));
    assert_eq!(places("pdf"), SavedPlaces::default());
    assert!(f.library.was_read_on_mac(id).unwrap());

    for status in [ReadingStatus::Finished, ReadingStatus::SetAside] {
        let state = ReadingSummary {
            status,
            ..ReadingSummary::default()
        };
        f.library.set_reading_summary(id, state).unwrap();
        let page = Place {
            page: Some(7),
            progress: Some(Progress(50.0)),
            ..Place::default()
        };
        let book = f.library.save_place(id, "pdf".into(), page).unwrap();
        assert_eq!(
            (book.reading.status, book.reading.progress),
            (status, Some(Progress(50.0)))
        );
    }
    assert_eq!(places("pdf").mac.unwrap().page, Some(7));

    for bad in [
        Place::default(),
        place_at("/a", 100.5),
        place_at("/a", f64::NAN),
        Place {
            page: Some(0),
            ..Place::default()
        },
    ] {
        assert!(f.library.save_place(id, "epub".into(), bad).is_err());
    }
    let missing = f
        .library
        .save_place(id + 1, "epub".into(), place_at("/a", 1.0));
    assert!(matches!(missing, Err(Error::BookNotFound(_))));

    let trash = f.library.delete(id).unwrap().trash_folder;
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(trash.join("book.json")).unwrap()).unwrap();
    assert_eq!(json["places"]["pdf"]["mac"]["page"], 7);
}

#[test]
fn highlights_of_mac_and_ereader_live_together() {
    let f = Fixture::new();
    let id = f.add("A - X.epub", "a");
    let on_ereader = |text: &str, start: &str| Highlight {
        text: text.into(),
        start: Some(start.into()),
        end: Some(format!("{start}9")),
        ..Highlight::default()
    };
    let new = |text: &str, start: &str| NewHighlight {
        text: text.into(),
        start: Some(start.into()),
        end: Some(format!("{start}9")),
        color: Some("yellow".into()),
        ..NewHighlight::default()
    };
    let texts = || -> Vec<String> {
        let all = f.library.highlights(id).unwrap();
        all.into_iter().map(|h| h.text).collect()
    };
    let mine = f.library.add_highlight(id, new("mine", "/a.")).unwrap();
    assert_eq!(
        (mine.source, mine.created.as_ref().unwrap().len()),
        (MadeBy::Mac, 19)
    );
    assert_eq!(
        f.library.highlights(id).unwrap(),
        std::slice::from_ref(&mine)
    );

    let from_ereader = vec![on_ereader("mine too", "/a."), on_ereader("one", "/b.")];
    assert!(f.library.set_highlights(id, from_ereader.clone()).unwrap());
    assert!(!f.library.set_highlights(id, from_ereader.clone()).unwrap());
    assert_eq!(texts(), ["one", "mine"]);

    let theirs = f.library.highlights(id).unwrap()[0].clone();
    assert_eq!(theirs.source, MadeBy::Koreader);
    let same = f.library.update_highlight(theirs.id, None, None).unwrap();
    assert_eq!(same, theirs);
    let noted = f
        .library
        .update_highlight(theirs.id, Some("note".into()), None)
        .unwrap();
    assert_eq!(
        (noted.id, noted.source, noted.note.as_deref()),
        (theirs.id, MadeBy::Mac, Some("note"))
    );
    assert!(!f.library.set_highlights(id, from_ereader).unwrap());
    assert_eq!(texts(), ["mine", "one"]);
    let cleared = f
        .library
        .update_highlight(theirs.id, Some(String::new()), Some("red".into()))
        .unwrap();
    assert_eq!(
        (cleared.note, cleared.color.as_deref()),
        (None, Some("red"))
    );

    f.library
        .set_highlights(id, vec![on_ereader("two", "/c.")])
        .unwrap();
    f.library.set_highlights(id, vec![]).unwrap();
    assert_eq!(texts(), ["mine", "one"]);
    f.library.delete_highlight(mine.id).unwrap();
    assert_eq!(texts(), ["one"]);
    assert!(matches!(
        f.library.delete_highlight(mine.id),
        Err(Error::HighlightNotFound(_))
    ));
    assert!(f.library.update_highlight(mine.id, None, None).is_err());

    let pdf = f.add("B - X.pdf", "b");
    let area = NewHighlight {
        text: "two  words".into(),
        page: Some(3),
        rects: Some(r#"[{"page":3,"x":1,"y":2,"w":3,"h":4}]"#.into()),
        ..NewHighlight::default()
    };
    f.library.add_highlight(pdf, area.clone()).unwrap();
    let same = Highlight {
        text: "two words".into(),
        page: Some(3),
        ..Highlight::default()
    };
    let other = Highlight {
        page: Some(4),
        ..same.clone()
    };
    f.library.set_highlights(pdf, vec![same, other]).unwrap();
    let pages: Vec<_> = f.library.highlights(pdf).unwrap();
    let pages: Vec<_> = pages.iter().map(|h| (h.source, h.page)).collect();
    assert_eq!(pages, [(MadeBy::Koreader, Some(4)), (MadeBy::Mac, Some(3))]);

    for bad in [
        NewHighlight {
            end: None,
            ..new("x", "/x.")
        },
        NewHighlight {
            page: None,
            ..area.clone()
        },
        NewHighlight {
            rects: Some("nonsense".into()),
            ..area
        },
    ] {
        assert!(f.library.add_highlight(id, bad).is_err());
    }
    assert!(f.library.add_highlight(99, new("x", "/x.")).is_err());
}
