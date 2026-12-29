//! What the screen shows while the Kindle sleeps: drawn once, shown, and
//! everything used for it freed again.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use kashkol_services::stats::Totals;
use reading_data::SleepScreen;
use ui::canvas::{BLACK, DARK, WHITE as PAPER};
use ui::draw::Retained;
use ui::widgets::{ScreenSize, corner};

use crate::canvas::{Canvas, WHITE};
use crate::decorations;
use crate::picture::{self, Grey};
use crate::screens::Context;
use crate::screens::logo::{self, ornament_line};
use crate::screens::nodes::{self, Build, Flat};
use crate::screens::settings::now;
use crate::screens::statistics::WEEKDAYS;
use crate::sleep_pictures::{parts, paste};
use crate::statistics::{Overview, overview, weekday};

/// How long sleep waits for the figures.
const PATIENCE: Duration = Duration::from_millis(1500);
const PATTERNS: [ornament::Pattern; 4] = [
    ornament::Pattern::Eight,
    ornament::Pattern::Ten,
    ornament::Pattern::Twelve,
    ornament::Pattern::Sixteen,
];
/// The book of the last sleep with one open, and its page as it looked.
const BOOK: &str = "sleep-book.txt";
const PAGE: &str = "sleep-page.grey";
/// The line drawing with its white edge, made by `pictures/draw.py` for a
/// screen this wide.
const STICKER: &[u8] = include_bytes!("../../pictures/sticker.png");
const STICKER_FOR: usize = 1072;

/// Draws the sleep picture over the whole canvas. False if the Kindle's own
/// is to stay.
pub fn picture(canvas: &mut Canvas, context: &mut Context) -> bool {
    let settings = context.shared.settings.clone();
    let cache = context.shared.sources.cache.clone();
    let turn = settings.sleep_turn;
    context.shared.settings.sleep_turn = turn.wrapping_add(1);
    let book = open_book(context, cache.as_deref());
    let shown = match settings.sleep_screen {
        SleepScreen::Blank => {
            canvas.clear();
            true
        }
        SleepScreen::Drawing => drawing(canvas, context),
        SleepScreen::Overlay => sticker(canvas, context),
        SleepScreen::CurrentPage => last_page(canvas, context, cache.as_deref()),
        // With no book open, the drawing.
        SleepScreen::Cover => match book.as_deref() {
            Some(book) => cover(canvas, context, book),
            None => drawing(canvas, context),
        },
        // Without a picture, as its page says, the statistics.
        SleepScreen::Pictures => own_picture(canvas, context) || statistics(canvas, context),
        SleepScreen::Patterns => false,
        SleepScreen::Statistics => statistics(canvas, context),
    };
    // What cannot be shown gives way to a pattern.
    if !shown {
        let chosen = match settings.sleep_pattern {
            n @ 1..=4 => n - 1,
            _ => turn % 4,
        } as usize;
        pattern(canvas, context, chosen, cache.as_deref());
    }
    let pictures = matches!(
        settings.sleep_screen,
        SleepScreen::Cover | SleepScreen::Overlay | SleepScreen::Pictures | SleepScreen::Patterns
    );
    if pictures && settings.statistics_on_picture {
        card(canvas, context, book.as_deref());
    }
    context.shared.save_settings();
    true
}

/// The open book, remembered for later sleeps, or the one remembered.
fn open_book(context: &mut Context, cache: Option<&Path>) -> Option<PathBuf> {
    let file = cache.map(|c| c.join(BOOK));
    if let Some(book) = context.book.as_ref() {
        let path = book.path().to_owned();
        if let (Some(file), Some(text)) = (file, path.to_str()) {
            decorations::store(&file, text.as_bytes());
        }
        return Some(path);
    }
    let text = fs::read_to_string(file?).ok()?;
    Some(PathBuf::from(text)).filter(|p| p.is_file())
}

fn pattern(canvas: &mut Canvas, context: &Context, index: usize, cache: Option<&Path>) {
    let (width, height) = (canvas.width as usize, canvas.height as usize);
    let dpi = context.metrics.screen.dpi as u32;
    let name = format!("sleep-pattern-{index}-{width}x{height}.grey");
    canvas.pixels = decorations::kept(cache, &name, width * height, || {
        let mut pixels = vec![WHITE; width * height];
        ornament::draw_pattern(&mut pixels, width, height, dpi, PATTERNS[index % 4]);
        pixels
    });
}

fn screen_size(context: &Context) -> ScreenSize {
    let shape = context.metrics.screen;
    ScreenSize::new(shape.width, shape.height, shape.dpi)
}

/// Kashkol's drawing in the middle of the screen.
fn drawing(canvas: &mut Canvas, context: &mut Context) -> bool {
    logo::draw(canvas, context.fonts, context.metrics.screen)
}

/// The page of the open book without anything over it, else as it was when the
/// Kindle last slept on a page.
fn last_page(canvas: &mut Canvas, context: &mut Context, cache: Option<&Path>) -> bool {
    let (width, height) = (canvas.width as usize, canvas.height as usize);
    let file = cache.map(|c| c.join(PAGE));
    if let Some(book) = context.book.as_ref() {
        let area = book.page_area();
        let length = width * (area.h.clamp(0, canvas.height) as usize);
        let mut pixels = vec![book.style().paper; width * height];
        let drawn = book
            .document()
            .is_some_and(|d| d.draw_into(book.page(), &mut pixels[..length]).is_ok());
        if drawn {
            if let Some(file) = file {
                decorations::store(&file, &pixels);
            }
            canvas.pixels = pixels;
            return true;
        }
    }
    let Some(pixels) = file.and_then(|f| decorations::read(&f, width * height)) else {
        return false;
    };
    canvas.pixels = pixels;
    true
}

fn cover(canvas: &mut Canvas, context: &mut Context, book: &Path) -> bool {
    let size = (canvas.width as usize, canvas.height as usize);
    let (info, pixels) = context.covers.details_of(book, size);
    canvas.pixels = pixels
        .unwrap_or_else(|| decorations::cover(context.fonts, &info.title, &info.authors, size));
    true
}

/// What a transparent picture lies on: the open book's page without anything
/// over it, else what is on the screen. The page is not written down: that
/// takes longer than all the rest of this.
fn beneath(canvas: &mut Canvas, context: &mut Context) {
    if context.book.is_some() {
        last_page(canvas, context, None);
    }
}

fn own_picture(canvas: &mut Canvas, context: &mut Context) -> bool {
    let Some(sheet) = context
        .shared
        .sleep_request(canvas.width, canvas.height)
        .take()
    else {
        return false;
    };
    let width = canvas.width as usize;
    let screen = width * canvas.height as usize;
    if sheet.len() == 2 * screen {
        beneath(canvas, context);
    }
    canvas.pixels.resize(screen, WHITE);
    let night = context.shared.settings.night_mode;
    paste(
        &mut canvas.pixels,
        width,
        parts(&sheet, screen),
        width,
        (0, 0),
        night,
    );
    true
}

/// The drawing as a sticker in the middle of the page.
fn sticker(canvas: &mut Canvas, context: &mut Context) -> bool {
    let Ok((art, Some(alpha))) = picture::png_layers(STICKER) else {
        return false;
    };
    let (width, height) = (canvas.width as usize, canvas.height as usize);
    let (w, h) = (
        art.width * width / STICKER_FOR,
        art.height * width / STICKER_FOR,
    );
    if w == 0 || h == 0 || w > width || h > height {
        return false;
    }
    let (greys, alphas) = if w == art.width {
        (art.pixels, alpha)
    } else {
        let shown = Grey {
            width: art.width,
            height: art.height,
            pixels: alpha,
        };
        (picture::shrink(&art, w, h), picture::shrink(&shown, w, h))
    };
    beneath(canvas, context);
    canvas.pixels.resize(width * height, WHITE);
    let night = context.shared.settings.night_mode;
    let at = ((width - w) / 2, (height - h) / 2);
    paste(&mut canvas.pixels, width, (&greys, &alphas), w, at, night);
    true
}

/// The overview's figures, if they come in time and there is something in them.
fn figures(context: &Context) -> Option<Overview> {
    let workers = context.shared.workers.as_ref()?;
    let now = now();
    // By a clock that was never set the figures would be another day's.
    if now < 1_700_000_000 {
        return None;
    }
    let task = workers.statistics.run(move |recording, _| {
        let found = overview(&recording.statistics, now);
        recording.statistics.release();
        found
    });
    let until = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = task.try_take() {
            return found.ok().filter(|o| !o.empty);
        }
        if Instant::now() >= until {
            task.cancel();
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn counted(count: u64, what: &str) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {what}{s}")
}

fn week(overview: &Overview) -> Totals {
    Totals {
        pages: overview.week.iter().map(|d| d.1.pages).sum(),
        seconds: overview.week.iter().map(|d| d.1.seconds).sum(),
    }
}

/// A white box with a black edge and round corners.
fn boxed(b: &mut Build<()>, (x, y, w, h): (i32, i32, i32, i32)) {
    let radius = corner::BOX;
    b.rounded((x, y, w, h), radius, BLACK, Flat::Nothing);
    b.rounded(
        (x + 4, y + 4, w - 8, h - 8),
        radius - 4,
        PAPER,
        Flat::Nothing,
    );
}

/// The open book's page with what was read in a box over it. With no book
/// open, the drawing.
fn statistics(canvas: &mut Canvas, context: &mut Context) -> bool {
    let Some(book) = context.book.as_ref().map(|b| b.path().to_owned()) else {
        return drawing(canvas, context);
    };
    let Some(found) = figures(context) else {
        return false;
    };
    let info = context.covers.details_of(&book, (1, 1)).0;
    let cache = context.shared.sources.cache.clone();
    if !last_page(canvas, context, cache.as_deref()) {
        canvas.clear();
    }
    let mut b: Build<()> = Build::new(screen_size(context), 0);
    boxed(&mut b, (108, 360, 856, 624));
    b.text(&info.title, (156, 408, 760, 84), 60, true, true);
    b.text(&info.authors, (156, 498, 760, 56), 40, false, true);
    ornament_line(&mut b, 536, 590);
    let today = found.today.pages.to_string();
    let week_pages = week(&found).pages.to_string();
    for (x, number, what) in [(276, &today, "today"), (556, &week_pages, "this week")] {
        b.text(number, (x, 636, 240, 76), 60, true, true);
        b.text(what, (x, 712, 240, 52), 40, false, true);
    }
    let most = found.week.iter().map(|d| d.1.pages).max().unwrap_or(0);
    for (i, (date, day)) in found.week.iter().enumerate().take(7) {
        let x = 326 + 60 * i as i32;
        let tall = (80 * day.pages / most.max(1)) as i32;
        let grey = if i == 6 { BLACK } else { DARK };
        b.rounded((x + 12, 884 - tall, 36, tall), 6, grey, Flat::Bottom);
        let letter = &WEEKDAYS[weekday(*date)][..1];
        b.text(letter, (x, 896, 60, 44), 32, false, true);
    }
    b.fill(326, 884, 420, 3, BLACK);
    let mut once = Retained::default();
    nodes::render(&mut once, canvas, context.fonts, b.screen, b.nodes);
    true
}

/// A box at the foot of a picture: the book, and what was read.
fn card(canvas: &mut Canvas, context: &mut Context, book: Option<&Path>) {
    let Some(found) = figures(context) else {
        return;
    };
    let title = book.map(|b| context.covers.details_of(b, (1, 1)).0.title);
    let mut b: Build<()> = Build::new(screen_size(context), 0);
    boxed(&mut b, (60, 1203, 952, 185));
    let line = format!(
        "{} today · {} this week",
        counted(found.today.pages, "page"),
        week(&found).pages
    );
    if let Some(title) = &title {
        b.text(title, (100, 1231, 872, 68), 48, true, true);
        b.text(&line, (100, 1307, 872, 54), 40, false, true);
    } else {
        b.text(&line, (100, 1267, 872, 60), 40, false, true);
    }
    let mut once = Retained::default();
    nodes::render(&mut once, canvas, context.fonts, b.screen, b.nodes);
}
