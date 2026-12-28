//! Looking up and releasing again and again: memory and open files stay flat.
//! One test, so that nothing else opens files meanwhile.

use std::fs;
use std::process::Command;

use kashkol_lookup::{Cancel, Dictionaries, Language};

fn open_files() -> usize {
    fs::read_dir("/dev/fd").unwrap().count()
}

/// Resident memory in KiB.
fn memory() -> u64 {
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap()
}

#[test]
fn repeated_use_stays_flat() {
    let folder = std::env::temp_dir().join(format!("lookup-release-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    // Enough words that the tables built in memory would show if kept.
    let (mut idx, mut data) = (Vec::new(), Vec::new());
    let words = 100_000_u32;
    for number in 0..words {
        idx.extend_from_slice(format!("word{number:06}\0").as_bytes());
        idx.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
        idx.extend_from_slice(&4_u32.to_be_bytes());
        data.extend_from_slice(b"text");
    }
    let ifo = format!(
        "StarDict's dict ifo file\nversion=2.4.2\nbookname=Made\nwordcount={words}\n\
         idxfilesize={}\nsametypesequence=m\n",
        idx.len()
    );
    fs::write(folder.join("made.ifo"), ifo).unwrap();
    fs::write(folder.join("made.idx"), idx).unwrap();
    fs::write(folder.join("made.dict"), data).unwrap();

    let files = open_files();
    let mut dictionaries = Dictionaries::new(&folder);
    let look = |dictionaries: &mut Dictionaries| {
        let mut articles = 0;
        dictionaries
            .lookup(
                "word054321",
                Language::English,
                false,
                &Cancel::default(),
                |_| {
                    articles += 1;
                },
            )
            .unwrap();
        assert_eq!(articles, 1);
    };
    let mut settled = 0;
    for round in 0..150 {
        look(&mut dictionaries);
        assert!(open_files() > files);
        dictionaries.release();
        assert_eq!(open_files(), files);
        if round == 30 {
            settled = memory();
        }
    }
    assert!(
        memory() < settled + 2048,
        "{} then {} KiB",
        settled,
        memory()
    );
    look(&mut dictionaries);
    drop(dictionaries);
    assert_eq!(open_files(), files, "closed when dropped");
    fs::remove_dir_all(folder).unwrap();
}
