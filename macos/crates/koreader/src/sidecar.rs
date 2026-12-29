use crate::lua::{self, Lua};
use crate::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KoreaderStatus {
    Reading,
    Finished,
    #[serde(rename = "on_hold")]
    SetAside,
}

/// A part of a PDF page, in points from its top left corner
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct PdfBox {
    /// From 1
    pub page: u32,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SidecarHighlight {
    pub text: String,
    pub note: Option<String>,
    pub chapter: Option<String>,
    pub page: Option<i64>,
    /// Local time on the e-reader, `YYYY-MM-DD HH:MM:SS`
    pub created: Option<String>,
    /// xpointers, only in reflowable books
    pub start: Option<String>,
    pub end: Option<String>,
    pub boxes: Vec<PdfBox>,
    pub color: Option<String>,
    pub style: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Sidecar {
    /// 0 to 100
    #[serde(rename = "percent")]
    pub progress: Option<f64>,
    /// xpointer of the top of the screen, only in reflowable books
    pub xpointer: Option<String>,
    /// From 1, only in PDFs and other books with fixed pages
    pub page: Option<u32>,
    /// The version of CREngine's DOM all xpointers here were made with. If there
    /// are xpointers but no version, KOReader takes the oldest.
    pub dom_version: Option<u32>,
    pub status: Option<KoreaderStatus>,
    /// 1 to 5
    pub rating: Option<u8>,
    pub review: Option<String>,
    /// The day the status was last changed, `YYYY-MM-DD`
    pub status_changed: Option<String>,
    pub highlights: Vec<SidecarHighlight>,
    /// Whether there is a list of highlights at all, if an empty one
    #[serde(default)]
    pub lists_highlights: bool,
    pub partial_md5: Option<String>,
}

pub fn sidecar_path(book_path: &str) -> String {
    let name_start = book_path.rfind('/').map_or(0, |i| i + 1);
    match book_path[name_start..].rfind('.') {
        Some(dot) => {
            let (stem, ext) = book_path.split_at(name_start + dot);
            format!("{stem}.sdr/metadata.{}.lua", &ext[1..])
        }
        None => format!("{book_path}.sdr/metadata._.lua"),
    }
}

fn text(table: &Lua, key: &str) -> Option<String> {
    table
        .str(key)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn page(table: &Lua, key: &str) -> Option<i64> {
    table.number(key).map(|n| n as i64)
}

fn whole(n: f64) -> Option<u32> {
    (n >= 1.0 && n <= f64::from(u32::MAX)).then_some(n as u32)
}

fn boxes(highlight: &Lua, page: Option<i64>) -> Vec<PdfBox> {
    let on_page = |table: &Lua, page: Option<u32>| -> Vec<PdfBox> {
        let (Some(page), Some(list)) = (page, table.get("pboxes")) else {
            return Vec::new();
        };
        list.list()
            .into_iter()
            .filter_map(|b| {
                Some(PdfBox {
                    page,
                    x: b.number("x")?,
                    y: b.number("y")?,
                    w: b.number("w")?,
                    h: b.number("h")?,
                })
            })
            .collect()
    };
    match highlight.get("ext") {
        Some(ext @ Lua::Table(_)) => ext
            .numbered()
            .into_iter()
            .flat_map(|(n, part)| on_page(part, whole(n)))
            .collect(),
        _ => on_page(highlight, page.and_then(|p| u32::try_from(p).ok())),
    }
}

/// Positions are xpointers, or tables with a page and coordinates
fn same_place(a: Option<&Lua>, b: Option<&Lua>) -> bool {
    match (a, b) {
        (Some(a @ Lua::Table(_)), Some(b @ Lua::Table(_))) => {
            a.number("x") == b.number("x") && a.number("y") == b.number("y")
        }
        _ => a == b,
    }
}

fn highlights(root: &Lua) -> Vec<SidecarHighlight> {
    if let Some(annotations) = root.get("annotations") {
        return annotations
            .list()
            .into_iter()
            .filter(|a| a.get("drawer").is_some())
            .map(|a| {
                let page = page(a, "pageno").or_else(|| page(a, "page"));
                SidecarHighlight {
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
            .collect();
    }
    // Before KOReader 2024.07: the highlighted text is in notes, and text is the
    // user's note or an automatic description that starts with the page. How it
    // is drawn is in another table, by page.
    let drawn: Vec<(i64, &Lua)> = root
        .get("highlight")
        .map(Lua::numbered)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|(page, list)| list.list().into_iter().map(move |h| (page as i64, h)))
        .collect();
    let empty = Lua::Nil;
    let mut ans: Vec<_> = root
        .get("bookmarks")
        .map(Lua::list)
        .unwrap_or_default()
        .into_iter()
        .filter(|b| matches!(b.get("highlighted"), Some(Lua::Bool(true))))
        .map(|b| {
            let quoted = text(b, "notes").unwrap_or_default();
            let own_page = page(b, "page");
            let found = drawn.iter().find(|(page, h)| {
                own_page.is_none_or(|own| own == *page)
                    && b.get("pos0").is_some()
                    && same_place(b.get("pos0"), h.get("pos0"))
                    && same_place(b.get("pos1"), h.get("pos1"))
                    && (h.get("datetime").is_none() || h.get("datetime") == b.get("datetime"))
            });
            let page = own_page.or(found.map(|(page, _)| *page));
            let drawn = found.map_or(&empty, |(_, h)| *h);
            SidecarHighlight {
                note: text(b, "text").filter(|t| *t != quoted && !t.contains(&quoted)),
                text: quoted,
                chapter: text(b, "chapter"),
                page,
                created: text(b, "datetime"),
                start: text(b, "pos0"),
                end: text(b, "pos1"),
                boxes: boxes(drawn, page),
                color: text(drawn, "color"),
                style: text(drawn, "drawer"),
            }
        })
        .collect();
    ans.reverse();
    ans
}

pub fn parse_sidecar(contents: &[u8]) -> Result<Sidecar> {
    let root = lua::parse(&String::from_utf8_lossy(contents))?;
    let empty = Lua::Nil;
    let summary = root.get("summary").unwrap_or(&empty);
    Ok(Sidecar {
        progress: root
            .number("percent_finished")
            .map(|p| (p * 100.0).clamp(0.0, 100.0)),
        xpointer: text(&root, "last_xpointer"),
        page: root.number("last_page").and_then(whole),
        dom_version: root.number("cre_dom_version").and_then(whole),
        status: match summary.str("status") {
            Some("reading") => Some(KoreaderStatus::Reading),
            Some("complete") => Some(KoreaderStatus::Finished),
            Some("abandoned") => Some(KoreaderStatus::SetAside),
            _ => None,
        },
        rating: summary
            .number("rating")
            .filter(|r| (1.0..=5.0).contains(r))
            .map(|r| r as u8),
        review: text(summary, "note"),
        status_changed: text(summary, "modified"),
        highlights: highlights(&root),
        lists_highlights: root.get("annotations").is_some(),
        partial_md5: text(&root, "partial_md5_checksum"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_are_stored_as_before() {
        for (status, name) in [
            (KoreaderStatus::Reading, "reading"),
            (KoreaderStatus::Finished, "finished"),
            (KoreaderStatus::SetAside, "on_hold"),
        ] {
            assert_eq!(serde_json::to_value(status).unwrap(), name);
        }
    }

    #[test]
    fn paths() {
        assert_eq!(sidecar_path("A b.epub"), "A b.sdr/metadata.epub.lua");
        assert_eq!(
            sidecar_path("x.y/A.v2.PDF"),
            "x.y/A.v2.sdr/metadata.PDF.lua"
        );
        assert_eq!(sidecar_path("x.y/A"), "x.y/A.sdr/metadata._.lua");
    }

    #[test]
    fn current_format() {
        let s = parse_sidecar(
            r#"return {
    ["annotations"] = {
        [1] = { ["chapter"] = "باب اول", ["datetime"] = "2026-12-01 10:00:00", ["drawer"] = "lighten", ["note"] = "n", ["pageno"] = 12, ["text"] = "متن" },
        [2] = { ["pageno"] = 13, ["text"] = "in a page bookmark" },
    },
    ["partial_md5_checksum"] = "abc",
    ["percent_finished"] = 0.425,
    ["summary"] = { ["modified"] = "2026-12-02", ["note"] = "good", ["rating"] = 4, ["status"] = "complete" },
}"#
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(s.progress, Some(42.5));
        assert_eq!(s.status, Some(KoreaderStatus::Finished));
        assert_eq!((s.rating, s.review.as_deref()), (Some(4), Some("good")));
        assert_eq!(s.highlights.len(), 1);
        assert_eq!(s.highlights[0].text, "متن");
        assert_eq!(s.highlights[0].page, Some(12));
    }

    #[test]
    fn old_format_and_empty() {
        let s = parse_sidecar(
            br#"return { ["bookmarks"] = {
            [1] = { ["highlighted"] = true, ["notes"] = "second", ["text"] = "my note" },
            [2] = { ["highlighted"] = true, ["notes"] = "first", ["text"] = "Page 3 first @ 2023" },
            [3] = { ["notes"] = "bookmark" } } }"#,
        )
        .unwrap();
        let got: Vec<_> = s
            .highlights
            .iter()
            .map(|h| (h.text.as_str(), h.note.as_deref()))
            .collect();
        assert_eq!(got, [("first", None), ("second", Some("my note"))]);
        assert_eq!(parse_sidecar(b"return {}").unwrap(), Sidecar::default());
    }

    #[test]
    fn places_and_positions() {
        let s = parse_sidecar(
            br#"return {
    ["annotations"] = {
        [1] = {
            ["color"] = "yellow", ["drawer"] = "underscore", ["pageno"] = 12, ["text"] = "a",
            ["page"] = "/body/DocFragment[11]/body/p[3]/text().0",
            ["pos0"] = "/body/DocFragment[11]/body/p[3]/text().0",
            ["pos1"] = "/body/DocFragment[11]/body/p[3]/text().9",
        },
    },
    ["cre_dom_version"] = 20240114,
    ["last_xpointer"] = "/body/DocFragment[12]/body/p[1]/text().5",
}"#,
        )
        .unwrap();
        assert_eq!(
            s.xpointer.as_deref(),
            Some("/body/DocFragment[12]/body/p[1]/text().5")
        );
        assert_eq!((s.page, s.dom_version), (None, Some(20240114)));
        let h = &s.highlights[0];
        assert_eq!(
            (h.start.as_deref(), h.end.as_deref()),
            (
                Some("/body/DocFragment[11]/body/p[3]/text().0"),
                Some("/body/DocFragment[11]/body/p[3]/text().9")
            )
        );
        assert_eq!(
            (h.page, h.color.as_deref(), h.style.as_deref()),
            (Some(12), Some("yellow"), Some("underscore"))
        );
        assert!(h.boxes.is_empty());
    }

    #[test]
    fn pdf_positions() {
        let s = parse_sidecar(
            br#"return {
    ["annotations"] = {
        [1] = {
            ["drawer"] = "lighten", ["page"] = 3, ["pageno"] = 3, ["text"] = "one page",
            ["pboxes"] = { [1] = { ["h"] = 12, ["w"] = 100.5, ["x"] = 72, ["y"] = 90 } },
            ["pos0"] = { ["page"] = 3, ["rotation"] = 0, ["x"] = 73, ["y"] = 95, ["zoom"] = 1.5 },
            ["pos1"] = { ["page"] = 3, ["rotation"] = 0, ["x"] = 170, ["y"] = 95, ["zoom"] = 1.5 },
        },
        [2] = {
            ["drawer"] = "lighten", ["page"] = 9, ["pageno"] = 9, ["text"] = "two pages",
            ["ext"] = {
                [10] = { ["pboxes"] = { [1] = { ["h"] = 1, ["w"] = 2, ["x"] = 3, ["y"] = 4 } } },
                [9] = { ["pboxes"] = { [1] = { ["h"] = 5, ["w"] = 6, ["x"] = 7, ["y"] = 8 } } },
            },
            ["pos0"] = { ["page"] = 9, ["x"] = 7, ["y"] = 8 },
            ["pos1"] = { ["page"] = 10, ["x"] = 5, ["y"] = 4 },
        },
        [3] = { ["drawer"] = "lighten", ["page"] = 11, ["pageno"] = 11, ["text"] = "no boxes" },
    },
    ["last_page"] = 14,
}"#,
        )
        .unwrap();
        assert_eq!((s.page, s.xpointer), (Some(14), None));
        let part = |page, x, y, w, h| PdfBox { page, x, y, w, h };
        let [one, two, none] = s.highlights.as_slice() else {
            panic!("{:?}", s.highlights)
        };
        assert_eq!((one.page, &one.start, &one.end), (Some(3), &None, &None));
        assert_eq!(one.boxes, [part(3, 72.0, 90.0, 100.5, 12.0)]);
        assert_eq!(
            two.boxes,
            [part(9, 7.0, 8.0, 6.0, 5.0), part(10, 3.0, 4.0, 2.0, 1.0)]
        );
        assert_eq!((none.page, none.boxes.len()), (Some(11), 0));
    }

    #[test]
    fn old_format_positions() {
        let s = parse_sidecar(
            br#"return {
    ["bookmarks"] = {
        [1] = { ["datetime"] = "d2", ["highlighted"] = true, ["notes"] = "b", ["page"] = "/b.0", ["pos0"] = "/b.0", ["pos1"] = "/b.4" },
        [2] = { ["datetime"] = "d1", ["highlighted"] = true, ["notes"] = "a", ["page"] = "/a.0", ["pos0"] = "/a.0", ["pos1"] = "/a.4" },
    },
    ["highlight"] = {
        [7] = { [1] = { ["datetime"] = "d1", ["drawer"] = "invert", ["pos0"] = "/a.0", ["pos1"] = "/a.4", ["text"] = "a" } },
    },
    ["last_xpointer"] = "/b.0",
}"#,
        )
        .unwrap();
        assert_eq!((s.xpointer.as_deref(), s.dom_version), (Some("/b.0"), None));
        let [a, b] = s.highlights.as_slice() else {
            panic!("{:?}", s.highlights)
        };
        assert_eq!(
            (a.start.as_deref(), a.end.as_deref(), a.page),
            (Some("/a.0"), Some("/a.4"), Some(7))
        );
        assert_eq!(a.style.as_deref(), Some("invert"));
        assert_eq!(
            (b.start.as_deref(), b.page, &b.style),
            (Some("/b.0"), None, &None)
        );

        let s = parse_sidecar(
            br#"return {
    ["bookmarks"] = {
        [1] = { ["datetime"] = "d", ["highlighted"] = true, ["notes"] = "a", ["page"] = 5,
            ["pos0"] = { ["page"] = 5, ["x"] = 1, ["y"] = 2 }, ["pos1"] = { ["page"] = 5, ["x"] = 3, ["y"] = 2 } },
    },
    ["highlight"] = {
        [4] = { [1] = { ["datetime"] = "d", ["drawer"] = "invert", ["pos0"] = { ["x"] = 1, ["y"] = 2 }, ["pos1"] = { ["x"] = 3, ["y"] = 2 } } },
        [5] = { [1] = { ["datetime"] = "d", ["drawer"] = "lighten",
            ["pboxes"] = { [1] = { ["h"] = 4, ["w"] = 3, ["x"] = 1, ["y"] = 2 } },
            ["pos0"] = { ["x"] = 1, ["y"] = 2 }, ["pos1"] = { ["x"] = 3, ["y"] = 2 } } },
    },
    ["last_page"] = 6,
}"#,
        )
        .unwrap();
        let h = &s.highlights[0];
        assert_eq!((s.page, h.page), (Some(6), Some(5)));
        assert_eq!((&h.start, h.style.as_deref()), (&None, Some("lighten")));
        assert_eq!(
            h.boxes,
            [PdfBox {
                page: 5,
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0
            }]
        );
    }
}
