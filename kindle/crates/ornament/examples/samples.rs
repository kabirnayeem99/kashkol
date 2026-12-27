//! Writes sample PNGs of everything the crate draws, quantised to 16 greys.
//!
//! `cargo run --release -p ornament --example samples -- OUT_DIR`

use std::path::Path;
use std::time::Instant;

use ornament::*;

fn save(path: &Path, buf: &[u8], width: usize, height: usize) -> std::io::Result<()> {
    let grey: Vec<u8> = buf
        .iter()
        .map(|&v| ((u16::from(v) + 8) / 17 * 17) as u8)
        .collect();
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, width as u32, height as u32);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&grey)?;
    Ok(())
}

fn main() -> std::io::Result<()> {
    let out = std::env::args().nth(1).unwrap_or_else(|| "shots".into());
    let out = Path::new(&out);
    std::fs::create_dir_all(out)?;
    let mut rects = String::new();

    for (width, height) in [(420, 630), (280, 420), (214, 321), (100, 150), (60, 90)] {
        for (i, v) in Variation::ALL.into_iter().enumerate() {
            let mut buf = vec![0; width * height];
            let start = Instant::now();
            draw_cover(&mut buf, width, height, v);
            println!("cover {v:?} {width}x{height}: {:?}", start.elapsed());
            let name = format!("cover-{i}-{width}x{height}.png");
            let r = text_rect(width, height);
            rects += &format!(
                "{name} {} {} {} {} {}\n",
                r.x,
                r.y,
                r.width,
                r.height,
                v.text_grey()
            );
            save(&out.join(name), &buf, width, height)?;
        }
    }
    std::fs::write(out.join("rects.txt"), rects)?;

    for (width, height, dpi) in [(1072, 1448, 300), (1860, 2480, 300)] {
        for (i, p) in Pattern::ALL.into_iter().enumerate() {
            let mut buf = vec![0; width * height];
            let start = Instant::now();
            draw_pattern(&mut buf, width, height, dpi, p);
            let took = start.elapsed();
            let black: u64 = buf.iter().map(|&v| 255 - u64::from(v)).sum();
            let dark = buf.iter().filter(|&&v| v < 128).count();
            println!(
                "pattern {p:?} {width}x{height}: {took:?}, ink {:.1}%, dark pixels {:.1}%",
                black as f64 * 100.0 / (255.0 * buf.len() as f64),
                dark as f64 * 100.0 / buf.len() as f64
            );
            save(
                &out.join(format!("pattern-{i}-{width}x{height}.png")),
                &buf,
                width,
                height,
            )?;
        }
    }

    for width in [600, 280, 120] {
        let height = chapter_end_height(width);
        let mut buf = vec![255; width * height];
        draw_chapter_end(&mut buf, width, height);
        save(
            &out.join(format!("chapter-{width}.png")),
            &buf,
            width,
            height,
        )?;
    }
    Ok(())
}
