//! Highlights, notes and bookmarks: KOReader's `annotations` list, and the
//! `bookmarks` and `highlight` tables it used before 2024.

use crate::lua::{self, Key, Table, Value};
use koreader_files::highlight::{is_automatic_text, same_page};

/// One entry of `annotations`, with every field kept
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation(pub Table);

/// Which annotation it is, however its note or style change
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AnnotationId(Vec<u8>);

pub struct NewHighlight<'a> {
    /// xpointers
    pub start: &'a str,
    pub end: &'a str,
    pub text: &'a str,
    pub chapter: Option<&'a str>,
    /// Left out while it is not known: only a part of the book is laid out
    pub page_number: Option<u32>,
    /// `lighten`, `underscore`, `strikeout` or `invert`
    pub drawer: &'a str,
    pub color: &'a str,
    /// Local time, see [`crate::format_datetime`]
    pub datetime: &'a str,
}

fn text(value: &str) -> Option<Value> {
    Some(value.into())
}

impl Annotation {
    pub fn highlight(new: &NewHighlight) -> Self {
        let mut t = Table::default();
        t.set("page", text(new.start));
        t.set("pos0", text(new.start));
        t.set("pos1", text(new.end));
        t.set("text", text(new.text));
        t.set("chapter", new.chapter.map(Value::from));
        t.set("pageno", new.page_number.map(|n| f64::from(n).into()));
        t.set("drawer", text(new.drawer));
        t.set("color", text(new.color));
        t.set("datetime", text(new.datetime));
        Self(t)
    }

    /// A page bookmark
    pub fn bookmark(xpointer: &str, label: &str, page_number: Option<u32>, datetime: &str) -> Self {
        let mut t = Table::default();
        t.set("page", text(xpointer));
        t.set("text", text(label));
        t.set("pageno", page_number.map(|n| f64::from(n).into()));
        t.set("datetime", text(datetime));
        Self(t)
    }

    pub fn is_highlight(&self) -> bool {
        self.0.get("drawer").is_some()
    }

    /// As KOReader's matching: the kind and the positions
    pub fn id(&self) -> AnnotationId {
        let mut key = Table::default();
        key.set("highlight", Some(self.is_highlight().into()));
        for name in ["page", "pos0", "pos1"] {
            let value = match self.0.get(name) {
                // PDF positions also record the zoom, which does not matter
                Some(Value::Table(position)) => {
                    let mut kept = Table::default();
                    for part in ["page", "x", "y"] {
                        kept.set(part, position.get(part).cloned());
                    }
                    Some(kept.into())
                }
                other => other.cloned(),
            };
            key.set(name, value);
        }
        AnnotationId(lua::dump(&key))
    }

    pub fn set_note(&mut self, note: Option<&str>) {
        self.0
            .set("note", note.filter(|n| !n.is_empty()).map(Value::from));
    }

    pub fn set_style(&mut self, drawer: &str, color: &str) {
        self.0.set("drawer", text(drawer));
        self.0.set("color", text(color));
    }

    /// When it was last made or edited
    pub(crate) fn changed(&self) -> &[u8] {
        match self
            .0
            .get("datetime_updated")
            .or_else(|| self.0.get("datetime"))
        {
            Some(Value::String(s)) => s,
            _ => b"",
        }
    }

    /// The order in the book, as far as it can be told without the engine:
    /// by place, page bookmarks first, then by end. KOReader sorts again when
    /// told that the list was changed.
    pub(crate) fn order(&self) -> (Vec<u64>, bool, Vec<u64>) {
        let place = |name| match self.0.get(name) {
            Some(Value::String(xpointer)) => xpointer_order(&String::from_utf8_lossy(xpointer)),
            Some(Value::Number(page)) => vec![*page as u64],
            _ => Vec::new(),
        };
        (place("page"), self.is_highlight(), place("pos1"))
    }
}

/// `/body/DocFragment[2]/body/p/text().5` as 1, 2, 1, 1, 1, 5: a step without
/// a number is the first one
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

/// The annotations of a book, from whichever format it has
pub(crate) fn of(root: &Table) -> Vec<Annotation> {
    match root.table("annotations") {
        Some(list) => list
            .list()
            .filter_map(|v| match v {
                Value::Table(t) => Some(Annotation(t.clone())),
                _ => None,
            })
            .collect(),
        None => migrate(root),
    }
}

/// KOReader's `migrateToAnnotations` and `buildAnnotation`, without the
/// engine: page numbers and chapters are those that were saved
fn migrate(root: &Table) -> Vec<Annotation> {
    let empty = Table::default();
    let highlights = root.table("highlight").unwrap_or(&empty);
    let drawn: Vec<(&Key, &Table)> = highlights
        .0
        .iter()
        .filter_map(|(page, list)| match list {
            Value::Table(list) => Some((page, list)),
            _ => None,
        })
        .flat_map(|(page, list)| {
            list.list().filter_map(move |h| match h {
                Value::Table(h) => Some((page, h)),
                _ => None,
            })
        })
        .collect();
    let mut bookmarks: Vec<Table> = root
        .table("bookmarks")
        .unwrap_or(&empty)
        .list()
        .filter_map(|v| match v {
            Value::Table(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    let paging = bookmarks
        .first()
        .is_some_and(|b| matches!(b.get("page"), Some(Value::Number(_))))
        || root.get("last_page").is_some();
    // Before 2014 highlights were not in the bookmarks. One that is there all
    // the same is not taken a second time.
    if root.get("highlights_imported").is_none() {
        let written = bookmarks.len();
        for (page, h) in &drawn {
            // Without a position only the time can tell that it is the same one
            let known = |bm: &Table| {
                bm.bool("highlighted") == Some(true)
                    && (h.get("pos0").is_some()
                        || h.get("datetime").is_some() && h.get("datetime") == bm.get("datetime"))
                    && is_drawing_of(page, h, bm)
            };
            if bookmarks[..written].iter().any(known) {
                continue;
            }
            let at = match (paging, page) {
                (true, Key::Number(n)) => Some(Value::Number(*n)),
                _ => h.get("pos0").cloned(),
            };
            let Some(at) = at else { continue };
            let mut item = Table::default();
            item.set("page", Some(at));
            item.set("highlighted", Some(true.into()));
            item.set("notes", h.get("text").cloned());
            for name in ["datetime", "pos0", "pos1"] {
                item.set(name, h.get(name).cloned());
            }
            bookmarks.push(item);
        }
    }
    let mut ans: Vec<Annotation> = bookmarks
        .iter()
        .rev()
        .map(|bm| {
            let highlighted = bm.bool("highlighted") == Some(true);
            let found = drawn
                .iter()
                .find(|(page, h)| highlighted && is_drawing_of(page, h, bm));
            let mut t = Table::default();
            for name in ["datetime", "chapter", "page", "pos0", "pos1"] {
                t.set(name, bm.get(name).cloned());
            }
            t.set("text", bm.get("notes").cloned());
            t.set("note", own_note(bm));
            match found {
                Some((page, h)) => {
                    for name in ["drawer", "color", "pboxes", "ext"] {
                        t.set(name, h.get(name).cloned());
                    }
                    t.set("text_edited", h.get("edited").cloned());
                    if let Key::Number(n) = page {
                        t.set("pageno", Some(Value::Number(*n)));
                    }
                }
                // A highlight whose drawing was lost gets the usual one
                None if highlighted => {
                    t.set("drawer", text("lighten"));
                }
                None => {}
            }
            if t.get("pageno").is_none() {
                if let Some(Value::Number(n)) = bm.get("page") {
                    t.set("pageno", Some(Value::Number(*n)));
                }
            }
            Annotation(t)
        })
        .collect();
    ans.sort_by_cached_key(Annotation::order);
    ans
}

/// Whether the drawing `h`, listed under `page`, is that of the bookmark: the
/// same time, the same positions and, in a PDF, the same page
fn is_drawing_of(page: &Key, h: &Table, bm: &Table) -> bool {
    let same = |name| match (h.get(name), bm.get(name)) {
        (Some(Value::Table(a)), Some(Value::Table(b))) => {
            a.get("x") == b.get("x") && a.get("y") == b.get("y")
        }
        (a, b) => a == b,
    };
    // A position says its page; an old one has the page it is listed under
    let position = |t: &Table| match t.get("pos0") {
        Some(Value::Table(position)) => position.number("page"),
        _ => None,
    };
    let listed = match page {
        Key::Number(n) => Some(*n),
        _ => None,
    };
    let noted = match bm.get("page") {
        Some(Value::Number(n)) => Some(*n),
        _ => None,
    };
    (bm.get("datetime").is_none()
        || h.get("datetime").is_none()
        || bm.get("datetime") == h.get("datetime"))
        && same("pos0")
        && same("pos1")
        && same_page(position(h).or(listed), position(bm).or(noted))
}

/// The old `text` field is the user's note, or a description KOReader made:
/// "Page 3 the highlighted words @ 2023-01-01 10:00:00"
fn own_note(bm: &Table) -> Option<Value> {
    let note = match bm.get("text") {
        Some(Value::String(s)) if !s.is_empty() => s,
        _ => return None,
    };
    if let Some(Value::String(quoted)) = bm.get("notes") {
        let datetime = match bm.get("datetime") {
            Some(Value::String(at)) => Some(at.as_slice()),
            _ => None,
        };
        if is_automatic_text(note, quoted, datetime) {
            return None;
        }
    }
    Some(Value::String(note.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(record: &str) -> Vec<(String, String, Option<f64>)> {
        let root = lua::parse(record.as_bytes()).unwrap();
        let text = |a: &Annotation, name| match a.0.get(name) {
            Some(Value::String(s)) => String::from_utf8_lossy(s).into_owned(),
            _ => String::new(),
        };
        of(&root)
            .iter()
            .filter(|a| a.is_highlight())
            .map(|a| (text(a, "text"), text(a, "drawer"), a.0.number("pageno")))
            .collect()
    }

    fn one(text: &str, style: &str, page: f64) -> (String, String, Option<f64>) {
        (text.to_owned(), style.to_owned(), Some(page))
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
        let on = |style, page| one("same words", style, page);
        assert_eq!(listed(record), [on("lighten", 3.0), on("underscore", 9.0)]);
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
        assert_eq!(
            listed(record),
            [
                one("in both", "invert", 2.0),
                one("drawn only", "lighten", 5.0)
            ]
        );
    }
}
