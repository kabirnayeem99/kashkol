//! Looks each word up twice, the first time with nothing held, and prints the
//! times and the memory held.
//! `cargo run --release --example lookup -- FOLDER en [--close] WORD...`

use std::process::Command;
use std::time::Instant;

use kashkol_lookup::{Cancel, Dictionaries, Language};

/// Resident memory in KiB, where there is `ps`.
fn resident() -> String {
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output();
    output.map_or_else(
        |_| "?".into(),
        |o| String::from_utf8_lossy(&o.stdout).trim().to_owned(),
    )
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(folder), Some(language)) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: lookup FOLDER LANGUAGE [--close] WORD...");
        std::process::exit(2);
    };
    let language = Language::from_tag(&language);
    let mut dictionaries = Dictionaries::new(folder.as_ref());
    println!("before the first lookup: {} KiB", resident());
    let mut close = false;
    for word in arguments {
        if word == "--close" {
            close = true;
            continue;
        }
        for turn in ["first", "later"] {
            if turn == "first" {
                dictionaries.release();
            }
            let started = Instant::now();
            let (mut first, mut count, mut size) = (None, 0, 0);
            let outcome =
                dictionaries.lookup(&word, language, close, &Cancel::default(), |entry| {
                    first.get_or_insert_with(|| started.elapsed());
                    count += 1;
                    size += entry.blocks.len();
                });
            let how = outcome.map(|o| o.how);
            println!(
                "{turn} {word}: {how:?}, {count} entries, {size} blocks, first {first:?}, all {:?}, {} KiB",
                started.elapsed(),
                resident()
            );
        }
    }
    dictionaries.release();
    println!("released: {} KiB", resident());
    for problem in dictionaries.problems() {
        eprintln!("{problem}");
    }
}
