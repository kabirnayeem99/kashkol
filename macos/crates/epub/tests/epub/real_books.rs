//! Runs over a folder of real books, given in `KASHKOL_SAMPLE_EPUBS`. Work on copies:
//! KASHKOL_SAMPLE_EPUBS=/path cargo test --release -- --ignored --nocapture

use std::path::PathBuf;

use kashkol_epub::{check_epub, clean_up_book, count_pages_and_words, CleanUpOptions};

use crate::verify::assert_valid_output;

#[test]
#[ignore = "needs a folder of real books"]
fn cleaning_real_books() {
    let folder = std::env::var("KASHKOL_SAMPLE_EPUBS").expect("KASHKOL_SAMPLE_EPUBS is not set");
    let output_folder = std::env::var("KASHKOL_SAMPLE_OUTPUT").map(PathBuf::from);
    let scratch = tempfile::tempdir().unwrap();
    let output_folder = output_folder.unwrap_or(scratch.path().to_owned());
    let mut books: Vec<PathBuf> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "epub"))
        .collect();
    books.sort();
    assert!(!books.is_empty());

    for input in books {
        let name = input.file_name().unwrap().to_string_lossy().into_owned();
        let output = output_folder.join(&name);
        let findings = check_epub(input.clone()).unwrap().len();
        let report = match clean_up_book(input.clone(), output.clone(), CleanUpOptions::default()) {
            Ok(report) => report,
            Err(error) => {
                println!("{name}: {error}");
                continue;
            }
        };
        assert_valid_output(&input, &output, &report);
        let before = count_pages_and_words(input).unwrap();
        let after = count_pages_and_words(output.clone()).unwrap();
        let actions: Vec<String> = report
            .actions
            .iter()
            .filter(|a| !a.changes.is_empty())
            .map(|a| format!("{:?}:{}", a.action, a.changes.len()))
            .collect();
        println!(
            "{name}: findings {findings} -> {}, {before:?} -> {after:?}, warnings {:?}, {actions:?}",
            check_epub(output.clone()).unwrap().len(),
            report.warnings,
        );

        let again = output_folder.join(format!("again-{name}"));
        let second = clean_up_book(output, again, CleanUpOptions::default()).unwrap();
        assert!(!second.changed, "second run changed more: {second:?}");
    }
}
