//! The book as the screen in front: drawing it, touches, and work in idle time.

use std::any::Any;
use std::time::{Duration, Instant};

use ui::reading::Tap;
use ui::size;

use super::close;
use super::open::words;
use super::parts::{ReopenFailed, SETTLE, SectionOnly, WakeUp, memory_is_low, wake_in};
use super::place::Timed;
use super::{OpenBook, PATIENCE, reading_line_height};
use crate::canvas::{BLACK, Canvas, Rect, WHITE};
use crate::clock::now;
use crate::decorations::chapter_star;
use crate::device::hardware::Report;
use crate::device::refresh::Refresh;
use crate::gesture_actions::{self, Action, InFront};
use crate::layout::ScreenMetrics;
use crate::reader::layout_job::Prepared;
use crate::reader::link_following::Linked;
use crate::reader::reading_page::tap_turns_forward;
use crate::reader::reading_time;
use crate::reader::section_log::LogEntry;
use crate::screens::pages;
use crate::screens::{Context, Screen, ScreenName, ScreenRequest, ShownBook, toolbar};
use crate::text::Placing;

impl OpenBook {
    fn page_area(metrics: &ScreenMetrics) -> usize {
        metrics.screen.width as usize
            * (metrics.screen.height - reading_line_height(metrics)) as usize
    }

    /// Turns the words of a note over the page, if there are more of them.
    fn scroll_card(&mut self, forward: bool) -> ScreenRequest {
        if self.links.swipe(forward) {
            ScreenRequest::Update(Refresh::Partial)
        } else {
            ScreenRequest::Nothing
        }
    }

    /// A star in the empty foot of a chapter's last page.
    fn star(&self, page: u32, pixels: &mut [u8], metrics: &ScreenMetrics) {
        let last = page + 1 == self.pages || self.chapters.iter().any(|c| c.0 == page + 1);
        // A section alone has no list of chapters, and ends on its last page.
        let ends = match self.section_only {
            Some(_) => page + 1 == self.pages,
            None => last && !self.chapters.is_empty(),
        };
        if ends {
            let width = metrics.screen.width as usize;
            chapter_star(pixels, width, pixels.len() / width.max(1));
        }
    }
}

/// The box of a notice, in design pixels: from the sides, its height and its
/// border, and the room inside around the words.
const NOTICE_SIDE: i32 = 90;
const NOTICE_HIGH: i32 = 300;
const NOTICE_LINE: i32 = 6;
const NOTICE_ROOM: i32 = 50;
/// The notice starts a third of the way down, and a failure's words stand two
/// fifths down.
const NOTICE_THIRD: i32 = 3;
const FAILED_FIFTHS: i32 = 2;
const FIFTHS: i32 = 5;

/// A box over the page.
fn draw_notice(canvas: &mut Canvas, context: &mut Context, words: &str) {
    let metrics = context.metrics;
    let (margin, inner) = (metrics.scale(NOTICE_SIDE), metrics.scale(NOTICE_ROOM));
    let top = metrics.screen.height / NOTICE_THIRD;
    let height = metrics.scale(NOTICE_HIGH);
    let width = metrics.screen.width - 2 * margin;
    let line = metrics.scale(NOTICE_LINE).max(1);
    canvas.fill(Rect::new(margin, top, width, height), BLACK);
    let inside = Rect::new(
        margin + line,
        top + line,
        width - 2 * line,
        height - 2 * line,
    );
    canvas.fill(inside, WHITE);
    let style = context.style(size::text::BODY);
    context.fonts.paragraph(
        canvas,
        words,
        style,
        (margin + inner, top + inner),
        (width - 2 * inner, top + height - inner),
        true,
    );
}

impl Screen for OpenBook {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let metrics = context.metrics;
        let area = Self::page_area(&metrics);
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
                .map(|()| self.star(self.page, &mut canvas.pixels[..area], &metrics))
        };
        if let Err(error) = drawn {
            canvas.clear();
            let style = context.style(size::text::MINOR);
            context.fonts.label_centred(
                canvas,
                words(&error),
                style,
                metrics.screen.width / 2,
                metrics.screen.height * FAILED_FIFTHS / FIFTHS,
            );
            self.toolbar = true;
        }
        self.draw_mark(canvas, &metrics);
        if !self.toolbar {
            self.draw_reading_line(canvas, context);
            self.links.draw_back(canvas, context);
        }
        // Under what is drawn over the page from here on.
        if !self.toolbar && context.shared.settings.show_close_button {
            close::draw(canvas, &metrics);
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
        if let Some(words) = self.toast.filter(|_| !self.toolbar) {
            draw_notice(canvas, context, words);
        }
        if !self.toolbar
            && self.section_only.is_none()
            && let Some((found, document)) = self.found.as_mut().zip(self.document.as_ref())
        {
            found.draw(canvas, context, document, self.page);
        }
        if self.toolbar {
            let notes = self.notes_left_out(&context.shared.settings);
            let bar = toolbar::draw(canvas, context, &self.toolbar_state(&notes));
            self.bar = bar;
        }
        self.edge_light.draw(canvas, context);
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        if let Some(area) = self.edge_light.update(canvas, context) {
            return vec![area];
        }
        canvas.clear();
        self.draw(canvas, context);
        let mut damage = self.words.take_damage();
        damage.extend(self.links.take_damage());
        if std::mem::take(&mut self.bar_changed) {
            damage.extend(toolbar::areas(&context.metrics));
        }
        damage
    }

    fn hold(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        self.record_touch(&context.shared.post);
        if self.toolbar || self.links.is_over() {
            return ScreenRequest::Nothing;
        }
        if !self.words.is_over() && self.hold_margin(x, y, &context.metrics) {
            return ScreenRequest::Update(Refresh::Partial);
        }
        self.ask(|words, book| words.hold(book, x, y, context))
            .unwrap_or(ScreenRequest::Nothing)
    }

    fn drag(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        self.record_touch(&context.shared.post);
        if self.toolbar {
            return ScreenRequest::Nothing;
        }
        self.ask(|words, book| words.drag(book, x, y, context))
            .unwrap_or(ScreenRequest::Nothing)
    }

    fn lift(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        self.record_touch(&context.shared.post);
        if self.toolbar {
            return ScreenRequest::Nothing;
        }
        self.ask(|words, book| words.lift(book, x, y, context))
            .unwrap_or(ScreenRequest::Nothing)
    }

    fn book(&mut self) -> Option<&mut dyn ShownBook> {
        Some(self)
    }

    fn in_front(&self) -> InFront {
        if self.toolbar || self.links.is_over() || self.words.is_over() {
            InFront::Other
        } else {
            InFront::Page
        }
    }

    fn carry_out(&mut self, action: Action, context: &mut Context) -> Option<ScreenRequest> {
        match action {
            Action::Light(steps) => {
                self.record_touch(&context.shared.post);
                Some(if self.edge_light.change(steps, self.page, context) {
                    ScreenRequest::Update(Refresh::Partial)
                } else {
                    ScreenRequest::Nothing
                })
            }
            Action::StatusLine => {
                let settings = &mut context.shared.settings;
                settings.status_line = !settings.status_line;
                context.shared.save_settings();
                self.edge_light.forget();
                // The page keeps its room, so nothing is laid out again.
                Some(ScreenRequest::Redraw(Refresh::Page))
            }
            Action::FullRefresh => Some(ScreenRequest::Redraw(Refresh::Full)),
            // The app's own, as it is not only of a book.
            Action::QuickPanel => None,
            // Of taps, which `tap` does itself.
            Action::Toolbar | Action::Contents | Action::Turn => None,
        }
    }

    fn set_visible(&mut self, visible: bool, context: &mut Context) {
        // Under another screen it cannot be taken away: drawn anew after.
        if !visible && self.edge_light.forget() {
            self.changed = true;
        }
        if let Some(fixed) = &mut self.fixed {
            fixed.set_post(&context.shared.post);
            // What came before there was anybody to tell.
            if self.awaited.is_some() && fixed.collect(self.page) {
                context.shared.post.send(pages::Paged);
            }
        }
        // The statistics count pages of the whole book.
        if let Some(part) = &mut self.section_only {
            let here = (visible && !self.toolbar).then_some((part.number, self.page));
            if part.seen != here {
                part.seen = here;
                let place = here
                    .zip(self.document.as_ref())
                    .and_then(|((_, page), d)| d.place(page).ok());
                self.log
                    .push(now(), place.map_or(LogEntry::Hidden, LogEntry::Shown));
            }
            return;
        }
        let Some(services) = &context.shared.workers else {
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

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        self.record_touch(&context.shared.post);
        let metrics = context.metrics;
        if self.toast.take().is_some() {
            return ScreenRequest::Redraw(Refresh::Page);
        }
        if self.toolbar {
            if self.bar.hit(x, y) == Some(Tap::Bookmark) {
                return self.toggle_bookmark(&context.shared.settings);
            }
            return self.toolbar_tap(x, y, &metrics);
        }
        // A card first; the way back not from under a selection.
        if (self.links.is_over() || !self.words.is_over())
            && let Some(act) = self.links.tap_over(x, y, &metrics)
        {
            return self.follow(act);
        }
        if let Some(request) = self.found_tap(x, y, context) {
            return request;
        }
        // Before words and links under it, but not a selection over it.
        if !self.words.is_over()
            && context.shared.settings.show_close_button
            && close::corner(&metrics, x, y)
        {
            return ScreenRequest::Back;
        }
        if let Some(request) = self.ask(|words, book| words.tap(book, x, y, context)) {
            return request;
        }
        let linked: Option<&dyn Linked> = match &self.document {
            Some(document) => Some(document),
            None => self.fixed.as_deref().map(|f| f as &dyn Linked),
        };
        if let Some(book) = linked {
            let part = self.section_only.as_ref().map(|p| p.number);
            if let Some(act) = self.links.tap_page(book, self.page, part, x, y, &metrics) {
                return self.follow(act);
            }
        }
        match gesture_actions::page_tap(&context.shared.settings, &metrics, x, y) {
            Action::Toolbar => return self.show_toolbar(true),
            Action::Contents => return self.toolbar_act(Tap::Contents),
            Action::QuickPanel => return ScreenRequest::Open(ScreenName::QuickPanel),
            // Movements, not taps.
            Action::Turn | Action::Light(_) | Action::StatusLine | Action::FullRefresh => {}
        }
        let rtl = self.fixed.as_ref().is_some_and(|f| f.view().rtl);
        let forward = tap_turns_forward(x, metrics.screen.width, rtl);
        self.turn_and_wake(forward, context)
    }

    /// The position bar: the page turns once, where the finger is let go.
    fn slide(
        &mut self,
        from: (i32, i32),
        to: (i32, i32),
        context: &mut Context,
    ) -> Option<ScreenRequest> {
        self.record_touch(&context.shared.post);
        if !self.toolbar {
            return None;
        }
        let tap = self.bar.slid(from, to.0)?;
        Some(self.toolbar_act(tap))
    }

    fn swipe_sideways(&mut self, dx: i32, context: &mut Context) -> ScreenRequest {
        self.record_touch(&context.shared.post);
        self.turn_sideways(dx, context)
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> ScreenRequest {
        self.record_touch(&context.shared.post);
        self.scroll_card(dy < 0)
    }

    fn page_button(&mut self, forward: bool, context: &mut Context) -> ScreenRequest {
        self.record_touch(&context.shared.post);
        if self.toolbar {
            ScreenRequest::Nothing
        } else if self.links.is_over() {
            self.scroll_card(forward)
        } else {
            self.turn_and_wake(forward, context)
        }
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        if event.is::<Prepared>() {
            // The whole book is opened when there is nothing else to do.
            self.take_layout();
            if self.section_only.as_ref().is_some_and(|p| p.ready) && !self.is_touch_idle() {
                wake_in(SETTLE, context.shared.post.clone());
            }
            if self.links.waiting() && self.section_only.as_ref().is_some_and(|p| p.failed) {
                self.links.give_up();
                return ScreenRequest::Update(Refresh::Partial);
            }
        }
        if event.is::<pages::Paged>()
            && self.page_ready()
            && let Some(refresh) = self.awaited.take()
        {
            return ScreenRequest::Redraw(refresh);
        }
        if event.is::<WakeUp>() && self.awaited.is_some() {
            // Still not drawn: said over the page that was there.
            return ScreenRequest::Redraw(Refresh::Partial);
        }
        // The level asked for by a swipe along the left edge.
        if event.is::<Report>() && self.edge_light.answered(self.page, context) {
            return ScreenRequest::Update(Refresh::Partial);
        }
        if event.is::<WakeUp>() && self.edge_light.expire() {
            return ScreenRequest::Update(Refresh::Partial);
        }
        if event.is::<ReopenFailed>() {
            return self.lost().unwrap_or(ScreenRequest::Nothing);
        }
        ScreenRequest::Nothing
    }

    /// Asleep, the memory and the battery are not for a second process.
    fn free_memory(&mut self) {
        // Before sleep: a second process stopped now is begun again from the
        // start, but not for ever.
        if let Some(part) = &mut self.section_only
            && part.job.take().is_some()
        {
            self.log.strike(1);
        }
        self.log.save();
        if let Some(fixed) = &mut self.fixed {
            fixed.release(self.page);
        }
    }

    fn has_idle_work(&self) -> bool {
        let part = self.section_only.as_ref();
        let ahead = self.fixed.as_ref().and_then(|f| f.unprepared(self.page));
        (ahead.is_some() && !memory_is_low())
            || self.unsaved
            || self.asked.is_some()
            || self.wanted().is_some()
            || part.is_some_and(SectionOnly::waiting)
            // Not from under a finger's selection.
            // A note waited for does not wait for the touches to settle.
            || part.is_some_and(|p| p.ready) && self.words.idle() && self.should_open_whole()
    }

    fn do_idle_work(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let line = self.hear_time_left(canvas, context);
        if self.section_only.as_ref().is_some_and(|p| p.ready)
            && self.words.idle()
            && self.should_open_whole()
        {
            let before = canvas.pixels.clone();
            self.open_whole();
            if self.document.is_none() {
                context.shared.post.send(ReopenFailed);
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
            return changed(&before, &canvas.pixels, &context.metrics);
        }
        if self.section_only.as_ref().is_some_and(SectionOnly::waiting) {
            // The open book's own second process comes before those of others.
            context.shared.ahead.stop();
            self.prepare(context.shared.post.clone());
            return line.into_iter().collect();
        }
        if std::mem::take(&mut self.unsaved) {
            let interval =
                Duration::from_secs(context.shared.settings.save_interval_seconds.into());
            // What was read is written at the place's moments. A save that
            // fails is tried again after the next turn and on closing.
            if let Some(place) = &mut self.record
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
                self.spare.resize(Self::page_area(&context.metrics), WHITE);
                document.draw_into(next, &mut self.spare).is_ok()
            });
        if drawn {
            let mut spare = std::mem::take(&mut self.spare);
            self.star(next, &mut spare, &context.metrics);
            self.spare = spare;
            self.ready = Some(next);
        } else {
            self.spare = Vec::new();
            self.ready = None;
            self.gave_up = Some(next);
        }
        line.into_iter().collect()
    }

    fn save_now(&mut self) {
        if let Some(part) = &mut self.section_only {
            part.seen = None;
            self.log.push(now(), LogEntry::Hidden);
        }
        self.log.save();
        // Also of a book left without a page turned.
        if self.document.is_some() || self.fixed.is_some() {
            self.note_chapter();
        }
        if let Some(place) = &mut self.record
            && place.save().is_err()
        {
            // The old file stays as it was.
        }
    }
}

/// The parts of the screen that differ: none, the line under the page, or all.
fn changed(before: &[u8], after: &[u8], metrics: &ScreenMetrics) -> Vec<Rect> {
    let (width, height) = (metrics.screen.width, metrics.screen.height);
    let page = OpenBook::page_area(metrics);
    if before == after {
        Vec::new()
    } else if before.get(..page) == after.get(..page) {
        let top = height - reading_line_height(metrics);
        vec![Rect::new(0, top, width, height - top)]
    } else {
        vec![Rect::new(0, 0, width, height)]
    }
}
