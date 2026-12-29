//! One book, one entry: which entries are made one, and that no time is lost.

mod common;

use kashkol_reading_data::Progress;
use std::collections::BTreeMap;
use std::fs;

use common::{Folder, NOW};
use kashkol_stats::{Book, Merged, Settings, Statistics};
use rusqlite::{Connection, params};

/// An entry of a made-up book, its checksum made of one letter.
fn entry(
    db: &Connection,
    md5: char,
    title: &str,
    authors: &str,
    language: &str,
    last_open: i64,
) -> i64 {
    db.execute(
        "INSERT INTO book VALUES(NULL, ?1, ?2, 0, ?3, 0, 100, 'N/A', ?4, ?5, 0, 0)",
        params![title, authors, last_open, language, checksum(md5)],
    )
    .unwrap();
    db.last_insert_rowid()
}

fn checksum(letter: char) -> String {
    letter.to_string().repeat(32)
}

/// `count` pages from `page` on, a minute each, from `start` on.
fn visits(db: &Connection, book: i64, page: u32, count: u32, start: i64, layout: u32) {
    for i in 0..count {
        db.execute(
            "INSERT INTO page_stat_data VALUES(?1, ?2, ?3, 60, ?4)",
            params![book, page + i, start + i64::from(i) * 60, layout],
        )
        .unwrap();
    }
}

fn open(folder: &Folder) -> Statistics {
    Statistics::new(&folder.database(), Settings::default())
}

/// A database as KOReader makes it, and a second way into it.
fn made(name: &str) -> (Folder, Connection) {
    let folder = Folder::new(name);
    open(&folder).is_read_only().unwrap();
    let db = Connection::open(folder.database()).unwrap();
    (folder, db)
}

fn merge(folder: &Folder) -> Option<Merged> {
    open(folder).merge_duplicates(&|_| false).unwrap()
}

/// Seconds as noted down, in all and on each day.
fn time(db: &Connection) -> (i64, BTreeMap<String, i64>) {
    let mut query = db
        .prepare(
            "SELECT date(start_time, 'unixepoch'), sum(duration) FROM page_stat_data GROUP BY 1",
        )
        .unwrap();
    let days: BTreeMap<String, i64> = query
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    (days.values().sum(), days)
}

/// Everything in the two tables KOReader reads.
fn dump(db: &Connection) -> Vec<String> {
    let mut all = Vec::new();
    for sql in [
        "SELECT * FROM book ORDER BY id",
        "SELECT * FROM page_stat_data ORDER BY id_book, page, start_time",
    ] {
        let mut query = db.prepare(sql).unwrap();
        let columns = query.column_count();
        let mut rows = query.query([]).unwrap();
        while let Some(row) = rows.next().unwrap() {
            let values: Vec<String> = (0..columns)
                .map(|i| format!("{:?}", row.get_ref(i).unwrap()))
                .collect();
            all.push(values.join("|"));
        }
    }
    all
}

fn ids(db: &Connection) -> Vec<i64> {
    let mut query = db.prepare("SELECT id FROM book ORDER BY id").unwrap();
    let ids = query.query_map([], |r| r.get(0)).unwrap();
    ids.map(Result::unwrap).collect()
}

const DAY: i64 = 86_400;

/// Three entries of one book, two visits of them noted twice.
fn three(db: &Connection) -> [i64; 3] {
    let a = entry(db, 'a', "The Lamp", "Ann Writer", "en", NOW);
    let b = entry(
        db,
        'b',
        "the  lamp ",
        "ann writer\0",
        "en-GB",
        NOW + 2 * DAY,
    );
    let c = entry(db, 'c', "The Lamp", "Ann  Writer", "N/A", NOW + DAY);
    visits(db, a, 1, 3, NOW, 100);
    visits(db, b, 4, 3, NOW + DAY, 250);
    visits(db, c, 7, 2, NOW + 2 * DAY, 100);
    // One visit noted twice alike, and one with a longer copy.
    db.execute(
        "INSERT INTO page_stat_data VALUES(?1, 1, ?2, 60, 100)",
        params![c, NOW],
    )
    .unwrap();
    db.execute(
        "INSERT INTO page_stat_data VALUES(?1, 3, ?2, 90, 100)",
        params![c, NOW + 120],
    )
    .unwrap();
    db.execute(
        "UPDATE book SET highlights = 3, notes = 1 WHERE id = ?1",
        [a],
    )
    .unwrap();
    db.execute(
        "UPDATE book SET highlights = 2, notes = 2 WHERE id = ?1",
        [c],
    )
    .unwrap();
    [a, b, c]
}

#[test]
fn three_entries_become_one_and_no_time_is_lost() {
    let (folder, db) = made("merge-three");
    let [_, b, _] = three(&db);
    let other = entry(&db, 'd', "Alone", "Bo", "en", NOW);
    visits(&db, other, 1, 2, NOW + 3 * DAY, 100);
    let before = time(&db);
    let original = dump(&db);

    let merged = merge(&folder).unwrap();
    assert_eq!((merged.records_before, merged.records_after), (4, 2));
    assert_eq!((merged.books, merged.doubtful.len()), (1, 0));
    assert_eq!((merged.doubles, merged.doubled_seconds), (2, 120));
    // The last opened stays.
    assert_eq!(ids(&db), [b, other]);
    let after = time(&db);
    assert_eq!(after.0, before.0 - 120);
    let day = common_day(NOW);
    assert_eq!(after.1[&day], before.1[&day] - 120);
    assert_eq!(after.1.len(), before.1.len());
    for (date, seconds) in &after.1 {
        if *date != day {
            assert_eq!(*seconds, before.1[date]);
        }
    }
    let kept: (i64, i64, i64, i64, i64, i64) = db
        .query_row(
            "SELECT highlights, notes, last_open, total_read_pages, total_read_time,
                 (SELECT duration FROM page_stat_data WHERE id_book = book.id AND page = 3)
             FROM book WHERE id = ?1",
            [b],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .unwrap();
    let shown: (i64, i64) = db
        .query_row(
            "SELECT count(DISTINCT page), sum(duration) FROM page_stat WHERE id_book = ?1",
            [b],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(kept, (3, 2, NOW + 2 * DAY, shown.0, shown.1, 90));

    // The copy beside it has all as it was.
    let copy = folder.0.join("statistics.sqlite3.before-merge");
    assert_eq!(dump(&Connection::open(&copy).unwrap()), original);
    assert!(
        !folder
            .0
            .join("statistics.sqlite3.before-merge.part")
            .exists()
    );

    // Again changes nothing, not a byte.
    let bytes = fs::read(folder.database()).unwrap();
    assert_eq!(merge(&folder), None);
    assert_eq!(fs::read(folder.database()).unwrap(), bytes);
}

fn common_day(time: i64) -> String {
    Connection::open_in_memory()
        .unwrap()
        .query_row("SELECT date(?1, 'unixepoch')", [time], |r| r.get(0))
        .unwrap()
}

#[test]
fn an_entry_whose_file_is_there_stays() {
    let (folder, db) = made("merge-present");
    let [a, _, _] = three(&db);
    let there = checksum('a');
    open(&folder)
        .merge_duplicates(&|md5| md5 == there)
        .unwrap()
        .unwrap();
    assert_eq!(ids(&db), [a]);
}

#[test]
fn doubtful_entries_stay_apart() {
    let (folder, db) = made("merge-doubtful");
    let pair = |title: &str, authors: [&str; 2], languages: [&str; 2]| {
        [
            entry(&db, 'a', title, authors[0], languages[0], NOW),
            entry(
                &db,
                'b',
                &format!("{title} "),
                authors[1],
                languages[1],
                NOW,
            ),
        ]
    };
    let mut expected = [
        pair("Two Authors", ["Ann", "Bo"], ["en", "en"]),
        pair("One Word Alike", ["Ann Writer", "Ann Other"], ["en", "en"]),
        pair("No Author", ["N/A", "N/A"], ["en", "en"]),
        pair("Nobody Known", ["Unknown", "Unknown"], ["en", "en"]),
        pair("Untitled", ["Ann", "Ann"], ["en", "en"]),
        pair("Two Languages", ["Ann", "Ann"], ["en", "bn"]),
        pair("Volumes", ["Ann", "Ann"], ["en", "en"]),
        pair("At Once", ["Ann", "Ann"], ["en", "en"]),
    ];
    let [first, second] = expected[6];
    for (id, series) in [(first, "Sea #1"), (second, "Sea #2")] {
        db.execute(
            "UPDATE book SET series = ?1 WHERE id = ?2",
            params![series, id],
        )
        .unwrap();
    }
    let [first, second] = expected[7];
    visits(&db, first, 1, 3, NOW, 100);
    visits(&db, second, 9, 1, NOW + 30, 100);
    let before = dump(&db);

    let merged = merge(&folder).unwrap();
    assert_eq!(merged.records_after, merged.records_before);
    assert_eq!(merged.books, 0);
    let mut doubtful = merged.doubtful;
    doubtful.sort();
    expected.sort();
    assert_eq!(
        doubtful,
        expected
            .iter()
            .map(|pair| pair.to_vec())
            .collect::<Vec<_>>()
    );
    assert_eq!(dump(&db), before);
    // Nothing to keep a copy of.
    assert!(!folder.0.join("statistics.sqlite3.before-merge").exists());
    assert_eq!(merge(&folder), None);
}

/// Reads `pages` pages of a file of the made-up book, as the reader does.
fn read(statistics: &mut Statistics, book: &Book, pages: u32, now: i64) {
    statistics.adopt(&[], book, 100).unwrap();
    let mut session = statistics.start(book.clone(), 100, now);
    for page in 1..=pages + 1 {
        let _ = session.turn(page, now + 60 * i64::from(page));
    }
    statistics.flush(&mut session, now + 4000).unwrap();
}

fn file(md5: char) -> Book {
    Book {
        title: "The Lamp".into(),
        authors: Some("Ann Writer".into()),
        md5: checksum(md5),
        language: Some("en".into()),
        ..Book::default()
    }
}

#[test]
fn an_old_file_opened_again_begins_no_new_entry() {
    let (folder, db) = made("merge-old");
    let [_, b, _] = three(&db);
    merge(&folder).unwrap();
    let mut statistics = open(&folder);
    for (i, md5) in ['a', 'b', 'c', 'a'].into_iter().enumerate() {
        read(&mut statistics, &file(md5), 2, NOW + DAY * (5 + i as i64));
        assert_eq!(ids(&db), [b], "{md5}");
    }
    // The time left is told of an old file too.
    let s = open(&folder);
    let of_old = s.left_of(&checksum('c'), Progress::NONE).unwrap();
    assert_eq!(of_old, s.left_of(&checksum('a'), Progress::NONE).unwrap());
    // As the reader tells it when a file at one place is the old one again.
    assert!(!statistics.adopt(&[checksum('b')], &file('a'), 100).unwrap());
    assert_eq!(ids(&db), [b]);
}

#[test]
fn a_changed_file_takes_over_the_entry() {
    let (folder, db) = made("merge-changed");
    let mut statistics = open(&folder);
    read(&mut statistics, &file('a'), 3, NOW);
    let first = ids(&db);
    read(&mut statistics, &file('b'), 3, NOW + DAY);
    assert_eq!(ids(&db), first);
    read(&mut statistics, &file('a'), 1, NOW + 2 * DAY);
    assert_eq!(ids(&db), first);
    // Another volume, language or author is another book.
    let mut others = [file('c'), file('d'), file('e')];
    others[0].language = Some("bn".into());
    others[1].authors = Some("Bo".into());
    others[2].authors = None;
    for (i, other) in others.iter().enumerate() {
        read(&mut statistics, other, 1, NOW + DAY * (3 + i as i64));
    }
    assert_eq!(ids(&db).len(), 4);
}

#[test]
fn cut_off_or_out_of_room_it_is_as_before_and_is_done_later() {
    let (folder, db) = made("merge-cut");
    three(&db);
    let second = entry(&db, 'e', "Other", "Bo", "en", NOW);
    entry(&db, 'f', "Other", "Bo", "en", NOW + 1);
    let before = dump(&db);
    // It fails after the first book has been made one.
    db.execute_batch(&format!(
        "CREATE TRIGGER stop BEFORE DELETE ON book WHEN old.id = {second}
         BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END"
    ))
    .unwrap();
    assert!(open(&folder).merge_duplicates(&|_| false).is_err());
    assert_eq!(dump(&db), before);
    db.execute_batch("DROP TRIGGER stop").unwrap();

    // Someone else holds the file.
    db.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(open(&folder).merge_duplicates(&|_| false).is_err());
    db.execute_batch("ROLLBACK").unwrap();
    assert_eq!(dump(&db), before);

    // No room for the copy: nothing is done without it.
    let copy = folder.0.join("statistics.sqlite3.before-merge");
    let _ = fs::remove_file(&copy);
    fs::create_dir_all(copy.join("in the way")).unwrap();
    assert!(open(&folder).merge_duplicates(&|_| false).is_err());
    assert_eq!(dump(&db), before);
    fs::remove_dir_all(&copy).unwrap();

    assert_eq!(merge(&folder).unwrap().records_after, 2);
}

#[test]
fn a_read_only_file_is_left_alone() {
    let (folder, db) = made("merge-readonly");
    three(&db);
    let before = dump(&db);
    drop(db);
    let mut locked = fs::metadata(folder.database()).unwrap().permissions();
    locked.set_readonly(true);
    fs::set_permissions(folder.database(), locked).unwrap();
    let bytes = fs::read(folder.database()).unwrap();
    assert!(open(&folder).merge_duplicates(&|_| false).is_err());
    assert_eq!(fs::read(folder.database()).unwrap(), bytes);
    assert_eq!(dump(&Connection::open(folder.database()).unwrap()), before);
}

#[test]
fn a_missing_database_is_not_made() {
    let folder = Folder::new("merge-none");
    assert_eq!(merge(&folder), None);
    assert!(!folder.database().exists());
}

/// Two entries, each with its title and authors, and whether they become one.
fn one(name: &str, [a, b]: [(&str, &str); 2]) -> bool {
    let (folder, db) = made(name);
    entry(&db, 'a', a.0, a.1, "en", NOW);
    entry(&db, 'b', b.0, b.1, "N/A", NOW + 1);
    merge(&folder).unwrap().records_after == 1
}

#[test]
fn a_name_is_its_words() {
    for (i, (a, b)) in [
        ("Roe, Richard, 1951-", "Richard Roe"),
        ("Doe, Jane", "Jane Doe (1890-1976)"),
        ("J.R. Poe", "Poe, J R"),
        ("Ann Writer\nBo Other", "Other, Bo\nWriter, Ann"),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(one(&format!("name-{i}"), [("T", a), ("T", b)]), "{a} {b}");
    }
    for (i, (a, b)) in [
        // Father and son, and one word alike.
        ("Roe, Richard", "Roe, Robert"),
        ("Richard Roe", "Richard Roe Jr."),
        ("Richard Roe", "Jane Roe"),
        ("Ann Writer\nBo Other", "Ann Writer"),
        ("Ann Bo\nCy Dee", "Ann Cy\nBo Dee"),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(!one(&format!("apart-{i}"), [("T", a), ("T", b)]), "{a} {b}");
    }
}

#[test]
fn bangla_spellings_are_one() {
    // Long and short signs, a joiner, and a sign written in two parts.
    assert!(one(
        "bangla",
        [
            ("নীল দূর\u{9cb}", "ঊষা রায়"),
            ("নিল দু\u{200c}র\u{9c7}\u{9be}", "রা\u{9df} ঊষা"),
        ]
    ));
    // Another consonant is another word.
    assert!(!one("bangla-apart", [("নীল", "ঊষা রায়"), ("নীর", "ঊষা রায়")]));
}

#[test]
fn an_entry_without_its_author_joins_the_only_other() {
    let title = "The Red Lamp";
    for (i, nobody) in ["Unknown", "N/A", ""].into_iter().enumerate() {
        let (folder, db) = made(&format!("lacks-{i}"));
        entry(&db, 'a', title, "Ann Writer", "en", NOW);
        // The last opened stays, and takes the name.
        let stays = entry(&db, 'b', title, nobody, "N/A", NOW + 1);
        assert_eq!(merge(&folder).unwrap().records_after, 1);
        let kept: (i64, String) = db
            .query_row("SELECT id, authors FROM book", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(kept, (stays, "Ann Writer".to_owned()));
    }
    assert!(!one(
        "lacks-short",
        [("Red Lamp", "Ann Writer"), ("Red Lamp", "Unknown")]
    ));
    assert!(!one("lacks-both", [(title, "N/A"), (title, "Unknown")]));

    // Two named authors, or the same one twice: the third stays by itself.
    for (i, (third, left)) in [("Bo Other", 3), ("Ann Writer", 2)].into_iter().enumerate() {
        let (folder, db) = made(&format!("lacks-three-{i}"));
        entry(&db, 'a', title, "Ann Writer", "en", NOW);
        entry(&db, 'b', title, "Unknown", "en", NOW);
        entry(&db, 'c', title, third, "en", NOW);
        assert_eq!(merge(&folder).unwrap().records_after, left);
    }
    // Another language or series, and reading at once.
    for (i, (language, series, at_once)) in [
        ("bn", "N/A", false),
        ("en", "Sea #2", false),
        ("en", "N/A", true),
    ]
    .into_iter()
    .enumerate()
    {
        let (folder, db) = made(&format!("lacks-not-{i}"));
        let a = entry(&db, 'a', title, "Ann Writer", "en", NOW);
        let b = entry(&db, 'b', title, "Unknown", language, NOW);
        for (id, series) in [(a, "Sea #1"), (b, series)] {
            db.execute(
                "UPDATE book SET series = ?1 WHERE id = ?2",
                params![series, id],
            )
            .unwrap();
        }
        if at_once {
            visits(&db, a, 1, 2, NOW, 100);
            visits(&db, b, 5, 1, NOW + 30, 100);
        }
        assert_eq!(merge(&folder).unwrap().records_after, 2, "{i}");
    }
}

#[test]
fn a_changed_file_is_known_by_the_words_of_a_name() {
    let (folder, db) = made("merge-twin-words");
    let mut statistics = open(&folder);
    read(&mut statistics, &file('a'), 2, NOW);
    let first = ids(&db);
    let mut changed = file('b');
    changed.authors = Some("Writer, Ann, 1951-".into());
    read(&mut statistics, &changed, 2, NOW + DAY);
    assert_eq!(ids(&db), first);
}
