//! A folder of made-up books, and a reader who touches the screen.

use crate::common::{fonts_folder, zip};
use std::fs::{self, File, FileTimes};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{io, path::PathBuf};

use kashkol::app::{App, Ended, Limits};
use kashkol::canvas::{Canvas, Rect};
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::screens::library::{SortMenu, menu_area, menu_entries, menu_row};
use kashkol::screens::{Fixed, TestPageFacts};
use kashkol::{log::Log, text::Fonts};
use ui::data::{Data, Key as Key_, Purpose, Value};
use ui::widgets::{Act, ScreenSize};
use ui::{keyboard::Press, screens::ScreenId, ui::Ui};

/// A wide striped picture, so that cropping shows.
pub(crate) fn picture(seed: u32) -> Vec<u8> {
    let (width, height) = (300u32, 320u32);
    let pixels: Vec<u8> = (0..width * height)
        .map(|i| {
            let (x, y) = (i % width, i / width);
            (((x / (12 + seed * 7)) + (y / 40)) % 2 * 150 + y / 4) as u8
        })
        .collect();
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
    data
}

pub(crate) fn epub(title: &str, author: &str, description: &str, cover: Option<u32>) -> Vec<u8> {
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let item = if cover.is_some() {
        r#"<item id="c" href="cover.png" media-type="image/png" properties="cover-image"/>"#
    } else {
        ""
    };
    let opf = format!(
        r#"<?xml version="1.0"?><package version="3.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator><dc:description>{description}</dc:description></metadata><manifest>{item}</manifest><spine/></package>"#
    );
    let image = cover.map(picture).unwrap_or_default();
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("content.opf", opf.as_bytes()),
    ];
    if cover.is_some() {
        entries.push(("cover.png", &image));
    }
    zip(&entries)
}

pub(crate) struct BooksFolder(pub(crate) PathBuf);

impl BooksFolder {
    pub(crate) fn new(name: &str) -> BooksFolder {
        let path =
            std::env::temp_dir().join(format!("kashkol-shelf-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("books")).unwrap();
        BooksFolder(path)
    }

    /// `age` sets the last-read order: the smallest is shown first.
    pub(crate) fn add(&self, name: &str, data: &[u8], age: u64) {
        let path = self.0.join("books").join(name);
        fs::write(&path, data).unwrap();
        let time: SystemTime = UNIX_EPOCH + Duration::from_secs(1_700_000_000 - age);
        let file = File::options().write(true).open(path).unwrap();
        file.set_times(FileTimes::new().set_accessed(time).set_modified(time))
            .unwrap();
    }

    pub(crate) fn made_up(&self) {
        let english = "<p>A made-up story about a lighthouse &amp; its keeper, who counts ships \
            that never arrive.</p><p>Second paragraph.</p>";
        let bangla = "নদীর ধারে ছোট্ট একটি গ্রামের গল্প, যেখানে প্রতি সন্ধ্যায় বৃষ্টি নামে আর \
            মানুষেরা পুরোনো দিনের কথা বলে।";
        let urdu =
            "پرانے شہر کی گلیوں میں ایک لڑکا اپنی گم شدہ کتاب ڈھونڈتا ہے۔ یہ ایک فرضی کہانی ہے۔";
        let books = [
            ("The Lighthouse Ledger", "Ada Nobody", english, Some(1)),
            ("নদীর ওপারে", "কল্পিত লেখক", bangla, Some(2)),
            ("پرانے شہر کی کہانی", "فرضی مصنف", urdu, None),
            (
                "চাঁদের পাহাড়ে ক্ষুদ্র কর্ণফুলী শ্রাবণের বৃষ্টিতে ভেজা এক দীর্ঘ গল্প",
                "লেখক",
                bangla,
                None,
            ),
            (
                "An Extraordinarily Long Title About Nothing In Particular That Goes On And On",
                "A. Writer With A Very Long Name Indeed",
                english,
                Some(3),
            ),
            ("کتابوں کی دنیا", "مصنف", urdu, Some(4)),
        ];
        for (age, (title, author, description, cover)) in books.into_iter().enumerate() {
            let description = description
                .replace('<', "&lt;")
                .replace("&amp;", "&amp;amp;");
            self.add(
                &format!("{age}.epub"),
                &epub(title, author, &description, cover),
                age as u64,
            );
        }
    }

    pub(crate) fn app(&self, shape: ScreenShape) -> App {
        let fonts = Fonts::open(&fonts_folder()).expect("set KASHKOL_FONTS to the font folder");
        let covers = CoverCache::open(&self.0.join("books"), Some(self.0.join("cache")));
        let facts = TestPageFacts {
            mode: "normal".into(),
            screen: "made up".into(),
            ..TestPageFacts::default()
        };
        let mut app = App::new(
            fonts,
            covers,
            facts,
            Log::new(self.0.join("log")),
            ScreenMetrics::compute(shape),
        );
        // The status line of every picture: 10:42 with 76%.
        app.shared.fixed = Some(Fixed {
            time: 1_767_264_120,
            battery: Some((76, false)),
        });
        app
    }
}

impl Drop for BooksFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
pub(crate) struct Last {
    pub(crate) picture: Vec<u8>,
    pub(crate) size: (i32, i32),
    pub(crate) idle: Option<mpsc::Sender<()>>,
}

impl Device for Last {
    fn show(&mut self, canvas: &Canvas, _: Refresh) -> io::Result<()> {
        self.picture.clone_from(&canvas.pixels);
        self.size = (canvas.width, canvas.height);
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn idle(&mut self) {
        if let Some(idle) = &self.idle {
            let _ = idle.send(());
        }
    }
}

/// Runs the events, waiting for each screen to finish, and returns the last one.
pub(crate) fn drive(app: &mut App, gestures: &[Gesture]) -> (Ended, Last) {
    let (sender, receiver) = mpsc::channel();
    let (idle, screen_done) = mpsc::channel();
    let gestures = gestures.to_vec();
    let player = std::thread::spawn(move || {
        for gesture in gestures {
            if screen_done.recv().is_err() {
                return;
            }
            let _ = sender.send(Event::Touch(gesture));
        }
        let _ = screen_done.recv();
        let _ = sender.send(Event::Quit);
    });
    let mut device = Last {
        idle: Some(idle),
        ..Last::default()
    };
    let ended = app
        .run(
            &mut device,
            &receiver,
            Limits::default(),
            Instant::now(),
            None,
        )
        .unwrap();
    // The player waits for a screen that will not come after an exit.
    device.idle = None;
    player.join().unwrap();
    (ended, device)
}

pub(crate) fn centre(r: kashkol::canvas::Rect) -> (i32, i32) {
    (r.x + r.w / 2, r.y + r.h / 2)
}

pub(crate) fn tap((x, y): (i32, i32)) -> Gesture {
    Gesture::Tap { x, y }
}

/// A long press, which shows a book's details.
pub(crate) fn hold((x, y): (i32, i32)) -> Gesture {
    Gesture::Hold { x, y }
}

/// The menu, "Exit Kashkol" and "Exit to Kindle".
pub(crate) fn leave(metrics: &ScreenMetrics) -> [Gesture; 3] {
    let row = menu_row(metrics, menu_entries().len() - 1);
    [
        tap(centre(menu_area(metrics))),
        tap(centre(row)),
        tap((metrics.screen.width / 2, metrics.scale(636))),
    ]
}

pub(crate) fn urdu_font() -> bool {
    let there = fonts_folder().join("MutalaNastaliq-Regular.ttf").exists();
    if !there {
        eprintln!("SKIPPED: no MutalaNastaliq-Regular.ttf in the font folder");
    }
    there
}

/// Where the sort button is with no book being read.
pub(crate) fn sort_button(metrics: &ScreenMetrics) -> Gesture {
    let x = metrics.screen.width - metrics.margin() - 40;
    tap((x, metrics.scale(260)))
}

/// The row `at` of the box under it.
pub(crate) fn sort_row(metrics: &ScreenMetrics, at: usize) -> Gesture {
    let button = Rect {
        x: metrics.screen.width - metrics.margin() - metrics.scale(180),
        y: metrics.scale(192),
        w: metrics.scale(180),
        h: metrics.scale(136),
    };
    tap(centre(SortMenu::row(metrics, button, at)))
}

/// The key of the search keyboard that types `c`.
pub(crate) fn letter(c: char) -> Gesture {
    struct Nothing;
    impl Data for Nothing {
        fn get(&self, _: Key_) -> Value<'_> {
            Value::None
        }
        fn set(&mut self, _: Key_, _: Value<'_>) {}
    }
    let shape = ScreenShape::PW4;
    let mut ui = Ui::new(ScreenSize::new(shape.width, shape.height, shape.dpi));
    ui.open(ScreenId::TextEntry(Purpose::Search));
    let mut canvas = ui::canvas::Canvas::new(shape.width as u32, shape.height as u32);
    let mut fonts = ui::text::Fonts::open(&fonts_folder()).unwrap();
    ui.render(&mut canvas, &mut fonts, &Nothing);
    let key = ui
        .nodes()
        .iter()
        .find(|n| n.act == Some(Act::Key(Press::Char(c))));
    let a = key.unwrap().area;
    tap((a.x + a.w / 2, a.y + a.h / 2))
}

/// A book of many pages.
pub(crate) fn long(title: &str) -> Vec<u8> {
    let text = format!("<p>{}</p>", "Boats came in before the rain. ".repeat(2)).repeat(150);
    let page = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>1</title></head><body>{text}</body></html>"#
    );
    let opf = format!(
        r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#
    );
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("a.xhtml", page.as_bytes()),
    ])
}
