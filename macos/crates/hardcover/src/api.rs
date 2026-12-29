//! The requests to Hardcover's GraphQL, one top-level field each, so that
//! each counts as one against the limits. What comes back is text from
//! strangers: it is only read as data.

use crate::{http, Config, Error};
use kashkol_library::HardcoverId;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

/// A book a book of the library may be
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub book: HardcoverId,
    pub title: String,
    pub authors: Vec<String>,
    pub year: Option<i64>,
}

/// Why a request brought nothing
pub(crate) enum Failed {
    /// The access token is not accepted
    Token,
    /// Try again, not before this long
    Later(Option<Duration>),
}

pub(crate) struct Answer {
    pub data: Value,
    /// How long to wait before the next request
    pub wait: Duration,
}

/// The seconds of a `RateLimit` header to wait: those of a bucket with nothing
/// left, `"Free";r=0;t=42`
fn wait(header: &str) -> Duration {
    let seconds = header
        .split(',')
        .filter_map(|bucket| {
            let part = |name: &str| {
                let value = bucket.split(';').find_map(|p| p.trim().strip_prefix(name));
                value.and_then(|v| v.parse::<u64>().ok())
            };
            // One left is kept for whatever else the user does there
            (part("r=")? <= 1).then(|| part("t=").unwrap_or(1).max(1))
        })
        .max()
        .unwrap_or(0);
    Duration::from_secs(seconds)
}

pub(crate) fn request(
    config: &Config,
    token: &str,
    query: &str,
    variables: Value,
) -> Result<Answer, Failed> {
    let body = json!({ "query": query, "variables": variables }).to_string();
    let bearer = format!("Bearer {token}");
    let headers = [
        ("Authorization", bearer.as_str()),
        ("Content-Type", "application/json"),
    ];
    let response = http::post(&config.graphql, &headers, &body).ok_or(Failed::Later(None))?;
    let retry = response
        .header("retry-after")
        .and_then(|v| v.parse().ok())
        .map(Duration::from_secs);
    match response.status {
        200 => {}
        401 => return Err(Failed::Token),
        _ => return Err(Failed::Later(retry)),
    }
    let answer: Value = serde_json::from_slice(&response.body).map_err(|_| Failed::Later(None))?;
    // Half an answer is none
    if answer.get("errors").is_some() || !answer["data"].is_object() {
        return Err(Failed::Later(None));
    }
    Ok(Answer {
        data: answer["data"].clone(),
        wait: wait(response.header("ratelimit").unwrap_or_default()),
    })
}

pub(crate) const ME: &str = "query { me { id } }";

pub(crate) const BY_ISBN13: &str =
    "query ($isbn: String!) { editions(where: {isbn_13: {_eq: $isbn}}, limit: 1) { id book_id } }";
pub(crate) const BY_ISBN10: &str =
    "query ($isbn: String!) { editions(where: {isbn_10: {_eq: $isbn}}, limit: 1) { id book_id } }";
pub(crate) const BY_EDITION: &str =
    "query ($id: Int!) { editions(where: {id: {_eq: $id}}, limit: 1) { id book_id } }";

pub(crate) const SEARCH: &str =
    "query ($query: String!) { search(query: $query, query_type: \"Book\", per_page: 5) { ids } }";
pub(crate) const BOOKS: &str = "query ($ids: [Int!]!) { books(where: {id: {_in: $ids}}) { id title release_year contributions { author { name } } } }";

pub(crate) const ENTRY: &str = "query ($user: Int!, $book: Int!) { user_books(where: {user_id: {_eq: $user}, book_id: {_eq: $book}}, limit: 1) { id status_id edition_id user_book_reads(order_by: {id: desc}, limit: 1) { id finished_at progress_pages edition { pages } } } }";
pub(crate) const EDITION_PAGES: &str =
    "query ($id: Int!) { editions(where: {id: {_eq: $id}}, limit: 1) { id pages } }";

pub(crate) const ADD: &str = "mutation ($object: UserBookCreateInput!) { insert_user_book(object: $object) { error user_book { id } } }";
pub(crate) const SET_STATUS: &str = "mutation ($id: Int!, $status: Int!) { update_user_book(id: $id, object: {status_id: $status}) { error user_book { id } } }";
pub(crate) const SET_PAGES: &str = "mutation ($id: Int!, $pages: Int!) { update_user_book_read(id: $id, object: {progress_pages: $pages}) { error user_book_read { id } } }";
pub(crate) const SET_FINISHED: &str = "mutation ($id: Int!, $finished: date) { update_user_book_read(id: $id, object: {finished_at: $finished}) { error user_book_read { id } } }";
pub(crate) const SET_DATES: &str = "mutation ($id: Int!, $finished: date) { update_user_book_read(id: $id, object: {started_at: null, finished_at: $finished}) { error user_book_read { id } } }";

pub(crate) fn candidates(data: &Value, order: &[i64]) -> Vec<Candidate> {
    let short = |text: &str| text.chars().filter(|c| !c.is_control()).take(200).collect();
    let mut found: Vec<Candidate> = data["books"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|book| {
            Some(Candidate {
                book: HardcoverId(book["id"].as_i64()?),
                title: short(book["title"].as_str()?),
                authors: book["contributions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c["author"]["name"].as_str().map(short))
                    .take(5)
                    .collect(),
                year: book["release_year"].as_i64(),
            })
        })
        .collect();
    found.sort_by_key(|c| order.iter().position(|id| *id == c.book.0));
    found
}

impl From<Failed> for Error {
    fn from(failed: Failed) -> Self {
        match failed {
            Failed::Token => Error::SignInAgain,
            Failed::Later(_) => Error::Later,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_only_when_nearly_nothing_is_left() {
        let secs = |h| wait(h).as_secs();
        assert_eq!(secs(""), 0);
        assert_eq!(secs("\"Free\";r=8;t=0, \"daily\";r=4231;t=51234"), 0);
        assert_eq!(secs("\"Free\";r=0;t=42"), 42);
        assert_eq!(secs("\"Free\";r=1;t=0"), 1);
        assert_eq!(secs("\"daily\";r=0;t=900"), 900);
    }
}
