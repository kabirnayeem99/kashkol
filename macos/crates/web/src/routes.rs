//! What is where. Books and files are only found by their numbers in the
//! library, and no part of an address is ever used as a path.

use crate::auth::Auth;
use crate::covers::Covers;
use crate::http::{Request, Response};
use crate::{epub, opds, pages, text};
use kashkol_library::{Book, BookFile, BookGroup, Library, SearchQuery, SearchResults, SortBy};
use std::fs;
use std::net::IpAddr;

pub(crate) const PAGE_POLICY: &str =
    "default-src 'none'; img-src 'self'; style-src 'self'; script-src 'self'; \
    frame-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";
/// For the files inside a book: no scripts, no forms, nothing from elsewhere
const BOOK_POLICY: &str = "default-src 'none'; img-src 'self' data:; media-src 'self'; \
    style-src 'self' 'unsafe-inline'; font-src 'self' data:; script-src 'none'; form-action 'none'; \
    base-uri 'none'; frame-ancestors 'self'; sandbox allow-same-origin";

pub(crate) enum Failure {
    NotFound,
    Library(kashkol_library::Error),
}

impl From<kashkol_library::Error> for Failure {
    fn from(e: kashkol_library::Error) -> Self {
        match e {
            kashkol_library::Error::BookNotFound(_) => Self::NotFound,
            e => Self::Library(e),
        }
    }
}

pub(crate) type Answer = Result<Response, Failure>;

pub(crate) struct Site {
    pub library: Library,
    pub uuid: String,
    pub books: epub::OpenBooks,
    auth: Auth,
    covers: Covers,
}

/// Which books, as the address says
pub(crate) enum Listing {
    All(String),
    By(BookGroup, String),
}

/// Refuses names that someone else's website could point at this Mac, to read
/// the library through the visitor's own browser ("DNS rebinding")
fn is_own_host(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(rest) => {
            return rest
                .split_once(']')
                .is_some_and(|(ip, _)| ip.parse::<IpAddr>().is_ok())
        }
        None => host.rsplit_once(':').map_or(host, |(name, _)| name),
    };
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    name.parse::<IpAddr>().is_ok()
        || (!name.is_empty() && !name.contains('.'))
        || [".local", ".lan", ".home.arpa"]
            .iter()
            .any(|end| name.ends_with(end))
}

pub(crate) fn group_from_word(word: &str) -> Option<BookGroup> {
    match word {
        "author" | "authors" => Some(BookGroup::Author),
        "series" => Some(BookGroup::Series),
        "tag" | "tags" => Some(BookGroup::Tag),
        "language" | "languages" => Some(BookGroup::Language),
        _ => None,
    }
}

pub(crate) fn sort_order(name: &str) -> (SortBy, bool) {
    match name {
        "author" => (SortBy::Author, false),
        "series" => (SortBy::Series, false),
        "added" => (SortBy::Added, true),
        "published" => (SortBy::Pubdate, true),
        "rating" => (SortBy::Rating, true),
        _ => (SortBy::Title, false),
    }
}

/// From 1
pub(crate) fn list_page(request: &Request) -> u32 {
    let page = request.query("page").and_then(|p| p.parse().ok());
    page.unwrap_or(1).clamp(1, 1_000_000)
}

impl Site {
    pub fn new(library: Library, auth: Auth) -> Result<Self, kashkol_library::Error> {
        Ok(Self {
            uuid: library.uuid()?,
            library,
            auth,
            covers: Covers::default(),
            books: epub::OpenBooks::default(),
        })
    }

    pub fn answer(&self, request: &Request) -> Response {
        let mut response = if request.header("Host").is_some_and(|h| !is_own_host(h)) {
            Response::text(421, "Use the address that Kashkol shows.")
        } else if let Some(refusal) = self.auth.refuse(request) {
            refusal
        } else {
            match self.route(request) {
                Ok(response) => response,
                Err(Failure::NotFound) => Response::text(404, "Not found."),
                Err(Failure::Library(e)) => {
                    Response::text(500, &format!("The library could not be read: {e}"))
                }
            }
        };
        for (name, value) in [
            ("X-Content-Type-Options", "nosniff"),
            ("X-Frame-Options", "DENY"),
            ("Referrer-Policy", "no-referrer"),
            ("Cross-Origin-Resource-Policy", "same-origin"),
            ("X-DNS-Prefetch-Control", "off"),
            ("Content-Security-Policy", PAGE_POLICY),
            ("Cache-Control", "private, no-cache"),
        ] {
            if !response.has(name) {
                response = response.with(name, value);
            }
        }
        response
    }

    fn route(&self, request: &Request) -> Answer {
        let path = request.path();
        let parts: Vec<&str> = path.split('/').skip(1).collect();
        let id = |s: &str| s.parse::<i64>().map_err(|_| Failure::NotFound);
        match parts.as_slice() {
            [""] => pages::library(self, request),
            [kind @ ("authors" | "series" | "tags" | "languages")] => {
                pages::groups_page(self, request, kind)
            }
            ["by", kind] => pages::listing_page(self, request, kind),
            ["book", book] => pages::book(self, id(book)?),
            ["read", book, file] => pages::reader(self, id(book)?, id(file)?),
            ["content", book, file, name @ ..] => self.content(
                request,
                id(book)?,
                id(file)?,
                &text::decode(&name.join("/")),
            ),
            ["thumb" | "cover", book] => {
                let book = self.library.book(id(book)?)?;
                self.covers
                    .send(&book, parts[0] == "thumb", request)
                    .ok_or(Failure::NotFound)
            }
            [how @ ("get" | "view"), book, file, _] => {
                self.download(request, id(book)?, id(file)?, *how == "view")
            }
            ["static", name] => asset(name),
            ["favicon.ico"] => Ok(Response::empty(204)),
            ["opds", rest @ ..] => opds::answer(self, request, rest),
            _ => Err(Failure::NotFound),
        }
    }

    pub fn list(
        &self,
        listing: &Listing,
        sort: (SortBy, bool),
        page: u32,
        per_page: u32,
    ) -> Result<SearchResults, Failure> {
        let query = SearchQuery {
            text: match listing {
                Listing::All(text) => text.clone(),
                Listing::By(..) => String::new(),
            },
            sort: sort.0,
            descending: sort.1,
            offset: (page - 1).saturating_mul(per_page),
            limit: Some(per_page),
        };
        Ok(match listing {
            Listing::All(_) => self.library.search(query)?,
            Listing::By(group, value) => self.library.books_in_group(*group, value, query)?,
        })
    }

    /// A file of a book that is there. Originals kept for undoing are not
    /// among them.
    pub fn file(&self, book: i64, file: i64) -> Result<(Book, BookFile), Failure> {
        let book = self.library.book(book)?;
        let file = book
            .files
            .iter()
            .find(|f| f.id == file && is_present(f))
            .cloned()
            .ok_or(Failure::NotFound)?;
        Ok((book, file))
    }

    fn download(&self, request: &Request, book: i64, file: i64, inline: bool) -> Answer {
        let (book, file) = self.file(book, file)?;
        // Only PDFs are safe to show as they are
        if inline && file.format != "pdf" {
            return Err(Failure::NotFound);
        }
        let open = fs::File::open(&file.path).map_err(|_| Failure::NotFound)?;
        let size = open.metadata().map_err(|_| Failure::NotFound)?.len();
        let etag = format!("\"{}\"", file.sha256);
        let response = Response::file(open, size, request, &etag).map_err(|_| Failure::NotFound)?;
        let name = download_name(&book, &file);
        // KOReader reads `filename` and takes it as UTF-8, browsers read `filename*`
        let plain = name.replace(['"', '\\'], "'");
        let disposition = if inline { "inline" } else { "attachment" };
        let mut response = response
            .with("Content-Type", text::media_type(&file.format))
            .with(
                "Content-Disposition",
                format!(
                    "{disposition}; filename=\"{plain}\"; filename*=UTF-8''{}",
                    text::encode(&name)
                ),
            );
        if inline {
            // The browser's own PDF viewer does not work under a stricter one
            response = response.with("Content-Security-Policy", "frame-ancestors 'none'");
        }
        Ok(response)
    }

    fn content(&self, request: &Request, book: i64, file: i64, name: &str) -> Answer {
        let (_, file) = self.file(book, file)?;
        if !matches!(file.format.as_str(), "epub" | "kepub") {
            return Err(Failure::NotFound);
        }
        let key = format!("{}-{}", file.id, file.sha256);
        let view = self
            .books
            .open(&file.path, &key)
            .map_err(|_| Failure::NotFound)?;
        let resource = view
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .resource(name)
            .ok_or(Failure::NotFound)?;
        let mut media_type = resource.media_type;
        // Some books have pages that are not well-formed
        if request.query("as").as_deref() == Some("html") && media_type == "application/xhtml+xml" {
            media_type = "text/html";
        }
        let charset = if media_type.starts_with("text/") {
            "; charset=utf-8"
        } else {
            ""
        };
        Ok(
            Response::new(200, &format!("{media_type}{charset}"), resource.bytes)
                .with("Content-Security-Policy", BOOK_POLICY)
                .with("X-Frame-Options", "SAMEORIGIN")
                .with("Cache-Control", "private, max-age=600"),
        )
    }
}

pub(crate) fn is_present(file: &BookFile) -> bool {
    !file.missing && fs::symlink_metadata(&file.path).is_ok_and(|m| m.is_file())
}

pub(crate) fn download_name(book: &Book, file: &BookFile) -> String {
    let mut name = book.title.clone();
    if !book.authors.is_empty() {
        name = format!("{name} - {}", book.authors.join(" & "));
    }
    let mut name: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '?' | '#' | '%' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(80)
        .collect();
    name = name
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned();
    if name.is_empty() {
        name = "book".into();
    }
    // What Kobo and KOReader look for
    let extension = match file.format.as_str() {
        "kepub" => "kepub.epub",
        other => other,
    };
    format!("{name}.{extension}")
}

fn asset(name: &str) -> Answer {
    let (media_type, content) = match name {
        "style.css" => ("text/css", include_str!("assets/style.css")),
        "app.js" => (
            "text/javascript",
            include_str!(concat!(env!("OUT_DIR"), "/app.js")),
        ),
        "reader.js" => (
            "text/javascript",
            include_str!(concat!(env!("OUT_DIR"), "/reader.js")),
        ),
        _ => return Err(Failure::NotFound),
    };
    Ok(Response::new(
        200,
        &format!("{media_type}; charset=utf-8"),
        content,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        for own in [
            "192.168.1.4:8080",
            "10.0.0.1",
            "[fe80::1]:8080",
            "localhost:8080",
            "Some-Mac.local:8080",
            "mac.local.",
            "nas.lan",
            "macbook:8080",
        ] {
            assert!(is_own_host(own), "{own}");
        }
        for other in [
            "evil.example.com",
            "evil.example.com:8080",
            "192.168.1.4.nip.io:8080",
            "local.evil.com",
            "[evil]:80",
            "",
        ] {
            assert!(!is_own_host(other), "{other}");
        }
    }
}
