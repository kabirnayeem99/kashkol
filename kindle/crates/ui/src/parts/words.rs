//! Parts that are mostly words: section heading, figures and the empty state.

use super::Build;
use crate::icons::Icon;
use crate::size::{self, icon, space, text};
use crate::widgets::{Kind, Node};

/// A heading's box, and a line of a figure's number and caption.
const HEADING_HIGH: i32 = 60;
const NUMBER_HIGH: i32 = 80;
const CAPTION_HIGH: i32 = 45;
/// Between the side of the page and the outer figures.
const FIGURES_SIDE: i32 = space::S;
/// From the top of an empty state: its title and the line under it.
const EMPTY_TITLE: i32 = 170;
const EMPTY_LINE: i32 = 260;
const EMPTY_TITLE_HIGH: i32 = 72;
const EMPTY_LINE_HIGH: i32 = 54;

impl<T: Copy> Build<T> {
    /// A bold section heading between the margins, at design height `y`:
    /// `b.heading("This week", 420)`.
    pub fn heading(&mut self, words: &str, y: i32) {
        let area = (size::MARGIN, y, size::INSIDE, HEADING_HIGH);
        self.text(words, area, text::MINOR, true, false);
    }

    /// The title of a sheet that has no tabs, under its top line.
    pub fn sheet_title(&mut self, words: &str) {
        let area = (size::MARGIN, space::L, size::INSIDE, size::height::TOUCH);
        self.text(words, area, text::TITLE, true, false);
    }

    /// Large numbers side by side across the page, each over what it counts:
    /// `b.figures(250, &[("12".into(), "pages today", Some(page))])`. The icon
    /// stands before the caption, where both fit.
    pub fn figures(&mut self, y: i32, list: &[(String, &str, Option<Icon>)]) {
        let w = (size::PAGE - 2 * FIGURES_SIDE) / list.len().max(1) as i32;
        for (i, (number, what, picture)) in list.iter().enumerate() {
            let x = FIGURES_SIDE + w * i as i32;
            self.text(number, (x, y, w, NUMBER_HIGH), text::BIG, true, true);
            let caption = (x, y + NUMBER_HIGH, w, CAPTION_HIGH);
            self.text(what, caption, text::NOTE, false, true);
            if let Some(picture) = picture {
                self.with_icon(*picture);
            }
        }
    }

    /// A page with nothing to show, or waiting, centred from design height
    /// `y`: an icon if any, what there is to say and a line under it, which may
    /// be empty. `b.empty(Some(Icon(&icons::BOOK)), "No reading yet", "", 520)`.
    pub fn empty(&mut self, picture: Option<Icon>, title: &str, line: &str, y: i32) {
        let mut top = y;
        if let Some(picture) = picture {
            let x = (size::PAGE - icon::LARGE) / 2;
            let area = self.area(x, y, icon::LARGE, icon::LARGE);
            let kind = Kind::Icon(picture, self.screen.s(icon::LARGE));
            self.nodes.push(Node::new(area, kind));
            top += EMPTY_TITLE;
        }
        let across = |y, h| (size::MARGIN, y, size::INSIDE, h);
        self.text(
            title,
            across(top, EMPTY_TITLE_HIGH),
            text::TITLE,
            true,
            true,
        );
        if !line.is_empty() {
            let below = top + EMPTY_LINE - EMPTY_TITLE;
            let area = across(below, EMPTY_LINE_HIGH);
            self.text(line, area, text::MINOR, false, true);
        }
    }
}
