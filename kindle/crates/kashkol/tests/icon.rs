//! The cover of the two entries in the Kindle's library, made from the line
//! drawing: `KASHKOL_BLESS=1 cargo test -p kashkol --test icon` writes
//! `kindle/scriptlet/icon-line.png` anew.

mod common;

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use common::fonts_folder;
use kashkol::canvas::{BLACK, Canvas, Rect, WHITE};
use kashkol::desktop::write_png;
use kashkol::text::{Fonts, Placing, Style};

const WIDTH: i32 = 400;
const HEIGHT: i32 = 600;
/// The frame, and the drawing inside it.
const FRAME: i32 = 8;
const SIDE: i32 = 372;
/// How far each line grows, so that it is still there at a quarter the size.
const GROWN: i32 = 1;

fn grey(path: &Path) -> (i32, Vec<u8>) {
    let mut reader = png::Decoder::new(BufReader::new(File::open(path).unwrap()))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    let step = info.color_type.samples();
    let pixels = pixels[..info.buffer_size()]
        .chunks(step)
        .map(|p| p[0])
        .collect();
    (info.width as i32, pixels)
}

/// Black and white only: the drawing with thicker lines, the name below and a
/// frame around.
fn icon() -> Canvas {
    let drawing = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/assets/drawing.png");
    let (side, source) = grey(&drawing);
    // The darkest near each point.
    let grown = |x: i32, y: i32| {
        let near = (-GROWN..=GROWN).flat_map(|dy| (-GROWN..=GROWN).map(move |dx| (x + dx, y + dy)));
        near.filter(|&(x, y)| (0..side).contains(&x) && (0..side).contains(&y))
            .map(|(x, y)| source[(y * side + x) as usize])
            .min()
            .unwrap_or(WHITE)
    };
    let mut canvas = Canvas::new(WIDTH, HEIGHT);
    let left = (WIDTH - SIDE) / 2;
    for y in 0..SIDE {
        for x in 0..SIDE {
            let value = grown(x * side / SIDE, y * side / SIDE);
            canvas.pixels[((y + 40) * WIDTH + x + left) as usize] = value;
        }
    }
    let mut fonts = Fonts::open(&fonts_folder()).unwrap();
    let style = Style::new(86.0).bold();
    fonts.label_centred(&mut canvas, "Kashkol", style, WIDTH / 2, 490);
    for value in &mut canvas.pixels {
        *value = if *value < 140 { BLACK } else { WHITE };
    }
    for side in [
        Rect::new(0, 0, WIDTH, FRAME),
        Rect::new(0, HEIGHT - FRAME, WIDTH, FRAME),
        Rect::new(0, 0, FRAME, HEIGHT),
        Rect::new(WIDTH - FRAME, 0, FRAME, HEIGHT),
    ] {
        canvas.fill(side, BLACK);
    }
    canvas
}

#[test]
fn the_cover_in_the_kindles_library_is_the_line_drawing() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scriptlet/icon-line.png");
    let made = icon();
    if std::env::var_os("KASHKOL_BLESS").is_some() {
        write_png(&file, &made).unwrap();
    }
    let (width, kept) = grey(&file);
    assert_eq!(width, WIDTH);
    // The text may differ by a pixel between machines' rounding.
    let differ = kept
        .iter()
        .zip(&made.pixels)
        .filter(|(a, b)| a != b)
        .count();
    assert!(differ < 50, "{differ} pixels differ");
    for entry in ["kashkol.sh", "kashkol-no-framework.sh"] {
        let text = std::fs::read_to_string(file.with_file_name(entry)).unwrap();
        assert!(
            text.contains("# Icon: /mnt/us/kashkol/icon-line.png\n"),
            "{entry}"
        );
    }
}
