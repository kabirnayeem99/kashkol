//! The plain view of highlights and the reading status. Copied, in the part
//! used here, from the `sidecar.rs` of Kashkol's `koreader` crate on the Mac
//! (same owner, GPL-3.0), so that this crate stands alone.

use crate::lua::{Key, Table, Value};
use crate::Annotation;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadingStatus {
    Reading,
    Finished,
    OnHold,
}

/// A part of a PDF page, in points from its top left corner
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PageBox {
    /// From 1
    pub page: u32,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Highlight {
    pub text: String,
    pub note: Option<String>,
    pub chapter: Option<String>,
    pub page: Option<i64>,
    /// Local time on the device, `YYYY-MM-DD HH:MM:SS`
    pub created: Option<String>,
    /// xpointers, only in reflowable books
    pub start: Option<String>,
    pub end: Option<String>,
    pub boxes: Vec<PageBox>,
    pub color: Option<String>,
    pub style: Option<String>,
}

fn text(table: &Table, name: &str) -> Option<String> {
    table
        .str(name)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn boxes(highlight: &Table, page: Option<i64>) -> Vec<PageBox> {
    let on_page = |table: &Table, page: Option<u32>| -> Vec<PageBox> {
        let (Some(page), Some(list)) = (page, table.table("pboxes")) else {
            return Vec::new();
        };
        list.list()
            .filter_map(|b| match b {
                Value::Table(b) => Some(PageBox {
                    page,
                    x: b.number("x")?,
                    y: b.number("y")?,
                    w: b.number("w")?,
                    h: b.number("h")?,
                }),
                _ => None,
            })
            .collect()
    };
    match highlight.table("ext") {
        // One part for each page, under its number
        Some(ext) => ext
            .0
            .iter()
            .flat_map(|(key, part)| match (key, part) {
                (Key::Number(n), Value::Table(part)) if *n >= 1.0 => on_page(part, Some(*n as u32)),
                _ => Vec::new(),
            })
            .collect(),
        None => on_page(highlight, page.and_then(|p| u32::try_from(p).ok())),
    }
}

/// `None` for a page bookmark, which has no drawer
pub(crate) fn of(annotation: &Annotation) -> Option<Highlight> {
    let a = &annotation.0;
    annotation.is_highlight().then(|| {
        let page = a
            .number("pageno")
            .or_else(|| a.number("page"))
            .map(|p| p as i64);
        Highlight {
            text: text(a, "text").unwrap_or_default(),
            note: text(a, "note"),
            chapter: text(a, "chapter"),
            page,
            created: text(a, "datetime"),
            start: text(a, "pos0"),
            end: text(a, "pos1"),
            boxes: boxes(a, page),
            color: text(a, "color"),
            style: text(a, "drawer"),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_highlights_over_pages() {
        let t = crate::lua::parse(
            br#"return { ["drawer"] = "lighten", ["pageno"] = 9, ["text"] = " two pages ",
            ["ext"] = {
                [10] = { ["pboxes"] = { [1] = { ["h"] = 1, ["w"] = 2, ["x"] = 3, ["y"] = 4 } } },
                [9] = { ["pboxes"] = { [1] = { ["h"] = 5, ["w"] = 6, ["x"] = 7, ["y"] = 8 } } },
            },
            ["pos0"] = { ["page"] = 9, ["x"] = 7, ["y"] = 8 } }"#,
        )
        .unwrap();
        let h = of(&Annotation(t)).unwrap();
        assert_eq!(
            (h.text.as_str(), h.page, &h.start),
            ("two pages", Some(9), &None)
        );
        let part = |page, x, y, w, h| PageBox { page, x, y, w, h };
        assert_eq!(
            h.boxes,
            [part(9, 7.0, 8.0, 6.0, 5.0), part(10, 3.0, 4.0, 2.0, 1.0)]
        );
        assert_eq!(of(&Annotation(Table::default())), None);
    }
}
