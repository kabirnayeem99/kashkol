//! The web pages, made for a phone first

use crate::http::{Request, Response};
use crate::routes::{
    group_from_word, is_present, list_page, sort_order, Answer, Failure, Listing, Site,
};
use crate::text::{encode, escape};
use book_files::format;
use file_size::file_size;
use kashkol_epub::{safe_html, EpubError};
use kashkol_library::series_number;
use kashkol_library::{for_search, Book, BookFile, BookGroup, SearchResults};
use languages::english_name;

const PER_PAGE: u32 = 48;
const NAMES_PER_PAGE: usize = 200;

/// The cookie with the sorting of book lists
const SORT_COOKIE: &str = "kashkol_sort";
/// Apart, as series have an order of their own
const SERIES_SORT_COOKIE: &str = "kashkol_series_sort";
/// One year
const SORT_KEPT_SECONDS: u32 = 365 * 24 * 60 * 60;

const SORTS: &[(&str, &str)] = &[
    ("title", "Title"),
    ("author", "Author"),
    ("series", "Series"),
    ("added", "Newest"),
    ("published", "Published"),
    ("rating", "Rating"),
];

fn html(status: u16, body: String) -> Response {
    Response::new(status, "text/html; charset=utf-8", body)
}

fn head(title: &str, extra: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1, viewport-fit=cover\">\
         <meta name=\"color-scheme\" content=\"light dark\"><title>{}</title>\
         <link rel=\"stylesheet\" href=\"/static/style.css\">{extra}</head>",
        escape(title)
    )
}

fn page(title: &str, tab: &str, content: &str) -> Response {
    let mut out = head(
        title,
        "<link rel=\"alternate\" type=\"application/atom+xml;profile=opds-catalog\" href=\"/opds\" title=\"OPDS catalogue\">\
         <script src=\"/static/app.js\" defer></script>",
    );
    out += "<body><nav class=\"tabs\">";
    for (path, name) in [
        ("/", "Books"),
        ("/authors", "Authors"),
        ("/series", "Series"),
        ("/tags", "Tags"),
        ("/languages", "Languages"),
    ] {
        let here = if name == tab {
            " aria-current=\"page\""
        } else {
            ""
        };
        out += &format!("<a href=\"{path}\"{here}>{name}</a>");
    }
    out += "</nav><main>";
    out += content;
    out += "</main><footer><a href=\"https://github.com/kabirnayeem99/kashkol\">\
            Kashkol source code (AGPL v3)</a></footer></body></html>";
    html(200, out)
}

/// `address` ends where the page number goes
fn pager(address: &str, page: u32, pages: u32) -> String {
    if pages <= 1 {
        return String::new();
    }
    let link = |to: u32, name: &str, shown: bool| {
        if shown {
            format!("<a href=\"{}page={to}\">{name}</a>", escape(address))
        } else {
            format!("<span>{name}</span>")
        }
    };
    format!(
        "<nav class=\"pager\">{}<em>Page {page} of {pages}</em>{}</nav>",
        link(page.saturating_sub(1), "Previous", page > 1),
        link(page + 1, "Next", page < pages)
    )
}

fn authors(book: &Book) -> String {
    book.authors.join(" & ")
}

fn grid(books: &SearchResults) -> String {
    let mut out = String::from("<ul class=\"grid\">");
    for book in &books.books {
        let title = escape(&book.title);
        let picture = match &book.cover {
            Some(_) => format!(
                "<img src=\"/thumb/{}\" alt=\"\" loading=\"lazy\" width=\"200\" height=\"300\">",
                book.id
            ),
            None => format!("<span class=\"blank\" dir=\"auto\">{title}</span>"),
        };
        out += &format!(
            "<li><a href=\"/book/{}\"><span class=\"cover\">{picture}</span>\
             <strong dir=\"auto\">{title}</strong><small dir=\"auto\">{}</small></a></li>",
            book.id,
            escape(&authors(book))
        );
    }
    out + "</ul>"
}

fn sort_menu(chosen: &str) -> String {
    let mut out = String::from("<select name=\"sort\" aria-label=\"Sort by\">");
    for (value, name) in SORTS {
        let selected = if *value == chosen { " selected" } else { "" };
        out += &format!("<option value=\"{value}\"{selected}>{name}</option>");
    }
    out + "</select>"
}

pub(crate) fn book_count(n: u32) -> String {
    if n == 1 {
        "1 book".into()
    } else {
        format!("{n} books")
    }
}

/// The sorting of this name, if there is one
fn known_sort(word: &str) -> Option<&'static str> {
    SORTS
        .iter()
        .map(|(value, _)| *value)
        .find(|value| *value == word)
}

fn asked_sort(request: &Request) -> Option<&'static str> {
    request.query("sort").and_then(|word| known_sort(&word))
}

/// What the address asks for, or else what was last chosen in this browser
fn chosen_sort(request: &Request, cookie: &str, otherwise: &'static str) -> &'static str {
    asked_sort(request)
        .or_else(|| request.cookies(cookie).find_map(known_sort))
        .unwrap_or(otherwise)
}

/// Has the browser keep a sorting that the address asks for. The page differs
/// with the cookie, so it is not stored: going back would show the old order.
fn keeping_sort(response: Response, request: &Request, cookie: &str) -> Response {
    let response = response.with("Cache-Control", "private, no-store");
    let Some(sort) = asked_sort(request) else {
        return response;
    };
    response.with(
        "Set-Cookie",
        format!("{cookie}={sort}; Path=/; Max-Age={SORT_KEPT_SECONDS}; SameSite=Lax; HttpOnly"),
    )
}

pub(crate) fn library(site: &Site, request: &Request) -> Answer {
    let text = request.query("q").unwrap_or_default();
    let sort = chosen_sort(request, SORT_COOKIE, "title");
    let number = list_page(request);
    let found = site.list(
        &Listing::All(text.clone()),
        sort_order(sort),
        number,
        PER_PAGE,
    )?;
    let mut out = format!(
        "<form class=\"find\" action=\"/\" role=\"search\">\
         <input type=\"search\" name=\"q\" value=\"{}\" placeholder=\"Search\" aria-label=\"Search\" dir=\"auto\">\
         {}<button>Go</button></form><p class=\"count\">{}</p>",
        escape(&text),
        sort_menu(sort),
        book_count(found.total)
    );
    out += &grid(&found);
    let address = format!("/?q={}&sort={sort}&", encode(&text));
    out += &pager(&address, number, found.total.div_ceil(PER_PAGE));
    Ok(keeping_sort(
        page("Kashkol", "Books", &out),
        request,
        SORT_COOKIE,
    ))
}

fn group_title(group: BookGroup) -> (&'static str, &'static str) {
    match group {
        BookGroup::Author => ("Authors", "author"),
        BookGroup::Series => ("Series", "series"),
        BookGroup::Tag => ("Tags", "tag"),
        BookGroup::Language => ("Languages", "language"),
    }
}

fn listing_address(group: BookGroup, value: &str) -> String {
    format!("/by/{}?v={}", group_title(group).1, encode(value))
}

fn shown_name(group: BookGroup, value: &str) -> &str {
    match group {
        BookGroup::Language => english_name(value),
        _ => value,
    }
}

pub(crate) fn groups_page(site: &Site, request: &Request, kind: &str) -> Answer {
    let group = group_from_word(kind).ok_or(Failure::NotFound)?;
    let (title, _) = group_title(group);
    let typed = request.query("q").unwrap_or_default();
    let wanted = for_search(&typed);
    let mut names = site.library.groups(group)?;
    names.retain(|n| for_search(shown_name(group, &n.value)).contains(&wanted));
    let pages = names.len().div_ceil(NAMES_PER_PAGE).max(1) as u32;
    let number = list_page(request).min(pages);
    let mut out = format!(
        "<form class=\"find\" action=\"/{kind}\" role=\"search\">\
         <input type=\"search\" name=\"q\" value=\"{}\" placeholder=\"Search {}\" aria-label=\"Search\" dir=\"auto\">\
         <button>Go</button></form><ul class=\"names\">",
        escape(&typed),
        title.to_lowercase()
    );
    for name in names
        .iter()
        .skip((number as usize - 1) * NAMES_PER_PAGE)
        .take(NAMES_PER_PAGE)
    {
        out += &format!(
            "<li><a href=\"{}\"><span dir=\"auto\">{}</span><small>{}</small></a></li>",
            escape(&listing_address(group, &name.value)),
            escape(shown_name(group, &name.value)),
            name.books
        );
    }
    out += "</ul>";
    if names.is_empty() {
        out += "<p class=\"count\">Nothing here.</p>";
    }
    out += &pager(&format!("/{kind}?q={}&", encode(&typed)), number, pages);
    Ok(page(title, title, &out))
}

pub(crate) fn listing_page(site: &Site, request: &Request, kind: &str) -> Answer {
    let group = group_from_word(kind).ok_or(Failure::NotFound)?;
    let value = request.query("v").ok_or(Failure::NotFound)?;
    let (cookie, otherwise) = if group == BookGroup::Series {
        (SERIES_SORT_COOKIE, "series")
    } else {
        (SORT_COOKIE, "title")
    };
    let sort = chosen_sort(request, cookie, otherwise);
    let number = list_page(request);
    let found = site.list(
        &Listing::By(group, value.clone()),
        sort_order(sort),
        number,
        PER_PAGE,
    )?;
    let name = shown_name(group, &value);
    let (title, kind) = group_title(group);
    let mut out = format!(
        "<h1 dir=\"auto\">{}</h1><form class=\"find\" action=\"/by/{kind}\">\
         <input type=\"hidden\" name=\"v\" value=\"{}\"><p class=\"count\">{}</p>{}<button>Sort</button></form>",
        escape(name),
        escape(&value),
        book_count(found.total),
        sort_menu(sort)
    );
    out += &grid(&found);
    let address = format!("{}&sort={sort}&", listing_address(group, &value));
    out += &pager(&address, number, found.total.div_ceil(PER_PAGE));
    Ok(keeping_sort(page(name, title, &out), request, cookie))
}

fn can_read(file: &BookFile) -> bool {
    format::holds_epub(&file.format)
}

fn links(group: BookGroup, values: &[String]) -> String {
    let links: Vec<String> = values
        .iter()
        .map(|v| {
            format!(
                "<a href=\"{}\" dir=\"auto\">{}</a>",
                escape(&listing_address(group, v)),
                escape(shown_name(group, v))
            )
        })
        .collect();
    links.join(", ")
}

fn actions(book: &Book) -> String {
    let mut out = String::from("<ul class=\"files\">");
    for file in book.files.iter().filter(|f| is_present(f)) {
        let name = encode(&crate::routes::download_name(book, file));
        let format = file.format.to_uppercase();
        out += "<li>";
        if can_read(file) {
            out += &format!(
                "<a class=\"main\" href=\"/read/{}/{}\">Read</a>",
                book.id, file.id
            );
        } else if file.format == "pdf" {
            out += &format!(
                "<a class=\"main\" href=\"/view/{}/{}/{name}\">Open</a>",
                book.id, file.id
            );
        }
        out += &format!(
            "<a href=\"/get/{}/{}/{name}\" download>Download {format} <small>{}</small></a></li>",
            book.id,
            file.id,
            file_size(file.size)
        );
    }
    out + "</ul>"
}

pub(crate) fn book(site: &Site, id: i64) -> Answer {
    let book = site.library.book(id)?;
    let title = escape(&book.title);
    let mut out = String::from("<article class=\"book\">");
    if book.cover.is_some() {
        out += &format!("<img class=\"large\" src=\"/cover/{id}\" alt=\"\">");
    }
    out += &format!("<div><h1 dir=\"auto\">{title}</h1>");
    if !book.authors.is_empty() {
        out += &format!(
            "<p class=\"by\" dir=\"auto\">{}</p>",
            links(BookGroup::Author, &book.authors)
        );
    }
    out += &actions(&book);
    out += "<dl>";
    let mut row = |name: &str, value: String| {
        if !value.is_empty() {
            out += &format!("<dt>{name}</dt><dd>{value}</dd>");
        }
    };
    if let Some(series) = &book.series {
        let index = book.series_index.map_or(String::new(), |i| {
            format!(" <span>({})</span>", series_number(i))
        });
        row(
            "Series",
            links(BookGroup::Series, std::slice::from_ref(series)) + &index,
        );
    }
    row("Tags", links(BookGroup::Tag, &book.tags));
    row("Language", links(BookGroup::Language, &book.languages));
    let stars = book.rating_half_stars.map_or(String::new(), |r| {
        let (whole, half) = r.whole_and_half();
        "★".repeat(usize::from(whole)) + if half { "½" } else { "" }
    });
    row("Rating", stars);
    row(
        "Publisher",
        escape(book.publisher.as_deref().unwrap_or_default()),
    );
    row(
        "Published",
        escape(book.pubdate.as_deref().unwrap_or_default()),
    );
    out += "</dl>";
    if let Some(description) = &book.description {
        out += &format!(
            "<div class=\"about\" dir=\"auto\">{}</div>",
            safe_html(description)
        );
    }
    out += "</div></article>";
    Ok(page(&book.title, "Books", &out))
}

/// JSON that can stand inside a script element
fn data(value: &serde_json::Value) -> String {
    value.to_string().replace('<', "\\u003c")
}

pub(crate) fn reader(site: &Site, book: i64, file: i64) -> Answer {
    let (book, file) = site.file(book, file)?;
    if !can_read(&file) {
        return Err(Failure::NotFound);
    }
    let cannot = |why: &str| {
        let content = format!(
            "<h1 dir=\"auto\">{}</h1><p>{why}</p><p><a href=\"/book/{}\">Back to the book</a></p>",
            escape(&book.title),
            book.id
        );
        Ok(page(&book.title, "Books", &content))
    };
    let key = format!("{}-{}", file.id, file.sha256);
    let view = match site.books.open(&file.path, &key) {
        Ok(view) => view,
        Err(EpubError::DrmProtected { .. }) => {
            return cannot("This book is protected by DRM, so it cannot be read here.")
        }
        Err(_) => return cannot("This book could not be opened."),
    };
    let view = view
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if view.spine().is_empty() {
        return cannot("This book has no pages.");
    }
    let language = book.languages.first().map_or("", String::as_str);
    let rtl_text = languages::is_right_to_left(language);
    let spine: Vec<_> = view
        .spine()
        .iter()
        .map(|d| serde_json::json!([d.name, d.linear]))
        .collect();
    let toc: Vec<_> = view
        .contents()
        .iter()
        .map(|e| serde_json::json!([e.title, e.name, e.fragment, e.depth]))
        .collect();
    let info = serde_json::json!({
        "base": format!("/content/{}/{}/", book.id, file.id),
        "key": format!("kashkol:{}:{}", book.uuid, file.format),
        "rtl": view.is_right_to_left() || rtl_text,
        "rtlText": rtl_text,
        "spine": spine,
        "toc": toc,
    });
    let mut out = head(
        &book.title,
        "<script src=\"/static/reader.js\" defer></script>",
    );
    out += &format!(
        "<body class=\"reader\"><header><a href=\"/book/{}\" aria-label=\"Back to the book\">✕</a>\
         <button id=\"contents\" aria-label=\"Contents\" aria-expanded=\"false\">☰</button>\
         <strong dir=\"auto\">{}</strong>\
         <button id=\"smaller\" aria-label=\"Smaller text\">A−</button>\
         <button id=\"bigger\" aria-label=\"Bigger text\">A+</button>\
         <button id=\"theme\" aria-label=\"Light, sepia or dark\">◐</button></header>\
         <nav id=\"toc\" hidden></nav>\
         <iframe id=\"page\" sandbox=\"allow-same-origin\" title=\"Book\"></iframe>\
         <footer><button id=\"previous\">Previous</button><span id=\"where\"></span>\
         <button id=\"next\">Next</button></footer>\
         <script type=\"application/json\" id=\"info\">{}</script></body></html>",
        book.id,
        escape(&book.title),
        data(&info)
    );
    // The reader styles the pages from outside, which some browsers count
    // against this page
    Ok(html(200, out).with(
        "Content-Security-Policy",
        crate::routes::PAGE_POLICY.replace("style-src 'self'", "style-src 'self' 'unsafe-inline'"),
    ))
}
