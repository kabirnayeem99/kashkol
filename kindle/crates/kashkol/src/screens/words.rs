//! Words on the page: selecting, looking up and highlighting. The reading
//! screen calls these; `None` leaves a touch to it.

mod card;
#[cfg(test)]
mod made_up;
pub mod marks;
pub mod overlay;
pub mod select;

use std::time::{SystemTime, UNIX_EPOCH};

use kashkol_engine::{Document, Look, Selection};
use reading_data::AnnotationId;

use self::marks::{Marks, Stamp};
use self::overlay::Choice;
use self::select::{Selecting, Sizes};
use crate::canvas::{Canvas, Rect};
use crate::screens::{Book, Context, Outcome, Refresh, book_search};

/// What selecting and marking need of an open book.
pub trait Pages {
    /// The whole words from the one at `from` to the one at `to`.
    fn select(&self, page: u32, from: (i32, i32), to: (i32, i32)) -> Option<Selection>;
    /// One box for each line of the range that is on `page`.
    fn boxes(&self, page: u32, start: &str, end: &str) -> Vec<Rect>;
    fn page_of_place(&self, place: &str) -> Option<u32>;
}

impl Pages for Document {
    fn select(&self, page: u32, from: (i32, i32), to: (i32, i32)) -> Option<Selection> {
        Document::select(self, page, from, to, true)
    }

    fn boxes(&self, page: u32, start: &str, end: &str) -> Vec<Rect> {
        Document::boxes(self, page, start, end)
            .into_iter()
            .map(|b| Rect::new(b.x, b.y, b.width, b.height))
            .collect()
    }

    fn page_of_place(&self, place: &str) -> Option<u32> {
        Document::page_of_place(self, place)
    }
}

#[derive(Default)]
pub struct Words {
    /// What `draw_over` changed, to be refreshed after an `Outcome::Update`.
    damage: Vec<Rect>,
    marks: Marks,
    /// The layout `marks` knows the pages of
    laid: Option<(u32, Look)>,
    selecting: Option<Selecting>,
    /// The finger that selects is still down
    dragging: bool,
    /// It has chosen other words than those first held
    moved: bool,
    /// The highlight that is to be deleted if the reader says so
    asking: Option<AnnotationId>,
    /// The words last copied
    copied: String,
    /// Their meaning was asked for: the card's close ends the selection too
    looked: bool,
}

fn sizes(context: &Context) -> Sizes {
    let s = |v| context.layout.scale(v).max(1);
    Sizes {
        touch: s(110),
        dot: s(16),
        stem: s(5),
    }
}

/// Now, as the reader's clock has it.
fn now(settings: &reading_data::AppSettings) -> String {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    reading_data::format_datetime(unix, settings.offset_minutes(unix))
}

impl Words {
    /// The words last copied, empty if none were.
    pub fn copied(&self) -> &str {
        &self.copied
    }

    /// Takes a text as copied, as the Copy of a selection does.
    pub fn copy(&mut self, text: String) {
        self.copied = text;
    }

    /// Whether the selection is exactly a highlight, and which.
    fn highlighted(&self) -> Option<&marks::Mark> {
        let selection = &self.selecting.as_ref()?.selection;
        self.marks
            .list()
            .iter()
            .find(|m| m.start == selection.start && m.end == selection.end)
    }

    /// Where the bar with the choices goes: at the top of the page, or at its
    /// foot if it would cover what is selected.
    fn bar(&self, page: Rect, context: &Context) -> Rect {
        let boxes = self.selecting.as_ref().map_or(&[][..], Selecting::boxes);
        overlay::bar(&context.layout, page, boxes)
    }

    /// Adds everything the selection covers to what is to be refreshed.
    fn spoil(&mut self, page: Rect, context: &Context) {
        let Some(selecting) = &self.selecting else {
            return;
        };
        self.damage.extend(selecting.areas());
        self.damage.push(self.bar(page, context));
    }

    fn unselect(&mut self, page: Rect, context: &Context) {
        self.spoil(page, context);
        self.selecting = None;
        self.dragging = false;
    }

    /// A finger held still on the page, still down.
    pub fn hold(
        &mut self,
        book: &mut dyn Book,
        x: i32,
        y: i32,
        context: &mut Context,
    ) -> Option<Outcome> {
        if self.asking.is_some() {
            return Some(Outcome::Nothing);
        }
        let area = book.page_area();
        if self.selecting.as_mut().is_some_and(|s| s.grab(x, y)) {
            self.dragging = true;
            self.moved = true;
            self.damage.push(self.bar(area, context));
            return Some(Outcome::Update(Refresh::Fast));
        }
        if !area.contains(x, y) {
            return None;
        }
        let page = book.page();
        let selecting = Selecting::hold(book.document()?, page, x, y, sizes(context))?;
        self.spoil(area, context);
        self.selecting = Some(selecting);
        self.dragging = true;
        self.moved = false;
        self.spoil(area, context);
        Some(Outcome::Update(Refresh::Fast))
    }

    /// It moves, after a hold.
    pub fn drag(
        &mut self,
        book: &mut dyn Book,
        x: i32,
        y: i32,
        context: &mut Context,
    ) -> Option<Outcome> {
        if !self.dragging {
            return None;
        }
        let area = book.page_area();
        let document = book.document()?;
        // Before the words change, as the bar may move with them
        let bar = self.bar(area, context);
        let changed = self.selecting.as_mut()?.drag(document, x, y);
        if changed.is_empty() {
            return Some(Outcome::Nothing);
        }
        if !std::mem::replace(&mut self.moved, true) {
            self.damage.push(bar);
        }
        self.damage.extend(changed);
        Some(Outcome::Update(Refresh::Fast))
    }

    /// It is lifted, after a hold.
    pub fn lift(
        &mut self,
        book: &mut dyn Book,
        _x: i32,
        _y: i32,
        context: &mut Context,
    ) -> Option<Outcome> {
        if !std::mem::take(&mut self.dragging) {
            return None;
        }
        if self.moved {
            self.damage.push(self.bar(book.page_area(), context));
            return Some(Outcome::Update(Refresh::Partial));
        }
        // One word held: its meaning, at once. The bar is under the card.
        let text = &self.selecting.as_ref()?.selection.text;
        if text.trim().contains(char::is_whitespace) {
            return Some(Outcome::Nothing);
        }
        Some(self.look_up(book.language(), context))
    }

    pub fn tap(
        &mut self,
        book: &mut dyn Book,
        x: i32,
        y: i32,
        context: &mut Context,
    ) -> Option<Outcome> {
        let area = book.page_area();
        if let Some(id) = self.asking.take() {
            self.damage
                .push(overlay::question_area(&context.layout, area));
            // Whatever the answer, the page is clean after it.
            self.spoil(area, context);
            if overlay::delete_button(&context.layout, area).contains(x, y) {
                if let Some(sidecar) = book.sidecar() {
                    marks::delete(sidecar, &id);
                    // A save that fails is tried again when the book closes.
                    let _ = sidecar.save();
                }
                // The lines under the highlight are all over the page
                self.damage.push(area);
            }
            self.selecting = None;
            return Some(Outcome::Update(Refresh::Partial));
        }
        if self.selecting.is_some() {
            let bar = self.bar(area, context);
            if overlay::touch(&context.layout, bar).contains(x, y) {
                return Some(self.choose(overlay::choice(bar, x), book, context));
            }
            let selecting = self.selecting.as_ref()?;
            if selecting.boxes().iter().any(|b| b.contains(x, y)) {
                return Some(self.look_up(book.language(), context));
            }
            self.unselect(area, context);
            return Some(Outcome::Update(Refresh::Partial));
        }
        if !area.contains(x, y) {
            return None;
        }
        // A highlight tapped is selected, to look up or to remove.
        let page = book.page();
        let document = book.document()?;
        let at = self.marks.at(document, page, x, y)?;
        let mark = &self.marks.list()[at];
        let selection = Selection {
            start: mark.start.clone(),
            end: mark.end.clone(),
            text: mark.text.clone(),
        };
        self.selecting = Selecting::of(document, page, selection, sizes(context));
        self.spoil(area, context);
        Some(Outcome::Update(Refresh::Partial))
    }

    /// Opens the card of the selected words.
    fn look_up(&mut self, language: &str, context: &mut Context) -> Outcome {
        let Some(selecting) = &self.selecting else {
            return Outcome::Nothing;
        };
        let outcome = card::open(&selecting.selection.text, language, context);
        self.looked |= matches!(outcome, Outcome::Push(_));
        outcome
    }

    /// The card is gone, if there was one: the selection goes with it, and
    /// the page has to be drawn again.
    pub fn end_lookup(&mut self) -> bool {
        let looked = std::mem::take(&mut self.looked);
        if looked {
            self.page_changed();
        }
        looked
    }

    fn choose(&mut self, choice: Choice, book: &mut dyn Book, context: &mut Context) -> Outcome {
        let area = book.page_area();
        match choice {
            Choice::Highlight => {
                if let Some(mark) = self.highlighted() {
                    // Asked first; the question takes the place of the bar.
                    self.asking = Some(mark.id.clone());
                    self.damage.push(self.bar(area, context));
                    self.damage
                        .push(overlay::question_area(&context.layout, area));
                    return Outcome::Update(Refresh::Partial);
                }
                let chapter = book.chapter_title().to_owned();
                // No page number while only a part of the book is laid out.
                let page = book.preparing().is_none().then(|| book.page());
                let settings = &context.shared.settings;
                let now = now(settings);
                if let (Some(selecting), Some(sidecar)) = (&self.selecting, book.sidecar()) {
                    let stamp = Stamp {
                        style: settings.highlight_style,
                        color: &settings.highlight_color,
                        now: &now,
                    };
                    let chapter = Some(chapter.as_str()).filter(|c| !c.is_empty());
                    marks::highlight(sidecar, &selecting.selection, chapter, page, stamp);
                    let _ = sidecar.save();
                }
                self.unselect(area, context);
                Outcome::Update(Refresh::Partial)
            }
            Choice::Dictionary => self.look_up(book.language(), context),
            Choice::Search => {
                let text = self.selecting.as_ref().map(|s| s.selection.text.clone());
                self.unselect(area, context);
                let text = text.unwrap_or_default();
                book_search::open_with(&text, book, context)
                    .map_or(Outcome::Update(Refresh::Partial), Outcome::Push)
            }
            Choice::Copy => {
                if let Some(selecting) = &self.selecting {
                    self.copied.clone_from(&selecting.selection.text);
                }
                self.unselect(area, context);
                Outcome::Update(Refresh::Partial)
            }
        }
    }

    /// Draws highlights and the selection over the page just drawn.
    pub fn draw_over(&mut self, book: &mut dyn Book, canvas: &mut Canvas, context: &mut Context) {
        let area = book.page_area();
        let page = book.page();
        let laid = (book.pages(), book.look().clone());
        if self.laid.as_ref() != Some(&laid) {
            self.laid = Some(laid);
            self.marks.relaid();
        }
        // Read each time: another screen may have changed them.
        match book.sidecar() {
            Some(sidecar) => self.marks.refresh(sidecar),
            None => self.marks = Marks::default(),
        }
        let thick = context.layout.scale(4).max(1);
        if let Some(document) = book.document() {
            self.marks.draw(canvas, document, page, thick);
        }
        let Some(selecting) = &self.selecting else {
            return;
        };
        selecting.draw(canvas);
        if self.asking.is_some() {
            let note = self.highlighted().is_some_and(|m| m.note.is_some());
            overlay::question(canvas, context, area, note);
        } else if !(self.dragging && self.moved) {
            let bar = self.bar(area, context);
            overlay::draw_bar(canvas, context, bar, self.highlighted().is_some());
        }
    }

    /// Whether a selection, with its bar or question, lies over the page.
    pub fn is_over(&self) -> bool {
        self.selecting.is_some()
    }

    pub fn take_damage(&mut self) -> Vec<Rect> {
        std::mem::take(&mut self.damage)
    }

    /// Nothing is selected.
    pub fn idle(&self) -> bool {
        self.selecting.is_none()
    }

    /// Another layout of the book, or other pages of it.
    pub fn forget_layout(&mut self) {
        self.laid = None;
        self.page_changed();
    }

    /// Another page, or another layout: the selection is gone.
    pub fn page_changed(&mut self) {
        self.selecting = None;
        self.dragging = false;
        self.asking = None;
        self.damage.clear();
    }
}
