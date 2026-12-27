//! One book: cover, title, author and description.

use crate::canvas::{Canvas, DARK, Rect};
use crate::library::{Card, Info};
use crate::screens::library::title_cover;
use crate::screens::{Context, Outcome, Screen, back_area, back_arrow, exit_area, header};

pub struct Details {
    index: usize,
    /// The cover is still to be read.
    pending: bool,
}

impl Details {
    pub fn new(index: usize) -> Self {
        Details {
            index,
            pending: false,
        }
    }

    fn cover_area(context: &Context) -> Rect {
        let layout = context.layout;
        // A third of the height, so the description has room on every screen.
        let height = (layout.key.height * 3 / 8).max(3);
        let width = height * 2 / 3;
        Rect::new(
            (layout.key.width - width) / 2,
            layout.header() + layout.scale(30),
            width,
            width * 3 / 2,
        )
    }

    fn draw_cover(canvas: &mut Canvas, context: &mut Context, card: &Card) {
        let area = Self::cover_area(context);
        match &card.cover {
            Some(pixels) => canvas.image(area.x, area.y, area.w as u32, pixels),
            None => title_cover(canvas, context, area, &card.info),
        }
        canvas.frame(area, 1, DARK);
    }

    /// Title, author and description under the cover.
    fn draw_text(&self, canvas: &mut Canvas, context: &mut Context, info: &Info) {
        let layout = context.layout;
        let cover = Self::cover_area(context);
        let (left, width) = (layout.margin(), layout.key.width - 2 * layout.margin());
        let bottom = layout.key.height - layout.scale(30);
        let top = cover.y + cover.h + layout.scale(24);
        canvas.fill(
            Rect::new(0, top, layout.key.width, layout.key.height - top),
            crate::canvas::WHITE,
        );
        let style = context.style(44).bold();
        // The whole title, which the grid cuts short.
        let mut y = context.fonts.paragraph(
            canvas,
            &info.title,
            style,
            (left, top),
            width,
            top + (bottom - top) / 2,
            true,
        );
        let style = context.style(32).ink(DARK);
        y = context.fonts.paragraph_lines(
            canvas,
            &info.authors,
            style,
            (left, y + layout.scale(8)),
            width,
            2,
            true,
        );
        if let Some(description) = context.library.description(self.index) {
            let style = context.style(30);
            context.fonts.paragraph(
                canvas,
                &description,
                style,
                (left, y + layout.scale(30)),
                width,
                bottom,
                false,
            );
        }
    }
}

impl Screen for Details {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        header(canvas, context, "", 0);
        back_arrow(canvas, &layout);
        self.pending = false;
        if !context.library.exists(self.index) {
            let style = context.style(36);
            context.fonts.label_centred(
                canvas,
                "This book is no longer there.",
                style,
                layout.key.width / 2,
                layout.key.height * 2 / 5,
            );
            return;
        }
        let area = Self::cover_area(context);
        let size = (area.w as usize, area.h as usize);
        let card = context.library.cached(self.index, size).unwrap_or_else(|| {
            self.pending = true;
            Card {
                info: context.library.name_only(self.index),
                cover: None,
            }
        });
        Self::draw_cover(canvas, context, &card);
        if !self.pending {
            self.draw_text(canvas, context, &card.info);
        }
    }

    fn busy(&self) -> bool {
        self.pending
    }

    fn work(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.pending = false;
        let area = Self::cover_area(context);
        let size = (area.w as usize, area.h as usize);
        if let Some(card) = context.library.card(self.index, size) {
            Self::draw_cover(canvas, context, &card);
            self.draw_text(canvas, context, &card.info);
        }
        vec![context.whole()]
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        if exit_area(&context.layout).contains(x, y) {
            Outcome::Exit
        } else if back_area(&context.layout).contains(x, y) {
            Outcome::Back
        } else {
            Outcome::Nothing
        }
    }
}
