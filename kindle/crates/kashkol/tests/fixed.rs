//! A PDF on the reading screen, in the whole app.

mod common;
#[path = "../../fixed/tests/common/pdf.rs"]
mod pdf;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use common::{fonts_folder, golden};
use kashkol::app::{App, Limits};
use kashkol::canvas::Canvas;
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::events::Post;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::log::Log;
use kashkol::screens::reading::{OpenBook, openable};
use kashkol::screens::{Fixed, ShownBook, Sources, TestPageFacts};
use kashkol::text::Fonts;
use pdf::{Page, line, pdf};
use reading_data::AppSettings;
use reading_data::import::Import;

/// Three made-up pages, taller than the screen is, with wide margins.
fn book() -> Vec<u8> {
    let page = |n: u32| {
        let mut content = line(2, 20, 60, 790, &format!("Chapter {n}"));
        for i in 0..34 {
            let text = format!("Boats came in before the rain, page {n}, line {i}.");
            content.push_str(&line(1, 14, 60, 750 - 20 * i, &text));
        }
        Page {
            size: (480, 860),
            content,
        }
    };
    pdf(
        &[page(1), page(2), page(3)],
        &[
            (0, 0, "The harbour"),
            (1, 1, "The boats"),
            (2, 0, "Home again"),
        ],
    )
}

const ROUNDS: u32 = 4;

/// Taps one place after the other, and keeps what the screen then showed.
struct Taps {
    sender: mpsc::Sender<Event>,
    places: Vec<(i32, i32)>,
    screen: Vec<u8>,
    after: Vec<Vec<u8>>,
    /// Rounds gone by since the last tap.
    waited: u32,
}

impl Device for Taps {
    fn show(&mut self, canvas: &Canvas, _: Refresh) -> io::Result<()> {
        self.screen.clone_from(&canvas.pixels);
        Ok(())
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn idle(&mut self) {
        // The app calls this while the last tap may still wait, so it takes
        // several rounds: each time what was drawn meanwhile is in the queue
        // before the message sent here.
        self.waited += 1;
        if self.waited < ROUNDS {
            thread::sleep(Duration::from_millis(100));
            Post::new(self.sender.clone()).send(());
            return;
        }
        self.waited = 0;
        let event = self.places.get(self.after.len());
        self.after.push(self.screen.clone());
        let _ = self.sender.send(match event {
            Some(&(x, y)) => Event::Touch(Gesture::Tap { x, y }),
            None => Event::Quit,
        });
    }
}

/// The screens after each tap, the first before any.
fn read(path: &Path, data: &Path, metrics: &ScreenMetrics, places: &[(i32, i32)]) -> Vec<Vec<u8>> {
    let mut app = App::new(
        Fonts::open(&fonts_folder()).unwrap(),
        CoverCache::empty(),
        TestPageFacts::default(),
        Log::default(),
        *metrics,
    );
    let sources = Sources {
        fonts: fonts_folder(),
        data: Some(data.to_owned()),
        ..Sources::default()
    };
    app.shared.sources = sources.clone();
    app.shared.fixed = Some(Fixed {
        time: 1_767_264_120,
        battery: Some((76, false)),
    });
    let (sender, events) = mpsc::channel();
    app.shared.post = Post::new(sender.clone());
    let screen = OpenBook::open(path, &sources, &app.shared.settings, metrics)
        .unwrap_or_else(|why| panic!("{why}"));
    app.start_with(Box::new(screen));
    let mut taps = Taps {
        sender,
        places: places.to_vec(),
        screen: Vec::new(),
        after: Vec::new(),
        waited: 0,
    };
    app.run(&mut taps, &events, Limits::default(), Instant::now(), None)
        .unwrap();
    taps.after
}

/// Kashkol's own data, taken over from no KOReader: places are kept in it.
fn data_folder(root: &Path) -> PathBuf {
    let data = root.join("data");
    fs::create_dir_all(&data).unwrap();
    let import = Import {
        koreader: root.join("no-koreader"),
        books: root.to_owned(),
        settings: None,
        data: data.clone(),
    };
    import.run(&mut |_, _| {}).unwrap();
    data
}

/// `without_clock` blanks the toolbar's status line, which tells the real time.
fn canvas(metrics: &ScreenMetrics, pixels: &[u8], without_clock: bool) -> Canvas {
    let mut canvas = Canvas::new(metrics.screen.width, metrics.screen.height);
    canvas.pixels.copy_from_slice(pixels);
    if without_clock {
        canvas.pixels[..75 * metrics.screen.width as usize].fill(255);
    }
    canvas
}

#[test]
fn a_pdf_is_read_turned_shown_by_width_and_found_again() {
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let root = tempfile::tempdir().unwrap();
    let data = data_folder(root.path());
    let path = root.path().join("Harbour.pdf");
    fs::write(&path, book()).unwrap();
    assert!(openable(&path));

    let next = (900, 700);
    let back = (100, 700);
    let middle = (536, 724);
    // Without a search button, one to the right of where it is otherwise.
    let aa = (669, 125);
    // The sheet's "Page width", and the page above it.
    let by_width = (774, 1121);
    let above = (536, 300);
    let shown = read(
        &path,
        &data,
        &metrics,
        &[next, back, middle, aa, by_width, above, middle, next, next],
    );
    let [
        first,
        second,
        again,
        toolbar,
        sheet,
        chosen,
        _,
        wide,
        step,
        over,
    ] = &shown[..]
    else {
        panic!("{} pictures", shown.len());
    };
    assert!(first != second, "no turn");
    let page = ..1300 * 1072;
    assert!(first[page] == again[page], "not back");
    assert!(toolbar != again);
    assert!(sheet != toolbar && chosen != sheet);
    // The page behind the sheet is already shown its new way.
    let behind = 200 * 1072..800 * 1072;
    assert!(chosen[behind.clone()] != sheet[behind], "page not changed");
    assert!(wide[page] != first[page], "not by width");
    assert!(step != wide, "no step down");
    assert!(over != step);
    for (name, pixels) in [
        ("fixed-page", first),
        ("fixed-toolbar", toolbar),
        ("fixed-view-sheet", chosen),
        ("fixed-width", wide),
        ("fixed-width-step", step),
    ] {
        let toolbar = name == "fixed-toolbar" || name == "fixed-view-sheet";
        golden(name, &canvas(&metrics, pixels, toolbar));
    }

    // It returns to the same part of the page, shown the same way.
    let reopened = read(&path, &data, &metrics, &[]);
    assert!(&reopened[0] == over, "not the same part");
    let sources = Sources {
        fonts: fonts_folder(),
        data: Some(data.clone()),
        ..Sources::default()
    };
    let screen = OpenBook::open(&path, &sources, &AppSettings::default(), &metrics).unwrap();
    assert_eq!((screen.page(), screen.pages()), (0, 3));
    let view = screen.page_fit().unwrap();
    assert!(view.by_width && view.trim && !view.rtl);
    assert!(!data.join("opening-book").exists());
}

#[test]
fn contents_and_bookmarks_work_on_fixed_pages() {
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let root = tempfile::tempdir().unwrap();
    let data = data_folder(root.path());
    let path = root.path().join("Harbour.pdf");
    fs::write(&path, book()).unwrap();
    let sources = Sources {
        fonts: fonts_folder(),
        data: Some(data.clone()),
        ..Sources::default()
    };
    let mut screen = OpenBook::open(&path, &sources, &AppSettings::default(), &metrics).unwrap();
    let titles: Vec<_> = screen.contents().iter().map(|c| c.title.clone()).collect();
    assert_eq!(titles, ["The harbour", "The boats", "Home again"]);
    // A bookmark is a page number, as KOReader keeps it.
    assert_eq!(screen.record().unwrap().extra("kashkol_nothing"), None);
    screen.go_to(2);
    assert_eq!(screen.chapter_title(), "Home again");
    assert_eq!(screen.page_of_place("3"), Some(2));
    drop(screen);
    // The bottom right corner shows the contents, not the next page.
    let corner = read(&path, &data, &metrics, &[(1000, 1400)]);
    let turned = read(&path, &data, &metrics, &[(900, 724)]);
    assert!(corner[1] != corner[0] && corner[1] != turned[1]);
}

/// What KOReader kept of a PDF: the page, and a bookmark that names it.
#[test]
fn place_and_bookmark_are_taken_over_from_koreader() {
    let metrics = ScreenMetrics::compute(ScreenShape::PW4);
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Harbour.pdf");
    fs::write(&path, book()).unwrap();
    let sdr = root.path().join("Harbour.sdr");
    fs::create_dir_all(&sdr).unwrap();
    fs::write(
        sdr.join("metadata.pdf.lua"),
        r#"return {
    ["annotations"] = {
        [1] = {
            ["chapter"] = "The boats",
            ["datetime"] = "2026-01-01 10:00:00",
            ["page"] = 2,
            ["pageno"] = 2,
            ["text"] = "in The boats",
        },
    },
    ["last_page"] = 2,
    ["percent_finished"] = 0.66,
}
"#,
    )
    .unwrap();
    let data = data_folder(root.path());
    let toolbar = &read(&path, &data, &metrics, &[(536, 724)])[1];
    let screen = OpenBook::open(
        &path,
        &Sources {
            fonts: fonts_folder(),
            data: Some(data),
            ..Sources::default()
        },
        &AppSettings::default(),
        &metrics,
    )
    .unwrap();
    assert_eq!(screen.page(), 1);
    // The bookmark's sign is filled.
    let width = metrics.screen.width as usize;
    let dark = (90..160)
        .flat_map(|y| (850..910).map(move |x| toolbar[y * width + x]))
        .filter(|&p| p < 128)
        .count();
    assert!(dark > 600, "{dark}");
    golden("fixed-bookmarked", &canvas(&metrics, toolbar, true));
}
