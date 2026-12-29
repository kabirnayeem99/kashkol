//! The word card's text beside a page of a book at its default size, by the
//! height of the letters.
//!
//! The engine is one for the process, so everything is in one test.

mod common;

use common::{fonts_folder, zip};
use kashkol::reader::appearance::{BookLanguage, Language, page_style};
use kashkol_engine::{Document, PageStyle, Setup, set_up};
use kashkol_services::lookup::{Article, Block, How, Kind, Language as Words, Script, Span};
use kashkol_services::wiki::{self, Error, Search, Summary};
use reading_data::{AppSettings, Appearance};
use std::cell::RefCell;
use std::sync::Arc;
use ui::draw::{Refresh, Retained};
use ui::text::Fonts;
use ui::widgets::ScreenSize;
use word_card::{Context, Meanings, Pending, Source, WordCard};

struct Ready<T>(RefCell<Option<T>>);

impl<T> Pending<T> for Ready<T> {
    fn try_take(&self) -> Option<T> {
        self.0.borrow_mut().take()
    }

    fn stop(self: Box<Self>) {}
}

/// One entry of one line.
struct Says(&'static str);

impl Source for Says {
    fn lookup(&self, _: String, _: Words) -> Box<dyn Pending<Meanings>> {
        let span = Span {
            text: self.0.into(),
            bold: false,
            italic: false,
            script: Script::Latin,
            lang: None,
        };
        let entry = Article {
            headword: self.0.into(),
            dictionary: String::new(),
            blocks: vec![Block {
                kind: Kind::Paragraph,
                depth: 0,
                rtl: false,
                spans: vec![span],
            }],
        };
        Box::new(Ready(RefCell::new(Some(Meanings {
            entries: vec![entry],
            how: How::Direct,
        }))))
    }

    fn search(&self, _: String, _: String) -> Box<dyn Pending<Result<Search, Error>>> {
        unreachable!("only the dictionary is asked")
    }

    fn summary(&self, _: String, _: String) -> Box<dyn Pending<Result<Summary, Error>>> {
        unreachable!("only the dictionary is asked")
    }

    fn article(&self, _: String, _: String) -> Box<dyn Pending<Result<Arc<wiki::Article>, Error>>> {
        unreachable!("only the dictionary is asked")
    }
}

/// The height of the first line of ink between `top` and `foot`, left of the
/// scroll bar.
fn first_line(pixels: &[u8], width: usize, (top, foot): (usize, usize)) -> usize {
    let ink = |y: usize| {
        pixels[y * width + 40..y * width + 960]
            .iter()
            .any(|&p| p < 128)
    };
    let start = (top..foot).find(|&y| ink(y)).expect("some ink");
    (start..foot).take_while(|&y| ink(y)).count()
}

fn on_page(language: &str, text: &str) -> usize {
    let paragraphs = format!("<p>{}</p>", format!("{text} ").repeat(3)).repeat(3);
    let page = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" lang="{language}"><head><title>1</title></head><body>{paragraphs}</body></html>"#
    );
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let opf = format!(
        r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Made up</dc:title><dc:language>{language}</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#
    );
    let path = std::env::temp_dir().join(format!(
        "kashkol-card-{language}-{}.epub",
        std::process::id()
    ));
    let data = zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("c.opf", opf.as_bytes()),
        ("a.xhtml", page.as_bytes()),
    ]);
    std::fs::write(&path, data).unwrap();
    let style = page_style(
        &AppSettings::default(),
        Language::of(language),
        &Appearance::default(),
        &PageStyle::default(),
        300,
    );
    let document = Document::open(&path, &style, language, None).unwrap();
    let picture = document.draw(0).unwrap();
    let _ = std::fs::remove_file(path);
    let height = picture.height as usize;
    first_line(&picture.pixels, picture.width as usize, (0, height))
}

fn on_card(fonts: &mut Fonts, text: &'static str) -> usize {
    let source = Says(text);
    let context = Context {
        word: text.into(),
        language: "en".into(),
    };
    let mut card = WordCard::open(&source, ScreenSize::PW4, context);
    assert!(card.poll(&source));
    let nodes = card.nodes(fonts);
    let mut drawn = ui::canvas::Canvas::new(1072, 1448);
    Retained::default().render(
        ScreenSize::PW4,
        &mut drawn,
        fonts,
        &(),
        nodes,
        Refresh::Normal,
    );
    // Under the tabs and above the dictionary's name.
    let area = card.area();
    let rows = (area.y as usize + 120, area.bottom() as usize - 130);
    first_line(&drawn.pixels, 1072, rows)
}

#[test]
fn the_card_is_no_larger_than_a_book() {
    let fonts = std::fs::read_dir(fonts_folder())
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "ttf"))
        .collect();
    set_up(&Setup {
        fonts,
        ..Setup::default()
    })
    .unwrap();
    let mut fonts = Fonts::open(&fonts_folder()).unwrap();
    // The height of an x, a Bangla ka and an alif are the same on both.
    for (language, text) in [("en", "xxxx"), ("bn", "ককক"), ("ur", "اااا")] {
        let (page, card) = (on_page(language, text), on_card(&mut fonts, text));
        println!("{language}: page {page}, card {card}");
        assert!(card.abs_diff(page) <= 1, "{language}: {card} for {page}");
    }
}
