use kashkol_core as core;
use kashkol_core::book_tools as tools;
use kashkol_core::epub;
use kashkol_core::library as lib;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

pub(crate) fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

macro_rules! mirror {
    ($name:ident = $other:path { $($case:ident),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
        pub enum $name { $($case),+ }

        impl From<$other> for $name {
            fn from(x: $other) -> Self {
                use $other as Other;
                match x { $(Other::$case => Self::$case),+ }
            }
        }

        impl From<$name> for $other {
            fn from(x: $name) -> Self {
                use $other as Other;
                match x { $($name::$case => Other::$case),+ }
            }
        }
    };
}

mirror!(
    SortBy = lib::SortBy {
        Title,
        Author,
        Series,
        Added,
        Modified,
        Pubdate,
        Rating,
        LastRead,
        Progress,
        Pages,
    }
);
mirror!(
    BookGroup = lib::BookGroup {
        Author,
        Tag,
        Series,
        Language
    }
);
mirror!(
    ReadingStatus = lib::ReadingStatus {
        Unread,
        Reading,
        Finished,
        SetAside
    }
);
mirror!(
    AddKind = lib::AddKind {
        NewBook,
        NewFormat,
        Duplicate,
        Restored
    }
);
mirror!(
    Severity = epub::Severity {
        Info,
        Warning,
        Error
    }
);
mirror!(
    ConnectionPhase = core::ConnectionPhase {
        Off,
        Waiting,
        Connected,
        Busy
    }
);
mirror!(
    ReflowMode = tools::ReflowMode {
        Reflow,
        FitPage,
        FitWidth,
        TwoColumns,
        TrimMargins,
        Copy
    }
);

#[derive(Debug, Clone, uniffi::Record)]
pub struct BookFile {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub format: String,
    pub size: u64,
    pub missing: bool,
    pub has_original: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Book {
    pub id: i64,
    pub uuid: String,
    pub title: String,
    pub authors: Vec<String>,
    pub tags: Vec<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    /// In half stars
    pub rating_half_stars: Option<u8>,
    pub publisher: Option<String>,
    pub pubdate: Option<String>,
    pub languages: Vec<String>,
    pub description: Option<String>,
    pub identifiers: HashMap<String, String>,
    pub cover: Option<String>,
    pub files: Vec<BookFile>,
    pub pages: Option<u32>,
    pub words: Option<u64>,
    pub added_at: i64,
    pub modified_at: i64,
    pub progress: Option<f64>,
    pub status: ReadingStatus,
    pub koreader_stars: Option<u8>,
    pub review: Option<String>,
    pub last_read: Option<String>,
    pub highlight_count: u32,
}

impl From<lib::Book> for Book {
    fn from(b: lib::Book) -> Self {
        Self {
            id: b.id,
            uuid: b.uuid,
            title: b.title,
            authors: b.authors,
            tags: b.tags,
            series: b.series,
            series_index: b.series_index,
            rating_half_stars: b.rating_half_stars.map(|r| r.0),
            publisher: b.publisher,
            pubdate: b.pubdate,
            languages: b.languages,
            description: b.description,
            identifiers: b.identifiers.into_iter().collect(),
            cover: b.cover.as_deref().map(path_string),
            files: b
                .files
                .into_iter()
                .map(|f| BookFile {
                    id: f.id,
                    name: f.name,
                    path: path_string(&f.path),
                    format: f.format,
                    size: f.size,
                    missing: f.missing,
                    has_original: f.has_original,
                })
                .collect(),
            pages: b.pages,
            words: b.words,
            added_at: b.added_at,
            modified_at: b.modified_at,
            progress: b.reading.progress.map(|p| p.0),
            status: b.reading.status.into(),
            koreader_stars: b.reading.koreader_stars.map(|r| r.0),
            review: b.reading.review,
            last_read: b.reading.last_read,
            highlight_count: b.highlight_count,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DetailsChange {
    #[uniffi(default)]
    pub title: Option<String>,
    #[uniffi(default)]
    pub authors: Option<Vec<String>>,
    #[uniffi(default)]
    pub tags: Option<Vec<String>>,
    #[uniffi(default)]
    pub series: Option<String>,
    #[uniffi(default)]
    pub series_index: Option<f64>,
    #[uniffi(default)]
    pub rating_half_stars: Option<u8>,
    #[uniffi(default)]
    pub publisher: Option<String>,
    #[uniffi(default)]
    pub pubdate: Option<String>,
    #[uniffi(default)]
    pub languages: Option<Vec<String>>,
    #[uniffi(default)]
    pub description: Option<String>,
    #[uniffi(default)]
    pub identifiers: Option<HashMap<String, String>>,
}

impl From<DetailsChange> for lib::DetailsChange {
    fn from(u: DetailsChange) -> Self {
        Self {
            title: u.title,
            authors: u.authors,
            tags: u.tags,
            series: u.series,
            series_index: u.series_index,
            rating_half_stars: u.rating_half_stars.map(lib::HalfStars),
            publisher: u.publisher,
            pubdate: u.pubdate,
            languages: u.languages,
            description: u.description,
            identifiers: u
                .identifiers
                .map(|i| i.into_iter().collect::<BTreeMap<_, _>>()),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct BookGroupCount {
    pub value: String,
    pub books: u32,
}

impl From<lib::BookGroupCount> for BookGroupCount {
    fn from(f: lib::BookGroupCount) -> Self {
        Self {
            value: f.value,
            books: f.books,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Place {
    /// xpointer, for reflowable books
    pub xpointer: Option<String>,
    /// From 1, for PDFs
    pub page: Option<u32>,
    /// 0 to 100, none where the reading app noted none
    pub progress: Option<f64>,
    /// The CREngine DOM version the xpointer was made with
    pub dom_version: Option<u32>,
    /// Unix seconds, ignored when saving. For an e-reader the time of the first
    /// reading that found it at this place.
    pub updated_at: i64,
}

impl From<lib::Place> for Place {
    fn from(p: lib::Place) -> Self {
        Self {
            xpointer: p.xpointer,
            page: p.page,
            progress: p.progress.map(|p| p.0),
            dom_version: p.dom_version,
            updated_at: p.updated_at,
        }
    }
}

impl From<Place> for lib::Place {
    fn from(p: Place) -> Self {
        Self {
            xpointer: p.xpointer,
            page: p.page,
            progress: p.progress.map(lib::Progress),
            dom_version: p.dom_version,
            updated_at: p.updated_at,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SavedPlaces {
    pub mac: Option<Place>,
    pub koreader: Option<Place>,
}

impl From<lib::SavedPlaces> for SavedPlaces {
    fn from(p: lib::SavedPlaces) -> Self {
        let koreader = p.latest_on_ereader().cloned().map(Place::from);
        Self {
            koreader,
            mac: p.mac.map(Place::from),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Highlight {
    pub id: i64,
    /// Made in KOReader
    pub from_koreader: bool,
    /// Made in Kashkol on an e-reader
    pub from_kashkol: bool,
    pub text: String,
    pub note: Option<String>,
    pub chapter: Option<String>,
    pub page: Option<i64>,
    pub created: Option<String>,
    /// xpointers, for reflowable books
    pub start: Option<String>,
    pub end: Option<String>,
    /// For PDFs, a JSON list of `{"page", "x", "y", "w", "h"}`, in points from
    /// the top left corner of the page
    pub rects: Option<String>,
    pub color: Option<String>,
}

impl From<lib::Highlight> for Highlight {
    fn from(h: lib::Highlight) -> Self {
        Self {
            id: h.id,
            from_koreader: h.source == lib::MadeBy::Koreader,
            from_kashkol: h.source == lib::MadeBy::Kashkol,
            text: h.text,
            note: h.note,
            chapter: h.chapter,
            page: h.page,
            created: h.created,
            start: h.start,
            end: h.end,
            rects: h.rects,
            color: h.color,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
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

impl From<NewHighlight> for lib::NewHighlight {
    fn from(h: NewHighlight) -> Self {
        Self {
            text: h.text,
            note: h.note,
            chapter: h.chapter,
            page: h.page,
            start: h.start,
            end: h.end,
            rects: h.rects,
            color: h.color,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CustomColumnValue {
    pub name: String,
    pub value: String,
}

pub(crate) fn custom_column_values(
    book: &lib::Book,
    columns: &[lib::CustomColumn],
) -> Vec<CustomColumnValue> {
    use lib::CustomValue as V;
    columns
        .iter()
        .filter_map(|column| {
            let value = match book.custom.get(&column.label)? {
                V::Text(s) => s.clone(),
                V::Date(s) => s.split('T').next().unwrap_or(s).to_owned(),
                V::List(items) => items.join(", "),
                V::Integer(n) => n.to_string(),
                V::Float(n) => n.to_string(),
                V::Bool(b) => if *b { "Yes" } else { "No" }.to_owned(),
                V::Series { name, index } => match index {
                    Some(index) => format!("{name} [{index}]"),
                    None => name.clone(),
                },
            };
            Some(CustomColumnValue {
                name: column.name.clone(),
                value,
            })
        })
        .collect()
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct AddResult {
    pub book_id: i64,
    pub kind: AddKind,
    pub file_name: String,
    pub warning: Option<String>,
}

impl From<lib::AddResult> for AddResult {
    fn from(a: lib::AddResult) -> Self {
        Self {
            book_id: a.book_id,
            kind: a.kind.into(),
            file_name: a.file_name,
            warning: a.warning,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ScanReport {
    pub added: u32,
    pub renamed: u32,
    pub changed: u32,
    pub returned: u32,
    pub missing: Vec<String>,
    pub problems: Vec<String>,
}

impl From<lib::ScanReport> for ScanReport {
    fn from(r: lib::ScanReport) -> Self {
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        Self {
            added: count(r.adopted.len()),
            renamed: count(r.renamed.len()),
            changed: count(r.changed.len()),
            returned: count(r.returned.len()),
            missing: r.missing,
            problems: r
                .problems
                .into_iter()
                .map(|p| format!("{}: {}", p.file_name, p.reason))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ImportReport {
    pub books_found: u32,
    pub books_imported: u32,
    pub books_already_imported: u32,
    pub books_matched: u32,
    pub files_copied: u32,
    pub cancelled: bool,
    pub problems: Vec<String>,
}

impl From<lib::ImportReport> for ImportReport {
    fn from(r: lib::ImportReport) -> Self {
        use lib::SkipKind as K;
        Self {
            books_found: r.books_found,
            books_imported: r.books_imported,
            books_already_imported: r.books_already_imported,
            books_matched: r.books_matched,
            files_copied: r.files_copied,
            cancelled: r.cancelled,
            problems: r
                .skipped
                .into_iter()
                .filter(|s| {
                    !matches!(
                        s.kind,
                        K::OriginalFormat | K::Duplicate | K::DeletedInKashkol
                    )
                })
                .map(|s| match s.format {
                    Some(format) => format!("{} ({format}): {}", s.title, s.reason),
                    None => format!("{}: {}", s.title, s.reason),
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CleanUpAction {
    pub key: String,
    pub title: String,
    pub group: String,
}

const FILES: &str = "Files";
const TEXT: &str = "Text and style";
const STRUCTURE: &str = "Structure";
const ADOBE: &str = "Adobe and Google leftovers";

pub(crate) const CLEAN_UP_ACTIONS: [(&str, &str, &str); 22] = [
    ("remove_itunes_files", "Remove iTunes files", FILES),
    (
        "remove_calibre_bookmarks",
        "Remove calibre bookmarks",
        FILES,
    ),
    (
        "remove_os_artifacts",
        "Remove macOS and Windows leftovers",
        FILES,
    ),
    ("remove_unused_images", "Remove unused images", FILES),
    (
        "remove_missing_files",
        "Remove listed files that do not exist",
        FILES,
    ),
    (
        "add_unmanifested_files",
        "List files missing from the manifest",
        FILES,
    ),
    (
        "remove_unmanifested_files",
        "Remove files not in the manifest",
        FILES,
    ),
    ("remove_embedded_fonts", "Remove embedded fonts", TEXT),
    ("smarten_punctuation", "Smarten punctuation", TEXT),
    ("strip_kobo", "Remove Kobo code", TEXT),
    ("strip_spans", "Remove empty spans", TEXT),
    ("encode_html_utf8", "Convert pages to UTF-8", TEXT),
    ("remove_javascript", "Remove JavaScript", TEXT),
    (
        "remove_broken_ncx_links",
        "Remove broken contents links",
        STRUCTURE,
    ),
    (
        "remove_broken_covers",
        "Remove broken cover pages",
        STRUCTURE,
    ),
    (
        "remove_legacy_jackets",
        "Remove old calibre jackets",
        STRUCTURE,
    ),
    (
        "remove_non_dc_elements",
        "Remove non-standard metadata",
        STRUCTURE,
    ),
    (
        "zero_xpgt_margins",
        "Remove margins from Adobe templates",
        ADOBE,
    ),
    ("remove_xpgt_files", "Remove Adobe templates", ADOBE),
    ("remove_page_map", "Remove Adobe page maps", ADOBE),
    ("remove_gp_page_map", "Remove Google Play page maps", ADOBE),
    (
        "remove_drm_meta_tags",
        "Remove leftover Adobe meta tags",
        ADOBE,
    ),
];

#[derive(Debug, Clone, uniffi::Record)]
pub struct EpubPreview {
    pub changes: bool,
    pub original_bytes: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct WriteProblem {
    pub book_id: i64,
    pub title: String,
    pub reason: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CleanUpReport {
    pub changed: bool,
    pub changes: Vec<String>,
    pub warnings: Vec<String>,
}

impl From<epub::CleanUpReport> for CleanUpReport {
    fn from(r: epub::CleanUpReport) -> Self {
        Self {
            changed: r.changed,
            changes: r
                .actions
                .into_iter()
                .flat_map(|a| a.changes)
                .map(|c| format!("{}: {}", c.file, c.description))
                .collect(),
            warnings: r
                .warnings
                .into_iter()
                .map(|w| format!("{}: {}", w.file, w.message))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Finding {
    pub severity: Severity,
    pub message: String,
    pub file: Option<String>,
}

impl From<epub::Finding> for Finding {
    fn from(f: epub::Finding) -> Self {
        Self {
            severity: f.severity.into(),
            message: f.message,
            file: f.file,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ReflowOptions {
    pub mode: ReflowMode,
    pub right_to_left: bool,
    pub max_columns: u8,
    pub landscape: bool,
    pub color: bool,
    pub straighten: bool,
    pub pages: String,
}

impl From<ReflowOptions> for tools::ReflowOptions {
    fn from(o: ReflowOptions) -> Self {
        Self {
            mode: o.mode.into(),
            right_to_left: o.right_to_left,
            max_columns: o.max_columns,
            landscape: o.landscape,
            color: o.color,
            straighten: o.straighten,
            pages: o.pages,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct EReaderListing {
    pub path: String,
    pub title: String,
    pub authors: Vec<String>,
    pub size: Option<u64>,
    pub book_id: Option<i64>,
    pub cover: Option<String>,
}

impl From<core::EReaderListing> for EReaderListing {
    fn from(b: core::EReaderListing) -> Self {
        Self {
            path: b.path,
            title: b.title,
            authors: b.authors,
            size: b.size,
            book_id: b.book_id,
            cover: b.cover.as_deref().map(path_string),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ProgressReport {
    pub updated: Vec<String>,
    pub unchanged: u32,
    pub without_progress: u32,
    pub unknown: u32,
    pub problems: Vec<String>,
}

impl From<core::ProgressReport> for ProgressReport {
    fn from(r: core::ProgressReport) -> Self {
        Self {
            updated: r.updated,
            unchanged: r.unchanged,
            without_progress: r.without_progress,
            unknown: r.unknown,
            problems: r
                .problems
                .into_iter()
                .map(|(path, reason)| format!("{path}: {reason}"))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Sending {
    pub title: String,
    pub cover: Option<String>,
    pub total: u32,
    pub sent: u32,
    pub failed: u32,
    pub progress: f64,
    pub finished: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct BackupReport {
    pub folder: String,
    /// Unix seconds
    pub made_at: i64,
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ConnectionState {
    pub phase: ConnectionPhase,
    pub port: Option<u16>,
    pub over_ssh: bool,
    pub other_program: bool,
    pub name: Option<String>,
    pub address: Option<String>,
    pub free_space: Option<u64>,
    pub books: Vec<EReaderListing>,
    pub activity: String,
    pub progress: Option<f64>,
    pub sending: Option<Sending>,
    pub last_progress_report: Option<ProgressReport>,
    pub last_backup: Option<BackupReport>,
    pub error: Option<String>,
}

impl From<core::ConnectionState> for ConnectionState {
    fn from(s: core::ConnectionState) -> Self {
        Self {
            phase: s.phase.into(),
            port: s.port,
            over_ssh: s.over_ssh,
            other_program: s.other_program,
            address: s.ereader.as_ref().map(|d| d.address.clone()),
            name: s.ereader.map(|d| d.name),
            free_space: s.free_space,
            books: s.books.into_iter().map(EReaderListing::from).collect(),
            activity: s.activity,
            progress: s.progress,
            sending: s.sending.map(|b| Sending {
                title: b.title,
                cover: b.cover.as_deref().map(path_string),
                total: b.total,
                sent: b.sent,
                failed: b.failed,
                progress: b.progress,
                finished: b.finished,
            }),
            last_progress_report: s.last_progress_report.map(ProgressReport::from),
            last_backup: s.last_backup.map(|b| BackupReport {
                folder: path_string(&b.folder),
                made_at: b.made_at,
                problems: b.problems,
            }),
            error: s.error,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SshSettings {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub key: String,
    pub known_hosts: String,
    /// Where books are on the e-reader, found out if empty
    pub folder: String,
    /// Where backups of KOReader go on this Mac
    pub backups: String,
}

impl From<SshSettings> for core::SshConfig {
    fn from(s: SshSettings) -> Self {
        Self {
            host: s.host,
            port: s.port,
            user: s.user,
            key: s.key.into(),
            known_hosts: s.known_hosts.into(),
            folder: Some(s.folder).filter(|f| !f.is_empty()),
        }
    }
}
