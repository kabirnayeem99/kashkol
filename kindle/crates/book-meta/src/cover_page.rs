//! Finds the image of a cover page, for books whose metadata names no usable cover.

use crate::NotSure;
use crate::xml::{self, Handler};

/// crengine only looks into cover pages this small.
pub(crate) const MAX_COVER_PAGE: u64 = 5000;

/// Returns the image reference when the page is just one image, or starts with one
/// marked `alt="cover"`.
pub(crate) fn image_reference(data: &[u8]) -> Option<String> {
    let text = xml::decode(data).unwrap_or_else(|_| String::from_utf8_lossy(data).into_owned());
    let lower = text.to_ascii_lowercase();
    if !["<html", "<body", "<!doctype html", "<?xml"]
        .iter()
        .any(|sign| lower.contains(sign))
    {
        return None;
    }
    let mut scan = Scan::default();
    xml::parse(&text, true, &mut scan).ok()?;
    scan.finish_image();
    let only_image = !scan.has_text && !scan.more_images;
    (only_image || scan.marked_as_cover)
        .then_some(scan.image)
        .flatten()
}

#[derive(Default)]
struct Scan {
    open: Vec<String>,
    in_body: bool,
    /// Whether the element being read is an `img` or an `image`.
    current: Option<bool>,
    source: String,
    alt: String,
    image: Option<String>,
    marked_as_cover: bool,
    more_images: bool,
    has_text: bool,
    /// Set once crengine would have stopped walking the page.
    done: bool,
}

impl Scan {
    fn finish_image(&mut self) {
        let Some(is_img) = self.current.take() else {
            return;
        };
        let source = std::mem::take(&mut self.source);
        let alt = std::mem::take(&mut self.alt);
        if self.done {
            return;
        }
        if self.image.is_some() {
            self.more_images = true;
            self.done = true;
        } else if !source.is_empty() {
            self.marked_as_cover = is_img && alt.eq_ignore_ascii_case("cover");
            self.image = Some(source);
        }
    }
}

impl Handler for Scan {
    fn open(&mut self, name: &str) -> Result<(), NotSure> {
        self.finish_image();
        let outside_body = matches!(name, "html" | "head" | "title" | "meta" | "link" | "base")
            || name.starts_with('?')
            || self.open.iter().any(|open| open == "head");
        if name == "body" || !outside_body {
            if self.in_body {
                self.current = match name {
                    "img" => Some(true),
                    "image" => Some(false),
                    _ => None,
                };
            }
            self.in_body = true;
        }
        let void = matches!(
            name,
            "img" | "br" | "hr" | "meta" | "link" | "input" | "base"
        );
        if !void {
            // The size limit on a cover page also bounds this stack.
            self.open.push(name.to_owned());
        }
        Ok(())
    }

    fn attribute(&mut self, name: &str, value: String) -> Result<(), NotSure> {
        match (self.current, name) {
            (Some(true), "src") | (Some(false), "href") => self.source = value,
            (Some(true), "alt") => self.alt = value,
            _ => {}
        }
        Ok(())
    }

    fn close(&mut self, name: &str) -> Result<(), NotSure> {
        self.finish_image();
        if let Some(depth) = self.open.iter().rposition(|open| open == name) {
            self.open.truncate(depth);
        }
        Ok(())
    }

    fn text(&mut self, text: String) -> Result<(), NotSure> {
        self.finish_image();
        // SVG containers hold no text of their own.
        let hidden = matches!(
            self.open.last().map(String::as_str),
            Some("script" | "stylesheet" | "svg" | "g")
        );
        if !self.done && self.in_body && !hidden && !xml::trim(&text).is_empty() {
            self.has_text = true;
            self.done = true;
        }
        Ok(())
    }
}
