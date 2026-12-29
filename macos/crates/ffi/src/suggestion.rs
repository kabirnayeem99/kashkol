//! A suggested change, as the app shows it

use kashkol_core as core;
use kashkol_core::library as lib;
use std::collections::BTreeMap;

#[derive(Debug, Clone, uniffi::Record)]
pub struct FieldChange {
    pub field: String,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Suggestion {
    pub id: String,
    pub created_at: u64,
    pub book_id: Option<i64>,
    pub book_title: String,
    pub book_exists: bool,
    pub reason: String,
    pub changes: Vec<FieldChange>,
    /// For a suggested book of hardcover.app, its page there
    pub hardcover_url: Option<String>,
}

pub(crate) fn suggestion(p: core::Suggestion, book: Option<lib::Book>) -> Suggestion {
    fn pairs(map: &BTreeMap<String, String>) -> String {
        let items: Vec<_> = map.iter().map(|(k, v)| format!("{k}:{v}")).collect();
        items.join(", ")
    }
    fn number(n: Option<impl ToString>) -> String {
        n.map(|n| n.to_string()).unwrap_or_default()
    }
    fn stars(n: Option<lib::HalfStars>) -> String {
        number(n.map(lib::HalfStars::stars))
    }
    let old = book.as_ref();
    let u = p.update;
    let link = p
        .hardcover
        .map(|h| format!("https://hardcover.app/id/book/{}", h.book));
    let mut changes = Vec::new();
    let mut add = |field: &str, before: Option<String>, after: Option<String>| {
        if let Some(after) = after {
            changes.push(FieldChange {
                field: field.into(),
                before: before.unwrap_or_default(),
                after,
            });
        }
    };
    add("Title", old.map(|b| b.title.clone()), u.title);
    add(
        "Authors",
        old.map(|b| b.authors.join(", ")),
        u.authors.map(|l| l.join(", ")),
    );
    add(
        "Tags",
        old.map(|b| b.tags.join(", ")),
        u.tags.map(|l| l.join(", ")),
    );
    add("Series", old.and_then(|b| b.series.clone()), u.series);
    add(
        "Number in series",
        old.map(|b| number(b.series_index)),
        u.series_index.map(|n| n.to_string()),
    );
    add(
        "Stars",
        old.map(|b| stars(b.rating_half_stars)),
        u.rating_half_stars.map(|n| stars(Some(n))),
    );
    add(
        "Publisher",
        old.and_then(|b| b.publisher.clone()),
        u.publisher,
    );
    add("Published", old.and_then(|b| b.pubdate.clone()), u.pubdate);
    add(
        "Languages",
        old.map(|b| b.languages.join(", ")),
        u.languages.map(|l| l.join(", ")),
    );
    add(
        "Description",
        old.and_then(|b| b.description.clone()),
        u.description,
    );
    add(
        "Identifiers",
        old.map(|b| pairs(&b.identifiers)),
        u.identifiers.as_ref().map(pairs),
    );
    Suggestion {
        id: p.id,
        created_at: p.created_at,
        book_id: book.as_ref().map(|b| b.id),
        book_title: book.as_ref().map_or(p.book_title, |b| b.title.clone()),
        book_exists: book.is_some(),
        reason: p.reason,
        changes,
        hardcover_url: link,
    }
}
