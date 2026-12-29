//! The names that saved suggestions use. They must not change with the names
//! in the code.

use kashkol_core::Suggestion;
use serde_json::json;

#[test]
fn a_saved_suggestion_reads_and_is_written_as_it_is() {
    let saved = json!({
        "id": "1-2-3", "created_at": 1, "book_id": 2, "book_uuid": "u", "book_title": "T",
        "update": {"title": "N", "authors": null, "tags": null, "series": null,
                   "series_index": null, "rating": 8, "publisher": null, "pubdate": null,
                   "languages": null, "description": null, "identifiers": null},
        "hardcover": {"book": 3, "edition": null},
        "reason": "r",
    });
    let read: Suggestion = serde_json::from_value(saved.clone()).unwrap();
    assert_eq!(serde_json::to_value(read).unwrap(), saved);
}
