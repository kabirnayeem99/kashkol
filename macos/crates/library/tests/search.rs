//! Searching, sorting and grouping the library, and finding books that are there twice.

mod common;

use common::{Fixture, JPEG};
use kashkol_library::*;
use std::collections::BTreeMap;

#[test]
fn books_are_found_sorted_and_given_page_by_page() {
    let f = Fixture::new();
    let urdu = f.add("كتابِ عِشق - علي احمد.pdf", "1");
    let dune = f.add("The Dune - Frank Herbert.pdf", "2");
    f.add("Éclair - Zoë Ant.pdf", "3");
    let update = DetailsChange {
        tags: Some(vec!["Science Fiction".into(), "Art".into()]),
        series: Some("Dune Saga".into()),
        ..DetailsChange::default()
    };
    f.library.update(dune, update).unwrap();
    let update = DetailsChange {
        tags: Some(vec!["Party".into()]),
        identifiers: Some(BTreeMap::from([("isbn".into(), "1".into())])),
        ..DetailsChange::default()
    };
    f.library.update(urdu, update).unwrap();

    let urdu_title = "كتابِ عِشق";
    assert_eq!(f.find("کتاب"), [urdu_title]);
    assert_eq!(f.find("author:علی عشق"), [urdu_title]);
    assert_eq!(f.find("eclair ZOE"), ["Éclair"]);
    assert_eq!(f.find(r#"tag:"science fiction""#), ["The Dune"]);
    assert_eq!(f.find("series:saga"), ["The Dune"]);
    assert_eq!(f.find("tag:art").len(), 2);
    assert_eq!(f.find("tag:=art"), ["The Dune"]);
    assert!(f.find("title:herbert").is_empty());
    assert!(f.find("100% ' OR").is_empty());

    assert_eq!(f.find(""), ["The Dune", "Éclair", urdu_title]);
    let query = SearchQuery {
        sort: SortBy::Series,
        descending: true,
        offset: 1,
        limit: Some(1),
        ..SearchQuery::default()
    };
    let page = f.library.search(query).unwrap();
    assert_eq!((page.total, page.books.len()), (3, 1));
    assert_eq!(page.books[0].title, "Éclair");

    let tags = f.library.groups(BookGroup::Tag).unwrap();
    assert_eq!(tags.len(), 3);
    assert_eq!((tags[0].value.as_str(), tags[0].books), ("Art", 1));
}

#[test]
fn books_that_are_there_twice_are_found() {
    let f = Fixture::new();
    let mut next = 0;
    let mut add = |title: &str, authors: &[&str]| {
        next += 1;
        let id = f.add(&format!("{next}.pdf"), &next.to_string());
        let update = DetailsChange {
            title: Some(title.into()),
            authors: Some(authors.iter().map(|a| a.to_string()).collect()),
            ..DetailsChange::default()
        };
        f.library.update(id, update).unwrap();
        id
    };
    let a = add("Gulistan!", &["Saadi Shirazi"]);
    let k = add("کتاب", &["علی"]);
    let b = add("The Rest", &["Saadi Shirazi"]);
    let c = add("gulistān", &["Shirazi, Saadi", "Translator"]);
    let d = add("Gulistan", &["Translator"]);
    add("Gulistan", &["Someone Else"]);
    add("Gulistan", &[]);
    add("Gulistan", &[]);
    let l = add("كتاب", &["علي"]);
    assert_eq!(f.library.duplicates().unwrap(), [vec![a, c, d], vec![k, l]]);
    f.library.delete(c).unwrap();
    f.library.delete(l).unwrap();
    assert!(f.library.duplicates().unwrap().is_empty());
    assert!(f.library.book(b).is_ok());
}

fn stocked_library() -> Fixture {
    let f = Fixture::new();
    let dracula = f.add("Dracula - Bram Stoker.epub", "1");
    let diwan = f.add("دیوان - غالب.pdf", "2");
    let peace = f.add("War and Peace - Leo Tolstoy.mobi", "3");
    let alive = f.add("Dead or Alive - Why Not.pdf", "4");
    let tags = |t: &[&str]| Some(t.iter().map(|s| s.to_string()).collect());
    let update = |id, update| {
        f.library.update(id, update).unwrap();
    };
    update(
        dracula,
        DetailsChange {
            tags: tags(&["Horror"]),
            rating_half_stars: Some(HalfStars(7)),
            publisher: Some("Archibald Constable".into()),
            pubdate: Some("1897-05-26".into()),
            languages: tags(&["eng"]),
            description: Some(
                "<p class=\"div\">A <b>count</b> from Transylvania &amp; after</p>".into(),
            ),
            identifiers: Some(BTreeMap::from([(
                "isbn".into(),
                "978-0-14-143984-6".into(),
            )])),
            series: Some("Gothic".into()),
            series_index: Some(2.0),
            ..DetailsChange::default()
        },
    );
    update(
        diwan,
        DetailsChange {
            tags: tags(&["Poetry"]),
            rating_half_stars: Some(HalfStars(10)),
            publisher: Some("مطبع نظامی".into()),
            pubdate: Some("1957".into()),
            languages: tags(&["urd"]),
            ..DetailsChange::default()
        },
    );
    update(
        peace,
        DetailsChange {
            tags: tags(&["Drama"]),
            rating_half_stars: Some(HalfStars(6)),
            pubdate: Some("1869-03".into()),
            languages: tags(&["ben", "eng"]),
            ..DetailsChange::default()
        },
    );
    let _ = alive;
    let state = |status, percent, last_read: &str| ReadingSummary {
        status,
        progress: Some(Progress(percent)),
        last_read: Some(last_read.into()),
        ..ReadingSummary::default()
    };
    let reading = state(ReadingStatus::Reading, 41.6, "2026-03-05 10:00:00");
    f.library.set_reading_summary(dracula, reading).unwrap();
    let finished = state(ReadingStatus::Finished, 100.0, "2025-12-31");
    f.library.set_reading_summary(diwan, finished).unwrap();
    let held = state(ReadingStatus::SetAside, 10.0, "2024-01-01");
    f.library.set_reading_summary(peace, held).unwrap();
    f.library
        .set_page_and_word_count(dracula, Some(400), Some(160_000))
        .unwrap();
    f.library
        .set_page_and_word_count(diwan, Some(90), None)
        .unwrap();
    f.library.set_cover(diwan, Some(JPEG.to_vec())).unwrap();
    let mark = NewHighlight {
        text: "blood is the life".into(),
        note: Some("Renfield".into()),
        start: Some("/a.".into()),
        end: Some("/b.".into()),
        ..NewHighlight::default()
    };
    f.library.add_highlight(dracula, mark).unwrap();
    // 2020-06-15 12:00 UTC, the same day everywhere
    f.sql(&format!(
        "UPDATE books SET added_at = 1592222400, modified_at = 1592222400 WHERE id = {diwan}"
    ));
    f
}

fn found(f: &Fixture, query: &str) -> String {
    let mut titles: Vec<&str> = f
        .find(query)
        .iter()
        .map(|t| match t.as_str() {
            "Dracula" => "D",
            "دیوان" => "G",
            "War and Peace" => "W",
            "Dead or Alive" => "A",
            other => panic!("{other}"),
        })
        .collect();
    titles.sort_unstable();
    titles.concat()
}

#[track_caller]
fn finds(f: &Fixture, cases: &[(&str, &str)]) {
    for (query, expected) in cases {
        assert_eq!(found(f, query), *expected, "{query}");
    }
}

#[test]
fn a_search_combines_with_and_or_not_and_brackets() {
    let f = stocked_library();
    finds(
        &f,
        &[
            ("war and peace", "W"),
            ("why not", "A"),
            ("dead or alive", "A"),
            ("war AND peace", "W"),
            ("dracula OR dead", "AD"),
            ("NOT dracula", "AGW"),
            ("tag:horror and not author:stoker", ""),
            ("tag:horror or tag:poetry", "DG"),
            ("not tag:horror", "AGW"),
            ("not not tag:horror", "D"),
            ("(tag:poetry or tag:drama) rating:>=4", "G"),
            ("tag:poetry or tag:drama rating:>=4", "G"),
            ("tag:drama or tag:poetry rating:>=4", "GW"),
            ("not (tag:poetry or tag:drama)", "AD"),
            ("not(tag:poetry)", ""),
            (r#"tag:horror "or" tag:poetry"#, ""),
            ("Tag:horror OR title:peace", "DW"),
        ],
    );
}

#[test]
fn a_search_finds_books_by_each_field() {
    let f = stocked_library();
    finds(
        &f,
        &[
            ("publisher:constable", "D"),
            ("publisher:نظامی", "G"),
            (r#"publisher:"=archibald constable""#, "D"),
            ("publisher:=constable", ""),
            ("language:urd", "G"),
            ("language:ur", "G"),
            ("languages:Urdu", "G"),
            ("language:اردو", "G"),
            ("language:en", "DW"),
            ("language:Bengali", "W"),
            ("format:pdf", "AG"),
            ("formats:EPUB", "D"),
            ("format:azw", ""),
            ("identifier:isbn", "D"),
            ("identifier:isbn:978", "D"),
            ("isbn:9780141439846", "D"),
            ("isbn:14-3984", "D"),
            ("identifier:doi", ""),
            ("description:transylvania", "D"),
            ("comments:\"count from\"", "D"),
            ("description:div", ""),
            ("status:reading", "D"),
            ("status:unread", "A"),
            ("status:finished", "G"),
            (r#"status:"on hold""#, "W"),
            ("status:onhold", "W"),
            ("cover:true", "G"),
            ("cover:false", "ADW"),
            ("highlights:true", "D"),
            ("highlights:false", "AGW"),
            ("highlights:1", "D"),
            ("highlights:>1", ""),
            ("highlights:renfield", "D"),
        ],
    );
}

#[test]
fn a_search_compares_numbers_and_dates() {
    let f = stocked_library();
    finds(
        &f,
        &[
            ("rating:3.5", "D"),
            ("rating:>=3.5", "DG"),
            ("rating:>3.5", "G"),
            ("rating:<4", "DW"),
            ("rating:!=5", "ADW"),
            ("not rating:>3", "AW"),
            ("rating:true", "DGW"),
            ("rating:false", "A"),
            ("rating:>=۴", "G"),
            ("rating:٥", "G"),
            ("progress:42", "D"),
            ("percent:>50", "G"),
            ("progress:<=41.6", "DW"),
            ("progress:false", "A"),
            ("pages:>100", "D"),
            ("pages:<=90", "G"),
            ("words:>1000", "D"),
            ("words:false", "AGW"),
            ("series_index:2", "D"),
            ("series_index:<2", ""),
            ("series:true", "D"),
            ("author:false", ""),
            ("tag:false", "A"),
            ("publisher:false", "AW"),
            ("pubdate:1957", "G"),
            ("pubdate:۱۹۵۷", "G"),
            ("pubdate:<1900", "DW"),
            ("pubdate:>=1897", "DG"),
            ("pubdate:1897-5", "D"),
            ("pubdate:1897-05-26", "D"),
            ("pubdate:>1897-05-25", "DG"),
            ("pubdate:1957-03", ""),
            ("pubdate:!=1957", "ADW"),
            ("pubdate:false", "A"),
            ("added:2020-06", "G"),
            ("date:<2021", "G"),
            ("added:>2021-01-01", "ADW"),
            ("added:today", "ADW"),
            ("added:>=yesterday", "ADW"),
            ("added:>7daysago", "ADW"),
            ("added:<7daysago", "G"),
            ("modified:>=1daysago", "ADW"),
            ("added:>99999999daysago", "ADGW"),
            ("added:<4000000daysago", ""),
            ("last_read:2026", "D"),
            ("last_read:<2026", "GW"),
            ("last_read:2025-12-31", "G"),
            ("last_read:false", "A"),
        ],
    );
}

#[test]
fn a_search_finds_books_by_custom_columns() {
    let f = stocked_library();
    f.sql(
        r##"INSERT INTO custom_columns (id, label, name, datatype, is_multiple, display) VALUES
            (1, 'shelf', 'Shelf', 'text', 0, '{}'), (2, 'moods', 'Moods', 'text', 1, '{}'),
            (3, 'count', 'Count', 'int', 0, '{}'), (4, 'weight', 'Weight', 'float', 0, '{}'),
            (5, 'stars', 'Stars', 'rating', 0, '{}'), (6, 'owned', 'Owned', 'bool', 0, '{}'),
            (7, 'bought', 'Bought', 'datetime', 0, '{}'), (8, 'cycle', 'Cycle', 'series', 0, '{}'),
            (9, 'notes', 'Notes', 'comments', 0, '{}');"##,
    );
    let id = |title: &str| f.books().iter().find(|b| b.title == title).unwrap().id;
    let set = |title, label: &str, value| {
        f.library
            .set_custom_value(id(title), label.into(), Some(value))
            .unwrap();
    };
    set("Dracula", "shelf", CustomValue::Text("Top left".into()));
    let moods = vec!["Dark".to_owned(), "اداس".to_owned()];
    set("Dracula", "moods", CustomValue::List(moods));
    set("دیوان", "moods", CustomValue::List(Vec::new()));
    set("Dracula", "count", CustomValue::Integer(3));
    set("دیوان", "count", CustomValue::Integer(12));
    set("Dracula", "weight", CustomValue::Float(1.5));
    set("Dracula", "stars", CustomValue::Integer(9));
    set("Dracula", "owned", CustomValue::Bool(true));
    set("دیوان", "owned", CustomValue::Bool(false));
    set(
        "Dracula",
        "bought",
        CustomValue::Date("2020-01-02T12:00:00+00:00".into()),
    );
    set("دیوان", "bought", CustomValue::Date("2021-07".into()));
    let cycle = CustomValue::Series {
        name: "Carpathians".into(),
        index: Some(1.0),
    };
    set("Dracula", "cycle", cycle);
    set(
        "Dracula",
        "notes",
        CustomValue::Text("<i>lent</i> to Mina".into()),
    );
    finds(
        &f,
        &[
            ("#shelf:left", "D"),
            ("#SHELF:\"=top left\"", "D"),
            ("#moods:اداس", "D"),
            ("#moods:=dark", "D"),
            ("#moods:true", "D"),
            ("#moods:false", "AGW"),
            ("#count:>3", "G"),
            ("#count:3", "D"),
            ("#count:!=3", "AGW"),
            ("#count:false", "AW"),
            ("#weight:<=1.5", "D"),
            ("#stars:4.5", "D"),
            ("#stars:>=4", "D"),
            ("#owned:true", "D"),
            ("#owned:yes", "D"),
            ("#owned:no", "G"),
            ("#owned:false", "AGW"),
            ("#bought:2020", "D"),
            ("#bought:>2020-12-31", "G"),
            ("#bought:2020-01-02", "D"),
            ("#cycle:carpath", "D"),
            ("#notes:\"lent to\"", "D"),
            ("#shelf:left or #count:12", "DG"),
            // No such column: words like any others
            ("#nothing:left", ""),
        ],
    );
}

#[test]
fn search_is_never_an_error() {
    let f = stocked_library();
    finds(
        &f,
        &[
            ("", "ADGW"),
            ("(", "ADGW"),
            (")", "ADGW"),
            (")) dracula ((", "D"),
            ("()", "ADGW"),
            ("tag:", "ADGW"),
            ("rating:>", "ADGW"),
            ("rating:>=", "ADGW"),
            ("pubdate:<", "ADGW"),
            ("pubdate:19", "ADGW"),
            ("pubdate:1957-", "ADGW"),
            ("added:7days", "ADGW"),
            ("added:tod", "ADGW"),
            ("status:rea", "ADGW"),
            ("cover:tr", "ADGW"),
            ("tag:horror and", "D"),
            ("tag:horror or", "D"),
            ("tag:horror not", "D"),
            ("tag:horror and (", "D"),
            ("(tag:horror or", "D"),
            ("AND dracula", "D"),
            ("not and or", ""),
            ("NOT AND OR", "ADGW"),
            // What makes no sense is searched for as words, as before
            ("rating:high", ""),
            ("cover:story", ""),
            ("status:quo", ""),
            ("foo:dracula", ""),
            ("language:foobar", ""),
            ("%' OR 1=1 --", ""),
            ("publisher:'); DROP TABLE books; --", ""),
            ("identifier:' OR 1=1 --", ""),
        ],
    );
}

#[test]
fn very_long_and_deep_searches_still_answer() {
    let f = stocked_library();
    let deep =
        |open: &str, close: &str| format!("{}tag:horror{}", open.repeat(5000), close.repeat(5000));
    assert_eq!(found(&f, &deep("(", ")")), "D");
    assert_eq!(found(&f, &deep("not ", "")), "D");
    assert_eq!(found(&f, &deep("(not ", ")")).len() % 2, 1);
    found(&f, &deep("(tag:x or (", "))"));
    found(&f, &deep("(a OR b c ", ")"));
    assert_eq!(found(&f, &"dracula ".repeat(50_000)), "D");
    assert_eq!(found(&f, &"tag:horror or ".repeat(3000)), "D");
    let many: String = (0..40_000).map(|i| format!("w{i} OR ")).collect();
    assert_eq!(found(&f, &format!("dracula OR {many}")), "D");
    let fields: String = (0..3000).map(|i| format!("publisher:p{i} or ")).collect();
    assert_eq!(found(&f, &format!("{fields} publisher:constable")), "D");
    let custom = "description:count ".repeat(3000);
    assert_eq!(found(&f, &custom), "D");
}
