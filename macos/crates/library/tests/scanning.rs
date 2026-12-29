//! A scan finds what was changed in the library folder by hand.

mod common;

use common::{epub, Fixture};
use std::fs;

#[test]
fn scan_follows_renames() {
    let f = Fixture::new();
    let a = f.add("A - X.pdf", "a");
    let b = f.add("B - X.pdf", "b");
    let c = f.add("C - X.pdf", "c");
    let d = f.add("D - X.pdf", "d");
    fs::rename(f.path("A - X.pdf"), f.path("tmp")).unwrap();
    fs::rename(f.path("B - X.pdf"), f.path("A - X.pdf")).unwrap();
    fs::rename(f.path("tmp"), f.path("B - X.pdf")).unwrap();
    fs::rename(f.path("C - X.pdf"), f.path("نیا نام.pdf")).unwrap();
    fs::rename(f.path("D - X.pdf"), f.outside.join("d")).unwrap();
    fs::write(f.path("E - X.pdf"), "e").unwrap();
    fs::write(f.path("E - X.mobi"), "e2").unwrap();
    fs::write(f.path("copy.pdf"), "a").unwrap();
    for other in ["notes.md", "photo.png", "plain.txt"] {
        fs::write(f.path(other), other).unwrap();
    }

    let report = f.library.scan().unwrap();
    assert_eq!(report.renamed.len(), 3, "{report:?}");
    assert_eq!(report.missing, ["D - X.pdf"]);
    assert_eq!(report.adopted.len(), 2);
    assert_eq!(report.adopted[0].book_id, report.adopted[1].book_id);
    assert_eq!(report.duplicates.len(), 1);
    assert_eq!(report.ignored, ["notes.md", "photo.png", "plain.txt"]);
    let name = |id| f.library.book(id).unwrap().files[0].name.clone();
    assert_eq!(name(a), "B - X.pdf");
    assert_eq!(name(b), "A - X.pdf");
    assert_eq!(name(c), "نیا نام.pdf");
    assert!(f.library.book(d).unwrap().files[0].missing);

    let second = f.library.scan().unwrap();
    assert_eq!((second.unchanged, second.missing.len()), (5, 1));
    assert!(second.renamed.is_empty() && second.adopted.is_empty());

    fs::rename(f.outside.join("d"), f.path("D back.pdf")).unwrap();
    f.library.scan().unwrap();
    let back = &f.library.book(d).unwrap().files[0];
    assert_eq!((back.missing, back.name.as_str()), (false, "D back.pdf"));
}

#[test]
fn scan_sees_changed_contents() {
    let f = Fixture::new();
    let id = f.add("A - X.pdf", "a");
    fs::write(f.path("A - X.pdf"), "changed").unwrap();
    assert_eq!(f.library.scan().unwrap().changed, ["A - X.pdf"]);
    assert_eq!(f.library.book(id).unwrap().files[0].size, 7);
    assert_eq!(f.library.scan().unwrap().unchanged, 1);
}

#[test]
fn scanning_again_writes_nothing_and_takes_a_file_once_whole() {
    let f = Fixture::new();
    f.add("A - X.pdf", "a");
    fs::write(f.path("copy.pdf"), "a").unwrap();
    f.library.scan().unwrap();
    let state = || {
        ["library.db", "library.db-wal", "lock"].map(|name| {
            let meta = fs::metadata(f.path(".library").join(name)).unwrap();
            (meta.len(), meta.modified().unwrap())
        })
    };
    let before = state();
    for _ in 0..3 {
        assert_eq!(f.library.scan().unwrap().duplicates.len(), 1);
    }
    assert_eq!(state(), before);

    let whole = epub("Whole", "Z", None);
    fs::write(f.path("w.epub"), &whole[..whole.len() / 2]).unwrap();
    let report = f.library.scan().unwrap();
    assert_eq!((report.problems.len(), report.adopted.len()), (1, 0));
    fs::write(f.path("w.epub"), &whole).unwrap();
    assert_eq!(f.library.scan().unwrap().adopted.len(), 1);
    assert_eq!(f.find("whole"), ["Whole"]);
}
