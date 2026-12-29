//! Choosing words: held, dragged over, and adjusted by two handles. Every step
//! says which parts of the page changed, so that only they are drawn again.

use kashkol_engine::Selection;

use crate::canvas::{BLACK, Canvas, Rect, WHITE};
use crate::reader::drawn_highlights::shade;
use crate::reader::page_text::PageText;

/// The handles, in pixels of the screen.
#[derive(Clone, Copy, Debug)]
pub struct Sizes {
    /// Of the square a finger takes a handle by
    pub touch: i32,
    pub dot: i32,
    pub stem: i32,
}

/// One end of the selection, where its handle is
#[derive(Clone, Copy, Debug)]
struct End {
    x: i32,
    top: i32,
    bottom: i32,
    /// A point just inside the selection
    inside: (i32, i32),
}

pub struct Selecting {
    page: u32,
    sizes: Sizes,
    /// The end that stays while the finger moves
    anchor: (i32, i32),
    /// From the finger to the point it stands for, when it holds a handle
    offset: (i32, i32),
    pub selection: Selection,
    /// One for each line
    boxes: Vec<Rect>,
}

/// Whether the text runs from right to left.
fn right_to_left(text: &str) -> bool {
    let first = text.chars().find(|c| c.is_alphabetic());
    first.is_some_and(
        |c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'),
    )
}

/// What differs between two sets of lines
fn differences(old: &[Rect], new: &[Rect]) -> Vec<Rect> {
    let gone = old.iter().filter(|r| !new.contains(r));
    let come = new.iter().filter(|r| !old.contains(r));
    gone.chain(come).copied().collect()
}

impl Selecting {
    /// The word held. `None` where there is none.
    pub fn hold(pages: &dyn PageText, page: u32, x: i32, y: i32, sizes: Sizes) -> Option<Self> {
        let selection = pages.select(page, (x, y), (x, y))?;
        let boxes = pages.boxes(page, &selection.start, &selection.end);
        Some(Self {
            page,
            sizes,
            anchor: (x, y),
            offset: (0, 0),
            selection,
            boxes,
        })
    }

    /// A selection that is already known, such as a highlight tapped. `None`
    /// if none of it is on the page.
    pub fn of(pages: &dyn PageText, page: u32, selection: Selection, sizes: Sizes) -> Option<Self> {
        let boxes = pages.boxes(page, &selection.start, &selection.end);
        (!boxes.is_empty()).then_some(Self {
            page,
            sizes,
            // Replaced when a handle is taken
            anchor: (0, 0),
            offset: (0, 0),
            selection,
            boxes,
        })
    }

    pub fn boxes(&self) -> &[Rect] {
        &self.boxes
    }

    /// The first and last end
    fn ends(&self) -> Option<[End; 2]> {
        let (first, last) = (self.boxes.first()?, self.boxes.last()?);
        let rtl = right_to_left(&self.selection.text);
        let end = |line: &Rect, left: bool| {
            let x = if left { line.x } else { line.x + line.w };
            End {
                x,
                top: line.y,
                bottom: line.y + line.h,
                inside: (if left { x + 1 } else { x - 2 }, line.y + line.h / 2),
            }
        };
        Some([end(first, !rtl), end(last, rtl)])
    }

    fn knob(&self, end: End) -> Rect {
        let touch = self.sizes.touch;
        Rect::new(end.x - touch / 2, end.bottom, touch, touch)
    }

    /// Where the handles are drawn
    fn handle_areas(&self) -> Vec<Rect> {
        let Some(ends) = self.ends() else {
            return Vec::new();
        };
        let Sizes { dot, stem, .. } = self.sizes;
        ends.iter()
            .map(|e| {
                let wide = (2 * dot + 1).max(stem);
                Rect::new(e.x - wide / 2, e.top, wide, e.bottom - e.top + 2 * dot + 1)
            })
            .collect()
    }

    /// A finger came down again: `true` if it took a handle.
    pub fn grab(&mut self, x: i32, y: i32) -> bool {
        let Some(ends) = self.ends() else {
            return false;
        };
        // The last one first: on one short word its area covers the other's
        let taken = [1, 0]
            .into_iter()
            .find(|&i| self.knob(ends[i]).contains(x, y));
        let Some(taken) = taken else {
            return false;
        };
        let (moving, staying) = (ends[taken], ends[1 - taken]);
        self.anchor = staying.inside;
        self.offset = (moving.inside.0 - x, moving.inside.1 - y);
        true
    }

    /// The finger moved. Returns the areas to draw again; none if nothing
    /// changed.
    pub fn drag(&mut self, pages: &dyn PageText, x: i32, y: i32) -> Vec<Rect> {
        let to = (x + self.offset.0, y + self.offset.1);
        let Some(selection) = pages.select(self.page, self.anchor, to) else {
            return Vec::new();
        };
        if selection == self.selection {
            return Vec::new();
        }
        let handles = self.handle_areas();
        let boxes = pages.boxes(self.page, &selection.start, &selection.end);
        let mut changed = differences(&self.boxes, &boxes);
        self.selection = selection;
        self.boxes = boxes;
        changed.extend(differences(&handles, &self.handle_areas()));
        changed
    }

    /// Everything the selection covers, to draw again when it goes.
    pub fn areas(&self) -> Vec<Rect> {
        let mut areas = self.boxes.clone();
        areas.extend(self.handle_areas());
        areas
    }

    /// Over the page: the words inverted, and the handles. On a fresh copy of
    /// the page only, as inverting twice undoes it.
    pub fn draw(&self, canvas: &mut Canvas) {
        for &line in &self.boxes {
            shade(canvas, line, |p| !p);
        }
        let Some(ends) = self.ends() else {
            return;
        };
        let Sizes { dot, stem, .. } = self.sizes;
        for end in ends {
            canvas.fill(
                Rect::new(end.x - stem / 2, end.top, stem, end.bottom - end.top),
                BLACK,
            );
            // A white rim, so that it shows over a selected line below
            canvas.dot(end.x, end.bottom + dot, dot, WHITE);
            canvas.dot(end.x, end.bottom + dot, dot - stem, BLACK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{LINE, Made};

    const SIZES: Sizes = Sizes {
        touch: 50,
        dot: 10,
        stem: 4,
    };

    fn held(pages: &Made, line: i32, word: i32) -> Selecting {
        let (x, y) = pages.point(line, word);
        Selecting::hold(pages, 0, x, y, SIZES).expect("a word")
    }

    #[test]
    fn a_drag_changes_only_the_lines_it_must() {
        let pages = Made { urdu: false };
        let mut chosen = held(&pages, 0, 1);
        assert_eq!(chosen.selection.text, "word");
        let (x, y) = pages.point(2, 0);
        let changed = chosen.drag(&pages, x, y);
        assert_eq!(chosen.boxes().len(), 3);
        assert!(!changed.is_empty());
        assert!(chosen.drag(&pages, x + 1, y).is_empty(), "the same words");
        // One word further on the last line: the first lines stay
        let (x, y) = pages.point(2, 1);
        let changed = chosen.drag(&pages, x, y);
        assert!(changed.iter().all(|r| r.y + r.h > 2 * LINE), "{changed:?}");
    }

    #[test]
    fn a_handle_moves_its_end_in_both_directions_of_writing() {
        for urdu in [false, true] {
            let pages = Made { urdu };
            let mut chosen = held(&pages, 1, 1);
            let (x, y) = pages.point(1, 3);
            chosen.drag(&pages, x, y);
            let (from, to) = (chosen.selection.start.clone(), chosen.selection.end.clone());

            // The first handle is at the right in Urdu
            let line = chosen.boxes()[0];
            let start = if urdu { line.x + line.w } else { line.x };
            assert!(chosen.grab(start, line.y + line.h + 15), "urdu {urdu}");
            let (_, target) = pages.point(0, 1);
            let across = pages.point(0, 1).0;
            chosen.drag(&pages, across, target + LINE / 2 + 15);
            assert_ne!(chosen.selection.start, from);
            assert_eq!(chosen.selection.end, to, "urdu {urdu}");
            assert!(!chosen.grab(5, 235), "no handle there");
        }
    }

    #[test]
    fn a_selection_is_drawn_inverted() {
        let pages = Made { urdu: false };
        let chosen = held(&pages, 0, 0);
        let mut canvas = Canvas::new(500, 240);
        chosen.draw(&mut canvas);
        assert_eq!(canvas.pixels[500 * 10 + 50], BLACK);
        assert_eq!(canvas.pixels[500 * 10 + 250], 255);
    }
}
