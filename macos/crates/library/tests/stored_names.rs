// SPDX-License-Identifier: AGPL-3.0-only
//! The names that JSON output and saved files use. They must not change with
//! the names in the code: each value here has to read and be written as it is.

use kashkol_library::{
    AddKind, AddResult, Book, BookGroup, DetailsChange, Highlight, SavedPlaces, SortBy,
};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};

fn keeps<T: Serialize + DeserializeOwned>(written: Value) {
    let read: T = serde_json::from_value(written.clone()).unwrap();
    assert_eq!(serde_json::to_value(read).unwrap(), written);
}

#[test]
fn book() {
    keeps::<Book>(json!({
        "id": 1, "uuid": "u", "title": "T", "authors": ["A"], "tags": ["t"],
        "series": "S", "series_index": 1.0, "rating": 8, "publisher": "P",
        "pubdate": "2000", "languages": ["urd"], "description": "D",
        "identifiers": {"isbn": "1"}, "cover": "c.jpg",
        "custom": {"mine": {"type": "text", "value": "v"}},
        "pages": 2, "words": 3,
        "reading": {"percent": 40.0, "status": "on_hold", "rating": 4,
                    "review": "R", "last_read": "2000-01-01"},
        "highlight_count": 0,
        "files": [{"id": 1, "name": "T.epub", "path": "p", "format": "epub",
                   "size": 1, "sha256": "h", "missing": false, "has_original": false}],
        "added_at": 1, "modified_at": 2,
    }));
}

#[test]
fn changes() {
    keeps::<DetailsChange>(json!({
        "title": "T", "authors": ["A"], "tags": [], "series": "S", "series_index": 1.0,
        "rating": 8, "publisher": "P", "pubdate": "2000", "languages": [],
        "description": "D", "identifiers": {},
    }));
}

#[test]
fn places_and_highlights() {
    let place =
        json!({"place": "/x", "page": 1, "percent": 2.0, "dom_version": 3, "updated_at": 4});
    keeps::<SavedPlaces>(json!({"mac": place, "device": place, "kashkol": place}));
    for source in ["mac", "device", "kashkol"] {
        keeps::<Highlight>(json!({
            "id": 1, "source": source, "text": "t", "note": null, "chapter": null,
            "page": null, "created": null, "start": null, "end": null, "rects": null,
            "color": null, "style": null,
        }));
    }
}

#[test]
fn choices() {
    for sort in [
        "title",
        "author",
        "series",
        "added",
        "modified",
        "pubdate",
        "rating",
        "last_read",
        "percent",
        "pages",
    ] {
        keeps::<SortBy>(json!(sort));
    }
    for group in ["author", "tag", "series", "language"] {
        keeps::<BookGroup>(json!(group));
    }
    for kind in ["new_book", "new_format", "duplicate", "restored"] {
        keeps::<AddKind>(json!(kind));
    }
    keeps::<AddResult>(
        json!({"book_id": 1, "kind": "new_book", "file_name": "f", "warning": null}),
    );
}
