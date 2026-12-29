use kashkol_reader::*;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut fonts = Vec::new();
    for folder in [
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
    ] {
        for f in std::fs::read_dir(folder).unwrap() {
            let p: PathBuf = f.unwrap().path();
            let n = p.file_name().unwrap().to_string_lossy().into_owned();
            if [
                "Georgia",
                "Iowan",
                "Kohinoor",
                "NotoNastaliq",
                "GeezaPro",
                "Menlo",
                "Bangla",
                "Helvetica",
                "Charter",
            ]
            .iter()
            .any(|x| n.starts_with(x))
            {
                fonts.push(p);
            }
        }
    }
    let t = Instant::now();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../vendor/crengine/data/hyph");
    set_up(&std::env::temp_dir().join("kashkol-look"), &root, &fonts);
    println!("{:?} set up, fonts: {:?}", t.elapsed(), font_names());
    let dark = a.get(6).is_some();
    let appearance = Appearance {
        font: a[3].clone(),
        fallback_fonts: [
            "Iowan Old Style",
            "Kohinoor Bangla",
            "Noto Nastaliq Urdu",
            "Kohinoor Devanagari",
            "Helvetica",
        ]
        .map(String::from)
        .to_vec(),
        width: 1200,
        height: 1600,
        margin_x: 100,
        margin_y: 100,
        font_size: 40,
        line_spacing: 100,
        two_columns: false,
        scale: 2.0,
        book_styles: true,
        book_fonts: true,
        paper: if dark { 0x1c1c1e } else { 0xffffff },
        ink: if dark { 0xd8d8d8 } else { 0 },
    };
    let t = Instant::now();
    let doc = Document::open(Path::new(&a[1]), &appearance, &a[4], None).unwrap();
    println!(
        "{:?} open, {} pages, language {:?}, dom {}",
        t.elapsed(),
        doc.page_count(),
        doc.language(),
        doc.dom_version()
    );
    let page = a[5]
        .parse()
        .unwrap_or_else(|_| doc.page_of_xpointer(&a[5]).expect("place"));
    let t = Instant::now();
    let px = doc.draw(page).pixels;
    println!(
        "{:?} draw page {} at {}",
        t.elapsed(),
        page,
        doc.xpointer_at_page(page)
    );
    println!("{:?}", doc.contents().iter().take(4).collect::<Vec<_>>());
    if let Some(s) = doc.select(page, (300, 500), (700, 640), true) {
        println!(
            "{s:?} {:?} same text: {}",
            doc.boxes(page, &s.start, &s.end),
            doc.text(&s.start, &s.end).as_ref() == Some(&s.text)
        );
        let word = s.text.split_whitespace().next().unwrap().to_owned();
        let t = Instant::now();
        let m = doc.search(&word, 500);
        println!(
            "{:?} search {word}: {} {:?}",
            t.elapsed(),
            m.len(),
            m.first()
        );
    }
    let mut out = format!("P6 {} {} 255\n", appearance.width, appearance.height).into_bytes();
    for p in px.chunks(4) {
        out.extend([p[2], p[1], p[0]]);
    }
    std::fs::write(&a[2], out).unwrap();
}
