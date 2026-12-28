//! Opening a book: what may be opened, how it looks and where it was left.

use std::path::{Path, PathBuf};
use std::time::Instant;

use kashkol_engine::{Document, Look, Opening, Setup, Which};
use reading_data::{AppSettings, Locations, ReadingStatus};

use super::parts::{Part, Preparer};
use super::{FORCED_FONTS, Reading, status_height};
use crate::canvas::Rect;
use crate::chapter_log::ChapterLog;
use crate::layout::Layout;
use crate::log;
use crate::reading_look::{Language, page_look};
use crate::reading_time;
use crate::screens::links::Links;
use crate::screens::pages::{self, Pages};
use crate::screens::words::Words;
use crate::screens::{Book, Refresh, Sources, toolbar};

/// The endings of the kinds of book the engine may open.
const OPENABLE: [&str; 12] = [
    ".epub", ".fb2", ".fb2.zip", ".fb3", ".mobi", ".txt", ".html", ".htm", ".rtf", ".docx", ".odt",
    ".pdf",
];

/// Whether it is worth trying to open a book of this name.
pub fn openable(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase());
    name.is_some_and(|n| OPENABLE.iter().any(|kind| n.ends_with(kind)))
}

pub const NOT_OPENABLE: &str = "Kashkol cannot open this kind of book yet. Open it in KOReader.";

/// Laid out books are kept up to this size.
pub const LAYOUT_CACHE: u32 = 32 << 20;

const FONTS: [&str; 5] = [
    "Mutala-Regular.ttf",
    "Mutala-Bold.ttf",
    "Mutala-Italic.ttf",
    "Mutala-BoldItalic.ttf",
    "NotoNastaliqUrdu-Regular.ttf",
];

/// The look the settings and the book give this language.
fn look(
    settings: &AppSettings,
    language: &str,
    place: Option<&reading_data::Book>,
    layout: &Layout,
) -> Look {
    let base = Look {
        width: layout.key.width as u32,
        height: (layout.key.height - status_height(layout)) as u32,
        ..Look::default()
    };
    let book = place.map(reading_data::Book::look).unwrap_or_default();
    let language = Language::of(language);
    let dpi = layout.key.dpi as u32;
    black_on_white(page_look(settings, language, &book, &base, dpi))
}

/// Night is made by inverting the whole screen, so pages are not.
pub(super) fn black_on_white(look: Look) -> Look {
    Look {
        paper: 255,
        ink: 0,
        ..look
    }
}

/// The book's own title and authors, by which the statistics know it.
fn details_of(path: &Path) -> reading_time::Details {
    let Ok(meta) = book_meta::read_file(path) else {
        return reading_time::Details::default();
    };
    reading_time::Details {
        title: meta.title,
        authors: meta.authors,
        series: meta.series,
        series_index: meta.series_index.map(|n| n.to_string()),
        language: meta.language,
        ..reading_time::Details::default()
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

pub(super) fn chapters_of(document: &Document) -> Vec<(u32, String)> {
    let mut chapters: Vec<(u32, String)> = document
        .contents()
        .unwrap_or_default()
        .into_iter()
        .map(|c| (c.page, c.title))
        .collect();
    chapters.sort_by_key(|c| c.0);
    chapters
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
fn set_up(path: &Path, sources: &Sources) -> Result<Setup, &'static str> {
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

/// The pages of the whole book, or those of the only chapter there is.
pub(super) fn count(document: &Document) -> Result<u32, kashkol_engine::Error> {
    match document.chapter() {
        Some(chapter) => Ok(chapter.last_page + 1),
        None => document.page_count(),
    }
}

/// Books of fixed pages.
const FIXED: [&str; 1] = [".pdf"];

fn fixed_pages(path: &Path) -> bool {
    let name = path.to_string_lossy().to_ascii_lowercase();
    FIXED.iter().any(|kind| name.ends_with(kind))
}

/// What is known of a book before its pages are opened.
struct Known<'a> {
    /// Kashkol's data, once KOReader's has been taken over.
    data: Option<&'a Path>,
    /// Where the book was left. Without it only the place is not kept.
    place: Option<reading_data::Book>,
    /// The checksums the file had before it was replaced.
    before: Vec<String>,
    dom: Option<u32>,
    language: String,
    look: Look,
    log: ChapterLog,
    at: Option<reading_data::Position>,
    /// Of the page, over the status line.
    height: i32,
}

impl<'a> Known<'a> {
    fn read(
        path: &Path,
        sources: &'a Sources,
        settings: &AppSettings,
        layout: &Layout,
    ) -> Known<'a> {
        let data = sources
            .data
            .as_deref()
            .filter(|d| reading_data::import::is_done(d));
        // Without it the book is read, and only its place is not kept.
        let mut place = data
            .zip(path.to_str())
            .and_then(|(data, p)| Locations::own(data).open(p).ok());
        // Saved with the place, so that a replaced file is followed.
        let before = place
            .as_mut()
            .and_then(|p| p.renew_fingerprint().ok())
            .unwrap_or_default();
        let dom = place
            .as_ref()
            .and_then(|p| p.table().number("cre_dom_version"))
            .map(|v| v as u32);
        let language = crate::library::language(path);
        let look = look(settings, &language, place.as_ref(), layout);
        let log = ChapterLog::load(data, path);
        let at = place.as_ref().map(reading_data::Book::position);
        let height = layout.key.height - status_height(layout);
        Known {
            data,
            place,
            before,
            dom,
            language,
            look,
            log,
            at,
            height,
        }
    }
}

/// The pages of a book as they were opened.
struct Opened {
    document: Option<Document>,
    fixed: Option<Box<Pages>>,
    part: Option<Part>,
    pages: u32,
    page: u32,
    chapters: Vec<(u32, String)>,
}

/// Opens a book of fixed pages.
fn open_fixed(
    path: &Path,
    sources: &Sources,
    known: &Known,
    layout: &Layout,
) -> Result<Opened, &'static str> {
    if !path.is_file() {
        return Err("This book is no longer there.");
    }
    let at = &known.at;
    // A place chosen in a list is a page number.
    let chosen = sources.at.as_ref().and_then(|p| p.parse().ok());
    let number = chosen.or_else(|| at.as_ref().and_then(|p| p.page));
    let fraction = at.as_ref().and_then(|p| p.fraction);
    let kept = sources.data.as_deref();
    let place = known.place.as_ref();
    let (fixed, page) = Pages::open(path, place, number, fraction, layout, known.height, kept)
        .map_err(pages::words)?;
    let (count, chapters) = (fixed.count(), fixed.chapters());
    Ok(Opened {
        document: None,
        fixed: Some(Box::new(fixed)),
        part: None,
        pages: count,
        page,
        chapters,
    })
}

/// Opens a book that the engine lays out: only the chapter of the place where
/// that is enough, else all of it.
fn open_laid_out(
    path: &Path,
    sources: &Sources,
    known: &Known,
    watch: &Opening,
) -> Result<(Opened, Option<Preparer>), &'static str> {
    let setup = set_up(path, sources)?;
    let at = &known.at;
    let saved = at.as_ref().and_then(|p| p.xpointer.clone());
    let xpointer = sources.at.clone().or(saved);
    // A fraction alone does not say which chapter.
    let chapter_known = xpointer.is_some()
        || at
            .as_ref()
            .and_then(|p| p.fraction)
            .is_none_or(|f| f <= 0.0);
    let started = Instant::now();
    let at_hand = sources.preparer.clone().zip(sources.cache.clone());
    let preparer = at_hand.map(|(program, cache)| (program, cache, setup));
    let mut shown = None;
    if let Some(with) = &preparer
        && chapter_known
        && !known.log.given_up()
        && !kashkol_engine::has_layout(path, &known.look)
    {
        shown = open_chapter_of(path, known, xpointer.as_deref(), with, started);
    }
    let (document, part) = match shown {
        Some((document, part)) => (document, Some(part)),
        None => {
            let whole =
                Document::open_watched(path, &known.look, &known.language, known.dom, watch);
            (whole.map_err(|e| words(&e))?, None)
        }
    };
    let pages = count(&document).map_err(|e| words(&e))?;
    let page = xpointer
        .as_deref()
        .and_then(|p| document.page_of_place(p))
        .or_else(|| Some((at.as_ref()?.fraction? * f64::from(pages)) as u32))
        .unwrap_or(0)
        .min(pages.saturating_sub(1));
    let chapters = chapters_of(&document);
    let opened = Opened {
        document: Some(document),
        fixed: None,
        part,
        pages,
        page,
        chapters,
    };
    Ok((opened, preparer))
}

/// Only the chapter of the place. None for anything that cannot be opened so:
/// it is opened whole.
fn open_chapter_of(
    path: &Path,
    known: &Known,
    xpointer: Option<&str>,
    with: &Preparer,
    started: Instant,
) -> Option<(Document, Part)> {
    let which = Which::Place(xpointer.unwrap_or_default());
    let one = Document::open_chapter(path, &known.look, &known.language, known.dom, which);
    let Ok(Some(one)) = one else {
        return None;
    };
    let chapter = one.chapter()?;
    let part = Part::new(chapter, with);
    log::note(&format!(
        "chapter shown {} ms",
        started.elapsed().as_millis()
    ));
    Some((one, part))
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

impl Reading {
    /// Opens the book where it was left.
    pub fn open(
        path: &Path,
        sources: &Sources,
        settings: &AppSettings,
        layout: &Layout,
    ) -> Result<Reading, &'static str> {
        Reading::open_watched(path, sources, settings, layout, &Opening::new())
    }

    /// As [`Reading::open`], followed and stopped through `watch`.
    pub fn open_watched(
        path: &Path,
        sources: &Sources,
        settings: &AppSettings,
        layout: &Layout,
        watch: &Opening,
    ) -> Result<Reading, &'static str> {
        let known = Known::read(path, sources, settings, layout);
        let (opened, preparer) = if fixed_pages(path) {
            (open_fixed(path, sources, &known, layout)?, None)
        } else {
            open_laid_out(path, sources, &known, watch)?
        };
        note_read(known.data, path);
        let mut reading = Reading::put_together(path, sources, layout, known, opened, preparer);
        reading.tell_forced_fonts();
        Ok(reading)
    }

    /// The screen of a book that has just been opened.
    fn put_together(
        path: &Path,
        sources: &Sources,
        layout: &Layout,
        known: Known,
        opened: Opened,
        preparer: Option<Preparer>,
    ) -> Reading {
        let Known {
            data,
            place,
            before,
            dom,
            language,
            look,
            log,
            height,
            ..
        } = known;
        let Opened {
            document,
            fixed,
            part,
            pages,
            page,
            chapters,
        } = opened;
        let awaited = fixed
            .as_ref()
            .is_some_and(|f| !f.ready(page))
            .then_some(Refresh::Partial);
        Reading {
            document,
            fixed,
            awaited,
            part,
            preparer,
            log,
            touched: None,
            fail_whole: false,
            peek: sources.at.is_some(),
            again: data
                .filter(|_| {
                    let status = place.as_ref().and_then(reading_data::Book::status);
                    status == Some(ReadingStatus::Finished)
                })
                .map(Path::to_owned),
            dom,
            place,
            path: path.to_owned(),
            language,
            area: Rect::new(0, 0, layout.key.width, height),
            look,
            words: Words::default(),
            links: Links::default(),
            found: None,
            changed: false,
            page,
            pages,
            chapters,
            spare: Vec::new(),
            ready: None,
            gave_up: None,
            forward: true,
            turns: 0,
            toolbar: false,
            bar: toolbar::Targets::default(),
            bar_changed: false,
            unsaved: false,
            details: reading_time::Details {
                before,
                ..details_of(path)
            },
            timed: None,
            left: None,
            pace: None,
            asked: None,
            notice: None,
            warned: false,
        }
    }

    /// Says once for each book that its own fonts stay on.
    pub(super) fn tell_forced_fonts(&mut self) {
        if !self.fonts_forced() {
            return;
        }
        match &mut self.place {
            Some(place) if place.told_own_fonts() => {}
            Some(place) => {
                place.tell_own_fonts();
                self.unsaved = true;
                self.notice = Some(FORCED_FONTS);
            }
            // Nowhere to remember it.
            None => self.notice = Some(FORCED_FONTS),
        }
    }
}
