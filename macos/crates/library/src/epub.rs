use crate::model::{date_prefix, BookDetails};
use epub_rules::creators::{is_author_role, keep_authors};
use kashkol_epub::{cover_name, CoverSources, ManifestItem, MAX_COVER_PAGE_BYTES};
use languages::three_letter_code;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use zip::ZipArchive;

const MAX_XML: u64 = 16 * 1024 * 1024;
const MAX_COVER: u64 = 64 * 1024 * 1024;

type Archive = ZipArchive<BufReader<File>>;

pub(crate) struct EpubInfo {
    pub details: BookDetails,
    pub cover: Option<Vec<u8>>,
    pub cover_problem: Option<String>,
}

/// The package file of a book, with its name in the archive
fn open_package(path: &Path) -> Result<(Archive, String, Vec<Element>), String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let container = parse_xml(&read_entry(&mut zip, "META-INF/container.xml", MAX_XML)?)?;
    let opf_path = container
        .iter()
        .filter(|e| e.name == "rootfile")
        .find_map(|e| e.attr("full-path"))
        .ok_or("container.xml names no package file")?
        .to_owned();
    let opf = parse_xml(&read_entry(&mut zip, &opf_path, MAX_XML)?)?;
    Ok((zip, opf_path, opf))
}

/// Without the cover, which takes longest to read
pub(crate) fn read_details(path: &Path) -> Result<BookDetails, String> {
    let (_, _, opf) = open_package(path)?;
    Ok(book_details(&opf))
}

pub(crate) fn read(path: &Path) -> Result<EpubInfo, String> {
    let (mut zip, opf_path, opf) = open_package(path)?;
    let page = first_page(&mut zip, &opf_path, &opf);
    let page = page
        .as_ref()
        .map(|(name, text)| (name.as_str(), text.as_str()));
    // Without one that is there, a missing one is still told of
    let cover = cover_of(&opf_path, &opf, page, |name| {
        zip.index_for_name(name).is_some()
    })
    .or_else(|| cover_of(&opf_path, &opf, None, |_| true));
    let (cover, cover_problem) = match cover {
        None => (None, None),
        Some(name) => match read_entry(&mut zip, &name, MAX_COVER) {
            Ok(bytes) => (Some(bytes), None),
            Err(e) => (None, Some(e)),
        },
    };
    Ok(EpubInfo {
        details: book_details(&opf),
        cover,
        cover_problem,
    })
}

pub(crate) fn is_zip(path: &Path) -> bool {
    File::open(path).is_ok_and(|file| ZipArchive::new(BufReader::new(file)).is_ok())
}

fn read_entry(zip: &mut Archive, name: &str, limit: u64) -> Result<Vec<u8>, String> {
    let entry = zip.by_name(name).map_err(|e| format!("{name}: {e}"))?;
    let mut bytes = Vec::new();
    entry
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{name}: {e}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{name} is too large"));
    }
    Ok(bytes)
}

fn resolve(opf_path: &str, href: &str) -> String {
    let href = percent_decode(href.split('#').next().unwrap_or(href));
    let mut parts: Vec<&str> = match opf_path.rsplit_once('/') {
        Some((dir, _)) if !href.starts_with('/') => dir.split('/').collect(),
        _ => Vec::new(),
    };
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Default)]
struct Element {
    name: String,
    attrs: Vec<(String, String)>,
    text: String,
}

impl Element {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.trim())
            .filter(|v| !v.is_empty())
    }

    fn text(&self) -> Option<&str> {
        Some(self.text.trim()).filter(|t| !t.is_empty())
    }
}

fn parse_xml(bytes: &[u8]) -> Result<Vec<Element>, String> {
    let text = decode(bytes);
    let mut reader = Reader::from_str(&text);
    reader.config_mut().check_end_names = false;
    reader.config_mut().allow_unmatched_ends = true;
    let mut all: Vec<Element> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    loop {
        let mut push = |s: &str| {
            if let Some(element) = open.last().and_then(|i| all.get_mut(*i)) {
                element.text.push_str(s);
            }
        };
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(tag) => {
                open.push(all.len());
                all.push(element(&tag));
            }
            Event::Empty(tag) => all.push(element(&tag)),
            Event::End(_) => {
                open.pop();
            }
            Event::Text(t) => push(&t.xml10_content()),
            Event::CData(t) => push(&t.xml10_content()),
            Event::GeneralRef(r) => match r.resolve_char_ref() {
                Ok(Some(c)) => push(c.encode_utf8(&mut [0; 4])),
                _ => push(match r.as_ref() {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    _ => " ",
                }),
            },
            Event::Eof => return Ok(all),
            _ => {}
        }
    }
}

fn element(tag: &BytesStart) -> Element {
    Element {
        name: tag.local_name().as_ref().to_lowercase(),
        attrs: tag
            .attributes()
            .with_checks(false)
            .flatten()
            .map(|a| {
                let value = a
                    .normalized_value(XmlVersion::Implicit1_0)
                    .map(|v| v.into_owned())
                    .unwrap_or_else(|_| a.value.to_string());
                (a.key.local_name().as_ref().to_owned(), value)
            })
            .collect(),
        text: String::new(),
    }
}

fn decode(bytes: &[u8]) -> String {
    let utf16 = |unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| unit(*pair))
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => utf16(u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn book_details(opf: &[Element]) -> BookDetails {
    let texts = |name: &str| -> Vec<String> {
        opf.iter()
            .filter(|e| e.name == name)
            .filter_map(Element::text)
            .map(str::to_owned)
            .collect()
    };
    let named_meta = |name: &str| {
        opf.iter()
            .filter(|e| e.name == "meta" && e.attr("name") == Some(name))
            .find_map(|e| e.attr("content"))
    };
    let (mut series, mut index) = (
        named_meta("calibre:series").map(str::to_owned),
        named_meta("calibre:series_index").and_then(|i| i.parse().ok()),
    );
    if series.is_none() {
        (series, index) = collection(opf);
    }

    let dates: Vec<&Element> = opf.iter().filter(|e| e.name == "date").collect();
    let pubdate = dates
        .iter()
        .find(|e| e.attr("event") == Some("publication"))
        .or_else(|| dates.iter().find(|e| e.attr("event").is_none()))
        .and_then(|e| date_prefix(e.text()?))
        // calibre writes this year for "unknown"
        .filter(|d| !d.starts_with("0101"));

    let mut details = BookDetails {
        title: texts("title").into_iter().next().unwrap_or_default(),
        authors: authors(opf),
        tags: texts("subject"),
        series,
        series_index: index.filter(|i: &f64| i.is_finite()),
        rating_half_stars: None,
        publisher: texts("publisher").into_iter().next(),
        pubdate,
        languages: texts("language")
            .iter()
            .map(|l| three_letter_code(l))
            .collect(),
        description: texts("description").into_iter().next(),
        identifiers: opf
            .iter()
            .filter(|e| e.name == "identifier")
            .filter_map(identifier)
            .collect(),
    };
    details.languages.retain(|l| l != "und");
    details.tidy();
    details
}

fn refined<'a>(opf: &'a [Element], element: &Element, property: &str) -> Option<&'a str> {
    let id = element.attr("id")?;
    opf.iter()
        .filter(|e| e.name == "meta" && e.attr("property") == Some(property))
        .find(|e| e.attr("refines").map(|r| r.trim_start_matches('#')) == Some(id))?
        .text()
}

fn authors(opf: &[Element]) -> Vec<String> {
    let mut creators: Vec<(&str, bool)> = opf
        .iter()
        .filter(|e| e.name == "creator")
        .filter_map(|e| {
            let role = e.attr("role").or_else(|| refined(opf, e, "role"));
            Some((e.text()?, is_author_role(role)))
        })
        .collect();
    keep_authors(&mut creators, |creator| creator.1);
    creators
        .into_iter()
        .map(|(name, _)| name.to_owned())
        .collect()
}

fn collection(opf: &[Element]) -> (Option<String>, Option<f64>) {
    let found = opf.iter().find(|e| {
        e.name == "meta"
            && e.attr("property") == Some("belongs-to-collection")
            && refined(opf, e, "collection-type").is_none_or(|t| t == "series")
    });
    match found {
        Some(e) => (
            e.text().map(str::to_owned),
            refined(opf, e, "group-position").and_then(|p| p.parse().ok()),
        ),
        None => (None, None),
    }
}

fn identifier(element: &Element) -> Option<(String, String)> {
    let text = element.text()?;
    let lower = text.to_lowercase();
    if let Some(rest) = lower.strip_prefix("urn:") {
        let (kind, value) = rest.split_once(':')?;
        return Some((kind.to_owned(), value.to_owned()));
    }
    let digits: String = text.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
    let is_isbn13 = digits.len() == 13
        && digits.bytes().all(|b| b.is_ascii_digit())
        && (digits.starts_with("978") || digits.starts_with("979"));
    if is_isbn13 {
        return Some(("isbn".to_owned(), digits));
    }
    let scheme = element.attr("scheme")?;
    let value = if scheme.eq_ignore_ascii_case("isbn") {
        lower
            .trim_start_matches("isbn")
            .trim_start_matches([':', ' '])
            .to_uppercase()
    } else {
        text.to_owned()
    };
    Some((scheme.to_lowercase(), value))
}

/// The name in the archive and the text of the first page in reading order, if
/// it is small enough to be a cover page
fn first_page(zip: &mut Archive, opf_path: &str, opf: &[Element]) -> Option<(String, String)> {
    let idref = opf.iter().find(|e| e.name == "itemref")?.attr("idref")?;
    let href = opf
        .iter()
        .find(|e| e.name == "item" && e.attr("id") == Some(idref))?
        .attr("href")?;
    let name = resolve(opf_path, href);
    let bytes = read_entry(zip, &name, MAX_COVER_PAGE_BYTES).ok()?;
    Some((name, decode(&bytes)))
}

/// The name in the archive of the picture that is the cover
fn cover_of(
    opf_path: &str,
    opf: &[Element],
    first_page: Option<(&str, &str)>,
    contains: impl Fn(&str) -> bool,
) -> Option<String> {
    let listed: Vec<(&Element, String)> = opf
        .iter()
        .filter(|e| e.name == "item")
        .map(|e| {
            let name = e.attr("href").map(|href| resolve(opf_path, href));
            (e, name.unwrap_or_default())
        })
        .collect();
    let items: Vec<ManifestItem> = listed
        .iter()
        .map(|(e, name)| ManifestItem {
            id: e.attr("id").unwrap_or_default(),
            href: name,
            media_type: e.attr("media-type").unwrap_or_default(),
            properties: e.attr("properties").unwrap_or_default(),
        })
        .collect();
    let sources = CoverSources {
        package: opf_path,
        cover_meta: opf
            .iter()
            .filter(|e| e.name == "meta" && e.attr("name") == Some("cover"))
            .find_map(|e| e.attr("content")),
        epub3: opf
            .iter()
            .find(|e| e.name == "package")
            .and_then(|e| e.attr("version"))
            .is_some_and(|version| version.starts_with('3')),
        items: &items,
        first_page,
    };
    cover_name(&sources, contains)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(opf: &str) -> BookDetails {
        book_details(&parse_xml(opf.as_bytes()).unwrap())
    }

    #[test]
    fn epub2() {
        let m = parse(
            r#"<package><metadata>
            <dc:title>Fire &amp; Ice &#1575;</dc:title>
            <dc:creator opf:role="trl">T. Ranslator</dc:creator>
            <dc:creator opf:role="aut">A. Uthor</dc:creator>
            <dc:language>ur-PK</dc:language>
            <dc:date opf:event="modification">2020-01-01</dc:date>
            <dc:date opf:event="publication">1999-05-06T00:00:00+00:00</dc:date>
            <dc:identifier opf:scheme="ISBN">978-0-441-17271-9</dc:identifier>
            <dc:identifier opf:scheme="GOOGLE">aBc</dc:identifier>
            <dc:subject>One</dc:subject><dc:subject>one</dc:subject><dc:subject/>
            <meta name="calibre:series" content="Saga"/>
            <meta name="calibre:series_index" content="2.5"/>
            </metadata></package>"#,
        );
        assert_eq!(m.title, "Fire & Ice ا");
        assert_eq!(m.authors, ["A. Uthor"]);
        assert_eq!(m.languages, ["urd"]);
        assert_eq!(m.pubdate.as_deref(), Some("1999-05-06"));
        assert_eq!(m.identifiers["isbn"], "9780441172719");
        assert_eq!(m.identifiers["google"], "aBc");
        assert_eq!(m.tags, ["One"]);
        assert_eq!(
            (m.series.as_deref(), m.series_index),
            (Some("Saga"), Some(2.5))
        );
    }

    #[test]
    fn epub3_refinements() {
        let m = parse(
            r##"<package><metadata>
            <dc:title>T</dc:title>
            <dc:creator id="a">Editor</dc:creator><meta refines="#a" property="role">edt</meta>
            <dc:creator id="b">Author</dc:creator><meta refines="#b" property="role">aut</meta>
            <meta property="belongs-to-collection" id="c">Saga</meta>
            <meta refines="#c" property="collection-type">series</meta>
            <meta refines="#c" property="group-position">3</meta>
            </metadata></package>"##,
        );
        assert_eq!(m.authors, ["Author"]);
        assert_eq!(
            (m.series.as_deref(), m.series_index),
            (Some("Saga"), Some(3.0))
        );
    }

    #[test]
    fn utf16_and_broken_markup() {
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend("<a>اب</b>".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(parse_xml(&bytes).unwrap()[0].text(), Some("اب"));
    }

    #[test]
    fn cover_links() {
        let opf = parse_xml(
            br#"<package><metadata><meta name="cover" content="c1"/></metadata><manifest>
            <item id="x" href="other.png" media-type="image/png"/>
            <item id="c1" href="../im%20g/a.jpg" media-type="image/jpeg"/></manifest></package>"#,
        )
        .unwrap();
        let name = cover_of("OEBPS/content.opf", &opf, None, |_| true);
        assert_eq!(name.as_deref(), Some("im g/a.jpg"));
    }
}
