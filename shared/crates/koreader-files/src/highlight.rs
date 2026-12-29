//! Highlights, the parts of a PDF page they cover, and the reading status: the
//! plain view of what a reading record holds.

/// The `status` of a record's `summary`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum ReadingStatus {
    Reading,
    Finished,
    #[cfg_attr(feature = "serde", serde(rename = "on_hold"))]
    SetAside,
}

impl ReadingStatus {
    pub fn from_koreader(word: &str) -> Option<Self> {
        match word {
            "reading" => Some(Self::Reading),
            "complete" => Some(Self::Finished),
            "abandoned" => Some(Self::SetAside),
            _ => None,
        }
    }

    pub fn koreader_word(self) -> &'static str {
        match self {
            Self::Reading => "reading",
            Self::Finished => "complete",
            Self::SetAside => "abandoned",
        }
    }
}

/// A part of a PDF page, in points from its top left corner
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PageBox {
    /// From 1
    pub page: u32,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Highlight {
    pub text: String,
    pub note: Option<String>,
    pub chapter: Option<String>,
    pub page: Option<i64>,
    /// Local time on the e-reader, `YYYY-MM-DD HH:MM:SS`
    pub created: Option<String>,
    /// xpointers, only in reflowable books
    pub start: Option<String>,
    pub end: Option<String>,
    pub boxes: Vec<PageBox>,
    pub color: Option<String>,
    pub style: Option<String>,
}

/// Whether two positions can be on one page of a PDF. One whose page is not
/// known can be on any.
pub fn same_page(one: Option<f64>, other: Option<f64>) -> bool {
    one.zip(other).is_none_or(|(one, other)| one == other)
}

/// Whether KOReader wrote the `text` of a bookmark from before 2024 itself:
/// "Page 3 the highlighted words @ 2023-01-01 10:00:00". If not, it is the
/// user's note, also where it repeats the highlighted words.
pub fn is_automatic_text(text: &[u8], quoted: &[u8], datetime: Option<&[u8]>) -> bool {
    text.is_empty()
        || text == quoted
        || datetime.is_some_and(|at| text.ends_with(&[b" ", quoted, b" @ ", at].concat()))
}
