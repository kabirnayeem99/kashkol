//! The light changed by a swipe along the left edge: told to the Kindle, and
//! its level shown small for a moment over the page, which is not drawn again.

use std::time::{Duration, Instant};

use crate::canvas::{BLACK, Canvas, Rect, WHITE};
use crate::screens::Context;
use crate::screens::panel::{LightLine, stepped};
use crate::screens::reading::parts::wake_in;
use crate::text::Placing;

/// How long the level stays on the page.
const SHOWN: Duration = Duration::from_millis(1500);
/// How long the Kindle's answer is waited for: longer than it is given to
/// answer.
const ANSWER_WAIT: Duration = Duration::from_secs(6);
/// The box of the level, at 300 pixels an inch.
const BOX_WIDTH: i32 = 120;
const BOX_HEIGHT: i32 = 84;
const BOX_LEFT: i32 = 12;
const BOX_LINE: i32 = 4;
const BOX_TEXT_PX: i32 = 44;
/// The number's baseline, in thirds of the box's height from its top.
const BASELINE_THIRDS: (i32, i32) = (2, 3);

/// Steps swiped before it was known how bright the light is.
struct Waiting {
    steps: i32,
    /// The page they were swiped on; on another they are dropped.
    page: u32,
    since: Instant,
}

#[derive(Default)]
pub(super) struct EdgeLight {
    waiting: Option<Waiting>,
    line: Option<LightLine>,
    level: Option<(u8, Instant)>,
    /// What the box covers.
    under: Vec<u8>,
    /// Only the box differs from what was last drawn.
    alone: bool,
}

fn area(context: &Context) -> Rect {
    let s = |v| context.metrics.scale(v);
    let top = (context.metrics.screen.height - s(BOX_HEIGHT)) / 2;
    Rect::new(s(BOX_LEFT), top, s(BOX_WIDTH), s(BOX_HEIGHT))
}

/// Copies the box's rows between the canvas and `kept`.
fn rows(canvas: &mut Canvas, area: Rect, kept: &mut [u8], put_back: bool) {
    let width = canvas.width as usize;
    let (left, wide) = (area.x as usize, area.w as usize);
    for (row, kept) in (area.y as usize..).zip(kept.chunks_exact_mut(wide)) {
        let there = &mut canvas.pixels[row * width + left..row * width + left + wide];
        if put_back {
            there.copy_from_slice(kept);
        } else {
            kept.copy_from_slice(there);
        }
    }
}

impl EdgeLight {
    /// Changes the light by `steps`, swiped on `page`. Where it is not yet
    /// known how bright the light is, the Kindle is asked and the steps are
    /// kept. Says whether there is a level to show.
    pub(super) fn change(&mut self, steps: i32, page: u32, context: &mut Context) -> bool {
        let line = self
            .line
            .get_or_insert_with(|| LightLine::open(context.shared));
        let Some(was) = context.shared.light else {
            self.keep(steps, page);
            wake_in(ANSWER_WAIT, context.shared.post.clone());
            return false;
        };
        let level = stepped(was, steps);
        if level != was {
            context.shared.light_set(level);
            line.set(level);
        }
        self.level = Some((level, Instant::now()));
        self.alone = true;
        wake_in(SHOWN, context.shared.post.clone());
        true
    }

    fn keep(&mut self, steps: i32, page: u32) {
        let before = self.waiting.take().filter(|w| w.page == page);
        self.waiting = Some(Waiting {
            steps: before.map_or(0, |w| w.steps).saturating_add(steps),
            page,
            since: Instant::now(),
        });
    }

    /// The Kindle may have said how bright the light is: the steps kept are
    /// taken then, if `page` is still theirs.
    pub(super) fn answered(&mut self, page: u32, context: &mut Context) -> bool {
        if context.shared.light.is_none() {
            return false;
        }
        match self.waiting.take() {
            Some(waiting) if waiting.page == page => self.change(waiting.steps, page, context),
            _ => false,
        }
    }

    /// Takes the level away if it has been there long enough, and gives up on
    /// an answer that does not come.
    pub(super) fn expire(&mut self) -> bool {
        if (self.waiting.as_ref()).is_some_and(|w| w.since.elapsed() >= ANSWER_WAIT) {
            self.drop_waiting();
        }
        let over = self.level.is_some_and(|(_, at)| at.elapsed() >= SHOWN);
        if over {
            self.level = None;
            self.alone = true;
        }
        over
    }

    fn drop_waiting(&mut self) {
        if self.waiting.take().is_some() {
            // The next swipe asks again.
            self.line = None;
        }
    }

    /// Forgets the level and any steps kept, as the page is drawn anew, left
    /// or covered. Says whether the level was shown.
    pub(super) fn forget(&mut self) -> bool {
        self.drop_waiting();
        self.alone = false;
        self.level.take().is_some()
    }

    /// Draws the level over a page that has just been drawn.
    pub(super) fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let Some((level, _)) = self.level else {
            return;
        };
        let area = area(context);
        self.under.resize((area.w * area.h) as usize, WHITE);
        rows(canvas, area, &mut self.under, false);
        paint(canvas, context, area, level);
    }

    /// Changes only the box on the page that is there, and says where. `None`
    /// if the page is to be drawn for another reason.
    pub(super) fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Option<Rect> {
        if !std::mem::take(&mut self.alone) {
            return None;
        }
        let area = area(context);
        if self.under.len() == (area.w * area.h) as usize {
            rows(canvas, area, &mut self.under, true);
        }
        self.under.clear();
        self.draw(canvas, context);
        Some(area)
    }
}

fn paint(canvas: &mut Canvas, context: &mut Context, area: Rect, level: u8) {
    let line = context.metrics.scale(BOX_LINE).max(1);
    canvas.fill(area, BLACK);
    let inside = Rect::new(
        area.x + line,
        area.y + line,
        area.w - 2 * line,
        area.h - 2 * line,
    );
    canvas.fill(inside, WHITE);
    let style = context.style(BOX_TEXT_PX);
    context.fonts.label_centred(
        canvas,
        &level.to_string(),
        style,
        area.x + area.w / 2,
        area.y + area.h * BASELINE_THIRDS.0 / BASELINE_THIRDS.1,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(light: &EdgeLight) -> Option<i32> {
        light.waiting.as_ref().map(|w| w.steps)
    }

    #[test]
    fn steps_add_up_on_one_page_and_are_dropped() {
        let mut light = EdgeLight::default();
        light.keep(4, 7);
        light.keep(-1, 7);
        assert_eq!(steps(&light), Some(3));
        // Another page starts afresh.
        light.keep(2, 8);
        assert_eq!(steps(&light), Some(2));
        light.expire();
        assert_eq!(steps(&light), Some(2), "the answer may still come");
        // Sleep, another screen and a turned page.
        light.forget();
        assert_eq!(steps(&light), None);
        light.keep(2, 8);
        let long_ago = Instant::now().checked_sub(ANSWER_WAIT).unwrap();
        light.waiting.as_mut().unwrap().since = long_ago;
        light.expire();
        assert_eq!(steps(&light), None, "no answer came");
    }
}
