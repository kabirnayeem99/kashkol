use crate::{failed, Result};
use kashkol_core::epub::copy_protection;
use kashkol_reader as reader;
use std::path::{Path, PathBuf};

/// Sizes are in pixels of the screen
#[derive(uniffi::Record)]
pub struct EpubAppearance {
    pub font: String,
    pub fallback_fonts: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub margin_x: u32,
    pub margin_y: u32,
    pub font_size: u32,
    /// In percent of the normal one
    pub line_spacing: u32,
    pub two_columns: bool,
    pub scale: f64,
    pub book_fonts: bool,
    pub paper: u32,
    pub ink: u32,
}

impl From<EpubAppearance> for reader::Appearance {
    fn from(l: EpubAppearance) -> Self {
        Self {
            font: l.font,
            fallback_fonts: l.fallback_fonts,
            width: l.width,
            height: l.height,
            margin_x: l.margin_x,
            margin_y: l.margin_y,
            font_size: l.font_size,
            line_spacing: l.line_spacing,
            two_columns: l.two_columns,
            scale: l.scale,
            book_styles: true,
            book_fonts: l.book_fonts,
            paper: l.paper,
            ink: l.ink,
        }
    }
}

/// Four bytes for each pixel: blue, green, red, unused
#[derive(uniffi::Record)]
pub struct EpubPageImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(uniffi::Record)]
pub struct EpubChapter {
    pub depth: u32,
    pub page: u32,
    pub title: String,
    pub xpointer: String,
}

#[derive(uniffi::Record)]
pub struct EpubRange {
    pub start: String,
    pub end: String,
}

#[derive(uniffi::Record)]
pub struct EpubSelection {
    pub start: String,
    pub end: String,
    pub text: String,
}

#[derive(uniffi::Record)]
pub struct EpubMatch {
    pub page: u32,
    pub start: String,
    pub end: String,
    pub before: String,
    pub text: String,
    pub after: String,
}

/// In pixels from the top left of the page
#[derive(uniffi::Record)]
pub struct EpubRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[uniffi::export]
pub fn set_up_epub_reader(cache_folder: String, hyphenation_folder: String, fonts: Vec<String>) {
    let fonts: Vec<PathBuf> = fonts.into_iter().map(PathBuf::from).collect();
    reader::set_up(
        Path::new(&cache_folder),
        Path::new(&hyphenation_folder),
        &fonts,
    );
}

#[uniffi::export]
pub fn epub_font_names() -> Vec<String> {
    reader::font_names()
}

#[uniffi::export]
pub fn oldest_dom_version() -> u32 {
    reader::OLDEST_DOM_VERSION
}

/// Pages are counted from 0
#[derive(uniffi::Object)]
pub struct EpubDocument(reader::Document);

#[uniffi::export]
impl EpubDocument {
    #[uniffi::constructor]
    pub fn open(
        path: String,
        appearance: EpubAppearance,
        language: String,
        dom_version: Option<u32>,
    ) -> Result<Self> {
        let path = Path::new(&path);
        let is_epub = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("epub"));
        if is_epub && !starts_like_zip(path) {
            return Err(failed(
                "The file of this book is damaged, it is not an EPUB.",
            ));
        }
        if let Some(scheme) = is_epub.then(|| copy_protection(path)).flatten() {
            return Err(failed(format!(
                "This book is protected against copying ({scheme}), only the shop's own app can open it."
            )));
        }
        reader::Document::open(path, &appearance.into(), &language, dom_version)
            .map(Self)
            .map_err(failed)
    }

    pub fn dom_version(&self) -> u32 {
        self.0.dom_version()
    }

    pub fn set_appearance(&self, appearance: EpubAppearance) {
        self.0.set_appearance(&appearance.into());
    }

    pub fn page_count(&self) -> u32 {
        self.0.page_count()
    }

    pub fn xpointer_at_page(&self, page: u32) -> String {
        self.0.xpointer_at_page(page)
    }

    pub fn page_of_xpointer(&self, xpointer: String) -> Option<u32> {
        self.0.page_of_xpointer(&xpointer)
    }

    pub fn contents(&self) -> Vec<EpubChapter> {
        let chapters = self.0.contents().into_iter();
        chapters
            .map(|c| EpubChapter {
                depth: c.depth,
                page: c.page,
                title: c.title,
                xpointer: c.xpointer,
            })
            .collect()
    }

    pub fn draw(&self, page: u32) -> EpubPageImage {
        let p = self.0.draw(page);
        EpubPageImage {
            width: p.width,
            height: p.height,
            pixels: p.pixels,
        }
    }

    pub fn page_text(&self, page: u32) -> String {
        self.0.page_text(page)
    }

    pub fn select(&self, page: u32, x0: i32, y0: i32, x1: i32, y1: i32) -> Option<EpubSelection> {
        let s = self.0.select(page, (x0, y0), (x1, y1), false)?;
        Some(EpubSelection {
            start: s.start,
            end: s.end,
            text: s.text,
        })
    }

    pub fn boxes(&self, page: u32, ranges: Vec<EpubRange>) -> Vec<Vec<EpubRect>> {
        let rects = |r: &EpubRange| {
            let boxes = self.0.boxes(page, &r.start, &r.end).into_iter();
            boxes
                .map(|b| EpubRect {
                    x: b.x,
                    y: b.y,
                    width: b.width,
                    height: b.height,
                })
                .collect()
        };
        ranges.iter().map(rects).collect()
    }

    pub fn link_at(&self, page: u32, x: i32, y: i32) -> Option<String> {
        self.0.link_at(page, x, y)
    }

    pub fn page_of_link(&self, link: String) -> Option<u32> {
        self.0.page_of_link(&link)
    }

    pub fn search(&self, text: String, max: u32) -> Vec<EpubMatch> {
        let found = self.0.search(&text, max).into_iter();
        found
            .map(|m| EpubMatch {
                page: m.page,
                start: m.start,
                end: m.end,
                before: m.before,
                text: m.text,
                after: m.after,
            })
            .collect()
    }
}

fn starts_like_zip(path: &Path) -> bool {
    use std::io::Read;
    let mut start = [0; 2];
    std::fs::File::open(path).is_ok_and(|mut f| f.read_exact(&mut start).is_ok()) && start == *b"PK"
}
