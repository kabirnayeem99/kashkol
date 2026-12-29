use kashkol_core::mcp::McpServer;
use kashkol_core::{library_book_for, BookTools};
use kashkol_koreader::EReaderBook;
use kashkol_library::{DetailsChange, Library, NewHighlight, Place, Progress};
use std::fs;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;

const PACKAGE: &str = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:identifier id="uid">made-up</dc:identifier>
<dc:title>Old Lamp</dc:title>
<dc:language>en</dc:language>
</metadata>
<manifest><item id="one" href="one.xhtml" media-type="application/xhtml+xml"/></manifest>
<spine><itemref idref="one"/></spine>
</package>"#;

fn epub() -> Vec<u8> {
    let page = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>A made-up page about a lantern.</p></body></html>";
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in [
        ("mimetype", "application/epub+zip"),
        ("META-INF/container.xml", CONTAINER),
        ("content.opf", PACKAGE),
        ("one.xhtml", page),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// A PNG of one pixel.
const PICTURE: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d, 0xb0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

#[test]
fn the_cover_and_details_go_into_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(dir.path().join("Books")).unwrap();
    let source = dir.path().join("lamp.epub");
    fs::write(&source, epub()).unwrap();
    let id = library.add(source).unwrap().book_id;
    let update = DetailsChange {
        title: Some("নতুন বাতি".into()),
        authors: Some(vec!["A Made Writer".into()]),
        ..DetailsChange::default()
    };
    library.update(id, update).unwrap();
    library.set_cover(id, Some(PICTURE.to_vec())).unwrap();
    let file = |library: &Library| library.book(id).unwrap().files[0].clone();
    let before = file(&library);
    let bytes = fs::read(&before.path).unwrap();
    kashkol_core::index_epub(&library, &before.sha256, &before.path).unwrap();

    let tools = BookTools::new(library.clone());
    let dry = tools.write_details_into_book(id, false).unwrap().unwrap();
    assert!(!dry.changes.is_empty());
    assert_eq!(dry.original_bytes, before.size);
    assert_eq!(fs::read(&before.path).unwrap(), bytes);
    assert_eq!(file(&library), before);

    let server = McpServer::new(library.clone());
    let line = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"preview_epub_changes","arguments":{{"book_id":{id}}}}}}}"#
    );
    let answer = server.handle(&line).unwrap();
    assert!(
        answer.contains("A Made Writer") && answer.contains("\"isError\":false"),
        "{answer}"
    );
    assert_eq!(file(&library), before);

    let done = tools.write_details_into_book(id, true).unwrap().unwrap();
    assert_eq!(done.changes, dry.changes);
    let after = file(&library);
    assert_ne!(after.sha256, before.sha256);
    assert!(after.has_original);
    assert!(
        library.books_to_index().unwrap().is_empty(),
        "still indexed"
    );
    assert_eq!(
        library.search_inside("lantern", None, 5, 5).unwrap().len(),
        1
    );

    let again = tools.write_details_into_book(id, true).unwrap().unwrap();
    assert_eq!(again.changes, Vec::<String>::new());
    assert_eq!(file(&library), after);

    let mut seen = 0;
    tools
        .write_all_details(false, |_, result| {
            seen += 1;
            assert_eq!(result.unwrap().unwrap().original_bytes, 0);
        })
        .unwrap();
    assert_eq!(seen, 1);

    tools.restore_originals(id).unwrap();
    assert_eq!(fs::read(&before.path).unwrap(), bytes);
}

/// A library with one made-up book whose details differ from its file's.
fn edited() -> (tempfile::TempDir, Library, i64) {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(dir.path().join("Books")).unwrap();
    let source = dir.path().join("lamp.epub");
    fs::write(&source, epub()).unwrap();
    let id = library.add(source).unwrap().book_id;
    retitle(&library, id, "New Lamp");
    (dir, library, id)
}

fn retitle(library: &Library, id: i64, title: &str) {
    let update = DetailsChange {
        title: Some(title.into()),
        ..DetailsChange::default()
    };
    library.update(id, update).unwrap();
}

fn contents(library: &Library, id: i64) -> Vec<u8> {
    fs::read(&library.book(id).unwrap().files[0].path).unwrap()
}

#[test]
fn several_edits_make_one_write() {
    let (_dir, library, id) = edited();
    let tools = BookTools::new(library.clone());
    let before = contents(&library, id);
    tools.mark_for_writing(&[id]);
    retitle(&library, id, "Newer Lamp");
    tools.mark_for_writing(&[id, id]);
    assert_eq!(contents(&library, id), before, "not before it is asked to");
    assert_eq!(tools.write_marked(), []);
    let once = contents(&library, id);
    assert_ne!(once, before);
    assert_eq!(tools.write_marked(), []);
    assert_eq!(contents(&library, id), once);
}

#[test]
fn a_failed_write_keeps_the_change_and_is_tried_again() {
    let (_dir, library, id) = edited();
    let tools = BookTools::new(library.clone());
    let path = library.book(id).unwrap().files[0].path.clone();
    let before = contents(&library, id);
    let mut locked = fs::metadata(&path).unwrap().permissions();
    let open = locked.clone();
    locked.set_readonly(true);
    fs::set_permissions(&path, locked).unwrap();

    tools.mark_for_writing(&[id]);
    let problems = tools.write_marked();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].reason, "Its file is read-only.");
    assert_eq!(library.book(id).unwrap().title, "New Lamp");
    assert_eq!(contents(&library, id), before);
    assert!(!library.book(id).unwrap().files[0].has_original);

    fs::set_permissions(&path, open).unwrap();
    assert_eq!(tools.write_marked(), []);
    assert_ne!(contents(&library, id), before);
}

#[test]
fn a_restored_book_waits_for_the_next_edit() {
    let (_dir, library, id) = edited();
    let tools = BookTools::new(library.clone());
    let before = contents(&library, id);
    tools.mark_for_writing(&[id]);
    tools.write_marked();
    tools.mark_for_writing(&[id]);
    tools.restore_originals(id).unwrap();
    assert_eq!(tools.write_marked(), []);
    assert_eq!(contents(&library, id), before);
    library.scan().unwrap();
    assert_eq!(tools.write_marked(), []);
    assert_eq!(contents(&library, id), before);

    retitle(&library, id, "Another Lamp");
    tools.mark_for_writing(&[id]);
    tools.write_marked();
    assert_ne!(contents(&library, id), before);
}

#[test]
fn a_rewritten_book_keeps_its_place_highlights_and_ereader_copy() {
    let (_dir, library, id) = edited();
    let tools = BookTools::new(library.clone());
    let place = Place {
        xpointer: Some("/body/DocFragment[1]/body/p/text().3".into()),
        progress: Some(Progress(40.0)),
        ..Place::default()
    };
    library.save_place(id, "epub".into(), place).unwrap();
    let highlight = NewHighlight {
        text: "made-up page".into(),
        start: Some("/body/DocFragment[1]/body/p/text().2".into()),
        end: Some("/body/DocFragment[1]/body/p/text().14".into()),
        ..NewHighlight::default()
    };
    library.add_highlight(id, highlight).unwrap();
    let book = library.book(id).unwrap();
    let places = library.places(id, "epub".into()).unwrap();
    let highlights = library.highlights(id).unwrap();
    // As an e-reader that had the book before knows it
    let on_ereader = |uuid: Option<String>| EReaderBook {
        path: format!("inbox/{}", book.files[0].name),
        uuid,
        title: String::new(),
        authors: Vec::new(),
        size: None,
    };

    tools.mark_for_writing(&[id]);
    assert_eq!(tools.write_marked(), []);

    let after = library.book(id).unwrap();
    assert_ne!(after.files[0].sha256, book.files[0].sha256);
    assert_eq!(after.files[0].name, book.files[0].name);
    assert_eq!(after.uuid, book.uuid);
    assert_eq!(library.places(id, "epub".into()).unwrap(), places);
    assert_eq!(library.highlights(id).unwrap(), highlights);
    for uuid in [Some(book.uuid.clone()), None] {
        let found = library_book_for(&library, &on_ereader(uuid)).unwrap();
        assert_eq!(found.map(|b| b.id), Some(id));
    }
}
