//! Text with basic formatting, for book descriptions, articles and dictionary
//! entries: the one type and the one way it is laid out.
//!
//! Each paragraph runs its own way. Bangla and Urdu have no italics and are
//! drawn upright; Urdu has no bold face and is thickened a little.

use std::ops::Range;
use std::rc::Rc;

use crate::canvas::{BLACK, PALE, Rect};
use crate::screens::Block;
use crate::text::{Fonts, Line, Style};
use crate::widgets::{Kind, Node, ScreenSize};

pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
pub const UNDERLINE: u8 = 4;
pub const SUPERSCRIPT: u8 = 8;
pub const SUBSCRIPT: u8 = 16;
/// On a word card: Urdu as large as on a page, see [`crate::text`].
pub const LARGE_URDU: u8 = 32;

/// The size of running text, and of a heading, which is only a little larger.
const TEXT: i32 = 36;
const HEADING: i32 = 40;
/// The sizes of text and headings on a card, larger than on a page of text.
const LARGE: (i32, i32) = (48, 60);

/// Some words in one style: any of the flags above.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub style: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Text,
    Heading,
    /// A list item; `depth` 0 is the outermost list.
    Bullet {
        depth: u8,
    },
    Numbered {
        number: u32,
        depth: u8,
    },
    Quote,
    /// A dividing line; it has no runs.
    Divider,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paragraph {
    pub sort: Sort,
    pub runs: Vec<Run>,
}

/// Unformatted text, a paragraph a line.
pub fn plain(text: &str) -> Vec<Paragraph> {
    text.lines()
        .map(|line| Paragraph {
            sort: Sort::Text,
            runs: vec![Run {
                text: line.to_owned(),
                style: 0,
            }],
        })
        .collect()
}

/// A paragraph's words in one string, and where each style ends.
#[derive(Debug, PartialEq, Eq, Default)]
pub struct Flat {
    pub text: String,
    pub spans: Vec<(usize, u8)>,
}

/// Joins the runs, with single spaces and none at the ends.
fn flatten(runs: &[Run]) -> Flat {
    let mut flat = Flat::default();
    let mut space = false;
    for run in runs {
        let start = flat.text.len();
        for c in run.text.chars() {
            if c.is_whitespace() {
                space = !flat.text.is_empty();
                continue;
            }
            if space {
                flat.text.push(' ');
                // The space before a run keeps the style of what it follows.
                if flat.text.len() == start + 1
                    && let Some(last) = flat.spans.last_mut()
                {
                    last.0 = flat.text.len();
                }
                space = false;
            }
            flat.text.push(c);
        }
        match flat.spans.last_mut() {
            Some(last) if last.1 == run.style => last.0 = flat.text.len(),
            _ => flat.spans.push((flat.text.len(), run.style)),
        }
    }
    flat
}

/// One line of the text, or a divider, before it has a place.
struct Row {
    sort: Sort,
    flat: Rc<Flat>,
    range: Range<usize>,
    px: i32,
    rtl: bool,
    first: bool,
    gap: i32,
    high: i32,
}

/// How far a quote's words and a list's are set in, how much further for each
/// list inside another, and how deep that goes.
const QUOTE_IN: i32 = 48;
const LIST_IN: i32 = 56;
const NESTED_IN: i32 = 44;
const DEEPEST: u8 = 3;
/// The room above a paragraph, and between two items of a list.
const ITEM_GAP: i32 = 6;
const PARAGRAPH_GAP: i32 = 18;
/// The height of the space around a dividing line, its part of the width and
/// its thickness.
const DIVIDER_HIGH: i32 = 56;
const DIVIDER_PART: i32 = 3;
const DIVIDER_THICK: i32 = 4;
/// The bar beside a quote, never thinner than this many of the screen's pixels.
const QUOTE_BAR: i32 = 8;
const QUOTE_BAR_LEAST: i32 = 2;
/// A line is at least this many times its text's size high, and as guessed
/// before it is laid out this many hundredths.
const LINE_APART: f32 = 1.35;
const LINE_HUNDREDTHS: i32 = 135;
const HUNDRED: i32 = 100;

/// Where a row's words may go, from its left edge and width.
fn column(screen_size: ScreenSize, sort: Sort, rtl: bool, x: i32, width: i32) -> (i32, i32) {
    let indent = match sort {
        Sort::Quote => screen_size.s(QUOTE_IN),
        Sort::Bullet { depth } | Sort::Numbered { depth, .. } => {
            screen_size.s(LIST_IN) + i32::from(depth.min(DEEPEST)) * screen_size.s(NESTED_IN)
        }
        _ => 0,
    };
    let left = if rtl { x } else { x + indent };
    (left, width - indent)
}

fn style_of(screen_size: ScreenSize, sort: Sort) -> (i32, Style) {
    sized(screen_size, sort, (TEXT, HEADING))
}

fn sized(screen_size: ScreenSize, sort: Sort, (text, heading): (i32, i32)) -> (i32, Style) {
    if sort == Sort::Heading {
        (heading, screen_size.text(heading).bold())
    } else {
        (text, screen_size.text(text))
    }
}

/// Ends the line at `range` with an ellipsis, taking words off until it fits.
fn ellipsis(
    fonts: &mut Fonts,
    flat: &Flat,
    range: Range<usize>,
    style: Style,
    width: f32,
) -> (Flat, Range<usize>, Line) {
    let mut end = range.end;
    loop {
        let text = format!("{}…", &flat.text[..end]);
        let last = flat.spans.iter().find(|s| end.max(1) - 1 < s.0);
        let bits = last.map_or(0, |s| s.1);
        let mut spans: Vec<_> = flat
            .spans
            .iter()
            .take_while(|s| s.0 < end)
            .copied()
            .collect();
        spans.push((text.len(), bits));
        let cut = range.start..text.len();
        let line = fonts.flat_line(&text, &spans, cut.clone(), style);
        if line.width <= width || end <= range.start {
            return (Flat { text, spans }, cut, line);
        }
        end = match flat.text[range.start..end].rfind(' ') {
            Some(space) => range.start + space,
            None => {
                let last = flat.text[range.start..end].chars().next_back();
                end - last.map_or(1, char::len_utf8)
            }
        };
    }
}

/// The lines of one paragraph, after one of sort `before`.
fn paragraph_rows(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    paragraph: &Paragraph,
    before: Option<Sort>,
    width: i32,
    sizes: (i32, i32),
) -> Vec<Row> {
    let sort = paragraph.sort;
    let list = |s| matches!(s, Sort::Bullet { .. } | Sort::Numbered { .. });
    let gap = match before {
        None => 0,
        Some(last) if list(last) && list(sort) => screen_size.s(ITEM_GAP),
        Some(_) => screen_size.s(PARAGRAPH_GAP),
    };
    let flat = Rc::new(flatten(&paragraph.runs));
    if sort == Sort::Divider {
        // Never at the top, and never two together.
        let wanted = before.is_some_and(|s| s != Sort::Divider);
        let row = Row {
            sort,
            flat,
            range: 0..0,
            px: TEXT,
            rtl: false,
            first: true,
            gap: 0,
            high: screen_size.s(DIVIDER_HIGH),
        };
        return wanted.then_some(row).into_iter().collect();
    }
    if flat.text.is_empty() {
        return Vec::new();
    }
    let (px, style) = sized(screen_size, sort, sizes);
    let (_, free) = column(screen_size, sort, false, 0, width);
    let lines = fonts.wrap_flat(&flat.text, &flat.spans, style, free.max(1) as f32);
    let rows = lines.into_iter().enumerate().map(|(i, line)| Row {
        sort,
        flat: flat.clone(),
        range: line.range.clone(),
        px,
        rtl: line.rtl,
        first: i == 0,
        gap: if i == 0 { gap } else { 0 },
        high: line.height.max(LINE_APART * style.px).ceil() as i32,
    });
    rows.collect()
}

fn rows(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    paragraphs: &[Paragraph],
    width: i32,
    limit: usize,
) -> (Vec<Row>, bool) {
    let mut rows: Vec<Row> = Vec::new();
    let mut before = None;
    for paragraph in paragraphs {
        let more = paragraph_rows(
            screen_size,
            fonts,
            paragraph,
            before,
            width,
            (TEXT, HEADING),
        );
        if !more.is_empty() {
            before = Some(paragraph.sort);
        }
        rows.extend(more);
        if rows.len() > limit {
            break;
        }
    }
    let cut = rows.len() > limit;
    if cut {
        rows.truncate(limit);
        while rows.last().is_some_and(|r| r.sort == Sort::Divider) {
            rows.pop();
        }
    }
    (rows, cut)
}

/// A long text such as an article, laid out only near what is on the screen: a
/// screenful before the line `top` and two from it. Elsewhere lines are places
/// without nodes, counted from what was seen before or guessed from the
/// length, so that the scroll bar stays right. `counts` remembers the lines of
/// each paragraph; keep it with the text and empty it if the width changes.
/// Returns a block a line, and the paragraphs that were laid out.
#[allow(clippy::too_many_arguments)]
pub fn window(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    paragraphs: &[Paragraph],
    x: i32,
    width: i32,
    counts: &mut Vec<u16>,
    top: usize,
    view: i32,
) -> (Vec<Block>, Range<usize>) {
    let sizes = (TEXT, HEADING);
    window_sized(
        screen_size,
        fonts,
        paragraphs,
        x,
        width,
        counts,
        top,
        view,
        sizes,
    )
}

/// As [`window`], in the larger sizes of a card.
#[allow(clippy::too_many_arguments)]
pub fn window_large(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    paragraphs: &[Paragraph],
    x: i32,
    width: i32,
    counts: &mut Vec<u16>,
    top: usize,
    view: i32,
) -> (Vec<Block>, Range<usize>) {
    window_sized(
        screen_size,
        fonts,
        paragraphs,
        x,
        width,
        counts,
        top,
        view,
        LARGE,
    )
}

/// As [`window`], with text and headings of the sizes given.
#[allow(clippy::too_many_arguments)]
pub fn window_sized(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    paragraphs: &[Paragraph],
    x: i32,
    width: i32,
    counts: &mut Vec<u16>,
    top: usize,
    view: i32,
    sizes: (i32, i32),
) -> (Vec<Block>, Range<usize>) {
    counts.resize(paragraphs.len(), u16::MAX);
    let line = screen_size.s(sizes.0 * LINE_HUNDREDTHS / HUNDRED).max(1);
    let screen = (view / line).max(1) as usize;
    let near = top.saturating_sub(screen)..top + 2 * screen;
    let mut blocks = Vec::new();
    let mut before = None;
    let mut laid = paragraphs.len()..0;
    for (i, (paragraph, count)) in paragraphs.iter().zip(counts).enumerate() {
        let guess = if *count == u16::MAX {
            let letters: usize = paragraph.runs.iter().map(|r| r.text.chars().count()).sum();
            let wide = letters * screen_size.s(sizes.0 / 2).max(1) as usize;
            let least = usize::from(letters > 0 || paragraph.sort == Sort::Divider);
            wide.div_ceil(width.max(1) as usize).max(least)
        } else {
            usize::from(*count)
        };
        let from = blocks.len();
        if from < near.end && from + guess > near.start {
            let rows = paragraph_rows(screen_size, fonts, paragraph, before, width, sizes);
            *count = rows.len().min(usize::from(u16::MAX) - 1) as u16;
            if !rows.is_empty() {
                before = Some(paragraph.sort);
            }
            blocks.extend(
                rows.into_iter()
                    .map(|row| placed(screen_size, row, x, width)),
            );
            laid = laid.start.min(i)..i + 1;
        } else {
            if guess > 0 {
                before = Some(paragraph.sort);
            }
            blocks.extend((0..guess).map(|_| Block {
                height: line,
                nodes: Vec::new(),
            }));
        }
    }
    (blocks, laid.start.min(laid.end)..laid.end)
}

/// The text as one [`Block`] a line between `x` and `x + width`, so that long
/// text scrolls by lines. With a `limit` it ends after that many lines, the last
/// with an ellipsis; the second value says that it did.
pub fn blocks(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    paragraphs: &[Paragraph],
    x: i32,
    width: i32,
    limit: Option<usize>,
) -> (Vec<Block>, bool) {
    let (mut rows, cut) = rows(
        screen_size,
        fonts,
        paragraphs,
        width,
        limit.unwrap_or(usize::MAX),
    );
    if cut && let Some(row) = rows.last_mut() {
        let (_, style) = style_of(screen_size, row.sort);
        let (_, free) = column(screen_size, row.sort, false, 0, width);
        let (flat, range, _) = ellipsis(fonts, &row.flat, row.range.clone(), style, free as f32);
        row.flat = Rc::new(flat);
        row.range = range;
    }
    let blocks = rows
        .into_iter()
        .map(|row| placed(screen_size, row, x, width))
        .collect();
    (blocks, cut)
}

/// A line with its quote bar or list marker.
fn placed(screen_size: ScreenSize, row: Row, x: i32, width: i32) -> Block {
    let (left, free) = column(screen_size, row.sort, row.rtl, x, width);
    let height = row.gap + row.high;
    let at = |x, w| Rect::new(x, row.gap, w, row.high);
    let words = |flat, range| Kind::Rich {
        flat,
        range,
        px: row.px,
        bold: row.sort == Sort::Heading,
        rtl: row.rtl,
    };
    let mut nodes = Vec::new();
    match row.sort {
        Sort::Divider => {
            let wide = width / DIVIDER_PART;
            let thick = screen_size.s(DIVIDER_THICK).max(1);
            let line = Rect::new(x + (width - wide) / 2, row.high / 2, wide, thick);
            nodes.push(Node::new(line, Kind::Fill(PALE)));
        }
        sort => {
            if sort == Sort::Quote {
                let thick = screen_size.s(QUOTE_BAR).max(QUOTE_BAR_LEAST);
                let edge = if row.rtl { x + width - thick } else { x };
                // Unbroken from line to line.
                let top = if row.first { row.gap } else { 0 };
                let bar = Rect::new(edge, top, thick, height - top);
                nodes.push(Node::new(bar, Kind::Fill(BLACK)));
            }
            let marker = match sort {
                Sort::Bullet { .. } => Some("•".to_owned()),
                Sort::Numbered { number, .. } => Some(format!("{number}.")),
                _ => None,
            };
            if let Some(marker) = marker.filter(|_| row.first) {
                let wide = screen_size.s(LIST_IN);
                let beside = if row.rtl { left + free } else { left - wide };
                let flat = Flat {
                    spans: vec![(marker.len(), 0)],
                    text: marker,
                };
                let range = 0..flat.text.len();
                nodes.push(Node::new(at(beside, wide), words(Rc::new(flat), range)));
            }
            let kind = words(row.flat, row.range);
            nodes.push(Node::new(at(left, free), kind));
        }
    }
    Block { height, nodes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_join_with_single_spaces_and_keep_their_styles() {
        let run = |text: &str, style| Run {
            text: text.into(),
            style,
        };
        let flat = flatten(&[run("  a  ", 0), run("b ", BOLD), run("\n c", BOLD)]);
        assert_eq!(flat.text, "a b c");
        assert_eq!(flat.spans, [(2, 0), (5, BOLD)]);
        let flat = flatten(&[run("a ", BOLD), run("b c d", 0)]);
        assert_eq!(flat.spans, [(2, BOLD), (7, 0)]);
    }
}
