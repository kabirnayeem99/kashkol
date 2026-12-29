//! A row of tabs with a line under the chosen one.

use super::Build;
use crate::icons::Icon;
use crate::size::{self, grey, height, line, space, text};

/// The room left of the first tab and right of the last.
const SIDE: i32 = space::S;
/// The words' box within the row.
const WORDS_TOP: i32 = 5;
const WORDS_HIGH: i32 = 100;

impl<T: Copy> Build<T> {
    /// Tabs of equal width from design height `y`, the one at `on` bold and
    /// underlined, over a pale line across the screen:
    /// `b.tabs(&[("Overview", None), ("Time", Some(clock))], 0, y, Tap::Tab)`.
    /// They take `ROW` and the line under it.
    pub fn tabs(
        &mut self,
        names: &[(&str, Option<Icon>)],
        on: usize,
        y: i32,
        tap: impl Fn(usize) -> T,
    ) {
        let each = (size::PAGE - 2 * SIDE) / names.len().max(1) as i32;
        for (i, &(name, picture)) in names.iter().enumerate() {
            let x = SIDE + each * i as i32;
            let words = (x, y + WORDS_TOP, each, WORDS_HIGH);
            self.text(name, words, text::BODY, i == on, true);
            if let Some(picture) = picture {
                self.with_icon(picture);
            }
            if i == on {
                let top = y + height::ROW - line::MARK;
                self.fill(x, top, each, line::MARK, grey::BLACK);
            }
            let area = self.area(x, y, each, height::ROW + line::RULE);
            self.taps.push((area, tap(i)));
        }
        self.fill(0, y + height::ROW, size::PAGE, line::RULE, grey::PALE);
    }
}
