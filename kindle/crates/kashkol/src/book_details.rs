//! The facts of one book as its details say them, and what can be changed
//! there.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use book_files::series;
use file_size::file_size;
use languages::own_name;
use reading_data::{AppSettings, RecordFolders};
use ui::rich::Paragraph;

use crate::catalogue::{AUTHORS_APART, Book, ReadingStatus};
use crate::clock::clock_and_date;
use crate::cover_cache::CoverCache;
use crate::description;
use crate::reader::drawn_highlights::DrawnHighlights;
use crate::view::{Filter, SubjectFilter};
use kashkol_services::subjects::Subjects;

/// The year-month-day at the start of KOReader's date and time.
const DAY_LENGTH: usize = 10;

/// The kind and size of the book's file, such as "EPUB · 1.5 MB".
pub(crate) fn file_of(path: &Path) -> Option<String> {
    let bytes = std::fs::metadata(path).ok()?.len();
    let kind = path.extension()?.to_string_lossy().to_uppercase();
    Some(format!("{kind} · {}", file_size(bytes)))
}

/// "3 Jun", from a file's time; nothing for a time that was never set.
pub(crate) fn day_of(time: i64, settings: &AppSettings) -> Option<String> {
    let (_, date) = clock_and_date(time, settings);
    let (_, day) = date.split_once(' ')?;
    Some(day.to_owned())
}

/// "Book 2 of The Series", or the series alone; empty without one.
pub(crate) fn series_of(book: &Book) -> String {
    if book.series.is_empty() {
        String::new()
    } else if let Some(number) = series::shown_number(book.series_index) {
        format!("Book {number} of {}", book.series)
    } else {
        book.series.to_string()
    }
}

/// What the button that opens the book says.
pub(crate) fn open_label(status: ReadingStatus) -> &'static str {
    match status {
        ReadingStatus::Reading | ReadingStatus::SetAside => "Continue",
        _ => "Read",
    }
}

/// How far the book is read; nothing for an unread one.
pub(crate) fn progress_of(book: &Book) -> Option<String> {
    match book.status {
        ReadingStatus::Unread => None,
        ReadingStatus::Finished => Some("Finished".to_owned()),
        // Rounded; a begun book is never at none.
        _ => Some(format!("{}%", book.progress.percent_begun())),
    }
}

/// Where the book is in the list; none once its file is gone.
pub(crate) fn index_of(books: &[PathBuf], book: &Path) -> Option<usize> {
    let index = books.iter().position(|b| b == book)?;
    book.is_file().then_some(index)
}

/// The description of the book at `index`; empty without one.
pub(crate) fn description_of(covers: &mut CoverCache, index: usize) -> Vec<Paragraph> {
    let html = covers.description_html(index);
    html.map_or_else(Vec::new, |h| description::paragraphs(&h))
}

/// What can be done about how far the book is.
pub(crate) fn finished_label(status: ReadingStatus) -> &'static str {
    if status == ReadingStatus::Finished {
        "Mark as not finished"
    } else {
        "Mark as finished"
    }
}

/// The facts of the book listed under its description, each with its name.
pub(crate) fn facts(
    book: &Book,
    path: &Path,
    settings: &AppSettings,
) -> Vec<(&'static str, String)> {
    let language = (!book.language.is_empty()).then(|| own_name(&book.language).to_owned());
    [
        ("Language", language),
        ("File", file_of(path)),
        ("Added", day_of(book.modified, settings)),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name, value?)))
    .collect()
}

/// Turns the book at `index` to finished, or back to reading, in its record
/// and in the list. False if it could not be saved.
pub(crate) fn toggle_finished(
    covers: &mut CoverCache,
    data: Option<&Path>,
    book: &Path,
    index: usize,
) -> bool {
    let library = &mut covers.library;
    let finished = library.catalogue.books[index].status != ReadingStatus::Finished;
    let saved = save_finished(data, book, finished);
    if saved {
        let status = if finished {
            ReadingStatus::Finished
        } else {
            ReadingStatus::Reading
        };
        library.set_status(index, status);
    }
    saved
}

/// The subjects of the book at `index`.
pub(crate) fn subjects_of(subjects: &Subjects, index: usize) -> Vec<String> {
    subjects
        .subjects()
        .into_iter()
        .filter(|c| c.books.contains(&(index as u64)))
        .map(|c| c.name)
        .collect()
}

/// All of the books of this book's first author.
pub(crate) fn by_author(book: &Book) -> Filter {
    Filter {
        author: book.authors.split(AUTHORS_APART).next().map(str::to_owned),
        ..Filter::default()
    }
}

/// All of the books of this book's series.
pub(crate) fn in_series(book: &Book) -> Filter {
    Filter {
        series: Some(book.series.to_string()),
        ..Filter::default()
    }
}

pub(crate) fn of_subject(name: &str) -> Filter {
    Filter {
        subject: SubjectFilter::Named(name.to_owned()),
        ..Filter::default()
    }
}

/// The KOReader collections the book is in.
pub(crate) fn collections_of(data: Option<&Path>, book: &Path) -> Vec<String> {
    data.zip(book.to_str())
        .map_or_else(Vec::new, |(d, b)| reading_data::collections(d, b))
}

/// How many highlights the book has.
pub(crate) fn highlight_count(data: Option<&Path>, book: &Path) -> usize {
    data.zip(book.to_str())
        .and_then(|(data, path)| RecordFolders::own(data).open(path).ok())
        .map_or(0, |kept| DrawnHighlights::read(&kept).list().len())
}

/// Writes the book's record as finished or back to reading. False if it could
/// not be saved.
pub(crate) fn save_finished(data: Option<&Path>, book: &Path, finished: bool) -> bool {
    data.zip(book.to_str()).is_some_and(|(data, path)| {
        let now = UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() as i64);
        let today = reading_data::format_datetime(now, 0);
        RecordFolders::own(data).open(path).is_ok_and(|mut kept| {
            let status = if finished {
                reading_data::ReadingStatus::Finished
            } else {
                reading_data::ReadingStatus::Reading
            };
            kept.set_status(status, today.get(..DAY_LENGTH).unwrap_or(&today));
            // Finished anew: it gives way until it is read again.
            (!finished || reading_data::set_read_again(data, path, false).is_ok())
                && kept.save().is_ok()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_told_by_its_kind_and_size() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("made-up.epub");
        let one_and_a_half = 1_500_000;
        std::fs::write(&path, vec![0; one_and_a_half]).expect("a book");
        assert_eq!(file_of(&path).as_deref(), Some("EPUB · 1.5 MB"));
        assert_eq!(file_of(&folder.path().join("none.epub")), None);
    }

    #[test]
    fn progress_series_and_the_button_say_where_the_book_is() {
        let mut book = Book {
            series: "Made Up".into(),
            series_index: series::NO_NUMBER,
            authors: "One Writer\nAnother".into(),
            ..Book::default()
        };
        assert_eq!(progress_of(&book), None);
        assert_eq!(series_of(&book), "Made Up");
        assert_eq!(open_label(book.status), "Read");
        book.series_index = 2.0;
        book.status = ReadingStatus::Reading;
        assert_eq!(series_of(&book), "Book 2 of Made Up");
        assert_eq!(progress_of(&book).as_deref(), Some("1%"));
        book.progress = reading_data::Progress(455);
        assert_eq!(progress_of(&book).as_deref(), Some("45%"));
        assert_eq!(open_label(book.status), "Continue");
        assert_eq!(by_author(&book).author.as_deref(), Some("One Writer"));
        assert_eq!(in_series(&book).series.as_deref(), Some("Made Up"));
    }

    #[test]
    fn finished_is_written_to_the_record() {
        let data = tempfile::tempdir().expect("a folder");
        let book = data.path().join("made-up.epub");
        std::fs::write(&book, "made up").expect("a book");
        assert!(save_finished(Some(data.path()), &book, true));
        let kept = RecordFolders::own(data.path())
            .open(book.to_str().expect("a name"))
            .expect("its record");
        assert_eq!(kept.status(), Some(reading_data::ReadingStatus::Finished));
        assert!(!save_finished(None, &book, true));
        assert_eq!(highlight_count(Some(data.path()), &book), 0);
    }
}
