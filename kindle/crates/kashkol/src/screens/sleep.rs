//! What the screen shows while the Kindle sleeps: drawn once, shown, and
//! everything used for it freed again.

use std::path::Path;

use reading_data::SleepScreen;
use ui::canvas::{BLACK, DARK, WHITE as PAPER};
use ui::draw::Retained;
use ui::size::{line, text};
use ui::widgets::{ScreenSize, corner};

use crate::canvas::{Canvas, WHITE};
use crate::decorations;
use crate::screens::Context;
use crate::screens::logo::{self, ornament_line};
use crate::screens::nodes::{self, Build, Flat};
use crate::screens::settings::now;
use crate::screens::statistics::WEEKDAYS;
use crate::sleep_pictures::{parts, paste};
use crate::sleep_plan::{self, Figures, Plan};
use crate::sleep_screen::{counted, figures, open_book};

/// A box of figures: left, top, width and height.
type Place = (i32, i32, i32, i32);
/// The box over a page with the book, the day and the week.
const PANEL: Place = (108, 360, 856, 624);
const PANEL_TITLE: Place = (156, 408, 760, 84);
const PANEL_AUTHORS: Place = (156, 498, 760, 56);
/// The middle of the star under them, and its height on the page.
const PANEL_STAR: (i32, i32) = (536, 590);
/// Where today's and the week's figures stand, the number and what it counts.
const TODAY_X: i32 = 276;
const WEEK_X: i32 = 556;
const NUMBER_TOP: i32 = 636;
const WHAT_TOP: i32 = 712;
const NUMBER_SIZE: (i32, i32) = (240, 76);
const WHAT_HIGH: i32 = 52;
/// The week's bars: the first day's left edge, the days' width, each bar in it
/// and the base line they stand on.
const DAYS_LEFT: i32 = 326;
const DAY_WIDE: i32 = 60;
const BAR_IN: i32 = 12;
const BAR_WIDE: i32 = 36;
const BAR_HIGHEST: u64 = 80;
const BAR_ROUND: i32 = 6;
const BASE: i32 = 884;
const BASE_THICK: i32 = 3;
const BASE_WIDE: i32 = 420;
const LETTER_TOP: i32 = 896;
const LETTER_HIGH: i32 = 44;
/// The last of the week's days.
const TODAY: usize = 6;
/// The box at the foot of a picture, and the words in it: with a title over
/// the figures, or the figures alone in the middle.
const CARD: Place = (60, 1203, 952, 185);
const CARD_TITLE: Place = (100, 1231, 872, 68);
const CARD_UNDER: Place = (100, 1307, 872, 54);
const CARD_ALONE: Place = (100, 1267, 872, 60);

/// Draws the sleep picture over the whole canvas. False if the Kindle's own
/// is to stay.
pub fn picture(canvas: &mut Canvas, context: &mut Context) -> bool {
    let plan = Plan::next(&mut context.shared.settings);
    let cache = context.shared.sources.cache.clone();
    let current = context.book.as_ref().map(|b| b.path().to_owned());
    let book = open_book(current.as_deref(), cache.as_deref());
    let shown = match plan.settings.sleep_screen {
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
        pattern(canvas, context, plan.pattern(), cache.as_deref());
    }
    if plan.takes_card() {
        card(canvas, context, book.as_deref());
    }
    context.shared.save_settings();
    true
}

fn pattern(canvas: &mut Canvas, context: &Context, index: usize, cache: Option<&Path>) {
    let size = (canvas.width as usize, canvas.height as usize);
    let dpi = context.metrics.screen.dpi as u32;
    canvas.pixels = sleep_plan::pattern_pixels(cache, index, size, dpi, WHITE);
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
    if let Some(book) = context.book.as_ref() {
        let area = book.page_area();
        let length = width * (area.h.clamp(0, canvas.height) as usize);
        let mut pixels = vec![book.style().paper; width * height];
        let drawn = book
            .document()
            .is_some_and(|d| d.draw_into(book.page(), &mut pixels[..length]).is_ok());
        if drawn {
            sleep_plan::keep_page(cache, &pixels);
            canvas.pixels = pixels;
            return true;
        }
    }
    let Some(pixels) = sleep_plan::kept_page(cache, width * height) else {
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
    let (width, height) = (canvas.width as usize, canvas.height as usize);
    let Some((art, alphas)) = sleep_plan::sticker((width, height)) else {
        return false;
    };
    let (w, h) = (art.width, art.height);
    beneath(canvas, context);
    canvas.pixels.resize(width * height, WHITE);
    let night = context.shared.settings.night_mode;
    let at = ((width - w) / 2, (height - h) / 2);
    paste(
        &mut canvas.pixels,
        width,
        (&art.pixels, &alphas),
        w,
        at,
        night,
    );
    true
}

/// A white box with a black edge and round corners.
fn boxed(b: &mut Build<()>, (x, y, w, h): (i32, i32, i32, i32)) {
    let radius = corner::BOX;
    let edge = line::RULE;
    b.rounded((x, y, w, h), radius, BLACK, Flat::Nothing);
    b.rounded(
        (x + edge, y + edge, w - 2 * edge, h - 2 * edge),
        radius - edge,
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
    let Some(found) = figures(context.shared.workers.as_ref(), now()) else {
        return false;
    };
    let info = context.covers.details_of(&book, (1, 1)).0;
    let cache = context.shared.sources.cache.clone();
    if !last_page(canvas, context, cache.as_deref()) {
        canvas.clear();
    }
    let mut b: Build<()> = Build::new(screen_size(context), 0);
    boxed(&mut b, PANEL);
    b.text(&info.title, PANEL_TITLE, text::BIG, true, true);
    b.text(&info.authors, PANEL_AUTHORS, text::BODY, false, true);
    ornament_line(&mut b, PANEL_STAR.0, PANEL_STAR.1);
    let figures = Figures::of(&found);
    let today = figures.today.to_string();
    let week_pages = figures.week.to_string();
    let (wide, high) = NUMBER_SIZE;
    for (x, number, what) in [
        (TODAY_X, &today, "today"),
        (WEEK_X, &week_pages, "this week"),
    ] {
        let at = (x, NUMBER_TOP, wide, high);
        b.text(number, at, text::BIG, true, true);
        let at = (x, WHAT_TOP, wide, WHAT_HIGH);
        b.text(what, at, text::BODY, false, true);
    }
    for (i, day) in figures.days.iter().enumerate() {
        let x = DAYS_LEFT + DAY_WIDE * i as i32;
        let tall = (BAR_HIGHEST * day.pages / figures.most) as i32;
        let grey = if i == TODAY { BLACK } else { DARK };
        let bar = (x + BAR_IN, BASE - tall, BAR_WIDE, tall);
        b.rounded(bar, BAR_ROUND, grey, Flat::Bottom);
        let letter = &WEEKDAYS[day.weekday][..1];
        let at = (x, LETTER_TOP, DAY_WIDE, LETTER_HIGH);
        b.text(letter, at, text::NOTE, false, true);
    }
    b.fill(DAYS_LEFT, BASE, BASE_WIDE, BASE_THICK, BLACK);
    let mut once = Retained::default();
    nodes::render(&mut once, canvas, context.fonts, b.screen, b.nodes);
    true
}

/// A box at the foot of a picture: the book, and what was read.
fn card(canvas: &mut Canvas, context: &mut Context, book: Option<&Path>) {
    let Some(found) = figures(context.shared.workers.as_ref(), now()) else {
        return;
    };
    let title = book.map(|b| context.covers.details_of(b, (1, 1)).0.title);
    let figures = Figures::of(&found);
    let mut b: Build<()> = Build::new(screen_size(context), 0);
    boxed(&mut b, CARD);
    let line = format!(
        "{} today · {} this week",
        counted(figures.today, "page"),
        figures.week
    );
    if let Some(title) = &title {
        b.text(title, CARD_TITLE, text::TITLE, true, true);
        b.text(&line, CARD_UNDER, text::BODY, false, true);
    } else {
        b.text(&line, CARD_ALONE, text::BODY, false, true);
    }
    let mut once = Retained::default();
    nodes::render(&mut once, canvas, context.fonts, b.screen, b.nodes);
}
