//! The checksum and the choice of a record against KOReader's own code. Runs
//! when `KOREADER_SOURCE` names a KOReader folder, and needs `luajit`.

use reading_records::{checksum, record};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

fn koreader_says(root: &Path, preferred: &str, command: &str, book: &Path) -> Option<String> {
    let source = std::env::var_os("KOREADER_SOURCE")?;
    let out = Command::new("luajit")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/koreader.lua"))
        .arg(source)
        .arg(root.join(record::BY_PATH))
        .arg(root.join(record::BY_HASH))
        .args([preferred, command])
        .arg(book)
        .output()
        .expect("luajit");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(String::from_utf8(out.stdout).unwrap())
}

fn write_book(path: &Path, size: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let bytes: Vec<u8> = (0..size).map(|i| (i * 31 % 251) as u8).collect();
    fs::write(path, bytes).unwrap();
}

fn checksum_of(book: &Path) -> String {
    checksum::partial_md5(&mut File::open(book).unwrap()).unwrap()
}

/// Around every place a sample is read, and past the last but two
const SIZES: [usize; 12] = [
    0, 1, 1023, 1024, 1025, 4096, 5000, 16_385, 65_536, 70_000, 262_145, 1_100_000,
];

#[test]
fn the_checksum_is_koreaders() {
    let root = tempfile::tempdir().unwrap();
    for size in SIZES {
        let book = root.path().join(format!("{size}.epub"));
        write_book(&book, size);
        let ours = checksum_of(&book);
        if let Some(theirs) = koreader_says(root.path(), "doc", "md5", &book) {
            assert_eq!(ours, theirs, "{size} bytes");
        }
    }
}

/// All the places of a book's record, as the reading data asks for them
fn places(root: &Path, book: &Path) -> Vec<(PathBuf, bool)> {
    let text = book.to_str().unwrap();
    let name = record::file_name(text);
    let beside = PathBuf::from(record::folder(text));
    let by_path = PathBuf::from(format!(
        "{}{}",
        root.join(record::BY_PATH).display(),
        record::folder(text)
    ));
    let by_hash = root
        .join(record::BY_HASH)
        .join(record::hash_folder(&checksum_of(book)).unwrap());
    let pair = |folder: &Path| {
        let file = folder.join(&name);
        let backup = PathBuf::from(format!("{}{}", file.display(), record::BACKUP_SUFFIX));
        [(file, false), (backup, true)]
    };
    let mut all = pair(&beside).to_vec();
    all.push((beside.join(record::earlier_name(text)), false));
    all.extend(pair(&by_path));
    all.extend(pair(&by_hash));
    all
}

fn ours(root: &Path, book: &Path) -> String {
    let found = places(root, book).into_iter().map(|(path, backup)| {
        let modified = fs::metadata(&path).ok()?.modified().ok()?;
        Some(record::Copy {
            item: path,
            modified,
            backup,
        })
    });
    record::newest_first(found)
        .first()
        .map_or_else(String::new, |(path, _)| path.display().to_string())
}

fn write_record(path: &Path, seconds: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "return { [\"percent_finished\"] = 0.5 }\n").unwrap();
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + seconds);
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

#[test]
fn the_record_is_the_one_koreader_opens() {
    // Which places hold a copy, and how much later than the first each is
    let cases: &[&[(usize, u64)]] = &[
        &[],
        &[(0, 0)],
        &[(1, 0)],
        &[(2, 0)],
        &[(3, 0)],
        &[(5, 0)],
        &[(0, 0), (3, 9)],
        &[(0, 9), (3, 0), (5, 9)],
        &[(0, 0), (1, 9), (3, 5)],
        &[(2, 0), (3, 0)],
        &[(1, 9), (2, 5)],
        &[(3, 1), (4, 2), (5, 1), (6, 3)],
        &[(0, 0), (2, 0), (3, 0), (5, 0)],
    ];
    for (number, case) in cases.iter().enumerate() {
        for preferred in ["doc", "dir", "hash"] {
            let root = tempfile::tempdir().unwrap();
            fs::create_dir(root.path().join(record::BY_HASH)).unwrap();
            // A dot in a folder, and a book renamed after it was read
            let book = root.path().join("v1.2/A book.epub");
            write_book(&book, 5000);
            let all = places(root.path(), &book);
            for &(place, later) in *case {
                write_record(&all[place].0, later);
            }
            let ours = ours(root.path(), &book);
            if let Some(theirs) = koreader_says(root.path(), preferred, "open", &book) {
                assert_eq!(ours, theirs, "case {number}, {preferred}");
            }
            let moved = root.path().join("moved/Another name.epub");
            fs::create_dir_all(moved.parent().unwrap()).unwrap();
            fs::rename(&book, &moved).unwrap();
            let found = self::ours(root.path(), &moved);
            if let Some(theirs) = koreader_says(root.path(), preferred, "open", &moved) {
                assert_eq!(found, theirs, "case {number} moved, {preferred}");
            }
        }
    }
}

#[test]
fn names() {
    assert_eq!(record::folder("/a/b.v2.PDF"), "/a/b.v2.sdr");
    assert_eq!(record::file_name("/a/b.v2.PDF"), "metadata.PDF.lua");
    assert_eq!(record::folder("A"), "A.sdr");
    assert_eq!(record::file_name("A"), "metadata._.lua");
    assert_eq!(record::earlier_name("/a/b.epub"), "b.epub.lua");
    assert_eq!(record::hash_folder("abcd").as_deref(), Some("ab/abcd.sdr"));
    assert_eq!(record::hash_folder("a"), None);
}
