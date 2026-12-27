//! What needs a real file system.

mod common;

use std::os::unix::fs::symlink;

use book_library::{Options, SortBy, list};
use common::{scratch, write};

#[test]
fn symlink_loops_end() {
    let root = scratch("loops");
    write(&root.join("a/one.epub"), b"x");
    write(&root.join("b/two.epub"), b"x");
    symlink("..", root.join("a/up")).unwrap();
    symlink("../b", root.join("a/across")).unwrap();
    symlink("../a", root.join("b/back")).unwrap();
    symlink("self", root.join("self")).unwrap();
    symlink("nowhere", root.join("dangling.epub")).unwrap();
    let flat = Options {
        flat: true,
        sort: SortBy::Size,
        ..Options::default()
    };
    let listing = list(&root, &flat).unwrap();
    let count = |name: &str| listing.entries.iter().filter(|e| *e.name == *name).count();
    // Each file once directly and once through the link to its folder.
    assert_eq!((count("one.epub"), count("two.epub")), (2, 2));
    assert_eq!(listing.entries.len(), 4);
}

#[test]
fn missing_and_empty_folders() {
    let root = scratch("empty");
    assert!(list(&root, &Options::default()).unwrap().entries.is_empty());
    assert!(list(&root.join("missing"), &Options::default()).is_err());
}
