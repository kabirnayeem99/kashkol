//! The highlights of a record from before KOReader 2024.07, made the way the
//! Kindle app makes them: after KOReader's `migrateToAnnotations`. Then the
//! highlighted text was in `notes`, `text` was the user's note or an automatic
//! description that starts with the page, and how it is drawn was in another
//! table, by page.

use crate::lua::Lua;
use crate::sidecar::{boxes, text, SidecarHighlight};
use koreader_files::highlight::{is_automatic_text, same_page};

/// The style of a highlight whose drawing was lost
const USUAL_STYLE: &str = "lighten";

/// A bookmark, or a highlight taken for one
struct Bookmark<'a> {
    datetime: Option<&'a Lua>,
    pos0: Option<&'a Lua>,
    pos1: Option<&'a Lua>,
    page: Option<Lua>,
    highlighted: bool,
    notes: Option<&'a Lua>,
    table: Option<&'a Lua>,
}

impl<'a> Bookmark<'a> {
    fn read(table: &'a Lua) -> Self {
        Bookmark {
            datetime: table.get("datetime"),
            pos0: table.get("pos0"),
            pos1: table.get("pos1"),
            page: table.get("page").cloned(),
            highlighted: matches!(table.get("highlighted"), Some(Lua::Bool(true))),
            notes: table.get("notes"),
            table: Some(table),
        }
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

/// Whether the drawing `h`, listed under `page`, is that of the bookmark: the
/// same time, the same positions and, in a PDF, the same page
fn is_drawing_of(page: f64, h: &Lua, bm: &Bookmark) -> bool {
    // A position says its page; an old one has the page it is listed under
    let position = |place: Option<&Lua>| match place {
        Some(place @ Lua::Table(_)) => place.number("page"),
        _ => None,
    };
    let noted = match bm.page {
        Some(Lua::Number(n)) => Some(n),
        _ => None,
    };
    (bm.datetime.is_none() || h.get("datetime").is_none() || bm.datetime == h.get("datetime"))
        && same_place(h.get("pos0"), bm.pos0)
        && same_place(h.get("pos1"), bm.pos1)
        && same_page(
            position(h.get("pos0")).or(Some(page)),
            position(bm.pos0).or(noted),
        )
}

/// `/body/DocFragment[2]/body/p/text().5` as 2, 1, 1, 1, 5: a step without a
/// number is the first one
fn xpointer_order(xpointer: &str) -> Vec<u64> {
    let (path, offset) = xpointer
        .rsplit_once('.')
        .filter(|(_, n)| n.parse::<u64>().is_ok())
        .unwrap_or((xpointer, "0"));
    path.split('/')
        .skip(1)
        .map(|step| {
            step.split_once('[')
                .and_then(|(_, n)| n.trim_end_matches(']').parse().ok())
                .unwrap_or(1)
        })
        .chain(offset.parse())
        .collect()
}

/// The order in the book, as far as it can be told without the engine
fn order(place: Option<&Lua>) -> Vec<u64> {
    match place {
        Some(Lua::String(xpointer)) => xpointer_order(xpointer),
        Some(Lua::Number(page)) => vec![*page as u64],
        _ => Vec::new(),
    }
}

pub(crate) fn migrate(root: &Lua) -> Vec<SidecarHighlight> {
    let drawn: Vec<(f64, &Lua)> = root
        .get("highlight")
        .map(Lua::numbered)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|(page, list)| list.list().into_iter().map(move |h| (page, h)))
        .collect();
    let mut bookmarks: Vec<Bookmark> = root
        .get("bookmarks")
        .map(Lua::list)
        .unwrap_or_default()
        .into_iter()
        .map(Bookmark::read)
        .collect();
    let paging = bookmarks
        .first()
        .is_some_and(|b| matches!(b.page, Some(Lua::Number(_))))
        || root.get("last_page").is_some();
    // Before 2014 highlights were not in the bookmarks. One that is there all
    // the same is not taken a second time.
    if root.get("highlights_imported").is_none() {
        let written = bookmarks.len();
        for (page, h) in &drawn {
            // Without a position only the time can tell that it is the same one
            let known = |bm: &Bookmark| {
                bm.highlighted
                    && (h.get("pos0").is_some()
                        || h.get("datetime").is_some() && h.get("datetime") == bm.datetime)
                    && is_drawing_of(*page, h, bm)
            };
            if bookmarks[..written].iter().any(known) {
                continue;
            }
            let at = if paging {
                Some(Lua::Number(*page))
            } else {
                h.get("pos0").cloned()
            };
            let Some(at) = at else { continue };
            bookmarks.push(Bookmark {
                datetime: h.get("datetime"),
                pos0: h.get("pos0"),
                pos1: h.get("pos1"),
                page: Some(at),
                highlighted: true,
                notes: h.get("text"),
                table: None,
            });
        }
    }
    let empty = Lua::Nil;
    let mut found: Vec<_> = bookmarks
        .iter()
        .rev()
        .filter(|bm| bm.highlighted)
        .filter_map(|bm| {
            let drawing = drawn.iter().find(|(page, h)| is_drawing_of(*page, h, bm));
            let style = match drawing {
                // Not drawn, so no highlight
                Some((_, h)) => Some(text(h, "drawer")?),
                None => Some(USUAL_STYLE.to_owned()),
            };
            let own_page = match bm.page {
                Some(Lua::Number(n)) => Some(n as i64),
                _ => None,
            };
            let page = drawing.map(|(page, _)| *page as i64).or(own_page);
            let drawing = drawing.map_or(&empty, |(_, h)| *h);
            let bookmark = bm.table.unwrap_or(&empty);
            let quoted = match bm.notes {
                Some(Lua::String(s)) => s.trim().to_owned(),
                _ => String::new(),
            };
            let created = match bm.datetime {
                Some(Lua::String(s)) => Some(s.trim().to_owned()),
                _ => None,
            };
            let note = text(bookmark, "text").filter(|t| {
                let datetime = created.as_deref().map(str::as_bytes);
                !is_automatic_text(t.as_bytes(), quoted.as_bytes(), datetime)
            });
            let start = |place: Option<&Lua>| match place {
                Some(Lua::String(s)) => Some(s.clone()),
                _ => None,
            };
            let highlight = SidecarHighlight {
                note,
                text: quoted,
                chapter: text(bookmark, "chapter"),
                page,
                created,
                start: start(bm.pos0),
                end: start(bm.pos1),
                boxes: boxes(drawing, page),
                color: text(drawing, "color"),
                style,
            };
            Some(((order(bm.page.as_ref()), order(bm.pos1)), highlight))
        })
        .collect();
    // Stable: what has no place keeps the newest last
    found.sort_by(|(a, _), (b, _)| a.cmp(b));
    found.into_iter().map(|(_, highlight)| highlight).collect()
}

#[cfg(test)]
mod tests {
    use crate::sidecar::parse_sidecar;

    /// The same record as `old_bookmarks_migrate_as_in_koreader` of the Kindle
    /// app's `reading-data`
    #[test]
    fn the_same_as_on_the_kindle() {
        let old = br#"return {
    ["bookmarks"] = {
        [1] = { ["datetime"] = "d3", ["highlighted"] = true, ["notes"] = "three", ["page"] = "/p[9].0",
            ["pos0"] = "/p[9].0", ["pos1"] = "/p[9].4", ["text"] = "my own note", ["chapter"] = "c" },
        [2] = { ["datetime"] = "d2", ["notes"] = "in chapter", ["page"] = "/p[5].0", ["text"] = "" },
        [3] = { ["datetime"] = "d1", ["highlighted"] = true, ["notes"] = "one", ["page"] = "/p[2].0",
            ["pos0"] = "/p[2].0", ["pos1"] = "/p[2].4", ["text"] = "Page 2 one @ d1" },
    },
    ["highlight"] = {
        [2] = { [1] = { ["datetime"] = "d1", ["drawer"] = "invert", ["pos0"] = "/p[2].0", ["pos1"] = "/p[2].4", ["text"] = "one" } },
        [7] = { [1] = { ["datetime"] = "d0", ["drawer"] = "lighten", ["pos0"] = "/p[7].0", ["pos1"] = "/p[7].4", ["text"] = "before 2014" } },
        [9] = { [1] = { ["datetime"] = "d3", ["drawer"] = "underscore", ["color"] = "red", ["pos0"] = "/p[9].0", ["pos1"] = "/p[9].4", ["edited"] = true } },
    },
}"#;
        let got: Vec<_> = parse_sidecar(old)
            .unwrap()
            .highlights
            .into_iter()
            .map(|h| (h.text, h.note, h.style.unwrap_or_default(), h.page))
            .collect();
        let one = |text: &str, note: Option<&str>, style: &str, page| {
            (
                text.to_owned(),
                note.map(str::to_owned),
                style.to_owned(),
                Some(page),
            )
        };
        assert_eq!(
            got,
            [
                one("one", None, "invert", 2),
                one("before 2014", None, "lighten", 7),
                one("three", Some("my own note"), "underscore", 9),
            ]
        );
    }

    fn listed(record: &str) -> Vec<(String, String, Option<i64>)> {
        parse_sidecar(record.as_bytes())
            .unwrap()
            .highlights
            .into_iter()
            .map(|h| (h.text, h.style.unwrap_or_default(), h.page))
            .collect()
    }

    #[test]
    fn equal_words_on_two_pdf_pages_keep_their_own_page_and_style() {
        let record = r#"return {
    ["bookmarks"] = {
        [1] = { ["highlighted"] = true, ["notes"] = "same words", ["page"] = 9,
            ["pos0"] = { ["page"] = 9, ["x"] = 1, ["y"] = 2 }, ["pos1"] = { ["page"] = 9, ["x"] = 3, ["y"] = 2 } },
        [2] = { ["highlighted"] = true, ["notes"] = "same words", ["page"] = 3,
            ["pos0"] = { ["page"] = 3, ["x"] = 1, ["y"] = 2 }, ["pos1"] = { ["page"] = 3, ["x"] = 3, ["y"] = 2 } },
    },
    ["highlight"] = {
        [3] = { [1] = { ["drawer"] = "lighten",
            ["pos0"] = { ["page"] = 3, ["x"] = 1, ["y"] = 2 }, ["pos1"] = { ["page"] = 3, ["x"] = 3, ["y"] = 2 } } },
        [9] = { [1] = { ["drawer"] = "underscore",
            ["pos0"] = { ["page"] = 9, ["x"] = 1, ["y"] = 2 }, ["pos1"] = { ["page"] = 9, ["x"] = 3, ["y"] = 2 } } },
    },
    ["highlights_imported"] = true,
}"#;
        let on = |style: &str, page| ("same words".to_owned(), style.to_owned(), Some(page));
        assert_eq!(listed(record), [on("lighten", 3), on("underscore", 9)]);
    }

    #[test]
    fn a_highlight_of_an_older_record_is_there_once() {
        let record = r#"return {
    ["bookmarks"] = {
        [1] = { ["datetime"] = "d2", ["notes"] = "marked page", ["page"] = "/p[5].0", ["pos0"] = "/p[5].0", ["pos1"] = "/p[5].4" },
        [2] = { ["datetime"] = "d1", ["highlighted"] = true, ["notes"] = "in both", ["page"] = "/p[2].0",
            ["pos0"] = "/p[2].0", ["pos1"] = "/p[2].4" },
    },
    ["highlight"] = {
        [2] = { [1] = { ["datetime"] = "d1", ["drawer"] = "invert", ["pos0"] = "/p[2].0", ["pos1"] = "/p[2].4", ["text"] = "in both" } },
        [5] = { [1] = { ["datetime"] = "d2", ["drawer"] = "lighten", ["pos0"] = "/p[5].0", ["pos1"] = "/p[5].4", ["text"] = "drawn only" } },
    },
}"#;
        let one = |text: &str, style: &str, page| (text.to_owned(), style.to_owned(), Some(page));
        assert_eq!(
            listed(record),
            [one("in both", "invert", 2), one("drawn only", "lighten", 5)]
        );
    }
}
