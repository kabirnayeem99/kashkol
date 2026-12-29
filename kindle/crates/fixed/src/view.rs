//! Which part of a page fills the screen: the whole of it, or its width in
//! steps from top to bottom; and where its white margins end.

/// A part of a page in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Area {
    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }
}

/// The left, top, right and bottom of an area.
const SIDES: usize = 4;

impl From<[f32; SIDES]> for Area {
    fn from([left, top, right, bottom]: [f32; SIDES]) -> Area {
        Area {
            left,
            top,
            right,
            bottom,
        }
    }
}

/// How a screen is filled from a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Pixels a point.
    pub scale: f32,
    /// The point of the page at the screen's top left corner.
    pub from: (f32, f32),
}

/// No page is enlarged more than this.
const MOST: f32 = 40.0;
/// What two steps down a page share, as a part of the screen.
const OVERLAP: f32 = 0.05;
/// More steps than any page to be read needs.
const STEPS: u32 = 200;

/// The views of `part` on a screen of `width` x `height`, in reading order.
pub fn views(part: Area, width: u32, height: u32, by_width: bool) -> Vec<View> {
    let (w, h) = (width as f32, height as f32);
    let (pw, ph) = (part.width().max(1.0), part.height().max(1.0));
    let fit = (w / pw).min(h / ph);
    let scale = if by_width { w / pw } else { fit }.min(MOST);
    let (seen_w, seen_h) = (w / scale, h / scale);
    let x = part.left - (seen_w - pw) / 2.0;
    // Half a pixel over is not a step.
    const HALF_PIXEL: f32 = 0.5;
    if ph <= seen_h + HALF_PIXEL / scale {
        let y = part.top - (seen_h - ph) / 2.0;
        return vec![View {
            scale,
            from: (x, y),
        }];
    }
    let further = ph - seen_h;
    let steps = ((further / (seen_h * (1.0 - OVERLAP))).ceil() as u32 + 1).min(STEPS);
    (0..steps)
        .map(|i| View {
            scale,
            // Full steps, and the last one ends at the foot.
            from: (
                x,
                part.top + further.min(i as f32 * seen_h * (1.0 - OVERLAP)),
            ),
        })
        .collect()
}

/// Greys lighter than this are paper.
const PAPER: u8 = 230;
/// A trimmed page keeps at least this part of each side, so that a page with a
/// line or two is not blown up.
const LEAST: f32 = 0.5;
/// Left around what is printed, as a part of the page's width.
const AIR: f32 = 0.01;

/// What is printed on `page`, from a small drawing of it, `width` x `height`
/// greys. A single dark pixel in a line is dust.
pub fn printed(page: Area, pixels: &[u8], width: usize, height: usize) -> Area {
    if width == 0 || pixels.len() != width * height {
        return page;
    }
    let mut columns = vec![0u32; width];
    let (mut top, mut bottom) = (height, 0);
    for (y, row) in pixels.chunks_exact(width).enumerate() {
        let mut dark = 0;
        for (x, &pixel) in row.iter().enumerate() {
            if pixel < PAPER {
                columns[x] += 1;
                dark += 1;
            }
        }
        if dark > 1 {
            top = top.min(y);
            bottom = y + 1;
        }
    }
    let left = columns.iter().position(|&n| n > 1);
    let right = columns.iter().rposition(|&n| n > 1);
    let (Some(left), Some(right)) = (left, right) else {
        return page;
    };
    if top >= bottom {
        return page;
    }
    let air = page.width() * AIR;
    let along = |start: f32, length: f32, from: usize, to: usize, of: usize| {
        let mut a = start + length * from as f32 / of as f32 - air;
        let mut b = start + length * to as f32 / of as f32 + air;
        // Grown evenly to the least, kept on the page.
        let lack = (length * LEAST - (b - a)).max(0.0) / 2.0;
        (a, b) = (a - lack, b + lack);
        let over = (start - a).max(0.0) - (b - (start + length)).max(0.0);
        ((a + over).max(start), (b + over).min(start + length))
    };
    let (l, r) = along(page.left, page.width(), left, right + 1, width);
    let (t, b) = along(page.top, page.height(), top, bottom, height);
    Area {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

/// Whether a drawn page is mostly greys, as a photograph or a scan is.
pub fn greys(pixels: &[u8]) -> bool {
    const BETWEEN: std::ops::Range<u8> = 32..224;
    /// Mostly greys is more than one pixel in this many.
    const ONE_IN: usize = 4;
    let between = pixels.iter().filter(|&&p| BETWEEN.contains(&p)).count();
    between * ONE_IN > pixels.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: Area = Area {
        left: 0.0,
        top: 0.0,
        right: 600.0,
        bottom: 800.0,
    };

    #[test]
    fn a_whole_page_is_centred() {
        let got = views(PAGE, 1000, 1000, false);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].scale, 1.25);
        assert_eq!(got[0].from, (-100.0, 0.0));
    }

    #[test]
    fn page_width_steps_down_with_an_overlap_and_ends_at_the_foot() {
        let got = views(PAGE, 1200, 1000, true);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].from, (0.0, 0.0));
        // The second ends where the page ends.
        assert_eq!(got[1].from, (0.0, 300.0));
        let tall = views(PAGE, 1200, 500, true);
        for pair in tall.windows(2) {
            let step = pair[1].from.1 - pair[0].from.1;
            assert!(step > 0.0 && step <= 250.0 * 0.951, "{step}");
        }
        assert_eq!(tall.last().unwrap().from.1, 550.0);
        assert_eq!(views(PAGE, 600, 800, true).len(), 1);
    }

    #[test]
    fn margins_are_cut_to_what_is_printed() {
        let (w, h) = (60, 80);
        let mut pixels = vec![255; w * h];
        for y in 10..70 {
            for x in 6..54 {
                pixels[y * w + x] = 0;
            }
        }
        // Dust in the corner.
        pixels[0] = 0;
        let got = printed(PAGE, &pixels, w, h);
        assert_eq!((got.left, got.right), (54.0, 546.0));
        assert_eq!((got.top, got.bottom), (94.0, 706.0));
    }

    #[test]
    fn a_blank_page_and_a_page_with_one_line_are_not_blown_up() {
        let (w, h) = (60, 80);
        let mut pixels = vec![255; w * h];
        assert_eq!(printed(PAGE, &pixels, w, h), PAGE);
        for x in 25..35 {
            pixels[w + x] = 0;
            pixels[2 * w + x] = 0;
        }
        let got = printed(PAGE, &pixels, w, h);
        assert_eq!(got.width(), 300.0);
        assert_eq!((got.top, got.height()), (0.0, 400.0));
        assert!(!greys(&pixels));
        assert!(greys(&[128; 100]));
    }
}
