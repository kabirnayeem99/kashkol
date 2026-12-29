//! The rules about book files and how they are written, for the app

use crate::types::BookFile;
use book_files::{format, safe_name};
use kashkol_core::library::{fold_with_places, FoldGaps, Progress};

/// What the reader of the app opens
#[uniffi::export]
pub fn app_reader_formats() -> Vec<String> {
    format::APP_READS.map(str::to_owned).to_vec()
}

#[derive(uniffi::Record)]
pub struct BookFileName {
    /// Without the ending, which may be `kepub.epub`
    pub stem: String,
    pub format: String,
}

#[uniffi::export]
pub fn book_file_name(name: String) -> BookFileName {
    let parts = format::split(&name);
    BookFileName {
        stem: parts.stem.to_owned(),
        format: parts.format,
    }
}

/// The id of the file to open for one who takes the `accepted` formats
#[uniffi::export]
pub fn best_book_file(files: Vec<BookFile>, accepted: Vec<String>) -> Option<i64> {
    let present = files.iter().filter(|file| !file.missing);
    format::best_to_open(present, |file| (&file.format, &file.name), &accepted).map(|file| file.id)
}

#[uniffi::export]
pub fn ereader_name_bytes() -> u32 {
    safe_name::EREADER_NAME_BYTES as u32
}

/// `stem` and `suffix` as a file name an e-reader takes
#[uniffi::export]
pub fn safe_file_name(stem: String, suffix: String, fallback: String) -> String {
    safe_name::file_name(&stem, &suffix, safe_name::EREADER_NAME_BYTES, &fallback)
}

#[derive(uniffi::Record)]
pub struct FoldedSearchText {
    pub text: String,
    /// For each UTF-16 unit of `text`, its place in the original
    pub places: Vec<u32>,
}

/// See `fold_with_places`; `exact` for finding marked words again
#[uniffi::export]
pub fn fold_search_text(text: String, exact: bool) -> FoldedSearchText {
    let gaps = if exact {
        FoldGaps::Exact
    } else {
        FoldGaps::Spaces
    };
    let folded = fold_with_places(&text, gaps);
    FoldedSearchText {
        text: folded.text,
        places: folded.places,
    }
}

#[uniffi::export]
pub fn decode_html_entities(text: String) -> String {
    kashkol_core::epub::decode_html(&text)
}

#[uniffi::export]
pub fn series_number_text(number: f64) -> String {
    kashkol_core::library::series_number(number)
}

#[uniffi::export]
pub fn shown_percent(progress: f64) -> u32 {
    u32::from(kashkol_core::library::shown_percent(Progress(progress)))
}
