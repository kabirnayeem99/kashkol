//! What the screen shows while the Kindle sleeps: drawn once, shown, and
//! everything used for it freed again.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use kashkol_services::stats::Totals;
use reading_data::SleepScreen;
use ui::canvas::{BLACK, DARK, WHITE as PAPER};
use ui::draw::Retained;
use ui::widgets::{Kind, Look, Node};

use crate::canvas::{Canvas, WHITE};
use crate::decorations;
use crate::picture;
use crate::screens::Context;
use crate::screens::nodes::{self, Build, Flat};
use crate::screens::settings::now;
use crate::statistics::{Overview, overview};

/// A picture file larger than this is left alone.
const MAX_PICTURE: u64 = 20 * 1024 * 1024;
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
        SleepScreen::CurrentPage => last_page(canvas, context, cache.as_deref()),
        SleepScreen::Cover => cover(canvas, context, book.as_deref()),
        // Without a picture, as its page says, the statistics.
        SleepScreen::Pictures => own_picture(canvas, context, turn) || statistics(canvas, context),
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
        SleepScreen::Cover | SleepScreen::Pictures | SleepScreen::Patterns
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
    let dpi = context.layout.key.dpi as u32;
    let name = format!("sleep-pattern-{index}-{width}x{height}.grey");
    canvas.pixels = decorations::kept(cache, &name, width * height, || {
        let mut pixels = vec![WHITE; width * height];
        ornament::draw_pattern(&mut pixels, width, height, dpi, PATTERNS[index % 4]);
        pixels
    });
}

/// Draws `nodes` on a white screen.
fn draw_nodes(canvas: &mut Canvas, context: &mut Context, look: Look, list: Vec<Node>) -> bool {
    canvas.clear();
    let mut once = Retained::default();
    !nodes::render(&mut once, canvas, context.shared, look, list).is_empty()
}

fn screen_look(context: &Context) -> Look {
    let key = context.layout.key;
    Look::new(key.width, key.height, key.dpi)
}

fn drawing(canvas: &mut Canvas, context: &mut Context) -> bool {
    let look = screen_look(context);
    let side = look.width * 2 / 3;
    let area = ui::canvas::Rect::new(
        (look.width - side) / 2,
        (look.height - side) / 2,
        side,
        side,
    );
    draw_nodes(canvas, context, look, vec![Node::new(area, Kind::Art)])
}

/// The page of the open book without anything over it, else as it was when the
/// Kindle last slept on a page.
fn last_page(canvas: &mut Canvas, context: &mut Context, cache: Option<&Path>) -> bool {
    let (width, height) = (canvas.width as usize, canvas.height as usize);
    let file = cache.map(|c| c.join(PAGE));
    if let Some(book) = context.book.as_ref() {
        let area = book.page_area();
        let length = width * (area.h.clamp(0, canvas.height) as usize);
        let mut pixels = vec![book.look().paper; width * height];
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

fn cover(canvas: &mut Canvas, context: &mut Context, book: Option<&Path>) -> bool {
    let Some(book) = book else {
        return false;
    };
    let size = (canvas.width as usize, canvas.height as usize);
    let (info, pixels) = context.library.details_of(book, size);
    canvas.pixels = pixels
        .unwrap_or_else(|| decorations::cover(context.fonts, &info.title, &info.authors, size));
    true
}

/// The pictures of the folder "sleep" beside the settings, by name.
pub(super) fn pictures(settings: Option<&Path>) -> Vec<PathBuf> {
    let Some(folder) = settings.and_then(Path::parent) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(folder.join("sleep")) else {
        return Vec::new();
    };
    let mut list: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let kind = p.extension().and_then(|e| e.to_str()).unwrap_or_default();
            ["jpg", "jpeg", "png"]
                .iter()
                .any(|k| kind.eq_ignore_ascii_case(k))
        })
        // macOS leaves these beside the files it copies.
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| !n.to_string_lossy().starts_with("._"))
        })
        .collect();
    list.sort();
    list
}

pub(super) fn load(file: &Path) -> Option<picture::Grey> {
    let mut data = Vec::new();
    File::open(file)
        .ok()?
        .take(MAX_PICTURE)
        .read_to_end(&mut data)
        .ok()?;
    picture::decode(&data)
}

fn own_picture(canvas: &mut Canvas, context: &mut Context, turn: u32) -> bool {
    let settings = &context.shared.settings;
    let list = pictures(context.shared.sources.settings.as_deref());
    if list.is_empty() {
        return false;
    }
    let first = if settings.change_picture_each_time {
        turn as usize % list.len()
    } else {
        let chosen = |p: &PathBuf| p.file_name().is_some_and(|n| *n == *settings.sleep_picture);
        list.iter().position(chosen).unwrap_or(0)
    };
    // A damaged file gives way to the next one.
    let Some(source) = (0..list.len()).find_map(|i| load(&list[(first + i) % list.len()])) else {
        return false;
    };
    let (width, height) = (canvas.width as usize, canvas.height as usize);
    if !settings.show_whole_picture {
        canvas.pixels = picture::cover(&source, width, height);
        return true;
    }
    let scale = (width as f64 / source.width as f64).min(height as f64 / source.height as f64);
    let w = ((source.width as f64 * scale) as usize).clamp(1, width);
    let h = ((source.height as f64 * scale) as usize).clamp(1, height);
    canvas.clear();
    let (x, y) = ((width - w) / 2, (height - h) / 2);
    canvas.image(x as i32, y as i32, w as u32, &picture::cover(&source, w, h));
    true
}

/// The overview's figures, if they come in time and there is something in them.
fn figures(context: &Context) -> Option<Overview> {
    let services = context.shared.services.as_ref()?;
    let now = now();
    // By a clock that was never set the figures would be another day's.
    if now < 1_700_000_000 {
        return None;
    }
    let task = services.statistics.run(move |recording, _| {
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

fn statistics(canvas: &mut Canvas, context: &mut Context) -> bool {
    let Some(found) = figures(context) else {
        return false;
    };
    let mut b: Build<()> = Build::new(screen_look(context), 0);
    let big = found.today.pages.to_string();
    b.text(&big, (60, 330, 952, 260), 200, true, true);
    let what = if found.today.pages == 1 {
        "page today"
    } else {
        "pages today"
    };
    b.text(what, (60, 590, 952, 60), 44, false, true);
    let line = format!(
        "{} this week · {} in a row",
        counted(week(&found).pages, "page"),
        counted(found.streak.into(), "day")
    );
    b.text(&line, (60, 680, 952, 54), 36, false, true);
    let most = found
        .week
        .iter()
        .map(|d| d.1.pages)
        .max()
        .unwrap_or(0)
        .max(1);
    for (i, (_, day)) in found.week.iter().enumerate() {
        let tall = (220 * day.pages / most) as i32;
        let grey = if i == 6 { BLACK } else { DARK };
        let bar = (262 + 80 * i as i32, 1050 - tall, 50, tall);
        b.rounded(bar, 10, grey, Flat::Bottom);
    }
    b.fill(246, 1050, 580, 3, BLACK);
    draw_nodes(canvas, context, b.look, b.nodes)
}

/// A box at the foot of a picture: the book, and what was read.
fn card(canvas: &mut Canvas, context: &mut Context, book: Option<&Path>) {
    let Some(found) = figures(context) else {
        return;
    };
    let title = book.map(|b| context.library.details_of(b, (1, 1)).0.title);
    let mut b: Build<()> = Build::new(screen_look(context), 0);
    let (top, height) = (1448 - 260, 200);
    b.fill(60, top, 952, height, BLACK);
    b.fill(64, top + 4, 944, height - 8, PAPER);
    let line = format!(
        "{} today · {} this week",
        counted(found.today.pages, "page"),
        week(&found).pages
    );
    if let Some(title) = &title {
        b.text(title, (90, top + 30, 892, 76), 48, true, true);
        b.text(&line, (90, top + 115, 892, 54), 36, false, true);
    } else {
        b.text(&line, (90, top + 72, 892, 60), 40, false, true);
    }
    let mut once = Retained::default();
    nodes::render(&mut once, canvas, context.shared, b.look, b.nodes);
}
