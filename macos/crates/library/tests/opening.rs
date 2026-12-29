//! Creating and opening a library, and using it from several places at once.

mod common;

use common::{names, Fixture};
use kashkol_library::*;
use std::fs;

#[test]
fn one_library_can_be_used_from_several_threads() {
    fn check<T: Send + Sync + Clone + 'static>() {}
    check::<Library>();
}

#[test]
fn a_new_library_opens_again_and_a_newer_one_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("new");
    assert!(matches!(
        Library::open(folder.clone()),
        Err(Error::NotALibrary(_))
    ));
    let uuid = Library::create(folder.clone()).unwrap().uuid().unwrap();
    assert!(matches!(
        Library::create(folder.clone()),
        Err(Error::AlreadyALibrary(_))
    ));
    assert_eq!(Library::open(folder.clone()).unwrap().uuid().unwrap(), uuid);

    let db = rusqlite::Connection::open(folder.join(".library/library.db")).unwrap();
    db.pragma_update(None, "user_version", 99).unwrap();
    assert!(matches!(
        Library::open(folder),
        Err(Error::NewerLibrary { found: 99, .. })
    ));
}

#[test]
fn no_library_is_made_inside_a_calibre_library() {
    let dir = tempfile::tempdir().unwrap();
    let calibre = dir.path().join("calibre");
    fs::create_dir(&calibre).unwrap();
    fs::write(calibre.join("metadata.db"), "").unwrap();
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&calibre, &link).unwrap();
    for folder in [
        calibre.clone(),
        calibre.join("a/b"),
        link.clone(),
        link.join("a"),
    ] {
        let result = Library::create(folder);
        assert!(matches!(result, Err(Error::InsideCalibreLibrary(_))));
    }
    assert_eq!(names(&calibre), ["metadata.db"]);
}

#[test]
fn books_added_at_once_all_arrive() {
    let f = Fixture::new();
    let files: Vec<_> = (0..8)
        .map(|i| f.file(&format!("Same - Name.{i}.pdf"), format!("{i}")))
        .collect();
    std::thread::scope(|scope| {
        for (i, file) in files.into_iter().enumerate() {
            let library = if i % 2 == 0 {
                f.library.clone()
            } else {
                Library::open(f.library.folder()).unwrap()
            };
            scope.spawn(move || {
                let id = library.add(file).unwrap().book_id;
                let update = DetailsChange {
                    title: Some("Same".into()),
                    authors: Some(vec!["Name".into()]),
                    ..DetailsChange::default()
                };
                library.update(id, update).unwrap();
            });
        }
    });
    assert_eq!(f.names().len(), 8);
    assert_eq!(f.library.scan().unwrap().unchanged, 8);
}
