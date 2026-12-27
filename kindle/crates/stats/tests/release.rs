//! Opening, asking and releasing again and again: memory and open files stay
//! flat, and no journal is left behind. One test, so that nothing else opens
//! files meanwhile.

mod common;

use std::process::Command;

use common::{Folder, NOW, made_up};
use kashkol_stats::{Book, Settings, Statistics};

fn open_files() -> usize {
    std::fs::read_dir("/dev/fd").unwrap().count()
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

fn only_the_database(folder: &Folder) {
    let names: Vec<_> = std::fs::read_dir(&folder.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["statistics.sqlite3"]);
}

#[test]
fn repeated_use_stays_flat() {
    let folder = Folder::new("release");
    drop(made_up(&folder, 20, 5000));
    let files = open_files();
    let mut stats = Statistics::new(&folder.database(), Settings::default());
    let mut settled = 0;
    for round in 0..150 {
        let book = Book {
            title: "Flat".into(),
            ..Book::default()
        };
        let time = NOW + round * 1000;
        let mut session = stats.start(book, 100, time);
        let _ = session.turn(1, time);
        let _ = session.turn(2, time + 30);
        stats.time_left(&mut session, 5).unwrap();
        assert_eq!(open_files(), files, "closed after an estimate");
        session.close(time + 60);
        stats.flush(&mut session, time + 60).unwrap();
        assert_eq!(open_files(), files, "closed after a flush");
        only_the_database(&folder);
        stats.today(time).unwrap();
        stats.streak(time).unwrap();
        stats.release();
        assert_eq!(open_files(), files);
        only_the_database(&folder);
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
    stats.today(NOW).unwrap();
    assert!(open_files() > files);
    drop(stats);
    assert_eq!(open_files(), files, "closed when dropped");
}
