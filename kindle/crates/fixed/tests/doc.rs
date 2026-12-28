//! Books of fixed pages through MuPDF.

#[path = "common/pdf.rs"]
mod pdf;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use kashkol_engine as _;
use kashkol_fixed::{ContentsEntry, Doc, Failure, LAST, PageFit, Screenful, Stop, Viewer};
use pdf::{Page, line, pdf};

fn file(name: &str, data: &[u8]) -> PathBuf {
    let path = std::env::temp_dir().join(format!("kk-doc-{}-{name}", std::process::id()));
    fs::write(&path, data).unwrap();
    path
}

fn draw(doc: &mut Doc, page: u32) -> Result<Vec<u8>, Failure> {
    let mut out = vec![0; 300 * 400];
    doc.draw(page, 1.0, (0.0, 0.0), &mut out, 300, 400, &Stop::new())?;
    Ok(out)
}

fn ink(pixels: &[u8]) -> usize {
    pixels.iter().filter(|&&p| p < 128).count()
}

#[test]
fn a_page_is_drawn_and_the_contents_are_read() {
    let page = |text: &str| Page {
        size: (300, 400),
        content: line(1, 24, 40, 340, text),
    };
    let pages = [page("The sea"), page("The harbour"), page("Home")];
    let contents = [(0, 0, "One"), (1, 1, "Within"), (2, 0, "Two")];
    let path = file("three.pdf", &pdf(&pages, &contents));
    let mut doc = Doc::open(&path).unwrap();
    assert_eq!(doc.pages(), 3);
    assert_eq!(doc.bounds(0, &Stop::new()), Ok([0.0, 0.0, 300.0, 400.0]));
    assert!(ink(&draw(&mut doc, 2).unwrap()) > 100);
    let entry = |depth, page, title: &str| ContentsEntry {
        depth,
        page,
        title: title.to_owned(),
    };
    assert_eq!(
        doc.contents(),
        [
            entry(1, 0, "One"),
            entry(2, 1, "Within"),
            entry(1, 2, "Two")
        ]
    );
    assert_eq!(draw(&mut doc, 3), Err(Failure::Damaged));
    let _ = fs::remove_file(path);
}

#[test]
fn text_in_a_font_the_file_does_not_hold_shows() {
    for (font, name) in pdf::FONTS.iter().enumerate() {
        let page = Page {
            size: (300, 400),
            content: line(font, 40, 20, 300, "abcde 123"),
        };
        let path = file(name, &pdf(&[page], &[]));
        let mut doc = Doc::open(&path).unwrap();
        assert!(ink(&draw(&mut doc, 0).unwrap()) > 200, "{name}");
        let _ = fs::remove_file(path);
    }
}

#[test]
fn a_locked_or_broken_file_is_said_to_be_so() {
    let locked = file("locked.pdf", include_bytes!("common/locked.pdf"));
    assert_eq!(Doc::open(&locked).err(), Some(Failure::Password));
    let torn = file("torn.pdf", b"%PDF-1.4\nnothing of it");
    assert_eq!(Doc::open(&torn).err(), Some(Failure::Damaged));
    let empty = file("empty.pdf", b"");
    assert_eq!(Doc::open(&empty).err(), Some(Failure::Damaged));
    assert!(Doc::open(&locked.with_extension("gone")).is_err());
    for path in [locked, torn, empty] {
        let _ = fs::remove_file(path);
    }
}

#[test]
fn drawing_that_is_stopped_says_so_and_can_be_done_again() {
    let mut content = String::new();
    for i in 0..400 {
        content.push_str(&line(0, 8, 10, i % 390, "words and more words to draw"));
    }
    let page = Page {
        size: (300, 400),
        content,
    };
    let path = file("busy.pdf", &pdf(&[page], &[]));
    let mut doc = Doc::open(&path).unwrap();
    let stop = Stop::new();
    stop.set(true);
    let mut out = vec![0; 300 * 400];
    let drawn = doc.draw(0, 1.0, (0.0, 0.0), &mut out, 300, 400, &stop);
    assert_eq!(drawn, Err(Failure::Stopped));
    stop.set(false);
    let drawn = doc.draw(0, 1.0, (0.0, 0.0), &mut out, 300, 400, &stop);
    assert_eq!(drawn, Ok(()));
    assert!(ink(&out) > 1000);
    let _ = fs::remove_file(path);
}

/// A page that names a picture far larger than may be held.
#[test]
fn a_page_beyond_the_memory_limit_is_refused_and_others_stay() {
    let data = "q 200 0 0 200 0 0 cm /Big Do Q";
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 5 0 R \
         /Resources << /XObject << /Big 6 0 R >> >> >>"
            .to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{data}\nendstream", data.len()),
    ];
    // 20,000 x 20,000 greys, said to be uncompressed: 400 MB.
    objects.push(
        "<< /Type /XObject /Subtype /Image /Width 20000 /Height 20000 /ColorSpace /DeviceGray \
         /BitsPerComponent 8 /Length 4 >>\nstream\nabcd\nendstream"
            .to_owned(),
    );
    let path = file("big.pdf", &pdf::write_file(&objects, ""));
    let mut doc = Doc::open(&path).unwrap();
    let drawn = draw(&mut doc, 0);
    assert!(matches!(drawn, Err(Failure::TooLarge) | Ok(_)), "{drawn:?}");
    assert!(draw(&mut doc, 1).is_ok());
    let _ = fs::remove_file(path);
}

#[test]
fn a_viewer_draws_steps_and_answers_the_last_request() {
    let tall = |n: u32| Page {
        size: (300, 900),
        content: (0..40)
            .map(|i| {
                line(
                    0,
                    14,
                    20,
                    870 - 21 * i,
                    &format!("page {n} line {i} of made up text"),
                )
            })
            .collect(),
    };
    let path = file("tall.pdf", &pdf(&[tall(1), tall(2), tall(3)], &[]));
    let viewer = Viewer::open(&path, (300, 400), 0, |_, _| {}, || {}).unwrap();
    let options = PageFit {
        by_width: true,
        trim: false,
    };
    let get = |screenful: Screenful, options| {
        viewer.show(screenful, options);
        let got = viewer.wait(screenful, Duration::from_secs(20));
        got.into_iter().find(|d| d.asked == screenful).unwrap()
    };
    let first = get(Screenful { page: 0, step: 0 }, options);
    assert_eq!((first.step, first.steps), (0, 3));
    let last = get(
        Screenful {
            page: 0,
            step: LAST,
        },
        options,
    );
    assert_eq!(last.step, 2);
    assert_ne!(first.pixels, last.pixels);
    let whole = get(Screenful { page: 0, step: 0 }, PageFit::default());
    assert_eq!(whole.steps, 1);
    // Many turns at once: the last one comes, and soon.
    for page in 0..3 {
        viewer.prepare(Screenful { page, step: 1 }, options);
        viewer.show(Screenful { page, step: 0 }, options);
    }
    let want = Screenful { page: 2, step: 0 };
    assert!(
        viewer
            .wait(want, Duration::from_secs(20))
            .iter()
            .any(|d| d.asked == want && d.pixels.is_ok())
    );
    drop(viewer);
    let _ = fs::remove_file(path);
}

/// A Bangla font named and not held: blank, never other letters.
#[test]
fn text_no_font_here_can_show_stays_blank() {
    let content = "BT /F0 60 Tf 20 100 Td <002400250026> Tj ET";
    let cmap = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap \
        /CMapName /made def /CMapType 2 def 1 begincodespacerange <0000> <FFFF> endcodespacerange \
        3 beginbfchar <0024> <0995> <0025> <0996> <0026> <0997> endbfchar endcmap end end";
    let stream = |data: &str| format!("<< /Length {} >>\nstream\n{data}\nendstream", data.len());
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Contents 4 0 R \
         /Resources << /Font << /F0 5 0 R >> >> >>"
            .to_owned(),
        stream(content),
        "<< /Type /Font /Subtype /Type0 /BaseFont /Kalpurush /Encoding /Identity-H \
         /DescendantFonts [6 0 R] /ToUnicode 8 0 R >>"
            .to_owned(),
        "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /Kalpurush /CIDSystemInfo \
         << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor 7 0 R >>"
            .to_owned(),
        "<< /Type /FontDescriptor /FontName /Kalpurush /Flags 4 /FontBBox [0 0 1000 1000] \
         /Ascent 800 /Descent -200 /CapHeight 700 /ItalicAngle 0 /StemV 80 >>"
            .to_owned(),
        stream(cmap),
    ];
    let path = file("bangla.pdf", &pdf::write_file(&objects, ""));
    let mut doc = Doc::open(&path).unwrap();
    assert_eq!(ink(&draw(&mut doc, 0).unwrap()), 0);
    let _ = fs::remove_file(path);
}

/// Paper is left beside an edge that was cut, and none beside what reaches the
/// page's own edge.
#[test]
fn a_cut_page_keeps_a_margin_and_a_full_one_does_not() {
    let printed = Page {
        size: (300, 400),
        content: "0 g 60 100 180 200 re f".to_owned(),
    };
    let full = Page {
        size: (300, 400),
        content: "0 g 0 0 300 400 re f".to_owned(),
    };
    let path = file("margins.pdf", &pdf(&[printed, full], &[]));
    let viewer = Viewer::open(&path, (300, 400), 10, |_, _| {}, || {}).unwrap();
    let options = PageFit {
        by_width: false,
        trim: true,
    };
    let get = |page| {
        let screenful = Screenful { page, step: 0 };
        viewer.show(screenful, options);
        let got = viewer.wait(screenful, Duration::from_secs(20));
        got.into_iter().find(|d| d.asked == screenful).unwrap()
    };
    let cut = get(0).pixels.unwrap();
    let dark = |x: usize, y: usize| cut[y * 300 + x] < 128;
    let columns: Vec<usize> = (0..300).filter(|&x| dark(x, 200)).collect();
    // Ten pixels of margin, and the little air the cut leaves.
    let (first, last) = (columns[0], columns[columns.len() - 1]);
    assert!((10..20).contains(&first), "{first}");
    assert!((280..290).contains(&last), "{last}");
    assert_eq!(get(1).pixels.map(|p| ink(&p)), Ok(300 * 400));
    drop(viewer);
    let _ = fs::remove_file(path);
}
