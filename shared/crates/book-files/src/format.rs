//! Which file names are books, of which format, and which of a book's files to
//! open

/// The formats a library holds
pub const LIBRARY_FORMATS: [&str; 11] = [
    "epub", KEPUB, "pdf", "mobi", "azw", "azw3", "kfx", "fb2", "djvu", "cbz", "cbr",
];

/// What KOReader opens of the files it lists, as KOReader has it
pub const KOREADER_OPENS: [&str; 9] = [
    "epub", "pdf", "mobi", "azw3", "azw", "fb2", "djvu", "cbz", "cbr",
];

/// What KOReader's file browser shows: the endings it has a program for
pub const KOREADER_LISTS: &[&str] = &[
    "azw", "cbr", "cbt", "cbz", "cfb", "chm", "djv", "djvu", "doc", "docm", "docx", "epub",
    "epub3", "fb2", "fb3", "gif", "hdp", "htm", "html", "htmlz", "j2k", "jp2", "jpeg", "jpg",
    "jxr", "log", "md", "mobi", "odt", "pam", "pbm", "pdb", "pdf", "pgm", "png", "pnm", "ppm",
    "pptx", "prc", "py", "rtf", "sh", "svg", "tar", "tcr", "tif", "tiff", "txt", "wdp", "webp",
    "xhtml", "xlsx", "xml", "xps", "zip",
];

/// What Kashkol on the Kindle shows as well: a KEPUB and an FB2 packed as a ZIP,
/// which calibre may send
pub const KASHKOL_LISTS_TOO: [&str; 2] = [KEPUB, "fbz"];

/// What the reader of the Mac app opens
pub const APP_READS: [&str; 5] = ["epub", KEPUB, "pdf", "fb2", "mobi"];

/// The formats that are an EPUB inside
pub const EPUB_INSIDE: [&str; 2] = [EPUB, KEPUB];

const EPUB: &str = "epub";
const KEPUB: &str = "kepub";
/// How Kobo and KOReader know a KEPUB, which is an EPUB inside
const KEPUB_ENDING: &str = "kepub.epub";

/// A file name taken apart
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileName<'a> {
    /// The name without the ending and its dot
    pub stem: &'a str,
    /// Lower case, empty without an ending
    pub format: String,
    /// What follows the stem's dot, lower case: the format, or `kepub.epub`
    pub ending: String,
}

pub fn split(name: &str) -> FileName<'_> {
    if let Some(stem) = kepub_stem(name) {
        return FileName {
            stem,
            format: KEPUB.to_owned(),
            ending: KEPUB_ENDING.to_owned(),
        };
    }
    let (stem, ending) = last_ending(name);
    FileName {
        stem,
        format: ending.clone(),
        ending,
    }
}

/// The name without what follows its last dot, and that in lower case
pub fn last_ending(name: &str) -> (&str, String) {
    match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => (stem, ending.to_lowercase()),
        _ => (name, String::new()),
    }
}

fn kepub_stem(name: &str) -> Option<&str> {
    let dot = name.len().checked_sub(KEPUB_ENDING.len() + 1)?;
    let (stem, rest) = name.split_at_checked(dot)?;
    let ending = rest.strip_prefix('.')?;
    (!stem.is_empty() && ending.eq_ignore_ascii_case(KEPUB_ENDING)).then_some(stem)
}

pub fn format_of(name: &str) -> String {
    split(name).format
}

pub fn is_library_format(format: &str) -> bool {
    LIBRARY_FORMATS.contains(&format)
}

/// Whether a file of this format is an EPUB inside
pub fn holds_epub(format: &str) -> bool {
    EPUB_INSIDE.contains(&format)
}

/// How a new file of this format ends
pub fn ending_of(format: &str) -> &str {
    if format == KEPUB {
        KEPUB_ENDING
    } else {
        format
    }
}

/// Whether the file called `name` can be one that is noted as `format`. Before
/// `kepub.epub` was known, such files were noted as EPUB, and stay so.
pub fn is_noted_as(name: &str, format: &str) -> bool {
    let parts = split(name);
    parts.format == format || (format == EPUB && parts.ending == KEPUB_ENDING)
}

/// How well a file suits one who takes the `accepted` formats: the lower the
/// better, `None` if it cannot be opened. A file counts by its format or by the
/// last ending of its name, as a `kepub.epub` is an EPUB to those who know no
/// KEPUB.
pub fn open_rank<S: AsRef<str>>(format: &str, name: &str, accepted: &[S]) -> Option<u8> {
    let takes = |wanted: &str| accepted.iter().any(|a| a.as_ref() == wanted);
    if !takes(format) && !takes(&last_ending(name).1) {
        return None;
    }
    Some(match format {
        EPUB => 0,
        KEPUB => 1,
        _ => 2,
    })
}

/// The file to open of one book's `files`, each given to `of` as its format and
/// name: the EPUB, else the KEPUB, else the first that is `accepted`
pub fn best_to_open<T, S: AsRef<str>>(
    files: impl IntoIterator<Item = T>,
    of: impl Fn(&T) -> (&str, &str),
    accepted: &[S],
) -> Option<T> {
    files
        .into_iter()
        .filter_map(|file| {
            let (format, name) = of(&file);
            Some((open_rank(format, name, accepted)?, file))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, file)| file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(name: &str) -> (&str, String, String) {
        let parts = split(name);
        (parts.stem, parts.format, parts.ending)
    }

    #[test]
    fn a_double_ending_is_kepub() {
        let kepub = ("A", "kepub".to_owned(), "kepub.epub".to_owned());
        assert_eq!(parts("A.KEPUB.EPUB"), kepub);
        assert_eq!(format_of("کتاب.kepub.epub"), "kepub");
        assert_eq!(format_of("a.kepub"), "kepub");
        assert_eq!(
            parts("a.b.EPUB"),
            ("a.b", "epub".to_owned(), "epub".to_owned())
        );
        assert_eq!(parts(".hidden"), (".hidden", String::new(), String::new()));
        assert_eq!(format_of(".kepub.epub"), "epub");
        assert_eq!(ending_of("kepub"), "kepub.epub");
        assert_eq!(ending_of("pdf"), "pdf");
    }

    #[test]
    fn old_notes_of_a_kepub_as_epub_stay() {
        assert!(is_noted_as("a.kepub.epub", "epub"));
        assert!(is_noted_as("a.kepub.epub", "kepub"));
        assert!(!is_noted_as("a.kepub", "epub"));
        assert!(!is_noted_as("a.epub", "kepub"));
    }

    #[test]
    fn epub_first_then_kepub_then_any_accepted() {
        let rank = |name: &str, accepted: &[&str]| open_rank(&format_of(name), name, accepted);
        assert_eq!(rank("a.epub", &APP_READS), Some(0));
        assert_eq!(rank("a.kepub", &APP_READS), Some(1));
        assert_eq!(rank("a.pdf", &APP_READS), Some(2));
        assert_eq!(rank("a.azw3", &APP_READS), None);
        // KOReader takes the double ending for an EPUB, not the single one
        assert_eq!(rank("a.kepub.epub", &KOREADER_OPENS), Some(1));
        assert_eq!(rank("a.kepub", &KOREADER_OPENS), None);
    }
}
