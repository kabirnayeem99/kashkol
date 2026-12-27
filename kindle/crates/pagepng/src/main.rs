//! pagepng BOOK PAGE OUT.png: draws one page, counted from 0, and says how long
//! it took. PAGE may be "picture" (the first page after the cover with a large
//! dark or grey area), "middle" or an xpointer.

use kashkol_engine::*;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn ms(since: Instant) -> u128 {
    since.elapsed().as_millis()
}

/// The most memory the process held, where the system tells
fn peak() -> String {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("VmHWM:").map(|v| v.trim().to_owned()))
        })
        .unwrap_or_else(|| "?".into())
}

fn write(path: &Path, picture: &Picture) -> std::io::Result<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, picture.width, picture.height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&picture.pixels)?;
    Ok(())
}

/// Many greys over a large area, as no page of text has
fn has_picture(p: &Picture) -> bool {
    let grey = p.pixels.iter().filter(|&&v| (30..225).contains(&v)).count();
    grey > p.pixels.len() / 6
}

fn run() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (mut fonts, mut rest) = (Vec::new(), Vec::new());
    let mut setup = Setup::default();
    let mut look = Look::default();
    let (mut cache, mut cache_mb) = (None, 64);
    let (mut list, mut again, mut point) = (false, false, None);
    let mut dom = None;
    let mut later = Vec::new();
    let mut language = String::from("en");
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--fonts" => fonts.push(PathBuf::from(value()?)),
            "--face" => look.font = value()?,
            "--size" => look.font_size = value()?.parse()?,
            "--width" => look.width = value()?.parse()?,
            "--height" => look.height = value()?.parse()?,
            "--margin" => {
                (look.margin_x, look.margin_y) = {
                    let m = value()?.parse()?;
                    (m, m)
                }
            }
            "--spacing" => look.line_spacing = value()?.parse()?,
            "--dpi" => look.dpi = value()?.parse()?,
            "--space" => look.space_width = value()?.parse()?,
            "--min-space" => look.min_space = value()?.parse()?,
            "--lang" => language = value()?,
            "--night" => (look.paper, look.ink) = (0, 255),
            "--dither" => look.dither = true,
            "--book-fonts" => look.book_fonts = true,
            "--cache" => cache = Some(PathBuf::from(value()?)),
            "--cache-mb" => cache_mb = value()?.parse()?,
            "--hyph" => setup.hyphenation_folder = Some(value()?.into()),
            "--memory" => setup.memory_factor = value()?.parse()?,
            "--add-font" => later.push(PathBuf::from(value()?)),
            "--dom" => dom = Some(value()?.parse()?),
            "--toc" => list = true,
            "--again" => again = true,
            "--at" => {
                let v = value()?;
                let (x, y) = v.split_once(',').ok_or("--at X,Y")?;
                point = Some((x.parse()?, y.parse()?));
            }
            _ => rest.push(a),
        }
    }
    // pagepng --cover|--pdf FILE PAGE OUT.png, for the MuPDF functions alone
    if let [kind, file, page, out] = rest.as_slice() {
        let start = Instant::now();
        let (width, height) = (look.width, look.height);
        let (pages, pixels) = match kind.as_str() {
            "--cover" => (
                1,
                cover_grey(&std::fs::read(file)?, width, height).ok_or("no picture")?,
            ),
            "--pdf" => pdf_page_grey(Path::new(file), page.parse()?, width, height)
                .ok_or("cannot read the PDF")?,
            _ => return Err("unknown".into()),
        };
        let picture = Picture {
            width,
            height,
            pixels,
        };
        println!("pages {pages} draw {}ms peak {}", ms(start), peak());
        write(Path::new(out), &picture)?;
        return Ok(());
    }
    let [book, page, out] = rest.as_slice() else {
        return Err("pagepng BOOK PAGE OUT.png [--fonts FILE|FOLDER]...".into());
    };
    for f in fonts {
        if f.is_dir() {
            let mut all: Vec<PathBuf> = std::fs::read_dir(&f)?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "ttf" || e == "otf"))
                .collect();
            all.sort();
            setup.fonts.extend(all);
        } else {
            setup.fonts.push(f);
        }
    }
    setup.cache = cache.map(|c| (c, cache_mb * 1024 * 1024));
    let start = Instant::now();
    set_up(&setup)?;
    let set_up_ms = ms(start);
    let start = Instant::now();
    let doc = Document::open(Path::new(book), &look, &language, dom)?;
    let open_ms = ms(start);
    if !later.is_empty() {
        // Drawn once without the fonts, to show that they are taken up
        doc.draw(0)?;
        for f in &later {
            add_font(f)?;
        }
    }
    let pages = doc.page_count()?;
    let number = match page.as_str() {
        "middle" => pages / 2,
        "picture" => {
            let mut buffer = doc.draw(0)?;
            let mut found = 0;
            for i in 1..pages.min(400) {
                doc.draw_into(i, &mut buffer.pixels)?;
                if has_picture(&buffer) {
                    found = i;
                    break;
                }
            }
            found
        }
        p if p.starts_with('/') => doc.page_of_place(p).ok_or("no such place")?,
        p => p.parse()?,
    };
    let start = Instant::now();
    let picture = doc.draw(number)?;
    let draw_ms = ms(start);
    write(Path::new(out), &picture)?;
    let place = doc.place(number)?;
    let back = doc.page_of_place(&place);
    println!(
        "pages {pages} page {number} set-up {set_up_ms}ms open {open_ms}ms draw {draw_ms}ms peak {}",
        peak()
    );
    println!("place {place} is page {back:?}");
    if again {
        let mut buffer = picture.pixels.clone();
        let count = 20.min(pages);
        let start = Instant::now();
        for i in 0..count {
            doc.draw_into((number + i) % pages, &mut buffer)?;
        }
        println!(
            "{count} pages in a row {}ms each, peak {}",
            ms(start) / u128::from(count.max(1)),
            peak()
        );
    }
    if list {
        let contents = doc.contents()?;
        println!("contents: {} entries", contents.len());
        for c in contents.iter().take(5) {
            println!("  {} page {} {}", c.depth, c.page, c.place);
        }
    }
    if let Some((x, y)) = point {
        println!("at {x},{y}: {:?}", doc.text_at(number, x, y));
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("pagepng: {e}");
        std::process::exit(1);
    }
}
