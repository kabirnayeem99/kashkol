//! The chooser of sleep pictures: folders and pictures of the storage, a
//! picture held to sleep on it, tapped to see it as it will look. Previews are
//! made one after the other on a thread of their own, for what is in view.

use std::any::Any;
use std::path::PathBuf;

use ui::canvas::{BLACK, PALE, WHITE};
use ui::draw::Retained;
use ui::icons::{self, Icon};
use ui::parts::Lead;
use ui::size::{self, height, line, space, text};
use ui::widgets::{Row, ScreenSize};

use crate::canvas::{Canvas, Rect};
use crate::device::refresh::Refresh;
use crate::layout::ScreenMetrics;
use crate::picture::Failure;
use crate::picture_chooser::{self, Decoded, Listing, Maker, Previewed, sleep_on};
use crate::screens::nodes::{self, Build};
use crate::screens::{Context, Screen, ScreenRequest, Shared};
use crate::sleep_pictures::{self, Previews};

/// Where the list starts and ends; the foot is under it.
const HEAD: i32 = height::TITLE_BAR;
const FOOT: i32 = 1340;
const PICTURE_ROW: i32 = 340;
const ACROSS: usize = 4;
/// A preview's size, and from one preview to the next.
const PREVIEW: (i32, i32) = (206, 275);
const STEP: i32 = 248;
/// A preview under the top of its row.
const PREVIEW_DOWN: i32 = 8;
/// The edge of the chosen picture is the mark of it.
const CHOSEN_EDGE: i32 = 12;
/// A preview's name: from the preview's foot, and how high.
const NAME_GAP: i32 = 12;
const NAME_HIGH: i32 = 44;
/// The words of a preview that cannot be made, from its top.
const FAILED_DOWN: i32 = 110;
/// The count of pictures in view, at the right of the title: where, how wide,
/// and the room the title leaves it.
const COUNT: (i32, i32, i32) = (730, 34, 300);
const SHORT_TITLE: i32 = 600;
/// A list longer than this many rows has its count beside the title.
const COUNTED: usize = 3;
const EMPTY_TOP: i32 = 420;
/// The line over the foot and the words under it.
const FOOT_LINE: i32 = FOOT + 8;
const FOOT_WORDS: i32 = FOOT + 34;
/// The words about one picture, at the middle of the screen.
const FULL_WORDS: i32 = 660;
const WORDS_HIGH: i32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Back,
    /// A row of the places, or a folder of the listing.
    Folder(usize),
    Picture(usize),
}

struct Chooser {
    listing: Listing,
    /// The first row in view.
    top: usize,
    chosen: Option<PathBuf>,
    /// What a hold did, said at the foot.
    said: Option<&'static str>,
    maker: Maker,
    /// Where the previews that just came are, to show no more than them.
    fresh: Vec<Rect>,
    screen: Retained,
    taps: Vec<(ui::canvas::Rect, Item)>,
}

/// Opens where the present picture is, else at the list of places.
pub(super) fn open(context: &mut Context) -> Box<dyn Screen> {
    let (listing, chosen) = Listing::present(context.shared);
    Box::new(Chooser {
        listing,
        top: 0,
        chosen,
        said: None,
        maker: Maker::default(),
        fresh: Vec::new(),
        screen: Retained::default(),
        taps: Vec::new(),
    })
}

impl Chooser {
    fn enter(&mut self, listing: Listing) {
        self.listing = listing;
        self.top = 0;
        self.maker.forget();
        self.fresh.clear();
    }

    /// A touch comes before any preview.
    fn stop(&mut self) {
        self.maker.stop();
        self.fresh.clear();
    }

    fn leave(&mut self, shared: &Shared) -> ScreenRequest {
        let Some(listing) = self.listing.above(shared) else {
            return ScreenRequest::Back;
        };
        self.enter(listing);
        ScreenRequest::Update(Refresh::Partial)
    }

    fn rows(&self) -> usize {
        self.listing.folders() + self.listing.pictures.len().div_ceil(ACROSS)
    }

    /// The rows in view from `top`, each with its place down the screen.
    fn in_view(&self, top: usize) -> Vec<(usize, i32)> {
        let mut y = HEAD;
        (top..self.rows())
            .map_while(|row| {
                let high = if row < self.listing.folders() {
                    height::ROW
                } else {
                    PICTURE_ROW
                };
                let at = (row, y);
                y += high;
                (y <= FOOT).then_some(at)
            })
            .collect()
    }

    /// The pictures in view, with their corners.
    fn shown(&self) -> Vec<(usize, i32, i32)> {
        self.pictures_from(self.top)
    }

    fn pictures_from(&self, top: usize) -> Vec<(usize, i32, i32)> {
        let folders = self.listing.folders();
        self.in_view(top)
            .into_iter()
            .filter(|&(row, _)| row >= folders)
            .flat_map(|(row, y)| {
                let first = (row - folders) * ACROSS;
                let last = (first + ACROSS).min(self.listing.pictures.len());
                (first..last).map(move |i| {
                    let x = size::MARGIN + STEP * (i - first) as i32;
                    (i, x, y + PREVIEW_DOWN)
                })
            })
            .collect()
    }

    fn build(&self, metrics: ScreenMetrics) -> Build<Item> {
        let shape = metrics.screen;
        let screen = ScreenSize::new(shape.width, shape.height, shape.dpi);
        let mut b: Build<Item> = Build::page(screen);
        b.title_bar(&self.listing.title(), Lead::Back(Item::Back));
        // Room for the count of a long folder.
        if self.rows() > COUNTED
            && let Some(title) = b.nodes.last_mut()
        {
            title.area.w = title.area.w.min(screen.s(SHORT_TITLE));
        }
        let folders = self.listing.folders();
        for (row, y) in self.in_view(self.top) {
            if row >= folders {
                continue;
            }
            let name = self.listing.folder_name(row);
            let mut line = Row::new(&name);
            line.icon = Some(Icon(&icons::FOLDER));
            line.chevron = true;
            b.list_row(line, y, Some(Item::Folder(row)));
        }
        for (i, x, y) in self.shown() {
            let path = &self.listing.pictures[i];
            let chosen = self.chosen.as_ref() == Some(path);
            // The mark is a thick edge round the chosen one.
            let edge = if chosen { CHOSEN_EDGE } else { line::RULE };
            let ink = if chosen { BLACK } else { PALE };
            b.fill(
                x - edge,
                y - edge,
                PREVIEW.0 + 2 * edge,
                PREVIEW.1 + 2 * edge,
                ink,
            );
            b.fill(x, y, PREVIEW.0, PREVIEW.1, WHITE);
            let note = match self.maker.get(path) {
                Some(Err(Failure::TooLarge)) => Some("Too large"),
                Some(Err(_)) => Some("Damaged"),
                _ => None,
            };
            if let Some(note) = note {
                let area = (x, y + FAILED_DOWN, PREVIEW.0, WORDS_HIGH);
                b.text(note, area, text::NOTE, false, true);
            }
            let name = sleep_pictures::shown_name(path);
            let under = y + PREVIEW.1 + NAME_GAP;
            let area = (x - space::XS, under, PREVIEW.0 + space::S, NAME_HIGH);
            b.text(&name, area, text::SMALL, false, true);
            let (w, h) = (STEP - space::XS, PICTURE_ROW - CHOSEN_EDGE);
            let area = b.area(x - CHOSEN_EDGE, y - PREVIEW_DOWN, w, h);
            b.taps.push((area, Item::Picture(i)));
        }
        if self.rows() == 0 {
            let words = if self.listing.gone {
                "This folder cannot be read."
            } else {
                "No pictures or folders here."
            };
            b.empty(Some(Icon(&icons::FOLDER)), words, "", EMPTY_TOP);
        }
        // More above or below.
        let last = self.in_view(self.top).last().map_or(0, |r| r.0 + 1);
        let shown = self.shown();
        if let (Some(first), Some(end)) = (shown.first(), shown.last())
            && (self.top > 0 || last < self.rows())
        {
            let words = format!(
                "{}–{} of {}",
                first.0 + 1,
                end.0 + 1,
                self.listing.pictures.len()
            );
            let area = (COUNT.0, COUNT.1, COUNT.2, NAME_HIGH);
            b.text(&words, area, text::SMALL, false, true);
        }
        b.fill(0, FOOT_LINE, size::PAGE, line::RULE, PALE);
        let words = self
            .said
            .unwrap_or("Hold a picture to use it as the sleep screen");
        let area = (size::MARGIN, FOOT_WORDS, size::INSIDE, WORDS_HIGH);
        b.text(words, area, text::NOTE, false, true);
        b
    }

    fn render(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let previews = previews(context);
        // What was made before is read at once, so that a folder seen before
        // is there with its names.
        let shown = self.shown();
        let paths = shown.iter().map(|s| &self.listing.pictures[s.0]);
        self.maker.take_kept(paths, &previews);
        let built = self.build(context.metrics);
        self.taps = built.taps;
        let screen = built.screen;
        // The previews are drawn over the nodes: all is painted again.
        self.screen.forget();
        nodes::render(&mut self.screen, canvas, context.fonts, screen, built.nodes);
        let size = (screen.s(PREVIEW.0) as usize, screen.s(PREVIEW.1) as usize);
        for (i, x, y) in self.shown() {
            if let Some(Ok(pixels)) = self.maker.get(&self.listing.pictures[i])
                && pixels.len() == size.0 * size.1
            {
                canvas.image(screen.s(x), screen.s(y), size.0 as u32, pixels);
            }
        }
        self.ask(context, previews);
        vec![context.whole()]
    }

    /// Has the missing previews of the rows in view made, a row at a time,
    /// and after them, with nothing else to do, those of the next screenful.
    fn ask(&mut self, context: &Context, previews: Previews) {
        let shown = self.shown();
        let past = self.in_view(self.top).last().map_or(0, |r| r.0 + 1);
        let next = self.pictures_from(past);
        let wanted: Vec<&PathBuf> = shown
            .iter()
            .chain(&next)
            .map(|s| &self.listing.pictures[s.0])
            .collect();
        self.maker
            .ask(&wanted, ACROSS, previews, &context.shared.post);
    }

    fn item(&self, x: i32, y: i32) -> Option<Item> {
        let found = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        found.map(|t| t.1)
    }
}

fn previews(context: &Context) -> Previews {
    let side = |v| context.metrics.scale(v).max(1) as usize;
    let size = (side(PREVIEW.0), side(PREVIEW.1));
    Previews::new(context.shared.sources.cache.as_deref(), size)
}

impl Screen for Chooser {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        // Chosen on the full screen.
        if let Some(chosen) = picture_chooser::newly_chosen(self.chosen.as_deref(), context.shared)
        {
            self.chosen = Some(chosen);
            self.said = Some(picture_chooser::SET);
        }
        self.fresh.clear();
        self.render(canvas, context);
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let fresh = std::mem::take(&mut self.fresh);
        let all = self.render(canvas, context);
        // All was painted as before but for the previews that came.
        if fresh.is_empty() { all } else { fresh }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        self.stop();
        match self.item(x, y) {
            Some(Item::Back) => self.leave(context.shared),
            Some(Item::Folder(i)) => {
                let Some(listing) = self.listing.open(i) else {
                    return ScreenRequest::Nothing;
                };
                self.said = None;
                self.enter(listing);
                ScreenRequest::Update(Refresh::Partial)
            }
            Some(Item::Picture(i)) => match self.listing.pictures.get(i) {
                Some(path) if path.is_file() => {
                    ScreenRequest::Push(Box::new(Full::new(path.clone())))
                }
                // Taken away while the chooser was open.
                Some(_) => {
                    if let Some(listing) = self.listing.again() {
                        let top = self.top;
                        self.enter(listing);
                        self.top = top.min(self.rows().saturating_sub(1));
                    }
                    self.said = Some("This picture is no longer there.");
                    ScreenRequest::Update(Refresh::Partial)
                }
                None => ScreenRequest::Nothing,
            },
            None => ScreenRequest::Nothing,
        }
    }

    fn hold(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        self.stop();
        let Some(Item::Picture(i)) = self.item(x, y) else {
            return ScreenRequest::Nothing;
        };
        let Some(path) = self.listing.pictures.get(i).cloned() else {
            return ScreenRequest::Nothing;
        };
        // One that is known to show nothing is not chosen.
        if self.maker.get(&path).is_some_and(|p| p.is_err()) {
            self.said = Some("This picture cannot be shown.");
            return ScreenRequest::Update(Refresh::Partial);
        }
        self.said = Some(sleep_on(&path, None, context));
        if context.shared.settings.sleep_picture == path.to_string_lossy() {
            self.chosen = Some(path);
        }
        ScreenRequest::Update(Refresh::Partial)
    }

    fn swipe(&mut self, dy: i32, _: &mut Context) -> ScreenRequest {
        self.stop();
        // By the rows in view, whole ones.
        let top = if dy < 0 {
            match self.in_view(self.top).last() {
                Some(&(last, _)) if last + 1 < self.rows() => last + 1,
                _ => self.top,
            }
        } else {
            let mut top = self.top;
            while top > 0 && self.in_view(top - 1).iter().any(|r| r.0 + 1 >= self.top) {
                top -= 1;
            }
            top
        };
        if top == self.top {
            return ScreenRequest::Nothing;
        }
        self.top = top;
        self.said = None;
        ScreenRequest::Update(Refresh::Partial)
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        let came = event.downcast_ref::<Previewed>();
        let Some((made, done)) = came.and_then(|came| self.maker.receive(came)) else {
            return ScreenRequest::Nothing;
        };
        let at = |v| context.metrics.scale(v);
        self.fresh = self
            .shown()
            .into_iter()
            .filter(|s| made.contains(&&self.listing.pictures[s.0]))
            .map(|(_, x, y)| Rect::new(at(x), at(y), at(PREVIEW.0), at(PREVIEW.1)))
            .collect();
        if self.fresh.is_empty() {
            // The next screenful, which shows nothing yet.
            if done {
                self.ask(context, previews(context));
            }
            return ScreenRequest::Nothing;
        }
        ScreenRequest::Update(Refresh::Partial)
    }

    fn free_memory(&mut self) {
        self.stop();
        self.screen.forget();
        self.maker.forget();
    }
}

/// One picture as the sleep screen will show it.
struct Full {
    path: PathBuf,
    pixels: Option<Result<Vec<u8>, Failure>>,
    asked: bool,
}

impl Full {
    fn new(path: PathBuf) -> Full {
        Full {
            path,
            pixels: None,
            asked: false,
        }
    }
}

impl Screen for Full {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let size = (canvas.width as usize, canvas.height as usize);
        match &self.pixels {
            Some(Ok(pixels)) if pixels.len() % (size.0 * size.1) == 0 => {
                canvas.pixels = sleep_pictures::on_ground(pixels.clone(), size.0, size.1);
                return;
            }
            _ => {}
        }
        let words = match self.pixels {
            Some(Err(Failure::TooLarge)) => "This picture is too large.",
            Some(_) => "This picture cannot be shown.",
            None => "Opening…",
        };
        let shape = context.metrics.screen;
        let mut b: Build<()> = Build::new(ScreenSize::new(shape.width, shape.height, shape.dpi), 0);
        let area = (size::MARGIN, FULL_WORDS, size::INSIDE, WORDS_HIGH);
        b.text(words, area, text::BODY, false, true);
        canvas.clear();
        let screen = b.screen;
        nodes::render(
            &mut Retained::default(),
            canvas,
            context.fonts,
            screen,
            b.nodes,
        );
        if !std::mem::replace(&mut self.asked, true) {
            picture_chooser::decode(&self.path, size, context);
        }
    }

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> ScreenRequest {
        ScreenRequest::Back
    }

    fn hold(&mut self, _: i32, _: i32, context: &mut Context) -> ScreenRequest {
        if let Some(Ok(pixels)) = &self.pixels {
            sleep_on(&self.path, Some(pixels.clone()), context);
        }
        ScreenRequest::Back
    }

    fn event(&mut self, event: &dyn Any, _: &mut Context) -> ScreenRequest {
        match event.downcast_ref::<Decoded>() {
            Some(Decoded(path, made)) if *path == self.path => {
                self.pixels = Some(made.clone());
                ScreenRequest::Redraw(Refresh::Full)
            }
            _ => ScreenRequest::Nothing,
        }
    }
}
