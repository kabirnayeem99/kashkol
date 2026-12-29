//! Words on the page: selecting, looking up and highlighting. The reading
//! screen calls these; `None` leaves a touch to it.

mod card;
pub mod highlights;
#[cfg(test)]
mod made_up;
pub mod overlay;
pub mod select;

use kashkol_engine::{Document, PageStyle, Selection};
use reading_data::AnnotationId;

use self::highlights::DrawnHighlights;
use self::overlay::Choice;
use self::select::{Selecting, Sizes};
use crate::canvas::{Canvas, Rect};
use crate::clock::record_time as now;
use crate::highlighting::{self, Stamp};
use crate::screens::{Context, Refresh, ScreenRequest, ShownBook, book_search, note};

/// What selecting and marking need of an open book.
pub trait PageText {
    /// The whole words from the one at `from` to the one at `to`.
    fn select(&self, page: u32, from: (i32, i32), to: (i32, i32)) -> Option<Selection>;
    /// One box for each line of the range that is on `page`.
    fn boxes(&self, page: u32, start: &str, end: &str) -> Vec<Rect>;
    fn page_of_place(&self, place: &str) -> Option<u32>;
}

impl PageText for Document {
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
    /// What `draw_over` changed, to be refreshed after an `ScreenRequest::Update`.
    damage: Vec<Rect>,
    highlights: DrawnHighlights,
    /// The layout `highlights` knows the pages of
    laid: Option<(u32, PageStyle)>,
    selecting: Option<Selecting>,
    /// The finger that selects is still down
    dragging: bool,
    /// It has chosen other words than those first held
    moved: bool,
    /// It took a handle of words that were chosen before
    adjusting: bool,
    /// The highlight that is to be deleted if the reader says so
    asking: Option<AnnotationId>,
    /// The words last copied
    copied: String,
    /// Their meaning or note was asked for: the close of that ends the
    /// selection too
    looked: bool,
    /// A highlight just made, whose note is offered, and where
    offered: Option<(AnnotationId, Rect)>,
}

fn sizes(context: &Context) -> Sizes {
    let s = |v| context.metrics.scale(v).max(1);
    Sizes {
        touch: s(110),
        dot: s(16),
        stem: s(5),
    }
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
    fn highlighted(&self) -> Option<&highlights::DrawnHighlight> {
        let selection = &self.selecting.as_ref()?.selection;
        self.highlights
            .list()
            .iter()
            .find(|m| m.start == selection.start && m.end == selection.end)
    }

    /// Where the bar with the choices goes: at the top of the page, or at its
    /// foot if it would cover what is selected.
    fn bar(&self, page: Rect, context: &Context) -> Rect {
        let boxes = self.selecting.as_ref().map_or(&[][..], Selecting::boxes);
        let highlighted = self.highlighted().is_some();
        let mut bar = overlay::bar(&context.metrics, page, boxes, highlighted);
        // One word has its meaning in a card over the bottom of the screen: a
        // bar that cannot be at the top stands over the card, not under it.
        let one = self
            .selecting
            .as_ref()
            .is_some_and(|s| !s.selection.text.trim().contains(char::is_whitespace));
        let s = |v| context.metrics.scale(v);
        if one && bar.y > page.y + s(32) {
            bar.y = context.metrics.screen.height - s(word_card::HEIGHT) - s(32) - bar.h;
        }
        bar
    }

    /// Opens the note of a highlight.
    fn write_note(
        &mut self,
        id: &AnnotationId,
        book: &mut dyn ShownBook,
        context: &mut Context,
    ) -> ScreenRequest {
        let Some(highlight) = self.highlights.list().iter().find(|m| m.id == *id) else {
            return ScreenRequest::Nothing;
        };
        let about = note::About {
            id: highlight.id.clone(),
            start: &highlight.start,
            end: &highlight.end,
            words: &highlight.text,
            note: highlight.note.as_deref(),
        };
        let request = note::open_in(about, book, context.shared, &context.metrics);
        self.looked |= matches!(request, ScreenRequest::Push(_));
        request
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
        book: &mut dyn ShownBook,
        x: i32,
        y: i32,
        context: &mut Context,
    ) -> Option<ScreenRequest> {
        if self.asking.is_some() {
            return Some(ScreenRequest::Nothing);
        }
        let area = book.page_area();
        if self.selecting.as_mut().is_some_and(|s| s.grab(x, y)) {
            self.dragging = true;
            self.moved = true;
            self.adjusting = true;
            self.damage.push(self.bar(area, context));
            return Some(ScreenRequest::Update(Refresh::Partial));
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
        self.adjusting = false;
        self.spoil(area, context);
        Some(ScreenRequest::Update(Refresh::Partial))
    }

    /// It moves, after a hold.
    pub fn drag(
        &mut self,
        book: &mut dyn ShownBook,
        x: i32,
        y: i32,
        context: &mut Context,
    ) -> Option<ScreenRequest> {
        if !self.dragging {
            return None;
        }
        let area = book.page_area();
        let document = book.document()?;
        // Before the words change, as the bar may move with them
        let bar = self.bar(area, context);
        let changed = self.selecting.as_mut()?.drag(document, x, y);
        if changed.is_empty() {
            return Some(ScreenRequest::Nothing);
        }
        if !std::mem::replace(&mut self.moved, true) {
            self.damage.push(bar);
        }
        self.damage.extend(changed);
        Some(ScreenRequest::Update(Refresh::Partial))
    }

    /// It is lifted, after a hold.
    pub fn lift(
        &mut self,
        book: &mut dyn ShownBook,
        _x: i32,
        _y: i32,
        context: &mut Context,
    ) -> Option<ScreenRequest> {
        if !std::mem::take(&mut self.dragging) {
            return None;
        }
        if self.moved {
            // Without the menu, as with the Kindle's own setting. Words chosen
            // by a highlight's handles still get it, or each move would leave
            // one more highlight.
            let at_once = !context.shared.settings.highlight_menu
                && !self.adjusting
                && self.highlighted().is_none()
                && book.record().is_some();
            if at_once {
                return Some(self.mark(book, context));
            }
            self.damage.push(self.bar(book.page_area(), context));
            return Some(ScreenRequest::Update(Refresh::Partial));
        }
        // One word held: its meaning, at once. The bar is under the card.
        let text = &self.selecting.as_ref()?.selection.text;
        if text.trim().contains(char::is_whitespace) {
            return Some(ScreenRequest::Nothing);
        }
        Some(self.look_up(book.language(), book.page_area(), context))
    }

    pub fn tap(
        &mut self,
        book: &mut dyn ShownBook,
        x: i32,
        y: i32,
        context: &mut Context,
    ) -> Option<ScreenRequest> {
        let area = book.page_area();
        // A tap that gets here with a card asked for came through it.
        self.looked = false;
        // The offer of a note: taken, closed, or gone with whatever else the
        // tap does.
        if let Some((id, at)) = self.offered.take() {
            self.damage.push(at);
            let (chip, cross) = overlay::offer(&context.metrics, at);
            if cross.contains(x, y) {
                return Some(ScreenRequest::Update(Refresh::Partial));
            }
            if chip.contains(x, y) {
                return Some(self.write_note(&id, book, context));
            }
        }
        if let Some(id) = self.asking.take() {
            self.damage
                .push(overlay::question_area(&context.metrics, area));
            // Whatever the answer, the page is clean after it.
            self.spoil(area, context);
            if overlay::delete_button(&context.metrics, area).contains(x, y) {
                if let Some(record) = book.record() {
                    let data = context.shared.sources.data.as_deref();
                    let ends = self.highlights.list().iter().find(|m| m.id == id);
                    let ends = ends.map(|m| (m.start.as_str(), m.end.as_str()));
                    highlighting::remove(data, record, &id, ends);
                }
                // The lines under the highlight are all over the page
                self.damage.push(area);
            }
            self.selecting = None;
            return Some(ScreenRequest::Update(Refresh::Partial));
        }
        if self.selecting.is_some() {
            let bar = self.bar(area, context);
            if overlay::touch(&context.metrics, bar).contains(x, y) {
                let highlighted = self.highlighted().is_some();
                let choice = overlay::choice(bar, highlighted, x, y);
                return Some(self.choose(choice, book, context));
            }
            let selecting = self.selecting.as_ref()?;
            if selecting.boxes().iter().any(|b| b.contains(x, y)) {
                return Some(self.look_up(book.language(), area, context));
            }
            self.unselect(area, context);
            return Some(ScreenRequest::Update(Refresh::Partial));
        }
        if !area.contains(x, y) {
            return None;
        }
        // A highlight tapped is selected, to look up or to remove.
        let page = book.page();
        let document = book.document()?;
        let at = self.highlights.at(document, page, x, y)?;
        let highlight = &self.highlights.list()[at];
        let selection = Selection {
            start: highlight.start.clone(),
            end: highlight.end.clone(),
            text: highlight.text.clone(),
        };
        self.selecting = Selecting::of(document, page, selection, sizes(context));
        self.spoil(area, context);
        Some(ScreenRequest::Update(Refresh::Partial))
    }

    /// Opens the card of the selected words.
    fn look_up(&mut self, language: &str, page: Rect, context: &mut Context) -> ScreenRequest {
        let Some(selecting) = &self.selecting else {
            return ScreenRequest::Nothing;
        };
        let bar = (self.bar(page, context), self.highlighted().is_some());
        let request = card::open(&selecting.selection.text, language, bar, context);
        self.looked |= matches!(request, ScreenRequest::Push(_));
        request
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

    /// Highlights the selection, which ends with it, and offers a note.
    fn mark(&mut self, book: &mut dyn ShownBook, context: &mut Context) -> ScreenRequest {
        let area = book.page_area();
        let chapter = book.chapter_title().to_owned();
        // No page number while only a part of the book is laid out.
        let page = book.preparing().is_none().then(|| book.page());
        let settings = &context.shared.settings;
        let now = now(settings);
        let bar = self.bar(area, context);
        if let (Some(selecting), Some(record)) = (&self.selecting, book.record()) {
            let stamp = Stamp {
                style: settings.highlight_style,
                color: &settings.highlight_color,
                now: &now,
            };
            let chapter = Some(chapter.as_str()).filter(|c| !c.is_empty());
            let id = highlighting::highlight(record, &selecting.selection, chapter, page, stamp);
            let _ = record.save();
            self.offered = Some((id, bar));
            self.damage.push(overlay::offer(&context.metrics, bar).0);
        }
        self.unselect(area, context);
        ScreenRequest::Update(Refresh::Partial)
    }

    fn choose(
        &mut self,
        choice: Choice,
        book: &mut dyn ShownBook,
        context: &mut Context,
    ) -> ScreenRequest {
        let area = book.page_area();
        match choice {
            Choice::Highlight => {
                if let Some(highlight) = self.highlighted() {
                    // Asked first; the question takes the place of the bar.
                    self.asking = Some(highlight.id.clone());
                    self.damage.push(self.bar(area, context));
                    self.damage
                        .push(overlay::question_area(&context.metrics, area));
                    return ScreenRequest::Update(Refresh::Partial);
                }
                self.mark(book, context)
            }
            Choice::Note => match self.highlighted().map(|m| m.id.clone()) {
                Some(id) => self.write_note(&id, book, context),
                None => ScreenRequest::Nothing,
            },
            Choice::Dictionary => self.look_up(book.language(), area, context),
            Choice::Search => {
                let text = self.selecting.as_ref().map(|s| s.selection.text.clone());
                self.unselect(area, context);
                let text = text.unwrap_or_default();
                book_search::open_with(&text, book, context)
                    .map_or(ScreenRequest::Update(Refresh::Partial), ScreenRequest::Push)
            }
            Choice::Copy => {
                if let Some(selecting) = &self.selecting {
                    self.copied.clone_from(&selecting.selection.text);
                }
                self.unselect(area, context);
                ScreenRequest::Update(Refresh::Partial)
            }
        }
    }

    /// Draws highlights and the selection over the page just drawn.
    pub fn draw_over(
        &mut self,
        book: &mut dyn ShownBook,
        canvas: &mut Canvas,
        context: &mut Context,
    ) {
        let area = book.page_area();
        let page = book.page();
        let laid = (book.pages(), book.style().clone());
        if self.laid.as_ref() != Some(&laid) {
            self.laid = Some(laid);
            self.highlights.relaid();
        }
        // Read each time: another screen may have changed them.
        match book.record() {
            Some(record) => self.highlights.refresh(record),
            None => self.highlights = DrawnHighlights::default(),
        }
        let thick = context.metrics.scale(4).max(1);
        let margin = book.style().margin_x as i32;
        let side = context.metrics.scale(28);
        if let Some(document) = book.document() {
            self.highlights.draw(canvas, document, page, thick);
            self.highlights
                .draw_notes(canvas, document, page, margin, side);
        }
        if let Some((_, at)) = &self.offered {
            overlay::draw_offer(canvas, context, *at);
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
            let note = self.highlighted().map(|m| m.note.is_some());
            overlay::draw_bar(canvas, context, bar, note.is_some(), note == Some(true));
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
        self.offered = None;
        self.damage.clear();
    }
}
