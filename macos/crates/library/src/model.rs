use crate::values::{HalfStars, KoreaderStars, Progress};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Book {
    pub id: i64,
    pub uuid: String,
    pub title: String,
    pub authors: Vec<String>,
    pub tags: Vec<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    #[serde(rename = "rating")]
    pub rating_half_stars: Option<HalfStars>,
    pub publisher: Option<String>,
    /// `YYYY`, `YYYY-MM` or `YYYY-MM-DD`
    pub pubdate: Option<String>,
    /// ISO 639 codes, three letters where known
    pub languages: Vec<String>,
    pub description: Option<String>,
    pub identifiers: BTreeMap<String, String>,
    pub cover: Option<PathBuf>,
    pub custom: BTreeMap<String, CustomValue>,
    pub pages: Option<u32>,
    pub words: Option<u64>,
    pub reading: ReadingSummary,
    pub highlight_count: u32,
    pub files: Vec<BookFile>,
    /// Unix seconds
    pub added_at: i64,
    /// Unix seconds
    pub modified_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookFile {
    pub id: i64,
    pub name: String,
    pub path: PathBuf,
    pub format: String,
    pub size: u64,
    pub sha256: String,
    pub missing: bool,
    pub has_original: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DetailsChange {
    pub title: Option<String>,
    pub authors: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    #[serde(rename = "rating")]
    pub rating_half_stars: Option<HalfStars>,
    pub publisher: Option<String>,
    pub pubdate: Option<String>,
    pub languages: Option<Vec<String>>,
    pub description: Option<String>,
    pub identifiers: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomColumn {
    pub label: String,
    pub name: String,
    pub datatype: String,
    pub is_multiple: bool,
    pub display: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum CustomValue {
    Text(String),
    List(Vec<String>),
    Integer(i64),
    Float(f64),
    Bool(bool),
    /// ISO 8601
    Date(String),
    Series {
        name: String,
        index: Option<f64>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadingStatus {
    #[default]
    Unread,
    Reading,
    Finished,
    #[serde(rename = "on_hold")]
    SetAside,
}

impl ReadingStatus {
    const ALL: [ReadingStatus; 4] = [Self::Unread, Self::Reading, Self::Finished, Self::SetAside];

    /// As the database and JSON name it
    pub fn name(self) -> &'static str {
        match self {
            Self::Unread => "unread",
            Self::Reading => "reading",
            Self::Finished => "finished",
            Self::SetAside => "on_hold",
        }
    }

    /// `None` for a name that is none of [`ReadingStatus::name`]'s
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.name() == name)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadingSummary {
    #[serde(rename = "percent")]
    pub progress: Option<Progress>,
    pub status: ReadingStatus,
    #[serde(rename = "rating")]
    pub koreader_stars: Option<KoreaderStars>,
    pub review: Option<String>,
    /// `YYYY-MM-DD`, optionally with a time
    pub last_read: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MadeBy {
    Mac,
    /// KOReader on an e-reader
    #[default]
    #[serde(rename = "device")]
    Koreader,
    /// Kashkol on an e-reader
    Kashkol,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// KOReader's xpointer, for reflowable books
    #[serde(rename = "place")]
    pub xpointer: Option<String>,
    /// From 1, for PDFs
    pub page: Option<u32>,
    #[serde(rename = "percent")]
    pub progress: Progress,
    /// The version of CREngine's DOM the xpointer was made with
    pub dom_version: Option<u32>,
    /// Unix seconds. For an e-reader the time of the first reading that found it here.
    pub updated_at: i64,
}

impl Place {
    /// The progress only counts if nothing else is known, as it also changes
    /// with the font size
    pub fn is_same_place(&self, other: &Place) -> bool {
        let where_at = |p: &Place| (p.xpointer.clone(), p.page);
        where_at(self) == where_at(other)
            && (where_at(self) != (None, None) || self.progress == other.progress)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SavedPlaces {
    pub mac: Option<Place>,
    #[serde(rename = "device")]
    pub koreader: Option<Place>,
    pub kashkol: Option<Place>,
}

impl SavedPlaces {
    /// The place on the e-reader that was found there last, by either reading app
    pub fn latest_on_ereader(&self) -> Option<&Place> {
        match (&self.koreader, &self.kashkol) {
            (Some(koreader), Some(kashkol)) if kashkol.updated_at > koreader.updated_at => {
                Some(kashkol)
            }
            (koreader, kashkol) => koreader.as_ref().or(kashkol.as_ref()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Highlight {
    /// Never used again for another highlight. A reading of progress that brings changes gives
    /// the highlights of the e-reader new ones.
    pub id: i64,
    pub source: MadeBy,
    pub text: String,
    pub note: Option<String>,
    pub chapter: Option<String>,
    pub page: Option<i64>,
    /// `YYYY-MM-DD HH:MM:SS`, local time where it was made
    pub created: Option<String>,
    /// xpointer, for reflowable books
    pub start: Option<String>,
    /// xpointer, for reflowable books
    pub end: Option<String>,
    /// For PDFs, as JSON: a list of `{"page", "x", "y", "w", "h"}`, in points
    /// from the top left corner of the page
    pub rects: Option<String>,
    pub color: Option<String>,
    pub style: Option<String>,
}

impl Highlight {
    /// PDFs have no xpointers and each program finds slightly different boxes,
    /// so there the page and the text decide, if there is any
    pub fn is_same_place(&self, other: &Highlight) -> bool {
        let range = |h: &Highlight| h.start.clone().zip(h.end.clone());
        match (range(self), range(other)) {
            (Some(a), Some(b)) => a == b,
            _ => {
                let text = one_line(&self.text);
                self.page == other.page
                    && text == one_line(&other.text)
                    && (!text.is_empty() || self.rects == other.rects)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NewHighlight {
    pub text: String,
    pub note: Option<String>,
    pub chapter: Option<String>,
    pub page: Option<i64>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub rects: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddKind {
    NewBook,
    NewFormat,
    Duplicate,
    Restored,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddResult {
    pub book_id: i64,
    pub kind: AddKind,
    pub file_name: String,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileProblem {
    pub file_name: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ScanReport {
    pub unchanged: u32,
    pub adopted: Vec<AddResult>,
    pub renamed: Vec<(String, String)>,
    pub changed: Vec<String>,
    pub returned: Vec<String>,
    pub missing: Vec<String>,
    pub duplicates: Vec<FileProblem>,
    pub ignored: Vec<String>,
    pub problems: Vec<FileProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletedBook {
    pub book_id: i64,
    pub title: String,
    pub trash_folder: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    #[default]
    Title,
    Author,
    Series,
    Added,
    Modified,
    Pubdate,
    Rating,
    LastRead,
    #[serde(rename = "percent")]
    Progress,
    Pages,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchQuery {
    pub text: String,
    pub sort: SortBy,
    pub descending: bool,
    pub offset: u32,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchResults {
    pub total: u32,
    pub books: Vec<Book>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookGroup {
    Author,
    Tag,
    Series,
    Language,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookGroupCount {
    pub value: String,
    pub books: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct BookDetails {
    pub title: String,
    pub authors: Vec<String>,
    pub tags: Vec<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    pub rating_half_stars: Option<HalfStars>,
    pub publisher: Option<String>,
    pub pubdate: Option<String>,
    pub languages: Vec<String>,
    pub description: Option<String>,
    pub identifiers: BTreeMap<String, String>,
}

impl BookDetails {
    pub fn fill_from(&mut self, other: BookDetails) {
        fn list(into: &mut Vec<String>, from: Vec<String>) {
            if into.is_empty() {
                *into = from;
            }
        }
        if self.title.is_empty() {
            self.title = other.title;
        }
        list(&mut self.authors, other.authors);
        list(&mut self.tags, other.tags);
        list(&mut self.languages, other.languages);
        if self.series.is_none() {
            self.series = other.series;
            self.series_index = other.series_index;
        }
        self.rating_half_stars = self.rating_half_stars.or(other.rating_half_stars);
        self.publisher = self.publisher.take().or(other.publisher);
        self.pubdate = self.pubdate.take().or(other.pubdate);
        self.description = self.description.take().or(other.description);
        for (kind, value) in other.identifiers {
            self.identifiers.entry(kind).or_insert(value);
        }
    }

    pub fn tidy(&mut self) {
        self.title = one_line(&self.title);
        for list in [&mut self.authors, &mut self.tags, &mut self.languages] {
            tidy_list(list);
        }
        self.authors.retain(|a| a != "Unknown");
        for text in [&mut self.series, &mut self.publisher] {
            *text = text.as_deref().map(one_line).filter(|t| !t.is_empty());
        }
        for text in [&mut self.pubdate, &mut self.description] {
            *text = text
                .as_deref()
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty());
        }
        if self.series.is_none() {
            self.series_index = None;
        }
        self.rating_half_stars = self.rating_half_stars.filter(|r| *r > HalfStars::NONE);
        self.identifiers = std::mem::take(&mut self.identifiers)
            .into_iter()
            .map(|(k, v)| (one_line(&k).to_lowercase(), v.trim().to_owned()))
            .filter(|(k, v)| !k.is_empty() && !v.is_empty())
            .collect();
    }
}

pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn tidy_list(list: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    *list = list
        .iter()
        .map(|item| one_line(item))
        .filter(|item| !item.is_empty() && seen.insert(item.to_lowercase()))
        .collect();
}

/// `YYYY`, `YYYY-MM` or `YYYY-MM-DD` from the start of a date, `None` if it isn't one
pub(crate) fn date_prefix(text: &str) -> Option<String> {
    let day = text.trim().split(['T', ' ']).next()?;
    let parts: Vec<&str> = day.split('-').collect();
    let digits = |s: &str, len: usize| s.len() == len && s.bytes().all(|b| b.is_ascii_digit());
    let in_range =
        |s: &str, max: u8| digits(s, 2) && s.parse::<u8>().is_ok_and(|n| (1..=max).contains(&n));
    let valid = match parts.as_slice() {
        [y] => digits(y, 4),
        [y, m] => digits(y, 4) && in_range(m, 12),
        [y, m, d] => digits(y, 4) && in_range(m, 12) && in_range(d, 31),
        _ => false,
    };
    valid.then(|| day.to_owned())
}

#[cfg(test)]
mod tests {
    use super::ReadingStatus;

    #[test]
    fn status_names_there_and_back() {
        for status in ReadingStatus::ALL {
            assert_eq!(ReadingStatus::from_name(status.name()), Some(status));
            let json = serde_json::to_string(&status).unwrap();
            assert_eq!(json, format!("\"{}\"", status.name()));
        }
        assert_eq!(ReadingStatus::default().name(), "unread");
        assert_eq!(ReadingStatus::from_name("on hold"), None);
        assert_eq!(ReadingStatus::from_name(""), None);
    }
}
