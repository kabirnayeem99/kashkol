//! Opening a book: what may be opened, how it looks and where it was left.

use std::path::{Path, PathBuf};
use std::time::Instant;

use kashkol_engine::{Document, Opening, PageStyle, Setup, WhichSection};
use reading_data::{AppSettings, ReadingStatus, RecordFolders};

use super::mark::MarkInMargin;
use super::parts::{LayoutProcess, SectionOnly};
use super::{FORCED_FONTS, OpenBook, reading_line_height};
use crate::canvas::Rect;
use crate::canvas::WHITE;
use crate::device::refresh::Refresh;
use crate::layout::ScreenMetrics;
use crate::log;
use crate::reader::appearance::{BookLanguage, Language, page_style};
use crate::reader::counted::{NotePages, page_of_share};
use crate::reader::reading_time;
use crate::reader::section_log::SectionLog;
use crate::screens::links::Links;
use crate::screens::pages::{self, FixedBook};
use crate::screens::words::Words;
use crate::screens::{ShownBook, Sources, toolbar};

/// The endings of the kinds of book the engine may open.
const OPENABLE: [&str; 14] = [
    ".epub", ".kepub", ".fb2", ".fb2.zip", ".fbz", ".fb3", ".mobi", ".txt", ".html", ".htm",
    ".rtf", ".docx", ".odt", ".pdf",
];

/// Whether it is worth trying to open a book of this name.
pub fn openable(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase());
    name.is_some_and(|n| OPENABLE.iter().any(|kind| n.ends_with(kind)))
}

pub const NOT_OPENABLE: &str =
    "Kashkol cannot open this kind of book yet. Open it in another reader.";

/// Laid out books are kept up to this size, those made ahead among them.
pub const LAYOUT_CACHE: u32 = 64 << 20;

const FONTS: [&str; 7] = [
    "Mutala-Regular.ttf",
    "Mutala-Bold.ttf",
    "Mutala-Italic.ttf",
    "Mutala-BoldItalic.ttf",
    "MutalaNastaliq-Regular.ttf",
    "MutalaNastaliq-Bold.ttf",
    "NotoNastaliqUrdu-Regular.ttf",
];

/// The page style the settings and the book give this language.
pub(super) fn style_for(
    settings: &AppSettings,
    language: &str,
    place: Option<&reading_data::ReadingRecord>,
    metrics: &ScreenMetrics,
) -> PageStyle {
    let base = PageStyle {
        width: metrics.screen.width as u32,
        height: (metrics.screen.height - reading_line_height(metrics)) as u32,
        ..PageStyle::default()
    };
    let book = place
        .map(reading_data::ReadingRecord::appearance)
        .unwrap_or_default();
    let language = Language::of(language);
    let dpi = metrics.screen.dpi as u32;
    black_on_white(page_style(settings, language, &book, &base, dpi))
}

/// Night is made by inverting the whole screen, so pages are not.
pub(super) fn black_on_white(style: PageStyle) -> PageStyle {
    PageStyle {
        paper: WHITE,
        ink: 0,
        ..style
    }
}

/// The book's own title and authors, by which the statistics know it.
fn details_of(path: &Path) -> reading_time::BookDetails {
    let Ok(meta) = book_meta::read_file(path) else {
        return reading_time::BookDetails::default();
    };
    reading_time::BookDetails {
        title: meta.title,
        authors: meta.authors,
        series: meta.series,
        series_index: meta.series_index.map(|n| n.to_string()),
        language: meta.language,
        ..reading_time::BookDetails::default()
    }
}

/// Why a book cannot be shown, in words for the screen.
pub(super) fn words(error: &kashkol_engine::Error) -> &'static str {
    use kashkol_engine::Error;
    match error {
        Error::Protected => "This book is copy-protected and cannot be opened here.",
        Error::CannotOpen => "This book cannot be opened. It may be damaged.",
        Error::NoFonts | Error::NotSetUp | Error::BadFont => "Kashkol's fonts cannot be read.",
        Error::Engine | Error::Buffer => "Kashkol could not show this book.",
        Error::Cancelled => "Opening the book was stopped.",
        Error::NotWhole => "The book is still being prepared.",
    }
}

/// Where each chapter starts, with its title, and which pages are notes.
pub(super) fn chapters_of(document: &Document) -> (Vec<(u32, String)>, NotePages) {
    let contents = document.contents().unwrap_or_default();
    let notes = NotePages::of(&contents);
    let mut chapters: Vec<(u32, String)> =
        contents.into_iter().map(|c| (c.page, c.title)).collect();
    chapters.sort_by_key(|c| c.0);
    (chapters, notes)
}

/// The hyphenation patterns: beside the fonts on the Kindle, and with the
/// engine when run from the source tree.
fn hyphenation_folder(fonts: &Path) -> Option<PathBuf> {
    [
        fonts.with_file_name("hyph"),
        fonts.with_file_name("crates/engine/hyph"),
    ]
    .into_iter()
    .find(|folder| folder.is_dir())
}

/// Starts the engine, if it has not started, and says with what.
pub(super) fn set_up(path: &Path, sources: &Sources) -> Result<Setup, &'static str> {
    if !path.is_file() {
        return Err("This book is no longer there.");
    }
    if !openable(path) {
        return Err(NOT_OPENABLE);
    }
    let setup = Setup {
        fonts: FONTS.iter().map(|f| sources.fonts.join(f)).collect(),
        cache: sources.cache.clone().map(|c| (c, LAYOUT_CACHE)),
        hyphenation_folder: hyphenation_folder(&sources.fonts),
        ..Setup::default()
    };
    kashkol_engine::set_up(&setup).map_err(|e| words(&e))?;
    Ok(setup)
}

/// The pages of the whole book, or those of the only section there is.
pub(super) fn count(document: &Document) -> Result<u32, kashkol_engine::Error> {
    match document.section() {
        Some(section) => Ok(section.last_page + 1),
        None => document.page_count(),
    }
}

/// Books of fixed pages.
const FIXED: [&str; 1] = [".pdf"];

/// Whether the engine lays this book out, which can be done ahead.
pub(crate) fn is_laid_out(path: &Path) -> bool {
    openable(path) && !fixed_pages(path)
}

fn fixed_pages(path: &Path) -> bool {
    let name = path.to_string_lossy().to_ascii_lowercase();
    FIXED.iter().any(|kind| name.ends_with(kind))
}

/// What is known of a book before its pages are opened.
struct BeforeOpening<'a> {
    /// Kashkol's data, once KOReader's has been taken over.
    data: Option<&'a Path>,
    /// Where the book was left. Without it only the place is not kept.
    place: Option<reading_data::ReadingRecord>,
    /// The checksums the file had before it was replaced.
    before: Vec<String>,
    dom: Option<u32>,
    language: String,
    style: PageStyle,
    log: SectionLog,
    at: Option<reading_data::SavedPlace>,
    /// Of the page, over the status line.
    height: i32,
}

impl<'a> BeforeOpening<'a> {
    fn read(
        path: &Path,
        sources: &'a Sources,
        settings: &AppSettings,
        metrics: &ScreenMetrics,
    ) -> BeforeOpening<'a> {
        let data = sources
            .data
            .as_deref()
            .filter(|d| reading_data::import::is_done(d));
        // Without it the book is read, and only its place is not kept.
        let mut place = data
            .zip(path.to_str())
            .and_then(|(data, p)| RecordFolders::own(data).open(p).ok());
        // Saved with the place, so that a replaced file is followed.
        let before = place
            .as_mut()
            .and_then(|p| p.renew_fingerprint().ok())
            .unwrap_or_default();
        let dom = place
            .as_ref()
            .and_then(|p| p.table().number("cre_dom_version"))
            .map(|v| v as u32);
        let language = crate::file_details::language(path);
        let style = style_for(settings, &language, place.as_ref(), metrics);
        let log = SectionLog::load(data, path);
        let at = place.as_ref().map(reading_data::ReadingRecord::saved_place);
        let height = metrics.screen.height - reading_line_height(metrics);
        BeforeOpening {
            data,
            place,
            before,
            dom,
            language,
            style,
            log,
            at,
            height,
        }
    }
}

/// The pages of a book as they were opened.
struct OpenedPages {
    document: Option<Document>,
    fixed: Option<Box<FixedBook>>,
    section_only: Option<SectionOnly>,
    pages: u32,
    page: u32,
    chapters: Vec<(u32, String)>,
    notes: NotePages,
}

/// Opens a book of fixed pages.
fn open_fixed(
    path: &Path,
    sources: &Sources,
    before_opening: &BeforeOpening,
    metrics: &ScreenMetrics,
) -> Result<OpenedPages, &'static str> {
    if !path.is_file() {
        return Err("This book is no longer there.");
    }
    let at = &before_opening.at;
    // A place chosen in a list is a page number.
    let chosen = sources.at.as_ref().and_then(|p| p.parse().ok());
    let number = chosen.or_else(|| at.as_ref().and_then(|p| p.page).map(|p| p.0));
    let fraction = at.as_ref().and_then(|p| p.fraction);
    let kept = sources.data.as_deref();
    let place = before_opening.place.as_ref();
    let (fixed, page) = FixedBook::open(
        path,
        place,
        number,
        fraction,
        metrics,
        before_opening.height,
        kept,
    )
    .map_err(pages::words)?;
    let (count, chapters) = (fixed.count(), fixed.chapters());
    Ok(OpenedPages {
        document: None,
        fixed: Some(Box::new(fixed)),
        section_only: None,
        pages: count,
        page,
        chapters,
        notes: NotePages::default(),
    })
}

/// Opens a book that the engine lays out: only the section of the place where
/// that is enough, else all of it.
fn open_laid_out(
    path: &Path,
    sources: &Sources,
    before_opening: &BeforeOpening,
    watch: &Opening,
) -> Result<(OpenedPages, Option<LayoutProcess>), &'static str> {
    let setup = set_up(path, sources)?;
    let at = &before_opening.at;
    let saved = at.as_ref().and_then(|p| p.xpointer.clone());
    let xpointer = sources.at.clone().or(saved);
    // A fraction alone does not say which section.
    let section_known = xpointer.is_some()
        || at
            .as_ref()
            .and_then(|p| p.fraction)
            .is_none_or(|f| f <= 0.0);
    let started = Instant::now();
    let at_hand = sources.preparer.clone().zip(sources.cache.clone());
    let preparer = at_hand.map(|(program, cache)| (program, cache, setup));
    let mut shown = None;
    if let Some(with) = &preparer
        && section_known
        && !before_opening.log.given_up()
        && !kashkol_engine::has_layout(path, &before_opening.style)
    {
        shown = open_section_of(path, before_opening, xpointer.as_deref(), with, started);
    }
    let (document, section_only) = match shown {
        Some((document, section_only)) => (document, Some(section_only)),
        None => {
            let whole = Document::open_watched(
                path,
                &before_opening.style,
                &before_opening.language,
                before_opening.dom,
                watch,
            );
            (whole.map_err(|e| words(&e))?, None)
        }
    };
    let pages = count(&document).map_err(|e| words(&e))?;
    let page = xpointer
        .as_deref()
        .and_then(|p| document.page_of_place(p))
        .or_else(|| Some(page_of_share(at.as_ref()?.fraction?, pages)))
        .unwrap_or(0)
        .min(pages.saturating_sub(1));
    let (chapters, notes) = chapters_of(&document);
    let opened = OpenedPages {
        document: Some(document),
        fixed: None,
        section_only,
        pages,
        page,
        chapters,
        notes,
    };
    Ok((opened, preparer))
}

/// Only the section of the place. None for anything that cannot be opened so:
/// it is opened whole.
fn open_section_of(
    path: &Path,
    before_opening: &BeforeOpening,
    xpointer: Option<&str>,
    with: &LayoutProcess,
    started: Instant,
) -> Option<(Document, SectionOnly)> {
    let which = WhichSection::Place(xpointer.unwrap_or_default());
    let one = Document::open_section(
        path,
        &before_opening.style,
        &before_opening.language,
        before_opening.dom,
        which,
    );
    let Ok(Some(one)) = one else {
        return None;
    };
    let section = one.section()?;
    let section_only = SectionOnly::new(section, with);
    log::note(&format!(
        "chapter shown {} ms",
        started.elapsed().as_millis()
    ));
    Some((one, section_only))
}

/// Notes that the book is read now.
fn note_read(data: Option<&Path>, path: &Path) {
    if let Some((data, path)) = data.zip(path.to_str()) {
        let now = std::time::UNIX_EPOCH
            .elapsed()
            .map_or(0, |d| d.as_secs() as i64);
        // Only the order of the library depends on it.
        let _ = reading_data::note_read(data, path, now);
    }
}

impl OpenBook {
    /// Opens the book where it was left.
    pub fn open(
        path: &Path,
        sources: &Sources,
        settings: &AppSettings,
        metrics: &ScreenMetrics,
    ) -> Result<OpenBook, &'static str> {
        OpenBook::open_watched(path, sources, settings, metrics, &Opening::new())
    }

    /// As [`Reading::open`], followed and stopped through `watch`.
    pub fn open_watched(
        path: &Path,
        sources: &Sources,
        settings: &AppSettings,
        metrics: &ScreenMetrics,
        watch: &Opening,
    ) -> Result<OpenBook, &'static str> {
        let before_opening = BeforeOpening::read(path, sources, settings, metrics);
        let (opened, preparer) = if fixed_pages(path) {
            (open_fixed(path, sources, &before_opening, metrics)?, None)
        } else {
            open_laid_out(path, sources, &before_opening, watch)?
        };
        note_read(before_opening.data, path);
        let mut reading =
            OpenBook::put_together(path, sources, metrics, before_opening, opened, preparer);
        reading.tell_forced_fonts();
        Ok(reading)
    }

    /// The screen of a book that has just been opened.
    fn put_together(
        path: &Path,
        sources: &Sources,
        metrics: &ScreenMetrics,
        before_opening: BeforeOpening,
        opened: OpenedPages,
        preparer: Option<LayoutProcess>,
    ) -> OpenBook {
        let BeforeOpening {
            data,
            place: record,
            before,
            dom,
            language,
            style,
            log,
            height,
            ..
        } = before_opening;
        let OpenedPages {
            document,
            fixed,
            section_only,
            pages,
            page,
            chapters,
            notes,
        } = opened;
        let mark = record
            .as_ref()
            .and_then(reading_data::ReadingRecord::reading_mark);
        let mark = MarkInMargin::new(mark);
        let awaited = fixed
            .as_ref()
            .is_some_and(|f| !f.ready(page))
            .then_some(Refresh::Partial);
        OpenBook {
            document,
            fixed,
            awaited,
            section_only,
            preparer,
            log,
            touched: None,
            fail_whole: false,
            peek: sources.at.is_some(),
            again: data
                .filter(|_| {
                    let status = record
                        .as_ref()
                        .and_then(reading_data::ReadingRecord::status);
                    status == Some(ReadingStatus::Finished)
                })
                .map(Path::to_owned),
            dom,
            record,
            path: path.to_owned(),
            language,
            area: Rect::new(0, 0, metrics.screen.width, height),
            style,
            words: Words::default(),
            links: Links::default(),
            found: None,
            changed: false,
            page,
            pages,
            chapters,
            notes,
            mark,
            spare: Vec::new(),
            ready: None,
            gave_up: None,
            forward: true,
            turns: 0,
            toolbar: false,
            edge_light: Default::default(),
            bar: toolbar::Targets::default(),
            bar_changed: false,
            unsaved: false,
            details: reading_time::BookDetails {
                before,
                ..details_of(path)
            },
            timed: None,
            left: None,
            pace: None,
            asked: None,
            toast: None,
            warned: false,
        }
    }

    /// Says once for each book that its own fonts stay on.
    pub(super) fn tell_forced_fonts(&mut self) {
        if !self.fonts_forced() {
            return;
        }
        match &mut self.record {
            Some(place) if place.told_own_fonts() => {}
            Some(place) => {
                place.tell_own_fonts();
                self.unsaved = true;
                self.toast = Some(FORCED_FONTS);
            }
            // Nowhere to remember it.
            None => self.toast = Some(FORCED_FONTS),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kinds_of_book_that_open() {
        for name in ["a.EPUB", "a.kepub", "a.fbz", "a.fb2.zip", "a.odt", "a.PDF"] {
            assert!(openable(Path::new(name)), "{name}");
        }
        for name in [
            "a.cbz", "a.cbr", "a.djvu", "a.chm", "a.doc", "a.zip", "epub",
        ] {
            assert!(!openable(Path::new(name)), "{name}");
        }
    }
}
