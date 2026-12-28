use super::*;

/// The subjects one book's tags lead to, before the size limit
fn of(raw: &str) -> Vec<String> {
    let mut subjects = Subjects::default();
    for id in 0..3 {
        subjects.set_book(id, raw.as_bytes());
    }
    let mut names: Vec<String> = subjects.subjects().into_iter().map(|c| c.name).collect();
    names.sort();
    names
}

#[test]
fn variants_join() {
    assert_eq!(
        of("Thriller\nthrillers; Thriller & Suspense, SUSPENSE ,Thriller &amp; Suspense"),
        ["Thriller"]
    );
    assert_eq!(
        of("Mysteries\nDetective and mystery stories\nCrime\nরহস্য\nগোয়েন্দা\nجاسوسی"),
        ["Mystery"]
    );
    assert_eq!(
        of("Science Fiction & Fantasy"),
        ["Fantasy", "Science Fiction"]
    );
    assert_eq!(
        of("Horror tales، Love stories؛ Children's Books"),
        ["Children's", "Horror", "Romance"]
    );
    assert_eq!(of("ছোট গল্প\nافسانے\nShort Story"), ["Short stories"]);
}

#[test]
fn paths_give_the_most_specific_useful_part() {
    assert_eq!(of("Fiction / Mystery & Detective / General"), ["Mystery"]);
    assert_eq!(of("Fiction / Fantasy / Dragon Riders"), ["Fantasy"]);
    assert_eq!(of("Crafts / Paper Folding"), ["Paper Folding"]);
    assert_eq!(of("Fiction - Horror"), ["Horror"]);
    assert_eq!(of("Lighthouses -- History -- Fiction"), ["Lighthouses"]);
    assert_eq!(of("Harbours -- Juvenile fiction"), ["Children's"]);
    assert_eq!(
        of("Lighthouses -- Social life and customs -- 19th century -- Fiction"),
        ["Lighthouses"]
    );
    assert_eq!(of("sf_space_opera"), ["Science Fiction"]);
    assert_eq!(of("Ruritania -- History"), ["History"]);
    assert_eq!(of("Readers: Young Adult (Gr. 7-9)"), ["Young Adult"]);
    assert!(of("Jo Bloggs (Fictitious character) -- Fiction").is_empty());
}

#[test]
fn what_says_nothing_is_left_out() {
    for tag in [
        "General",
        "ADULT",
        "Fiction",
        "N/A",
        "Unknown",
        "Fiction / General",
        "বাংলা",
        "1984",
        "20 - 30",
        "!!!",
        "x",
        "http://example.invalid/books/thriller",
        "www.example.invalid",
        "someone@example.invalid",
        "Scanned by a friend",
        "Zed's eBook",
        "XYZ Books",
        "Kindle Shelf",
        "ABC123000",
        "ABC123000 - CRAFTS / Buyer",
        "12zed",
        "pile7",
        "N.Z.)",
        "&#160",
        "公众号：某某",
        "Ã©tude",
        "ab\u{FFFD}cd",
        "ককখগবই",
        "one two three four five six seven eight",
    ] {
        assert!(of(tag).is_empty(), "{tag}");
    }
    // Close to the rules, but words
    for tag in ["20th Century", "মমতা", "অনবরত", "Rare books", "WW2"] {
        assert_eq!(of(tag), [tag]);
    }
}

#[test]
fn spellings_and_scripts() {
    // Composed and not, both forms of য়, Arabic letters for Urdu ones
    assert_eq!(of("Cafe\u{301}s\nCAFÉS"), ["Cafés"]);
    assert_eq!(of("\u{9DF}মুনা\n\u{9AF}\u{9BC}মুনা").len(), 1);
    assert_eq!(of("کشتی\nكشتي").len(), 1);
    assert_eq!(of("می\u{200C}نا\nمینا").len(), 1);
    // Direction and control characters
    assert_eq!(of("\u{202B}باغبانی\u{202C}\u{200F}\u{7}"), ["باغبانی"]);
    assert_eq!(of("Gar\u{1}den \t  Sheds"), ["Gar den Sheds"]);

    let mut subjects = Subjects::default();
    subjects.set_book(1, b"gardening");
    subjects.set_book(2, b"Gardening");
    subjects.set_book(3, b"Gardening");
    assert_eq!(subjects.subjects()[0].name, "Gardening");
}

#[test]
fn size_order_updates_and_books_without() {
    let mut subjects = Subjects::default();
    for id in 1..=5 {
        subjects.set_book(id, b"Poetry\nBees");
    }
    for id in 6..=8 {
        subjects.set_book(id, b"Zoo\nArt");
    }
    subjects.set_book(9, b"");
    subjects.set_book(10, b"Rare Subject");
    let names = |subjects: &Subjects| -> Vec<(String, usize)> {
        subjects
            .subjects()
            .into_iter()
            .map(|c| (c.name, c.books.len()))
            .collect()
    };
    let n = |name: &str, books| (name.to_owned(), books);
    assert_eq!(
        names(&subjects),
        [n("Bees", 5), n("Poetry", 5), n("Art", 3), n("Zoo", 3)]
    );
    assert_eq!(subjects.without_subject(), [9, 10]);

    subjects.remove_book(6);
    subjects.set_book(1, b"Art");
    assert_eq!(
        names(&subjects),
        [n("Bees", 4), n("Poetry", 4), n("Art", 3)]
    );
    assert_eq!(subjects.without_subject(), [9, 10]);
    for id in 1..=10 {
        subjects.remove_book(id);
    }
    assert!(subjects.groups.is_empty() && subjects.books.is_empty());
}

#[test]
fn overrides() {
    let mut subjects = Subjects::new([
        ("Bees".to_owned(), Override::Hidden),
        (
            "my SHELF".to_owned(),
            Override::Subject("thrillers".to_owned()),
        ),
        ("Poetry".to_owned(), Override::Subject("Verse".to_owned())),
    ]);
    for id in 0..3 {
        subjects.set_book(id, b"bees\nMy shelf\npoetry\nSuspense");
    }
    let names: Vec<_> = subjects.subjects().into_iter().map(|c| c.name).collect();
    assert_eq!(names, ["Thriller", "Verse"]);
}

#[test]
fn awkward_input() {
    assert!(of("").is_empty());
    assert!(of("\n\n;;,,\r\n").is_empty());
    assert!(of(&"ক".repeat(1 << 20)).is_empty());
    assert!(of(&"a ".repeat(1 << 18)).is_empty());
    let many: String = (0..500).map(|i| format!("Subject number {i}\n")).collect();
    assert_eq!(of(&many).len(), 500);

    let mut subjects = Subjects::default();
    for id in 0..3 {
        subjects.set_book(id, b"Poetry\n\xff\xfe\xc3\nHistory");
    }
    assert_eq!(subjects.subjects().len(), 2);
}

#[test]
fn every_table_name_is_written_as_a_key_and_used_once() {
    let mut seen = BTreeSet::new();
    for (subject, names) in table::SUBJECTS {
        for name in *names {
            assert_eq!(text::key(&text::clean(name)), *name, "{subject}");
            assert!(seen.insert(*name), "{name}");
        }
    }
}
