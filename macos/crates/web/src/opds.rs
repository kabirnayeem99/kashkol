//! The catalogue for e-reader apps, OPDS 1.2, laid out as calibre's

use crate::http::{Request, Response};
use crate::pages::book_count;
use crate::routes::{
    download_name, group_from_word, is_present, list_page, Answer, Failure, Listing, Site,
};
use crate::text::{self, encode, escape};
use kashkol_epub::safe_html;
use kashkol_library::series_number;
use kashkol_library::{Book, BookGroup, SortBy};
use languages::english_name;

const PER_PAGE: u32 = 50;
const NAVIGATION: &str = "application/atom+xml;profile=opds-catalog;kind=navigation";
const ACQUISITION: &str = "application/atom+xml;profile=opds-catalog;kind=acquisition";

const SECTIONS: &[(&str, &str, &str)] = &[
    ("new", "Newest", "The books added last"),
    ("titles", "Titles", "All books by title"),
    ("authors", "Authors", "Books by author"),
    ("series", "Series", "Books in a series"),
    ("tags", "Tags", "Books by tag"),
    ("languages", "Languages", "Books by language"),
];

struct OpdsFeed<'a> {
    site: &'a Site,
    out: String,
    kind: &'static str,
    updated: String,
}

impl<'a> OpdsFeed<'a> {
    fn new(
        site: &'a Site,
        kind: &'static str,
        id: &str,
        title: &str,
        address: &str,
    ) -> Result<Self, Failure> {
        // The newest change, so that clients know when to look again
        let newest = site.list(&Listing::All(String::new()), (SortBy::Modified, true), 1, 1)?;
        let updated = text::timestamp(newest.books.first().map_or(0, |b| b.modified_at));
        let mut feed = Self {
            site,
            out: String::new(),
            kind,
            updated,
        };
        feed.out = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
             <feed xmlns=\"http://www.w3.org/2005/Atom\" xmlns:dc=\"http://purl.org/dc/terms/\" \
             xmlns:opds=\"http://opds-spec.org/2010/catalog\" \
             xmlns:opensearch=\"http://a9.com/-/spec/opensearch/1.1/\">\
             <id>urn:uuid:{}{}</id><title>{}</title><updated>{}</updated>\
             <author><name>Kashkol</name></author>",
            feed.site.uuid,
            escape(id),
            escape(title),
            feed.updated
        );
        feed.link("self", address, kind);
        feed.link("start", "/opds", NAVIGATION);
        feed.link(
            "search",
            "/opds/search.xml",
            "application/opensearchdescription+xml",
        );
        Ok(feed)
    }

    fn link(&mut self, rel: &str, address: &str, kind: &str) {
        self.out += &format!(
            "<link rel=\"{rel}\" href=\"{}\" type=\"{kind}\"/>",
            escape(address)
        );
    }

    fn folder(&mut self, id: &str, title: &str, about: &str, address: &str, kind: &str) {
        self.out += &format!(
            "<entry><title>{}</title><id>urn:uuid:{}{}</id><updated>{}</updated>\
             <content type=\"text\">{}</content>",
            escape(title),
            self.site.uuid,
            escape(id),
            self.updated,
            escape(about)
        );
        self.link("subsection", address, kind);
        self.out += "</entry>";
    }

    /// `address` ends where the page number goes
    fn paging(&mut self, address: &str, page: u32, total: usize) {
        let last = total.div_ceil(PER_PAGE as usize).max(1) as u32;
        self.out += &format!(
            "<opensearch:totalResults>{total}</opensearch:totalResults>\
             <opensearch:itemsPerPage>{PER_PAGE}</opensearch:itemsPerPage>"
        );
        if last == 1 {
            return;
        }
        let at = |n: u32| format!("{address}page={n}");
        let kind = self.kind;
        self.link("first", &at(1), kind);
        if page > 1 {
            self.link("previous", &at(page - 1), kind);
        }
        if page < last {
            self.link("next", &at(page + 1), kind);
        }
        self.link("last", &at(last), kind);
    }

    fn book(&mut self, book: &Book) {
        self.out += &format!(
            "<entry><title>{}</title><id>urn:uuid:{}</id><updated>{}</updated>",
            escape(&book.title),
            escape(&book.uuid),
            text::timestamp(book.modified_at)
        );
        for author in &book.authors {
            self.out += &format!("<author><name>{}</name></author>", escape(author));
        }
        for language in &book.languages {
            self.out += &format!("<dc:language>{}</dc:language>", escape(language));
        }
        if let Some(publisher) = &book.publisher {
            self.out += &format!("<dc:publisher>{}</dc:publisher>", escape(publisher));
        }
        if let Some(date) = &book.pubdate {
            self.out += &format!("<dc:issued>{}</dc:issued>", escape(date));
        }
        for tag in &book.tags {
            let tag = escape(tag);
            self.out += &format!("<category term=\"{tag}\" label=\"{tag}\"/>");
        }
        let mut about = String::new();
        if let Some(series) = &book.series {
            let index = book
                .series_index
                .map_or(String::new(), |i| format!(" [{}]", series_number(i)));
            about = format!("<p>Series: {}{index}</p>", escape(series));
        }
        about += &safe_html(book.description.as_deref().unwrap_or_default());
        if !about.is_empty() {
            self.out += &format!("<content type=\"html\">{}</content>", escape(&about));
        }
        if book.cover.is_some() {
            let id = book.id;
            self.link(
                "http://opds-spec.org/image",
                &format!("/cover/{id}"),
                "image/jpeg",
            );
            self.link(
                "http://opds-spec.org/image/thumbnail",
                &format!("/thumb/{id}"),
                "image/jpeg",
            );
        }
        for file in book.files.iter().filter(|f| is_present(f)) {
            self.out += &format!(
                "<link rel=\"http://opds-spec.org/acquisition\" href=\"/get/{}/{}/{}\" type=\"{}\" length=\"{}\"/>",
                book.id,
                file.id,
                encode(&download_name(book, file)),
                text::media_type(&file.format),
                file.size
            );
        }
        self.out += "</entry>";
    }

    fn finish(self) -> Response {
        Response::new(
            200,
            &format!("{};charset=utf-8", self.kind),
            self.out + "</feed>\n",
        )
    }
}

fn books(
    site: &Site,
    request: &Request,
    title: &str,
    address: &str,
    listing: &Listing,
    sort: (SortBy, bool),
) -> Answer {
    let number = list_page(request);
    let found = site.list(listing, sort, number, PER_PAGE)?;
    let here = format!("{address}page={number}");
    let mut feed = OpdsFeed::new(site, ACQUISITION, address, title, &here)?;
    feed.link("up", "/opds", NAVIGATION);
    feed.paging(address, number, found.total as usize);
    for book in &found.books {
        feed.book(book);
    }
    Ok(feed.finish())
}

fn group_feed(
    site: &Site,
    request: &Request,
    section: &str,
    title: &str,
    group: BookGroup,
) -> Answer {
    let all = site.library.groups(group)?;
    let address = format!("/opds/{section}?");
    let number = list_page(request);
    let here = format!("{address}page={number}");
    let mut feed = OpdsFeed::new(site, NAVIGATION, &address, title, &here)?;
    feed.link("up", "/opds", NAVIGATION);
    feed.paging(&address, number, all.len());
    let kind = match group {
        BookGroup::Author => "author",
        BookGroup::Series => "series",
        BookGroup::Tag => "tag",
        BookGroup::Language => "language",
    };
    let skipped = (number - 1) as usize * PER_PAGE as usize;
    for item in all.iter().skip(skipped).take(PER_PAGE as usize) {
        let shown = match group {
            BookGroup::Language => english_name(&item.value),
            _ => &item.value,
        };
        let about = book_count(item.books);
        let address = format!("/opds/by/{kind}?v={}", encode(&item.value));
        feed.folder(
            &format!(":{kind}:{}", encode(&item.value)),
            shown,
            &about,
            &address,
            ACQUISITION,
        );
    }
    Ok(feed.finish())
}

fn description() -> Response {
    Response::new(
        200,
        "application/opensearchdescription+xml;charset=utf-8",
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <OpenSearchDescription xmlns=\"http://a9.com/-/spec/opensearch/1.1/\">\
         <ShortName>Kashkol</ShortName><Description>Search the library</Description>\
         <InputEncoding>UTF-8</InputEncoding><OutputEncoding>UTF-8</OutputEncoding>\
         <Url type=\"application/atom+xml\" template=\"/opds/search?q={searchTerms}\"/>\
         </OpenSearchDescription>\n",
    )
}

pub(crate) fn answer(site: &Site, request: &Request, path: &[&str]) -> Answer {
    match path {
        [] | [""] => {
            let mut feed = OpdsFeed::new(site, NAVIGATION, "", "Kashkol", "/opds")?;
            for (section, title, about) in SECTIONS {
                let kind = match *section {
                    "new" | "titles" => ACQUISITION,
                    _ => NAVIGATION,
                };
                feed.folder(
                    &format!(":{section}"),
                    title,
                    about,
                    &format!("/opds/{section}"),
                    kind,
                );
            }
            Ok(feed.finish())
        }
        ["new"] => books(
            site,
            request,
            "Newest",
            "/opds/new?",
            &Listing::All(String::new()),
            (SortBy::Added, true),
        ),
        ["titles"] => books(
            site,
            request,
            "Titles",
            "/opds/titles?",
            &Listing::All(String::new()),
            (SortBy::Title, false),
        ),
        ["authors"] => group_feed(site, request, "authors", "Authors", BookGroup::Author),
        ["series"] => group_feed(site, request, "series", "Series", BookGroup::Series),
        ["tags"] => group_feed(site, request, "tags", "Tags", BookGroup::Tag),
        ["languages"] => group_feed(site, request, "languages", "Languages", BookGroup::Language),
        ["by", kind] => {
            let group = group_from_word(kind).ok_or(Failure::NotFound)?;
            let value = request.query("v").ok_or(Failure::NotFound)?;
            let sort = match group {
                BookGroup::Series => SortBy::Series,
                _ => SortBy::Title,
            };
            let title = match group {
                BookGroup::Language => english_name(&value).to_owned(),
                _ => value.clone(),
            };
            let address = format!("/opds/by/{kind}?v={}&", encode(&value));
            let listing = Listing::By(group, value);
            books(site, request, &title, &address, &listing, (sort, false))
        }
        ["search.xml"] => Ok(description()),
        ["search"] => {
            let typed = request.query("q").unwrap_or_default();
            let address = format!("/opds/search?q={}&", encode(&typed));
            let title = format!("Search: {typed}");
            let listing = Listing::All(typed);
            books(
                site,
                request,
                &title,
                &address,
                &listing,
                (SortBy::Title, false),
            )
        }
        _ => Err(Failure::NotFound),
    }
}
