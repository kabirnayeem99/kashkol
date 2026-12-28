//! A book's cover, or the stand-in drawn for one that has none.

use super::theirs;
use crate::canvas::{BLACK, Canvas, Rect, WHITE};
use crate::cover_cache::{BookPreview, TitleAndAuthors};
use crate::decorations;
use crate::screens::{Context, draw_with_ui};

/// The stand-in for a book without a cover: an ornament with the title and
/// author, drawn once and kept in the cache.
pub fn title_cover(canvas: &mut Canvas, context: &mut Context, area: Rect, info: &TitleAndAuthors) {
    let size = (area.w.max(0) as usize, area.h.max(0) as usize);
    let cache = context.shared.sources.cache.clone();
    let pixels = decorations::title_cover(
        cache.as_deref(),
        context.fonts,
        &info.title,
        &info.authors,
        size,
    );
    canvas.image(area.x, area.y, size.0 as u32, &pixels);
}

/// Rounds off a cover: paper outside the corners, and the design's line.
pub(super) fn round_cover(canvas: &mut Canvas, context: &mut Context, area: Rect) {
    let metrics = context.metrics;
    // A small cover has a thinner line.
    let small = area.w < metrics.scale(120);
    let radius = metrics.scale(if small { 6 } else { 8 });
    let border = metrics.scale(if small { 3 } else { 4 }).max(1);
    let half = radius as f32;
    for dy in 0..radius {
        for dx in 0..radius {
            if (half - dx as f32 - 0.5).hypot(half - dy as f32 - 0.5) <= half {
                continue;
            }
            for x in [area.x + dx, area.x + area.w - 1 - dx] {
                for y in [area.y + dy, area.y + area.h - 1 - dy] {
                    canvas.fill(Rect::new(x, y, 1, 1), WHITE);
                }
            }
        }
    }
    draw_with_ui(canvas, context.fonts, |c, _| {
        c.round_frame(theirs(area), radius, border, BLACK)
    });
}

/// A cover, or its stand-in, with a line around it. A stand-in is drawn anew
/// only if `make`: the first screen does not wait for them. False if one is
/// still to be drawn, and the frame is left empty.
pub(in crate::screens) fn draw_cover(
    canvas: &mut Canvas,
    context: &mut Context,
    area: Rect,
    preview: &BookPreview,
    make: bool,
) -> bool {
    let done = put_cover(canvas, context, area, preview, make);
    round_cover(canvas, context, area);
    done
}

/// The picture of a cover, or its stand-in, with nothing around it.
pub(in crate::screens) fn put_cover(
    canvas: &mut Canvas,
    context: &mut Context,
    area: Rect,
    preview: &BookPreview,
    make: bool,
) -> bool {
    canvas.fill(area, WHITE);
    let mut done = true;
    match &preview.cover {
        Some(pixels) => canvas.image(area.x, area.y, area.w as u32, pixels),
        None if make => title_cover(canvas, context, area, &preview.titles),
        None => {
            let size = (area.w.max(0) as usize, area.h.max(0) as usize);
            let cache = context.shared.sources.cache.as_deref();
            let (title, authors) = (&preview.titles.title, &preview.titles.authors);
            match decorations::kept_title_cover(cache, title, authors, size) {
                Some(pixels) => canvas.image(area.x, area.y, size.0 as u32, &pixels),
                None => done = false,
            }
        }
    }
    done
}
