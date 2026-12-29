//! The picture of a first page that is a cover: a page that is just one picture,
//! or starts with one marked `alt="cover"`.

/// Only pages this small are looked into
pub const MAX_COVER_PAGE_BYTES: u64 = 5000;

/// What a page is made of. An app's own parser tells each piece in turn, with
/// element and attribute names without their prefix.
#[derive(Default)]
pub struct CoverPage {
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
    /// Set once the walk of the page would have stopped.
    done: bool,
}

/// Whether a file's text is a page at all
pub fn is_page(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["<html", "<body", "<!doctype html", "<?xml"]
        .iter()
        .any(|sign| lower.contains(sign))
}

impl CoverPage {
    pub fn open(&mut self, name: &str) {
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
    }

    pub fn attribute(&mut self, name: &str, value: String) {
        match (self.current, name) {
            (Some(true), "src") | (Some(false), "href") => self.source = value,
            (Some(true), "alt") => self.alt = value,
            _ => {}
        }
    }

    pub fn close(&mut self, name: &str) {
        self.finish_image();
        if let Some(depth) = self.open.iter().rposition(|open| open == name) {
            self.open.truncate(depth);
        }
    }

    /// `blank` is text of nothing but spaces
    pub fn text(&mut self, blank: bool) {
        self.finish_image();
        // SVG containers hold no text of their own.
        let hidden = matches!(
            self.open.last().map(String::as_str),
            Some("script" | "stylesheet" | "svg" | "g")
        );
        if !self.done && self.in_body && !hidden && !blank {
            self.has_text = true;
            self.done = true;
        }
    }

    /// The link of the picture, as the page writes it
    pub fn picture(mut self) -> Option<String> {
        self.finish_image();
        let only_image = !self.has_text && !self.more_images;
        (only_image || self.marked_as_cover)
            .then_some(self.image)
            .flatten()
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    fn picture_and_words(alt: &str) -> Option<String> {
        let mut page = CoverPage::default();
        page.open("body");
        page.open("img");
        page.attribute("src", "a.jpg".into());
        page.attribute("alt", alt.into());
        page.close("img");
        page.text(false);
        page.picture()
    }

    #[test]
    fn words_beside_a_picture_need_it_marked() {
        assert_eq!(picture_and_words(""), None);
        assert_eq!(picture_and_words("Cover").as_deref(), Some("a.jpg"));
    }
}
