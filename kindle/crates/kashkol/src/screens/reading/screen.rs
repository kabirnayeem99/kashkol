//! The book as the screen in front: drawing it, touches, and work in idle time.

use std::any::Any;
use std::time::{Duration, Instant};

use ui::reading::Tap;

use super::open::words;
use super::parts::{Lost, Part, SETTLE, Settled, memory_is_low, wake_in};
use super::place::Timed;
use super::{PATIENCE, Reading, status_height};
use crate::canvas::{BLACK, Canvas, Rect, WHITE};
use crate::chapter_log::Entry;
use crate::decorations::chapter_star;
use crate::layout::Layout;
use crate::reading_time;
use crate::screens::links::Linked;
use crate::screens::pages;
use crate::screens::preparing::Prepared;
use crate::screens::settings::now;
use crate::screens::{Book, Context, Outcome, Refresh, Screen, toolbar};
use crate::text::Placing;

impl Reading {
    fn page_area(layout: &Layout) -> usize {
        layout.key.width as usize * (layout.key.height - status_height(layout)) as usize
    }

    /// A star in the empty foot of a chapter's last page.
    fn star(&self, page: u32, pixels: &mut [u8], layout: &Layout) {
        let last = page + 1 == self.pages || self.chapters.iter().any(|c| c.0 == page + 1);
        // A chapter alone has no list of chapters, and ends on its last page.
        let ends = match self.part {
            Some(_) => page + 1 == self.pages,
            None => last && !self.chapters.is_empty(),
        };
        if ends {
            let width = layout.key.width as usize;
            chapter_star(pixels, width, pixels.len() / width.max(1));
        }
    }
}

/// A box over the page.
fn draw_notice(canvas: &mut Canvas, context: &mut Context, words: &str) {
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
        words,
        style,
        (margin + inner, top + inner),
        (width - 2 * inner, top + height - inner),
        true,
    );
}

impl Screen for Reading {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        let area = Self::page_area(&layout);
        let mut unshown = None;
        let drawn = if let Some(fixed) = &mut self.fixed {
            // Drawn while another screen was in front.
            fixed.collect(self.page);
            if fixed.ready(self.page) {
                self.awaited = None;
            }
            unshown = fixed.draw(self.page, &mut canvas.pixels[..area]);
            // Slow enough to be said.
            if fixed.waiting(self.page).is_some_and(|t| t >= PATIENCE) {
                unshown = Some("Drawing the page…");
            }
            Ok(())
        } else if self.ready == Some(self.page) {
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
            self.links.draw_back(canvas, context);
        }
        if let Some(words) = unshown {
            draw_notice(canvas, context, words);
        }
        let mut words = std::mem::take(&mut self.words);
        words.draw_over(self, canvas, context);
        self.words = words;
        if !self.toolbar {
            self.links.draw_card(canvas, context);
        }
        if let Some(words) = self.notice.filter(|_| !self.toolbar) {
            draw_notice(canvas, context, words);
        }
        if !self.toolbar
            && self.part.is_none()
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
        damage.extend(self.links.take_damage());
        if std::mem::take(&mut self.bar_changed) {
            damage.extend(toolbar::areas(&context.layout));
        }
        damage
    }

    fn hold(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        self.note_touch(&context.shared.post);
        if self.toolbar || self.links.is_over() {
            return Outcome::Nothing;
        }
        self.ask(|words, book| words.hold(book, x, y, context))
            .unwrap_or(Outcome::Nothing)
    }

    fn drag(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        self.note_touch(&context.shared.post);
        if self.toolbar {
            return Outcome::Nothing;
        }
        self.ask(|words, book| words.drag(book, x, y, context))
            .unwrap_or(Outcome::Nothing)
    }

    fn lift(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        self.note_touch(&context.shared.post);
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
        if let Some(fixed) = &mut self.fixed {
            fixed.set_post(&context.shared.post);
            // What came before there was anybody to tell.
            if self.awaited.is_some() && fixed.collect(self.page) {
                context.shared.post.send(pages::Paged);
            }
        }
        // The statistics count pages of the whole book.
        if let Some(part) = &mut self.part {
            let here = (visible && !self.toolbar).then_some((part.number, self.page));
            if part.seen != here {
                part.seen = here;
                let place = here
                    .zip(self.document.as_ref())
                    .and_then(|((_, page), d)| d.place(page).ok());
                self.log
                    .push(now(), place.map_or(Entry::Hidden, Entry::Shown));
            }
            return;
        }
        let Some(services) = &context.shared.services else {
            return;
        };
        let lane = &services.statistics;
        if !self.log.entries().is_empty() {
            self.tell_log(lane);
        }
        // The toolbar covers the page.
        let visible = visible && !self.toolbar;
        let (page, pages, at) = (self.page, self.pages, now());
        let mut told = false;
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
                told = true;
            }
            Some(timed) if visible => {
                if std::mem::take(&mut timed.paused) {
                    drop(reading_time::resume(lane, at));
                }
                if timed.page != page {
                    timed.page = page;
                    drop(reading_time::turn(lane, page, at));
                    told = true;
                }
            }
            Some(timed) if !timed.paused => {
                timed.paused = true;
                drop(reading_time::pause(lane, at));
            }
            _ => {}
        }
        if told {
            self.ask_time_left(context);
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        self.note_touch(&context.shared.post);
        let layout = context.layout;
        if self.notice.take().is_some() {
            return Outcome::Redraw(Refresh::Page);
        }
        if self.toolbar {
            if self.bar.hit(x, y) == Some(Tap::Bookmark) {
                return self.toggle_bookmark(&context.shared.settings);
            }
            return self.toolbar_tap(x, y, &layout);
        }
        // A card first; the way back not from under a selection.
        if (self.links.is_over() || !self.words.is_over())
            && let Some(act) = self.links.tap_over(x, y, &layout)
        {
            return self.follow(act);
        }
        if let Some(outcome) = self.found_tap(x, y, context) {
            return outcome;
        }
        if let Some(outcome) = self.ask(|words, book| words.tap(book, x, y, context)) {
            return outcome;
        }
        let linked: Option<&dyn Linked> = match &self.document {
            Some(document) => Some(document),
            None => self.fixed.as_deref().map(|f| f as &dyn Linked),
        };
        if let Some(book) = linked {
            let part = self.part.as_ref().map(|p| p.number);
            if let Some(act) = self.links.tap_page(book, self.page, part, x, y, &layout) {
                return self.follow(act);
            }
        }
        let (width, height) = (layout.key.width, layout.key.height);
        let middle = (width / 3..width - width / 3).contains(&x)
            && (height / 3..height - height / 3).contains(&y);
        if middle || y < height / 8 {
            return self.show_toolbar(true);
        }
        // The left third goes back, the rest on, in every language; a book of
        // fixed pages may be told to run from the right.
        let rtl = self.fixed.as_ref().is_some_and(|f| f.view().rtl);
        let forward = if rtl {
            x < width - width / 3
        } else {
            x >= width / 3
        };
        self.turn_and_wake(forward, context)
    }

    /// The position bar: the page turns once, where the finger is let go.
    fn slide(
        &mut self,
        from: (i32, i32),
        to: (i32, i32),
        context: &mut Context,
    ) -> Option<Outcome> {
        self.note_touch(&context.shared.post);
        if !self.toolbar {
            return None;
        }
        let tap = self.bar.slid(from, to.0)?;
        Some(self.toolbar_act(tap))
    }

    fn side(&mut self, dx: i32, context: &mut Context) -> Outcome {
        self.note_touch(&context.shared.post);
        self.turn_sideways(dx, context)
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> Outcome {
        self.note_touch(&context.shared.post);
        if self.links.swipe(dy < 0) {
            Outcome::Update(Refresh::Partial)
        } else {
            Outcome::Nothing
        }
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> Outcome {
        if event.is::<Prepared>() {
            // The whole book is opened when there is nothing else to do.
            self.take_layout();
            if self.part.as_ref().is_some_and(|p| p.ready) && !self.settled() {
                wake_in(SETTLE, context.shared.post.clone());
            }
            if self.links.waiting() && self.part.as_ref().is_some_and(|p| p.failed) {
                self.links.give_up();
                return Outcome::Update(Refresh::Partial);
            }
        }
        if event.is::<pages::Paged>()
            && self.page_ready()
            && let Some(refresh) = self.awaited.take()
        {
            return Outcome::Redraw(refresh);
        }
        if event.is::<Settled>() && self.awaited.is_some() {
            // Still not drawn: said over the page that was there.
            return Outcome::Redraw(Refresh::Partial);
        }
        if event.is::<Lost>() {
            return self.lost().unwrap_or(Outcome::Nothing);
        }
        Outcome::Nothing
    }

    /// Asleep, the memory and the battery are not for a second process.
    fn release(&mut self) {
        // Before sleep: a second process stopped now is begun again from the
        // start, but not for ever.
        if let Some(part) = &mut self.part
            && part.job.take().is_some()
        {
            self.log.strike(1);
        }
        self.log.save();
        if let Some(fixed) = &mut self.fixed {
            fixed.release(self.page);
        }
    }

    fn busy(&self) -> bool {
        let part = self.part.as_ref();
        let ahead = self.fixed.as_ref().and_then(|f| f.unprepared(self.page));
        (ahead.is_some() && !memory_is_low())
            || self.unsaved
            || self.asked.is_some()
            || self.wanted().is_some()
            || part.is_some_and(Part::waiting)
            // Not from under a finger's selection.
            // A note waited for does not wait for the touches to settle.
            || part.is_some_and(|p| p.ready) && self.words.idle() && self.due()
    }

    fn work(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let line = self.hear_time_left(canvas, context);
        if self.part.as_ref().is_some_and(|p| p.ready) && self.words.idle() && self.due() {
            let before = canvas.pixels.clone();
            self.open_whole();
            if self.document.is_none() {
                context.shared.post.send(Lost);
                return Vec::new();
            }
            if let Some(document) = &self.document
                && let Some(act) = self.links.resolve(document)
            {
                self.follow(act);
            }
            canvas.clear();
            self.draw(canvas, context);
            self.links.take_damage();
            return changed(&before, &canvas.pixels, &context.layout);
        }
        if self.part.as_ref().is_some_and(Part::waiting) {
            self.prepare(context.shared.post.clone());
            return line.into_iter().collect();
        }
        if std::mem::take(&mut self.unsaved) {
            let interval =
                Duration::from_secs(context.shared.settings.save_interval_seconds.into());
            // What was read is written at the place's moments. A save that
            // fails is tried again after the next turn and on closing.
            if let Some(place) = &mut self.place
                && place
                    .save_if_due(Instant::now(), interval)
                    .is_ok_and(|saved| !matches!(saved, reading_data::Saved::No))
            {
                self.log.save();
            }
        }
        if let Some(fixed) = &mut self.fixed
            && !memory_is_low()
        {
            fixed.prepare(self.page);
        }
        let Some(next) = self.wanted() else {
            return line.into_iter().collect();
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
        line.into_iter().collect()
    }

    fn pause(&mut self) {
        if let Some(part) = &mut self.part {
            part.seen = None;
            self.log.push(now(), Entry::Hidden);
        }
        self.log.save();
        // Also of a book left without a page turned.
        if self.document.is_some() || self.fixed.is_some() {
            self.note_chapter();
        }
        if let Some(place) = &mut self.place
            && place.save().is_err()
        {
            // The old file stays as it was.
        }
    }
}

/// The parts of the screen that differ: none, the line under the page, or all.
fn changed(before: &[u8], after: &[u8], layout: &Layout) -> Vec<Rect> {
    let (width, height) = (layout.key.width, layout.key.height);
    let page = Reading::page_area(layout);
    if before == after {
        Vec::new()
    } else if before.get(..page) == after.get(..page) {
        let top = height - status_height(layout);
        vec![Rect::new(0, top, width, height - top)]
    } else {
        vec![Rect::new(0, 0, width, height)]
    }
}
