use ornament::*;

const SIZES: [(usize, usize); 24] = [
    (1, 1),
    (1, 9),
    (9, 1),
    (2, 3),
    (5, 7),
    (11, 17),
    (31, 47),
    (60, 90),
    (69, 104),
    (70, 105),
    (99, 149),
    (100, 150),
    (119, 178),
    (120, 180),
    (214, 321),
    (259, 389),
    (260, 390),
    (280, 420),
    (281, 421),
    (420, 630),
    (500, 300),
    (300, 900),
    (4000, 2),
    (2, 4000),
];

fn cover(width: usize, height: usize, v: Variation) -> Vec<u8> {
    let mut buf = vec![123; width * height];
    draw_cover(&mut buf, width, height, v);
    buf
}

#[test]
fn covers_are_exactly_symmetric() {
    for (w, h) in SIZES {
        for v in Variation::ALL {
            let buf = cover(w, h, v);
            for y in 0..h {
                for x in 0..w {
                    let p = buf[y * w + x];
                    assert_eq!(p, buf[y * w + (w - 1 - x)], "{v:?} {w}x{h} {x},{y}");
                    assert_eq!(p, buf[(h - 1 - y) * w + x], "{v:?} {w}x{h} {x},{y}");
                }
            }
        }
    }
}

#[test]
fn nothing_is_drawn_where_the_text_goes() {
    let every = SIZES
        .into_iter()
        .chain((60..=440).step_by(7).map(|w| (w, w * 3 / 2)));
    for (w, h) in every {
        let r = text_rect(w, h);
        assert!(r.x + r.width <= w && r.y + r.height <= h, "{w}x{h} {r:?}");
        if w >= 60 && (w * 3).abs_diff(h * 2) <= 3 {
            assert!(r.width * 2 >= w && r.height * 4 >= h, "{w}x{h} {r:?}");
        }
        for v in Variation::ALL {
            let buf = cover(w, h, v);
            let mut greys =
                (r.y..r.y + r.height).flat_map(|y| buf[y * w + r.x..y * w + r.x + r.width].iter());
            if let Some(&first) = greys.next() {
                assert!(greys.all(|&g| g == first), "{v:?} {w}x{h}");
                assert!(first.abs_diff(v.text_grey()) >= 187, "{v:?} contrast");
            }
        }
    }
}

#[test]
fn a_title_keeps_its_cover_and_all_five_are_used() {
    assert_eq!(cover_variation("Emma"), cover_variation("Emma"));
    let mut seen = Vec::new();
    for i in 0..100 {
        let v = cover_variation(&format!("Volume {i}"));
        if !seen.contains(&v) {
            seen.push(v);
        }
    }
    assert_eq!(seen.len(), 5);
    cover_variation("");
}

#[test]
fn patterns_fill_any_screen_and_are_not_dark() {
    let screens = [(1, 1, 300), (7, 333, 0), (600, 800, 167), (1072, 1448, 300)];
    for pattern in Pattern::ALL {
        for (w, h, dpi) in screens {
            let mut buf = vec![1; w * h];
            draw_pattern(&mut buf, w, h, dpi, pattern);
            assert!(!buf.contains(&1), "{pattern:?} {w}x{h}");
            if w >= 600 {
                let ink: u64 = buf.iter().map(|&v| 255 - u64::from(v)).sum();
                let share = ink as f64 / (255 * w * h) as f64;
                assert!((0.05..0.25).contains(&share), "{pattern:?}: {share}");
            }
        }
        let mut buf = vec![0; 64 * 64];
        draw_pattern(&mut buf, 64, 64, u32::MAX, pattern);
    }
}

#[test]
fn a_larger_screen_shows_the_same_middle() {
    for pattern in Pattern::ALL {
        let (w, h) = (300, 400);
        let (big_w, big_h) = (900, 1200);
        let mut small = vec![0; w * h];
        let mut big = vec![0; big_w * big_h];
        draw_pattern(&mut small, w, h, 300, pattern);
        draw_pattern(&mut big, big_w, big_h, 300, pattern);
        for y in 0..h {
            let at = (y + (big_h - h) / 2) * big_w + (big_w - w) / 2;
            assert_eq!(&small[y * w..(y + 1) * w], &big[at..at + w], "{pattern:?}");
        }
    }
}

#[test]
fn the_chapter_ornament_is_symmetric_and_only_adds_ink() {
    for width in [0, 1, 5, 12, 40, 120, 281, 600] {
        let height = chapter_end_height(width);
        let mut buf = vec![255; width * height];
        draw_chapter_end(&mut buf, width, height);
        for y in 0..height.min(buf.len()) {
            for x in 0..width {
                let p = buf[y * width + x];
                let mirrored = buf[y * width + width - 1 - x];
                assert!(p.abs_diff(mirrored) <= 1, "{width}: {x},{y}");
            }
        }
        if width >= 40 {
            assert!(buf.contains(&0));
            assert_eq!(buf[0], 255);
        }
        let mut black = vec![0; width * height];
        draw_chapter_end(&mut black, width, height);
        assert!(black.iter().all(|&v| v == 0));
    }
}

#[test]
fn short_buffers_and_absurd_sizes_are_left_alone() {
    let mut buf = vec![9; 100];
    for (w, h) in [(0, 0), (11, 10), (usize::MAX, 2), (100_000, 1)] {
        draw_cover(&mut buf, w, h, Variation::White);
        draw_pattern(&mut buf, w, h, 300, Pattern::Ten);
        draw_chapter_end(&mut buf, w, h);
        text_rect(w, h);
        chapter_end_height(w);
    }
    assert!(buf.iter().all(|&v| v == 9));
}

const HASH: u64 = 15_341_995_715_490_773_132;

/// FNV-1a of the pixels. The same numbers must come out on every machine.
#[test]
fn the_pixels_are_the_same_everywhere() {
    let hash = |buf: &[u8]| {
        buf.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
    };
    let mut all = Vec::new();
    for v in Variation::ALL {
        all.extend(cover(280, 420, v));
    }
    for pattern in Pattern::ALL {
        let mut buf = vec![0; 536 * 724];
        draw_pattern(&mut buf, 536, 724, 300, pattern);
        all.extend(buf);
    }
    assert_eq!(
        hash(&all),
        HASH,
        "drawing changed: update after looking at it"
    );
}
