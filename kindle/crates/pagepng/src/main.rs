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
    const GREYS: std::ops::Range<u8> = 30..225;
    const ONE_IN: usize = 6;
    let grey = p.pixels.iter().filter(|&&v| GREYS.contains(&v)).count();
    grey > p.pixels.len() / ONE_IN
}

/// Prints each change of an opening's progress, and stops it when asked
fn watch(opening: &Opening, print: bool, cancel_ms: Option<u128>) {
    let start = Instant::now();
    let mut last = (Stage::Waiting, 0);
    loop {
        if cancel_ms.is_some_and(|after| ms(start) >= after) {
            opening.cancel();
        }
        let now = opening.progress();
        if print && now != last {
            println!("{}ms {now:?}", ms(start));
            last = now;
        }
        const POLL: std::time::Duration = std::time::Duration::from_millis(5);
        std::thread::sleep(POLL);
    }
}

const DEFAULT_CACHE_MB: u32 = 64;
const MIB: u32 = 1024 * 1024;
/// Pages looked through for a picture.
const SEARCHED: u32 = 400;
const DRAWN_AGAIN: u32 = 20;
const ENTRIES_SHOWN: usize = 5;

fn run() -> std::result::Result<(), Box<dyn std::error::Error>> {
    // As they are, a file's name need not be UTF-8
    let mut args = std::env::args_os().skip(1);
    let (mut fonts, mut rest) = (Vec::new(), Vec::new());
    let mut setup = Setup::default();
    let mut style = PageStyle::default();
    let (mut cache, mut cache_mb) = (None, DEFAULT_CACHE_MB);
    let (mut list, mut again, mut point) = (false, false, None);
    let mut dom = None;
    let mut later = Vec::new();
    let mut language = String::from("en");
    let (mut progress, mut cancel_ms) = (false, None);
    while let Some(a) = args.next() {
        let name = a.to_string_lossy().into_owned();
        let mut path = || args.next().ok_or(format!("{name} needs a value"));
        let mut value = || {
            let v = path()?.into_string();
            v.map_err(|_| format!("{name} needs a value in UTF-8"))
        };
        match name.as_str() {
            "--fonts" => fonts.push(PathBuf::from(path()?)),
            "--face" => style.font = value()?,
            "--size" => style.font_size = value()?.parse()?,
            "--width" => style.width = value()?.parse()?,
            "--height" => style.height = value()?.parse()?,
            "--margin" => {
                (style.margin_x, style.margin_y) = {
                    let m = value()?.parse()?;
                    (m, m)
                }
            }
            "--spacing" => style.line_spacing = value()?.parse()?,
            "--dpi" => style.dpi = value()?.parse()?,
            "--space" => style.space_width = value()?.parse()?,
            "--min-space" => style.min_space = value()?.parse()?,
            "--lang" => language = value()?,
            "--night" => (style.paper, style.ink) = (0, u8::MAX),
            "--dither" => style.dither = true,
            "--book-fonts" => style.book_fonts = true,
            "--weight" => style.font_weight = value()?.parse()?,
            "--align" => {
                style.align = match value()?.as_str() {
                    "left" => Align::Left,
                    "justified" => Align::Justified,
                    _ => Align::Book,
                }
            }
            "--no-hyphenation" => style.hyphenation = false,
            "--cache" => cache = Some(PathBuf::from(path()?)),
            "--cache-mb" => cache_mb = value()?.parse()?,
            "--hyph" => setup.hyphenation_folder = Some(path()?.into()),
            "--memory" => setup.memory_factor = value()?.parse()?,
            "--add-font" => later.push(PathBuf::from(path()?)),
            "--dom" => dom = Some(value()?.parse()?),
            "--toc" => list = true,
            "--progress" => progress = true,
            "--cancel-after" => cancel_ms = Some(value()?.parse()?),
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
        let page = page.to_str().ok_or("not a page")?;
        let start = Instant::now();
        let (width, height) = (style.width, style.height);
        let (pages, pixels) = match kind.to_str().unwrap_or_default() {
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
    setup.cache = cache.map(|c| (c, cache_mb * MIB));
    let start = Instant::now();
    set_up(&setup)?;
    let set_up_ms = ms(start);
    let start = Instant::now();
    let opening = Opening::new();
    let watcher = (progress || cancel_ms.is_some()).then(|| {
        let opening = opening.clone();
        std::thread::spawn(move || watch(&opening, progress, cancel_ms))
    });
    let doc = if watcher.is_some() {
        Document::open_watched(Path::new(book), &style, &language, dom, &opening)
    } else {
        Document::open(Path::new(book), &style, &language, dom)
    };
    if progress {
        println!("ended at {:?}", opening.progress());
    }
    let doc = doc?;
    let open_ms = ms(start);
    if !later.is_empty() {
        // Drawn once without the fonts, to show that they are taken up
        doc.draw(0)?;
        for f in &later {
            add_font(f)?;
        }
    }
    if doc.book_fonts_forced() {
        println!("the book's own fonts are needed to read it");
    }
    let pages = doc.page_count()?;
    let number = match page.to_str().ok_or("not a page")? {
        "middle" => pages / 2,
        "picture" => {
            let mut buffer = doc.draw(0)?;
            let mut found = 0;
            for i in 1..pages.min(SEARCHED) {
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
        let count = DRAWN_AGAIN.min(pages);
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
        for c in contents.iter().take(ENTRIES_SHOWN) {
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
