//! The reading mark: a dot in the margin beside the line where the reader
//! stopped. It is tied to the words, so it stays with them when the page is
//! laid out anew, and goes once the page is read and turned.

use reading_data::ReadingMark;

use super::OpenBook;
use crate::canvas::{BLACK, Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::reader::page_text::PageText;

/// The width of the margin that can be held, at least.
const NARROWEST: i32 = 40;
const RADIUS: i32 = 10;
/// Places across a line where its words are looked for.
const PROBES: i32 = 12;

/// The mark, and where it is in the present layout once that was looked up.
#[derive(Default)]
pub(super) struct MarkInMargin {
    mark: Option<ReadingMark>,
    line: Option<Option<(u32, Rect)>>,
}

impl MarkInMargin {
    pub(super) fn new(mark: Option<ReadingMark>) -> MarkInMargin {
        MarkInMargin { mark, line: None }
    }

    /// The pages are others now.
    pub(super) fn forget_layout(&mut self) {
        self.line = None;
    }

    /// The page and the line it is beside.
    fn line(&mut self, text: &dyn PageText) -> Option<(u32, Rect)> {
        let mark = self.mark.as_ref()?;
        *self.line.get_or_insert_with(|| {
            let page = text.page_of_place(&mark.start)?;
            let line = text.boxes(page, &mark.start, &mark.end).first().copied()?;
            Some((page, line))
        })
    }
}

/// The line at height `y`, by the first words found from the held side.
fn line_at(text: &dyn PageText, page: u32, y: i32, right: bool, area: Rect) -> Option<ReadingMark> {
    (1..PROBES).find_map(|probe| {
        let along = area.w * probe / PROBES;
        let x = if right {
            area.x + area.w - along
        } else {
            area.x + along
        };
        let words = text.select(page, (x, y), (x, y))?;
        let line = text
            .boxes(page, &words.start, &words.end)
            .first()
            .copied()?;
        // The nearest words may be those of another line.
        (line.y..line.y + line.h)
            .contains(&y)
            .then_some(ReadingMark {
                start: words.start,
                end: words.end,
                right,
            })
    })
}

impl OpenBook {
    /// The margin at `x`: true for the right one.
    fn margin_at(&self, x: i32, metrics: &ScreenMetrics) -> Option<bool> {
        let wide = (self.style.margin_x as i32).max(metrics.scale(NARROWEST));
        if x < wide {
            Some(false)
        } else {
            (x >= metrics.screen.width - wide).then_some(true)
        }
    }

    /// Holding the margin marks the line beside it, and takes the mark away
    /// from a line that has it. False if this was no margin or no line.
    pub(super) fn hold_margin(&mut self, x: i32, y: i32, metrics: &ScreenMetrics) -> bool {
        let (Some(right), Some(document)) = (self.margin_at(x, metrics), &self.document) else {
            return false;
        };
        let Some(mark) = line_at(document, self.page, y, right, self.area) else {
            return false;
        };
        let same = self.mark.line(document).is_some_and(|(page, line)| {
            page == self.page && (line.y..line.y + line.h).contains(&y)
        });
        self.keep_mark((!same).then_some(mark));
        true
    }

    fn keep_mark(&mut self, mark: Option<ReadingMark>) {
        if let Some(record) = &mut self.record {
            record.set_reading_mark(mark.as_ref());
            self.unsaved = true;
        }
        self.mark = MarkInMargin::new(mark);
    }

    /// The page is being turned: one read to its end needs no mark.
    pub(super) fn leave_mark_behind(&mut self, forward: bool) {
        let here = self.document.as_ref().and_then(|d| self.mark.line(d));
        if forward && here.is_some_and(|(page, _)| page == self.page) {
            self.keep_mark(None);
        }
    }

    pub(super) fn draw_mark(&mut self, canvas: &mut Canvas, metrics: &ScreenMetrics) {
        let Some(document) = &self.document else {
            return;
        };
        let Some((_, line)) = self
            .mark
            .line(document)
            .filter(|(page, _)| *page == self.page)
        else {
            return;
        };
        let middle = (self.style.margin_x as i32).max(metrics.scale(NARROWEST)) / 2;
        let right = self.mark.mark.as_ref().is_some_and(|m| m.right);
        let x = if right {
            metrics.screen.width - middle
        } else {
            middle
        };
        canvas.dot(x, line.y + line.h / 2, metrics.scale(RADIUS).max(1), BLACK);
    }

    /// The line that is marked. For the tests.
    #[doc(hidden)]
    pub fn marked_line(&mut self) -> Option<(u32, Rect)> {
        self.mark.line(self.document.as_ref()?)
    }
}
