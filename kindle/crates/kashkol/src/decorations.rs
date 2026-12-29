//! The `ornament` crate's drawings as the app uses them: a cover for a book
//! without one, the star at the end of a chapter, and pictures drawn once and
//! kept.

use std::fs;
use std::path::Path;

use replace_file::{Leftover, Safety, replace};

use crate::canvas::{Canvas, MIDDLE_GREY, Rect, WHITE};
use crate::cover_cache;
use crate::picture::{self, Grey};
use crate::text::{Fonts, Placing, Style};

// A drawn cover's words: how many sizes go across it, the height of a line
// and where its letters stand, both in sizes
const TITLE_ACROSS: f32 = 9.0;
const AUTHOR_ACROSS: f32 = 13.0;
const LINE_HEIGHT: f32 = 1.35;
const BASELINE: f32 = 0.35;
const MOST_TITLE_LINES: i32 = 4;
/// How much larger a small cover is drawn before it is made small
const DRAWN_LARGER: usize = 4;
// The chapter star: it needs a sixth of the page empty and is a third as wide
const STAR_ROOM_PART: usize = 6;
const STAR_WIDTH_PART: usize = 3;

/// The picture kept in `folder` under `name`, or drawn now and kept there. A
/// folder that cannot be written only means drawing it again.
pub fn kept(
    folder: Option<&Path>,
    name: &str,
    length: usize,
    draw: impl FnOnce() -> Vec<u8>,
) -> Vec<u8> {
    let file = folder.map(|f| f.join(name));
    if let Some(pixels) = file.as_deref().and_then(|f| read(f, length)) {
        return pixels;
    }
    let pixels = draw();
    if let Some(file) = file {
        store(&file, &pixels);
    }
    pixels
}

/// A kept picture of exactly `length` pixels.
pub fn read(file: &Path, length: usize) -> Option<Vec<u8>> {
    if fs::metadata(file).ok()?.len() != length as u64 {
        return None;
    }
    fs::read(file).ok().filter(|p| p.len() == length)
}

/// Writes beside and renames, so that a half-written picture is never read.
pub fn store(file: &Path, pixels: &[u8]) {
    let part = file.with_extension("part");
    if let Some(folder) = file.parent() {
        let _ = fs::create_dir_all(folder);
    }
    // It can be drawn again, so a failure is not told.
    let _ = replace(file, &part, Safety::Cache, Leftover::Removed, pixels);
}

/// A cover for a book without a picture: an ornament with its title and
/// author, `width` x `height` grey pixels.
pub fn cover(
    fonts: &mut Fonts,
    title: &str,
    author: &str,
    (width, height): (usize, usize),
) -> Vec<u8> {
    let mut canvas = Canvas::new(width as i32, height as i32);
    let variation = ornament::cover_variation(title);
    ornament::draw_cover(&mut canvas.pixels, width, height, variation);
    let area = ornament::text_rect(width, height);
    let area = Rect::new(
        area.x as i32,
        area.y as i32,
        area.width as i32,
        area.height as i32,
    );
    if area.w <= 0 || area.h <= 0 {
        return canvas.pixels;
    }
    let grey = variation.text_grey();
    let large = Style::own(width as f32 / TITLE_ACROSS).bold().ink(grey);
    let small = Style::own(width as f32 / AUTHOR_ACROSS).ink(grey);
    let step = |style: Style| (LINE_HEIGHT * style.px) as i32;
    let writers = if author.is_empty() {
        Vec::new()
    } else {
        fonts.wrap(author, small, area.w as f32, 2)
    };
    // With a gap above them.
    let gap = step(small) / 2;
    let author_height = if writers.is_empty() {
        0
    } else {
        gap + writers.len() as i32 * step(small)
    };
    let room = ((area.h - author_height) / step(large)).clamp(1, MOST_TITLE_LINES);
    let lines = fonts.wrap(title, large, area.w as f32, room as usize);
    let tall = lines.len() as i32 * step(large) + author_height;
    let mut y = area.y + (area.h - tall).max(0) / 2;
    let middle = area.x as f32 + area.w as f32 / 2.0;
    for line in &lines {
        let base = y as f32 + step(large) as f32 / 2.0 + BASELINE * large.px;
        fonts.paint(&mut canvas, line, middle - line.width / 2.0, base, large);
        y += step(large);
    }
    y += gap;
    for line in &writers {
        let base = y as f32 + step(small) as f32 / 2.0 + BASELINE * small.px;
        fonts.paint(&mut canvas, line, middle - line.width / 2.0, base, small);
        y += step(small);
    }
    canvas.pixels
}

/// [`cover`], kept in `folder` for the next time.
/// The pattern of a book's cover without words, for one too small to read.
pub fn title_cover_art(
    folder: Option<&Path>,
    title: &str,
    (width, height): (usize, usize),
) -> Vec<u8> {
    let hash = cover_cache::hash(&[title.as_bytes()]);
    let name = format!("art-{hash:016x}-{width}x{height}.grey");
    kept(folder, &name, width * height, || {
        // Drawn large and made small: drawn small, little but the frame is left.
        let (w, h) = (width * DRAWN_LARGER, height * DRAWN_LARGER);
        let mut pixels = vec![WHITE; w * h];
        ornament::draw_cover(&mut pixels, w, h, ornament::cover_variation(title));
        let large = Grey {
            width: w,
            height: h,
            pixels,
        };
        picture::cover(&large, width, height)
    })
}

pub fn title_cover(
    folder: Option<&Path>,
    fonts: &mut Fonts,
    title: &str,
    author: &str,
    size: (usize, usize),
) -> Vec<u8> {
    let name = title_cover_name(title, author, size);
    kept(folder, &name, size.0 * size.1, || {
        cover(fonts, title, author, size)
    })
}

fn title_cover_name(title: &str, author: &str, size: (usize, usize)) -> String {
    let hash = cover_cache::hash(&[title.as_bytes(), author.as_bytes()]);
    format!("cover-{hash:016x}-{}x{}.grey", size.0, size.1)
}

/// A [`title_cover`] already drawn and kept; nothing is drawn here.
pub fn kept_title_cover(
    folder: Option<&Path>,
    title: &str,
    author: &str,
    size: (usize, usize),
) -> Option<Vec<u8>> {
    let file = folder?.join(title_cover_name(title, author, size));
    read(&file, size.0 * size.1)
}

/// Draws the chapter star in the empty foot of a chapter's last page, if at
/// least a sixth of the page is empty there. True if it was drawn.
pub fn chapter_star(page: &mut [u8], width: usize, height: usize) -> bool {
    if width == 0 || page.len() < width * height {
        return false;
    }
    let paper = page[width * height - 1];
    let used = page[..width * height]
        .chunks_exact(width)
        .rposition(|row| row.iter().any(|&p| p != paper))
        .map_or(0, |row| row + 1);
    let free = height - used;
    if used == 0 || free < height / STAR_ROOM_PART {
        return false;
    }
    let wide = width / STAR_WIDTH_PART;
    let high = ornament::chapter_end_height(wide).min(free);
    let mut star = vec![WHITE; wide * high];
    ornament::draw_chapter_end(&mut star, wide, high);
    let (left, top) = ((width - wide) / 2, used + (free - high) / 2);
    let night = paper < MIDDLE_GREY;
    for (y, row) in star.chunks_exact(wide).enumerate() {
        let from = (top + y) * width + left;
        for (pixel, &ink) in page[from..from + wide].iter_mut().zip(row) {
            if ink != WHITE {
                *pixel = if night { !ink } else { ink };
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::BLACK;

    #[test]
    fn the_star_is_drawn_only_where_a_sixth_of_the_page_is_empty() {
        let (width, height) = (600, 600);
        for (paper, ink) in [(WHITE, BLACK), (BLACK, WHITE)] {
            let mut page = vec![paper; width * height];
            page[..width * 501].fill(ink);
            assert!(!chapter_star(&mut page, width, height));
            let mut page = vec![paper; width * height];
            page[..width * 300].fill(ink);
            assert!(chapter_star(&mut page, width, height));
            assert!(page[width * 300..].contains(&ink));
        }
        assert!(!chapter_star(
            &mut vec![WHITE; width * height],
            width,
            height
        ));
    }

    #[test]
    fn a_picture_is_drawn_once_and_a_broken_one_again() {
        let folder = std::env::temp_dir().join(format!("kashkol-kept-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let first = kept(Some(&folder), "a.grey", 4, || vec![1; 4]);
        let second = kept(Some(&folder), "a.grey", 4, || vec![2; 4]);
        assert_eq!((first, second), (vec![1; 4], vec![1; 4]));
        fs::write(folder.join("a.grey"), [0]).unwrap();
        assert_eq!(kept(Some(&folder), "a.grey", 4, || vec![3; 4]), [3; 4]);
        assert_eq!(kept(None, "a.grey", 4, || vec![4; 4]), [4; 4]);
        let _ = fs::remove_dir_all(folder);
    }
}
