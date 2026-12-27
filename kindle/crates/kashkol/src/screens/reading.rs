//! A book's pages. The page on screen is drawn by the engine straight into the
//! canvas; the next one, in the direction of turning, is drawn in idle time.
//! The place is kept in Kashkol's own data folder.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kashkol_engine::{Document, Look, Opening, Setup};
use reading_data::{AppSettings, FullRefresh, Locations, Place as Saved};
use ui::reading::Tap;

use crate::canvas::{BLACK, Canvas, DARK, LIGHT, Rect, WHITE};
use crate::decorations::chapter_star;
use crate::layout::Layout;
use crate::reading_look::{Language, page_look};
use crate::reading_time;
use crate::screens::book_search::{Bar, Found};
use crate::screens::settings::now;
use crate::screens::words::Words;
use crate::screens::{Book, Context, Outcome, Place, Refresh, Screen, Sources};
use crate::screens::{bookmarks, toolbar};

/// The endings of the kinds of book the engine may open.
const OPENABLE: [&str; 11] = [
    ".epub", ".fb2", ".fb2.zip", ".fb3", ".mobi", ".txt", ".html", ".htm", ".rtf", ".docx", ".odt",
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
const LAYOUT_CACHE: u32 = 32 << 20;
/// Below this much free memory no page is prepared.
const SPARE_NEEDS_KB: u64 = 32 << 10;
const FONTS: [&str; 5] = [
    "KashkolSerif-Regular.ttf",
    "KashkolSerif-Bold.ttf",
    "KashkolSerif-Italic.ttf",
    "KashkolSerif-BoldItalic.ttf",
    "NotoNastaliqUrdu-Regular.ttf",
];

/// The height of the line under the page, with its progress bar.
fn status_height(layout: &Layout) -> i32 {
    layout.scale(56)
}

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
fn black_on_white(look: Look) -> Look {
    Look {
        paper: 255,
        ink: 0,
        ..look
    }
}

pub(crate) const FORCED_FONTS: &str =
    "This book uses an old Bangla encoding and needs its own font.";

fn memory_is_low() -> bool {
    let Ok(text) = std::fs::read_to_string("/proc/meminfo") else {
        return false;
    };
    text.lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))
        .and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok())
        .is_some_and(|free| free < SPARE_NEEDS_KB)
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
fn words(error: &kashkol_engine::Error) -> &'static str {
    use kashkol_engine::Error;
    match error {
        Error::Protected => "This book is copy-protected and cannot be opened here.",
        Error::CannotOpen => "This book cannot be opened. It may be damaged.",
        Error::NoFonts | Error::NotSetUp | Error::BadFont => "Kashkol's fonts cannot be read.",
        Error::Engine | Error::Buffer => "Kashkol could not show this book.",
        Error::Cancelled => "Opening the book was stopped.",
    }
}

fn chapters_of(document: &Document) -> Vec<(u32, String)> {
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

fn open_document(
    path: &Path,
    sources: &Sources,
    look: &Look,
    language: &str,
    dom: Option<u32>,
    watch: &Opening,
) -> Result<Document, &'static str> {
    if !path.is_file() {
        return Err("This book is no longer there.");
    }
    if !openable(path) {
        return Err(NOT_OPENABLE);
    }
    kashkol_engine::set_up(&Setup {
        fonts: FONTS.iter().map(|f| sources.fonts.join(f)).collect(),
        cache: sources.cache.clone().map(|c| (c, LAYOUT_CACHE)),
        hyphenation_folder: hyphenation_folder(&sources.fonts),
        ..Setup::default()
    })
    .map_err(|e| words(&e))?;
    Document::open_watched(path, look, language, dom, watch).map_err(|e| words(&e))
}

pub struct Reading {
    /// Only `None` while being dropped.
    document: Option<Document>,
    place: Option<reading_data::Book>,
    path: PathBuf,
    language: String,
    look: Look,
    words: Words,
    /// A search whose results are being stepped through.
    found: Option<Found>,
    /// Turned or laid out again by a screen above.
    changed: bool,
    area: Rect,
    page: u32,
    pages: u32,
    /// Where each chapter starts, with its title.
    chapters: Vec<(u32, String)>,
    /// The page drawn in advance, and which it is.
    spare: Vec<u8>,
    ready: Option<u32>,
    /// A page that could not be prepared, and is not tried again.
    gave_up: Option<u32>,
    forward: bool,
    turns: u32,
    toolbar: bool,
    /// What the toolbar last drew, for taps.
    bar: toolbar::Targets,
    /// The toolbar appeared or went, and the panel does not know yet.
    bar_changed: bool,
    unsaved: bool,
    /// What the statistics know of this book.
    details: reading_time::Details,
    timed: Option<Timed>,
    /// Saying why the book keeps its own fonts, until the next tap.
    notice: bool,
}

/// What was last told to the statistics.
struct Timed {
    page: u32,
    pages: u32,
    paused: bool,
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
        let document = open_document(path, sources, &look, &language, dom, watch)?;
        let pages = document.page_count().map_err(|e| words(&e))?;
        if let Some((data, path)) = data.zip(path.to_str()) {
            let now = std::time::UNIX_EPOCH
                .elapsed()
                .map_or(0, |d| d.as_secs() as i64);
            // Only the order of the library depends on it.
            let _ = reading_data::note_read(data, path, now);
        }
        let at = place.as_ref().map(reading_data::Book::position);
        let page = at
            .as_ref()
            .and_then(|p| document.page_of_place(p.xpointer.as_deref()?))
            .or_else(|| Some((at?.fraction? * f64::from(pages)) as u32))
            .unwrap_or(0)
            .min(pages.saturating_sub(1));
        let chapters = chapters_of(&document);
        let mut reading = Reading {
            document: Some(document),
            place,
            path: path.to_owned(),
            language,
            area: Rect::new(
                0,
                0,
                layout.key.width,
                layout.key.height - status_height(layout),
            ),
            look,
            words: Words::default(),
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
            notice: false,
        };
        reading.tell_forced_fonts();
        Ok(reading)
    }

    fn chapter(&self, page: u32) -> Option<usize> {
        self.chapters.iter().rposition(|c| c.0 <= page)
    }

    /// The page the next turn would most likely show.
    fn neighbour(&self) -> Option<u32> {
        if self.forward {
            Some(self.page + 1).filter(|&p| p < self.pages)
        } else {
            self.page.checked_sub(1)
        }
    }

    /// The page still to be prepared.
    fn wanted(&self) -> Option<u32> {
        self.neighbour()
            .filter(|&n| self.ready != Some(n) && self.gave_up != Some(n))
    }

    fn turn(&mut self, forward: bool, settings: &AppSettings) -> Outcome {
        self.forward = forward;
        let Some(next) = self.neighbour() else {
            return Outcome::Nothing;
        };
        let chapter = self.chapter(next) != self.chapter(self.page);
        self.page = next;
        self.notice = false;
        self.turns += 1;
        self.words.page_changed();
        self.note_place();
        let every = match settings.full_refresh {
            FullRefresh::EveryPage => 1,
            FullRefresh::Every12Pages => 12,
            FullRefresh::ChapterOnly => u32::MAX,
        };
        if self.turns.is_multiple_of(every) || (chapter && settings.refresh_at_chapter) {
            self.turns = 0;
            Outcome::Redraw(Refresh::Full)
        } else {
            Outcome::Redraw(Refresh::Page)
        }
    }

    /// Marks the place as changed. It is written later, in idle time.
    fn note_place(&mut self) {
        let (Some(place), Some(document)) = (&mut self.place, &self.document) else {
            return;
        };
        let Ok(xpointer) = document.place(self.page) else {
            return;
        };
        if xpointer.is_empty() {
            return;
        }
        let at = Saved::Xpointer {
            xpointer,
            dom_version: document.dom_version(),
        };
        place.set_position(&at, f64::from(self.page + 1) / f64::from(self.pages.max(1)));
        self.unsaved = true;
    }

    fn page_area(layout: &Layout) -> usize {
        layout.key.width as usize * (layout.key.height - status_height(layout)) as usize
    }

    fn at(&self) -> toolbar::At<'_> {
        toolbar::At {
            language: &self.language,
            page: self.page,
            pages: self.pages,
            chapters: &self.chapters,
            marked: self
                .place
                .as_ref()
                .zip(self.document.as_ref())
                .map(|(place, d)| self.toolbar && bookmarks::is_marked(place, d, self.page)),
        }
    }

    pub fn toolbar_open(&self) -> bool {
        self.toolbar
    }

    fn show_toolbar(&mut self, open: bool) -> Outcome {
        self.toolbar = open;
        self.bar_changed = true;
        Outcome::Update(Refresh::Partial)
    }

    /// Goes where the toolbar says, and stays open.
    fn browse(&mut self, page: u32) -> Outcome {
        if page == self.page {
            return Outcome::Nothing;
        }
        self.go_to(page);
        self.changed = false;
        self.toolbar = true;
        Outcome::Redraw(Refresh::Partial)
    }

    fn toggle_bookmark(&mut self, settings: &AppSettings) -> Outcome {
        let chapter = self.chapter_title().to_owned();
        if let (Some(place), Some(document)) = (&mut self.place, &self.document) {
            let offset = settings.utc_offset_minutes;
            bookmarks::toggle(place, document, self.page, &chapter, offset);
        }
        self.show_toolbar(true)
    }

    /// A tap on the bar of a search's results.
    fn found_tap(&mut self, x: i32, y: i32, context: &mut Context) -> Option<Outcome> {
        let mut found = self.found.take()?;
        let bar = found.tap(self, x, y, context);
        if !matches!(bar, Some(Bar::Closed)) {
            self.found = Some(found);
        }
        Some(match bar? {
            Bar::Moved | Bar::Closed => {
                self.changed = false;
                Outcome::Redraw(Refresh::Partial)
            }
            Bar::List(screen) => Outcome::Push(screen),
        })
    }

    fn toolbar_tap(&mut self, x: i32, y: i32, layout: &Layout) -> Outcome {
        if let Some(tap) = self.bar.hit(x, y) {
            return self.toolbar_act(tap);
        }
        if toolbar::areas(layout).iter().any(|a| a.contains(x, y)) {
            Outcome::Nothing
        } else {
            self.show_toolbar(false)
        }
    }

    fn toolbar_act(&mut self, tap: Tap) -> Outcome {
        match tap {
            Tap::Back => Outcome::Back,
            Tap::Appearance => Outcome::Open(Place::Appearance),
            Tap::Contents => Outcome::Open(Place::Contents),
            Tap::Search => Outcome::Open(Place::BookSearch),
            Tap::QuickPanel => Outcome::Open(Place::QuickPanel),
            Tap::Previous => {
                let page = self.at().previous();
                page.map_or(Outcome::Nothing, |p| self.browse(p))
            }
            Tap::Next => {
                let page = self.at().next();
                page.map_or(Outcome::Nothing, |p| self.browse(p))
            }
            Tap::Seek(permille) => {
                let page = self.at().page_at(permille);
                self.browse(page)
            }
            // The three dots, as the design has them.
            Tap::Menu => Outcome::Open(Place::Statistics),
            // A tap's own business: see `tap`.
            Tap::Bookmark => Outcome::Nothing,
        }
    }

    /// A star in the empty foot of a chapter's last page.
    fn star(&self, page: u32, pixels: &mut [u8], layout: &Layout) {
        let last = page + 1 == self.pages || self.chapters.iter().any(|c| c.0 == page + 1);
        if last && !self.chapters.is_empty() {
            let width = layout.key.width as usize;
            chapter_star(pixels, width, pixels.len() / width.max(1));
        }
    }

    fn draw_status(&self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let (width, height) = (layout.key.width, layout.key.height);
        let top = height - status_height(&layout);
        canvas.fill(Rect::new(0, top, width, height - top), WHITE);
        let style = context.style(22).ink(DARK);
        let baseline = (height - layout.scale(20)) as f32;
        let side = layout.scale(70);
        let numbers = format!(
            "{} / {}  ·  {}%",
            self.page + 1,
            self.pages,
            u64::from(self.page + 1) * 100 / u64::from(self.pages.max(1))
        );
        let numbers = context.fonts.single(&numbers, style);
        let x = (width - side) as f32 - numbers.width;
        context.fonts.draw(canvas, &numbers, x, baseline, style);
        if let Some(chapter) = self.chapter(self.page) {
            let room = x as i32 - side - layout.scale(30);
            let title = &self.chapters[chapter].1;
            // On the same baseline as the numbers.
            if let Some(line) = context.fonts.single_within(title, style, room) {
                context
                    .fonts
                    .draw(canvas, &line, side as f32, baseline, style);
            }
        }
        let bar = layout.scale(8).max(1);
        let read =
            (i64::from(width) * i64::from(self.page + 1) / i64::from(self.pages.max(1))) as i32;
        canvas.fill(Rect::new(0, height - bar, width, bar), LIGHT);
        canvas.fill(Rect::new(0, height - bar, read, bar), BLACK);
    }
}

/// A box over the page.
fn draw_notice(canvas: &mut Canvas, context: &mut Context) {
    let layout = context.layout;
    let (margin, inner) = (layout.scale(90), layout.scale(50));
    let (top, height) = (layout.key.height / 3, layout.scale(300));
    let width = layout.key.width - 2 * margin;
    let line = layout.scale(6).max(1);
    canvas.fill(Rect::new(margin, top, width, height), BLACK);
    let inside = Rect::new(
        margin + line,
        top + line,
        width - 2 * line,
        height - 2 * line,
    );
    canvas.fill(inside, WHITE);
    let style = context.style(40);
    context.fonts.paragraph(
        canvas,
        FORCED_FONTS,
        style,
        (margin + inner, top + inner),
        width - 2 * inner,
        top + height - inner,
        true,
    );
}

impl Reading {
    /// Says once for each book that its own fonts stay on.
    fn tell_forced_fonts(&mut self) {
        if !self.fonts_forced() {
            return;
        }
        match &mut self.place {
            Some(place) if place.told_own_fonts() => {}
            Some(place) => {
                place.tell_own_fonts();
                self.unsaved = true;
                self.notice = true;
            }
            // Nowhere to remember it.
            None => self.notice = true,
        }
    }

    /// Lets `words` act on the book it belongs to.
    fn ask<T>(&mut self, f: impl FnOnce(&mut Words, &mut dyn Book) -> T) -> T {
        let mut words = std::mem::take(&mut self.words);
        let result = f(&mut words, self);
        self.words = words;
        result
    }
}

impl Book for Reading {
    fn path(&self) -> &Path {
        &self.path
    }

    fn language(&self) -> &str {
        &self.language
    }

    fn page(&self) -> u32 {
        self.page
    }

    fn pages(&self) -> u32 {
        self.pages
    }

    fn chapter_title(&self) -> &str {
        self.chapter(self.page)
            .map_or("", |c| self.chapters[c].1.as_str())
    }

    fn page_area(&self) -> Rect {
        self.area
    }

    fn document(&self) -> Option<&Document> {
        self.document.as_ref()
    }

    fn sidecar(&mut self) -> Option<&mut reading_data::Book> {
        self.place.as_mut()
    }

    fn go_to(&mut self, page: u32) {
        let page = page.min(self.pages.saturating_sub(1));
        if page != self.page {
            self.forward = page > self.page;
            self.page = page;
            self.changed = true;
            // Chosen on a screen over the toolbar.
            self.toolbar = false;
            self.words.page_changed();
            self.note_place();
        }
    }

    fn show_found(&mut self, found: Found) {
        self.found = Some(found);
        self.toolbar = false;
        self.changed = true;
    }

    fn look(&self) -> &Look {
        &self.look
    }

    fn fonts_forced(&self) -> bool {
        self.document
            .as_ref()
            .is_some_and(Document::book_fonts_forced)
    }

    fn set_look(&mut self, look: Look) -> bool {
        let Some(document) = &self.document else {
            return false;
        };
        let look = black_on_white(look);
        let at = document.place(self.page).ok();
        if document.set_look(&look).is_err() {
            return false;
        }
        let Ok(pages) = document.page_count() else {
            return false;
        };
        let page = at.and_then(|p| document.page_of_place(&p));
        self.chapters = chapters_of(document);
        self.look = look;
        self.pages = pages;
        self.page = page.unwrap_or(self.page).min(pages.saturating_sub(1));
        self.ready = None;
        self.gave_up = None;
        self.spare = Vec::new();
        self.changed = true;
        self.words.page_changed();
        self.tell_forced_fonts();
        true
    }

    fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}

impl Screen for Reading {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let area = Self::page_area(&layout);
        let drawn = if self.ready == Some(self.page) {
            canvas.pixels[..area].copy_from_slice(&self.spare);
            Ok(())
        } else {
            self.document
                .as_ref()
                .map_or(Err(kashkol_engine::Error::Engine), |d| {
                    d.draw_into(self.page, &mut canvas.pixels[..area])
                })
                .map(|()| self.star(self.page, &mut canvas.pixels[..area], &layout))
        };
        if let Err(error) = drawn {
            canvas.clear();
            let style = context.style(36);
            context.fonts.label_centred(
                canvas,
                words(&error),
                style,
                layout.key.width / 2,
                layout.key.height * 2 / 5,
            );
            self.toolbar = true;
        }
        if !self.toolbar {
            self.draw_status(canvas, context);
        }
        let mut words = std::mem::take(&mut self.words);
        words.draw_over(self, canvas, context);
        self.words = words;
        if self.notice && !self.toolbar {
            draw_notice(canvas, context);
        }
        if !self.toolbar
            && let Some((found, document)) = self.found.as_mut().zip(self.document.as_ref())
        {
            found.draw(canvas, context, document, self.page);
        }
        if self.toolbar {
            self.bar = toolbar::draw(canvas, context, &self.at());
        }
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        canvas.clear();
        self.draw(canvas, context);
        let mut damage = self.words.take_damage();
        if std::mem::take(&mut self.bar_changed) {
            damage.extend(toolbar::areas(&context.layout));
        }
        damage
    }

    fn hold(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        if self.toolbar {
            return Outcome::Nothing;
        }
        self.ask(|words, book| words.hold(book, x, y, context))
            .unwrap_or(Outcome::Nothing)
    }

    fn drag(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        if self.toolbar {
            return Outcome::Nothing;
        }
        self.ask(|words, book| words.drag(book, x, y, context))
            .unwrap_or(Outcome::Nothing)
    }

    fn lift(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        if self.toolbar {
            return Outcome::Nothing;
        }
        self.ask(|words, book| words.lift(book, x, y, context))
            .unwrap_or(Outcome::Nothing)
    }

    fn book(&mut self) -> Option<&mut dyn Book> {
        Some(self)
    }

    fn seen(&mut self, visible: bool, context: &mut Context) {
        let Some(services) = &context.shared.services else {
            return;
        };
        let lane = &services.statistics;
        // The toolbar covers the page.
        let visible = visible && !self.toolbar;
        let (page, pages, at) = (self.page, self.pages, now());
        match &mut self.timed {
            // Opened, or laid out again with another number of pages.
            timed if visible && timed.as_ref().is_none_or(|t| t.pages != pages) => {
                let details = self.details.clone();
                drop(reading_time::open(
                    lane,
                    self.path.clone(),
                    details,
                    pages,
                    page,
                    at,
                ));
                *timed = Some(Timed {
                    page,
                    pages,
                    paused: false,
                });
            }
            Some(timed) if visible => {
                if std::mem::take(&mut timed.paused) {
                    drop(reading_time::resume(lane, at));
                }
                if timed.page != page {
                    timed.page = page;
                    drop(reading_time::turn(lane, page, at));
                }
            }
            Some(timed) if !timed.paused => {
                timed.paused = true;
                drop(reading_time::pause(lane, at));
            }
            _ => {}
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        if std::mem::take(&mut self.notice) {
            return Outcome::Redraw(Refresh::Page);
        }
        if self.toolbar {
            if self.bar.hit(x, y) == Some(Tap::Bookmark) {
                return self.toggle_bookmark(&context.shared.settings);
            }
            return self.toolbar_tap(x, y, &layout);
        }
        if let Some(outcome) = self.found_tap(x, y, context) {
            return outcome;
        }
        if let Some(outcome) = self.ask(|words, book| words.tap(book, x, y, context)) {
            return outcome;
        }
        let (width, height) = (layout.key.width, layout.key.height);
        let middle = (width / 3..width - width / 3).contains(&x)
            && (height / 3..height - height / 3).contains(&y);
        if middle || y < height / 8 {
            return self.show_toolbar(true);
        }
        // The left third goes back, the rest on, in every language.
        self.turn(x >= width / 3, &context.shared.settings)
    }

    /// The position bar: the page turns once, where the finger is let go.
    fn slide(&mut self, from: (i32, i32), to: (i32, i32), _: &mut Context) -> Option<Outcome> {
        if !self.toolbar {
            return None;
        }
        let tap = self.bar.slid(from, to.0)?;
        Some(self.toolbar_act(tap))
    }

    fn side(&mut self, dx: i32, context: &mut Context) -> Outcome {
        if self.toolbar || !context.shared.settings.swipe_pages {
            return Outcome::Nothing;
        }
        self.turn(dx < 0, &context.shared.settings)
    }

    fn busy(&self) -> bool {
        self.unsaved || self.wanted().is_some()
    }

    fn work(&mut self, _: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        if std::mem::take(&mut self.unsaved) {
            let interval =
                Duration::from_secs(context.shared.settings.save_interval_seconds.into());
            if let Some(place) = &mut self.place
                && place.save_if_due(Instant::now(), interval).is_err()
            {
                // Kept, and tried again after the next turn and on closing.
            }
        }
        let Some(next) = self.wanted() else {
            return Vec::new();
        };
        let drawn = !memory_is_low()
            && self.document.as_ref().is_some_and(|document| {
                self.spare.resize(Self::page_area(&context.layout), WHITE);
                document.draw_into(next, &mut self.spare).is_ok()
            });
        if drawn {
            let mut spare = std::mem::take(&mut self.spare);
            self.star(next, &mut spare, &context.layout);
            self.spare = spare;
            self.ready = Some(next);
        } else {
            self.spare = Vec::new();
            self.ready = None;
            self.gave_up = Some(next);
        }
        Vec::new()
    }

    fn pause(&mut self) {
        if let Some(place) = &mut self.place
            && place.save().is_err()
        {
            // The old file stays as it was.
        }
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.pause();
        self.document = None;
        // Refused if another book were open.
        kashkol_engine::release_caches();
    }
}
