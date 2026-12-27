//! Writing what a library knows of a book into the book: its details into the
//! package file, and its cover.
//!
//! Only what differs is written, as ranges of the package text, so that a book
//! that already says it all is not touched. `dc:identifier` is never changed,
//! as obfuscated fonts depend on it, and no page is added, as that would move
//! the places and highlights that readers have saved.

use std::collections::HashSet;
use std::path::Path;

use crate::book::Book;
use crate::drm::ENCRYPTION_FILE;
use crate::error::{invalid, Result};
use crate::href;
use crate::markup::{decode_entities, local_name, Edits, TokenKind};
use crate::opf::{Item, NewItem, Opf};
use crate::report::{Change, Warning};
use crate::tree::Tree;

/// What the book should say. Anything empty leaves what the book has.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Details {
    pub title: String,
    pub authors: Vec<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    /// May be HTML; it is written as text, escaped.
    pub description: Option<String>,
    pub tags: Vec<String>,
    /// ISO 639 codes, of two or three letters.
    pub languages: Vec<String>,
    pub publisher: Option<String>,
    /// `YYYY`, `YYYY-MM` or `YYYY-MM-DD`
    pub date: Option<String>,
}

/// The cover the book should have.
pub struct NewCover<'a> {
    /// The library's picture as a JPEG, PNG or GIF small enough for a book.
    pub picture: &'a [u8],
    /// `picture` as another kind of image, to replace a file of that kind.
    pub convert: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    /// What a book whose own picture already shows the library's one should
    /// have instead of `picture`: its own, or that made smaller.
    pub keep: &'a dyn Fn(&[u8]) -> Option<Vec<u8>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DetailsReport {
    pub changes: Vec<Change>,
    pub warnings: Vec<Warning>,
}

impl DetailsReport {
    pub fn changed(&self) -> bool {
        !self.changes.is_empty()
    }
}

/// Writes the EPUB at `input` with these details and cover to `output`, which
/// must not exist. Nothing is written if the book already has them all, or if
/// `output` is `None`, which only says what would change.
///
/// Copy-protected books, and ones whose package file cannot be read or whose
/// encoding is unclear, are refused.
pub fn write_details(
    input: &Path,
    output: Option<&Path>,
    details: &Details,
    cover: Option<&NewCover<'_>>,
) -> Result<DetailsReport> {
    let mut book = open(input)?;
    let mut changes = Vec::new();
    apply(&mut book, details, cover, &mut changes)?;
    if !changes.is_empty() && book.contains("META-INF/signatures.xml") {
        book.warn(
            "META-INF/signatures.xml",
            "the book was digitally signed; the signature no longer matches",
        );
    }
    let report = DetailsReport {
        warnings: std::mem::take(&mut book.warnings),
        changes,
    };
    let Some(output) = output.filter(|_| report.changed()) else {
        return Ok(report);
    };
    book.save(input, output)?;
    // A second run must find nothing to do, or the book was not understood.
    let mut again = Vec::new();
    let checked = open(output).and_then(|mut b| apply(&mut b, details, cover, &mut again));
    if checked.is_err() || !again.is_empty() {
        let _ = std::fs::remove_file(output);
        return Err(invalid("its package file cannot be changed safely"));
    }
    Ok(report)
}

fn open(path: &Path) -> Result<Book> {
    let mut book = Book::open(path)?;
    book.archive().ensure_intact()?;
    let package = book.opf.path.clone();
    if book.text(&package)?.lossy {
        return Err(invalid(format!("{package} is not in a readable encoding")));
    }
    if Tree::xml(&book.opf.text).named("metadata").next().is_none() {
        return Err(invalid("the package file has no metadata"));
    }
    Ok(book)
}

fn apply(
    book: &mut Book,
    details: &Details,
    cover: Option<&NewCover<'_>>,
    changes: &mut Vec<Change>,
) -> Result<()> {
    type Edit = fn(&Opf, &Details) -> Option<(String, String)>;
    let edits: [Edit; 8] = [
        title,
        authors,
        series,
        description,
        tags,
        languages,
        publisher,
        date,
    ];
    for edit in edits {
        if let Some((text, description)) = edit(&book.opf, details) {
            book.edit_package(changes, &description, |_| Some(text))?;
        }
    }
    match cover {
        Some(cover) => set_cover(book, cover, changes),
        None => Ok(()),
    }
}

/// The package file while one thing in it is changed.
struct Package<'a> {
    text: &'a str,
    tree: Tree<'a>,
    metadata: usize,
    edits: Edits,
    added: String,
}

impl<'a> Package<'a> {
    fn new(opf: &'a Opf) -> Option<Self> {
        let tree = Tree::xml(&opf.text);
        let metadata = tree.named("metadata").next()?;
        Some(Self {
            text: &opf.text,
            tree,
            metadata,
            edits: Edits::default(),
            added: String::new(),
        })
    }

    /// The entries of the metadata of this name, also inside the wrappers of
    /// old books.
    fn entries(&self, name: &str) -> Vec<usize> {
        let mut found = Vec::new();
        let mut open = vec![self.metadata];
        while let Some(node) = open.pop() {
            for &child in &self.tree.nodes[node].children {
                match self.tree.nodes[child].name.as_str() {
                    "dc-metadata" | "x-metadata" => open.push(child),
                    n if n == name => found.push(child),
                    _ => {}
                }
            }
        }
        found.sort_unstable();
        found
    }

    fn attribute(&self, node: usize, name: &str) -> Option<String> {
        self.tree
            .attributes(node)
            .into_iter()
            .find(|a| local_name(&a.name).eq_ignore_ascii_case(name))
            .map(|a| a.value.trim().to_owned())
            .filter(|v| !v.is_empty())
    }

    /// The text of an element, without that of elements inside it, as the
    /// library reads it.
    fn text_of(&self, node: usize) -> String {
        let mut text = String::new();
        let mut depth = 0usize;
        for token in self.tree.inner(node) {
            match token.kind {
                TokenKind::Start {
                    self_closing: false,
                } => depth += 1,
                TokenKind::End => depth = depth.saturating_sub(1),
                TokenKind::Text if depth == 0 => {
                    text.push_str(&decode_entities(token.text(self.text)));
                }
                TokenKind::Cdata if depth == 0 => {
                    let raw = token.text(self.text);
                    let raw = raw.strip_prefix("<![CDATA[").unwrap_or(raw);
                    text.push_str(raw.strip_suffix("]]>").unwrap_or(raw));
                }
                _ => {}
            }
        }
        text.replace("\r\n", "\n").trim().to_owned()
    }

    /// The text of the first entry of this name that has any, and the entry.
    fn first(&self, name: &str) -> Option<(usize, String)> {
        self.entries(name)
            .into_iter()
            .map(|node| (node, self.text_of(node)))
            .find(|(_, text)| !text.is_empty())
    }

    fn refinement(&self, node: usize, property: &str) -> Option<String> {
        let id = self.attribute(node, "id")?;
        self.entries("meta")
            .into_iter()
            .filter(|&m| self.attribute(m, "property").as_deref() == Some(property))
            .find(|&m| {
                let target = self.attribute(m, "refines");
                target.as_deref().map(|r| r.trim_start_matches('#')) == Some(&id)
            })
            .map(|m| self.text_of(m))
            .filter(|text| !text.is_empty())
    }

    fn named_meta(&self, name: &str) -> Vec<usize> {
        let mut metas = self.entries("meta");
        metas.retain(|&m| self.attribute(m, "name").as_deref() == Some(name));
        metas
    }

    /// Removes elements, and what refines them.
    fn remove(&mut self, nodes: &[usize]) {
        let ids: HashSet<String> = nodes
            .iter()
            .filter_map(|&n| self.attribute(n, "id"))
            .collect();
        let refining = self.entries("meta").into_iter().filter(|&m| {
            self.attribute(m, "refines")
                .is_some_and(|r| ids.contains(r.trim_start_matches('#')))
        });
        let all: Vec<usize> = nodes.iter().copied().chain(refining).collect();
        for node in all {
            self.edits.delete_line(self.text, self.tree.range(node));
        }
    }

    /// Puts `text` in an element in place of what it holds.
    fn set_text(&mut self, node: usize, text: &str) {
        let start = self.tree.start(node).range.clone();
        match self.tree.nodes[node].end {
            Some(end) => {
                let to = self.tree.tokens[end].range.start;
                self.edits.replace(start.end..to, escape(text));
            }
            None => {
                let name = &self.text[self.tree.start(node).name.clone()];
                let tag = self.text[start.clone()]
                    .trim_end_matches('>')
                    .trim_end_matches('/');
                let whole = format!("{tag}>{}</{name}>", escape(text));
                self.edits.replace(start, whole);
            }
        }
    }

    /// The prefix, with its colon, that a namespace has here.
    fn prefix_of(&self, namespace: &str) -> Option<String> {
        let mut scopes = vec![self.metadata];
        while let Some(parent) = self.tree.nodes[*scopes.last()?].parent {
            scopes.push(parent);
        }
        scopes.into_iter().find_map(|node| {
            self.tree.attributes(node).into_iter().find_map(|a| {
                let prefix = a.name.strip_prefix("xmlns:")?;
                (a.value == namespace).then(|| format!("{prefix}:"))
            })
        })
    }

    /// A Dublin Core element to add, such as `<dc:title>`.
    fn dublin(&self, name: &str, attributes: &str, text: &str) -> String {
        const DC: &str = "http://purl.org/dc/elements/1.1/";
        let (prefix, declare) = match self.prefix_of(DC) {
            Some(prefix) => (prefix, String::new()),
            None => ("dc:".into(), format!(" xmlns:dc=\"{DC}\"")),
        };
        format!(
            "<{prefix}{name}{declare}{attributes}>{}</{prefix}{name}>",
            escape(text)
        )
    }

    /// The prefix of the package's own elements.
    fn own_prefix(&self) -> &'a str {
        let name = &self.text[self.tree.start(self.metadata).name.clone()];
        &name[..name.len() - local_name(name).len()]
    }

    fn meta(&self, attributes: &str, text: Option<&str>) -> String {
        let prefix = self.own_prefix();
        match text {
            Some(text) => format!("<{prefix}meta {attributes}>{}</{prefix}meta>", escape(text)),
            None => format!("<{prefix}meta {attributes}/>"),
        }
    }

    fn add(&mut self, element: String) {
        self.added.push_str("    ");
        self.added.push_str(&element);
        self.added.push('\n');
    }

    /// An id that nothing in the package has.
    fn new_id(&self, base: &str) -> String {
        let used: HashSet<String> = (0..self.tree.nodes.len())
            .filter_map(|n| self.tree.attribute(n, "id"))
            .collect();
        (1..)
            .map(|n| format!("{base}-{n}"))
            .find(|id| !used.contains(id) && !self.added.contains(&format!("id=\"{id}\"")))
            .unwrap_or_default()
    }

    fn finish(mut self) -> Option<String> {
        if !self.added.is_empty() {
            match self.tree.nodes[self.metadata].end {
                Some(end) => {
                    let at = self.tree.tokens[end].range.start;
                    let line = self.text[..at].trim_end_matches([' ', '\t']).len();
                    if self.text[..line].ends_with('\n') {
                        self.edits.replace(line..line, self.added);
                    } else {
                        self.edits.replace(at..at, format!("\n{}", self.added));
                    }
                }
                None => {
                    let start = self.tree.start(self.metadata);
                    let name = &self.text[start.name.clone()];
                    let tag = start.text(self.text).trim_end_matches("/>");
                    let whole = format!("{tag}>\n{}</{name}>", self.added);
                    self.edits.replace(start.range.clone(), whole);
                }
            }
        }
        self.edits.apply(self.text)
    }
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\t' | '\n' => escaped.push(c),
            // Not allowed in XML
            c if c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => escaped.push(c),
        }
    }
    escaped
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// On one line, without empty ones and repeats, as the library keeps lists.
fn tidy<'a>(list: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    let mut seen = HashSet::new();
    list.into_iter()
        .map(|item| one_line(item))
        .filter(|item| !item.is_empty() && seen.insert(item.to_lowercase()))
        .collect()
}

fn filled(text: &Option<String>) -> Option<String> {
    text.as_deref()
        .map(|t| t.replace("\r\n", "\n").trim().to_owned())
        .filter(|t| !t.is_empty())
}

fn listed(list: &[String]) -> String {
    if list.is_empty() {
        "none".into()
    } else {
        list.join("; ")
    }
}

/// A description for the report, cut if long.
fn change(what: &str, from: &str, to: &str) -> String {
    let short = |text: &str| {
        let line = one_line(text);
        match line.char_indices().nth(60) {
            Some((at, _)) => format!("{}…", &line[..at]),
            None if line.is_empty() => "none".into(),
            None => line,
        }
    };
    format!("{what}: {} → {}", short(from), short(to))
}

/// Changes the text of the first element of a name, or adds one.
fn single(opf: &Opf, name: &str, what: &str, wanted: &str) -> Option<(String, String)> {
    let mut package = Package::new(opf)?;
    let found = package.first(name);
    let now = found.as_ref().map_or("", |(_, text)| text.as_str());
    if one_line(now) == wanted {
        return None;
    }
    let description = change(what, now, wanted);
    match found
        .map(|f| f.0)
        .or_else(|| package.entries(name).first().copied())
    {
        Some(node) => package.set_text(node, wanted),
        None => {
            let element = package.dublin(name, "", wanted);
            package.add(element);
        }
    }
    Some((package.finish()?, description))
}

fn title(opf: &Opf, details: &Details) -> Option<(String, String)> {
    let wanted = one_line(&details.title);
    if wanted.is_empty() {
        return None;
    }
    let (text, description) = single(opf, "title", "title", &wanted)?;
    // The old title's place in a list is not the new one's.
    let changed = Opf::parse(&opf.path, text.clone()).ok()?;
    let mut package = Package::new(&changed)?;
    let sort = package.named_meta("calibre:title_sort");
    package.remove(&sort);
    Some((package.finish().unwrap_or(text), description))
}

fn authors(opf: &Opf, details: &Details) -> Option<(String, String)> {
    let mut wanted = tidy(&details.authors);
    wanted.retain(|a| a != "Unknown");
    if wanted.is_empty() {
        return None;
    }
    let mut package = Package::new(opf)?;
    let creators: Vec<(usize, String, bool)> = package
        .entries("creator")
        .into_iter()
        .filter_map(|node| {
            let name = package.text_of(node);
            let role = package
                .attribute(node, "role")
                .or_else(|| package.refinement(node, "role"));
            (!name.is_empty()).then(|| (node, name, role.is_none_or(|r| r == "aut")))
        })
        .collect();
    let any = creators.iter().any(|c| c.2);
    let counted: Vec<_> = creators.iter().filter(|c| c.2 || !any).collect();
    let mut now = tidy(counted.iter().map(|c| &c.1));
    now.retain(|a| a != "Unknown");
    if now == wanted {
        return None;
    }
    let nodes: Vec<usize> = counted.iter().map(|c| c.0).collect();
    package.remove(&nodes);
    const OPF_NS: &str = "http://www.idpf.org/2007/opf";
    for name in &wanted {
        if opf.epub3 {
            let id = package.new_id("kashkol-author");
            let creator = package.dublin("creator", &format!(" id=\"{id}\""), name);
            package.add(creator);
            let attributes =
                format!("refines=\"#{id}\" property=\"role\" scheme=\"marc:relators\"");
            let role = package.meta(&attributes, Some("aut"));
            package.add(role);
        } else {
            let role = match package.prefix_of(OPF_NS) {
                Some(prefix) => format!(" {prefix}role=\"aut\""),
                None => format!(" xmlns:opf=\"{OPF_NS}\" opf:role=\"aut\""),
            };
            let creator = package.dublin("creator", &role, name);
            package.add(creator);
        }
    }
    let description = change("authors", &listed(&now), &listed(&wanted));
    Some((package.finish()?, description))
}

/// `2` for 2.0 and `2.5` for two and a half.
fn number(index: f64) -> String {
    format!("{index}")
}

fn series(opf: &Opf, details: &Details) -> Option<(String, String)> {
    let wanted = one_line(details.series.as_deref()?);
    if wanted.is_empty() {
        return None;
    }
    let mut package = Package::new(opf)?;
    let content = |package: &Package<'_>, name| {
        package
            .named_meta(name)
            .into_iter()
            .find_map(|m| package.attribute(m, "content"))
    };
    let collections: Vec<usize> = package
        .entries("meta")
        .into_iter()
        .filter(|&m| {
            package.attribute(m, "property").as_deref() == Some("belongs-to-collection")
                && package
                    .refinement(m, "collection-type")
                    .is_none_or(|t| t == "series")
        })
        .collect();
    let (mut name, mut index) = (
        content(&package, "calibre:series"),
        content(&package, "calibre:series_index").and_then(|i| i.parse::<f64>().ok()),
    );
    if name.is_none() {
        if let Some(&first) = collections.first() {
            name = Some(package.text_of(first));
            index = package
                .refinement(first, "group-position")
                .and_then(|p| p.parse().ok());
        }
    }
    let name = one_line(&name.unwrap_or_default());
    let wanted_index = details.series_index.filter(|i| i.is_finite());
    if name == wanted && wanted_index.is_none_or(|i| index == Some(i)) {
        return None;
    }
    let said = |name: &str, index: Option<f64>| match index {
        Some(index) if !name.is_empty() => format!("{name} #{}", number(index)),
        _ => name.to_owned(),
    };
    let description = change("series", &said(&name, index), &said(&wanted, wanted_index));

    let mut old = package.named_meta("calibre:series");
    old.extend(package.named_meta("calibre:series_index"));
    old.extend(collections);
    package.remove(&old);
    let meta = package.meta(
        &format!("name=\"calibre:series\" content=\"{}\"", escape(&wanted)),
        None,
    );
    package.add(meta);
    if let Some(index) = wanted_index {
        let attributes = format!(
            "name=\"calibre:series_index\" content=\"{}\"",
            number(index)
        );
        let meta = package.meta(&attributes, None);
        package.add(meta);
    }
    if opf.epub3 {
        let id = package.new_id("kashkol-series");
        let attributes = format!("property=\"belongs-to-collection\" id=\"{id}\"");
        let collection = package.meta(&attributes, Some(&wanted));
        package.add(collection);
        let attributes = format!("refines=\"#{id}\" property=\"collection-type\"");
        let kind = package.meta(&attributes, Some("series"));
        package.add(kind);
        if let Some(index) = wanted_index {
            let attributes = format!("refines=\"#{id}\" property=\"group-position\"");
            let position = package.meta(&attributes, Some(&number(index)));
            package.add(position);
        }
    }
    Some((package.finish()?, description))
}

fn description(opf: &Opf, details: &Details) -> Option<(String, String)> {
    let wanted = filled(&details.description)?;
    let mut package = Package::new(opf)?;
    let found = package.first("description");
    let now = found.as_ref().map_or("", |(_, text)| text.as_str());
    if now == wanted {
        return None;
    }
    let said = change("description", now, &wanted);
    let empty = package.entries("description").first().copied();
    match found.map(|f| f.0).or(empty) {
        Some(node) => package.set_text(node, &wanted),
        None => {
            let element = package.dublin("description", "", &wanted);
            package.add(element);
        }
    }
    Some((package.finish()?, said))
}

fn tags(opf: &Opf, details: &Details) -> Option<(String, String)> {
    let wanted = tidy(&details.tags);
    if wanted.is_empty() {
        return None;
    }
    let mut package = Package::new(opf)?;
    let old = package.entries("subject");
    let texts: Vec<String> = old.iter().map(|&n| package.text_of(n)).collect();
    let now = tidy(&texts);
    if now == wanted {
        return None;
    }
    package.remove(&old);
    for tag in &wanted {
        let element = package.dublin("subject", "", tag);
        package.add(element);
    }
    let description = change("tags", &listed(&now), &listed(&wanted));
    Some((package.finish()?, description))
}

/// One code for each language, however it is written.
fn language(code: &str) -> String {
    const CODES: &str = "ar ara az aze be bel bg bul bn ben bs bos ca cat cs ces cy cym da dan \
        de deu el ell en eng eo epo es spa et est eu eus fa fas fi fin fr fra ga gle gl glg \
        gu guj he heb hi hin hr hrv hu hun hy hye id ind is isl it ita ja jpn ka kat kk kaz \
        kn kan ko kor ks kas ku kur la lat lt lit lv lav mk mkd ml mal mn mon mr mar ms msa \
        ne nep nl nld no nor or ori pa pan pl pol ps pus pt por ro ron ru rus sa san sd snd \
        si sin sk slk sl slv sq sqi sr srp sv swe sw swa ta tam te tel tg tgk th tha tr tur \
        tt tat ug uig uk ukr ur urd uz uzb vi vie yi yid zh zho";
    let code = one_line(code).to_lowercase();
    let primary = code.split(['-', '_']).next().unwrap_or_default();
    let mut codes = CODES.split_whitespace();
    while let (Some(two), Some(three)) = (codes.next(), codes.next()) {
        if primary == two || primary == three {
            return two.into();
        }
    }
    primary.into()
}

fn codes<'a>(list: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for code in list.into_iter().map(|l| language(l)) {
        if !code.is_empty() && code != "und" && !found.contains(&code) {
            found.push(code);
        }
    }
    found
}

fn languages(opf: &Opf, details: &Details) -> Option<(String, String)> {
    let wanted = codes(&details.languages);
    if wanted.is_empty() {
        return None;
    }
    let mut package = Package::new(opf)?;
    let old = package.entries("language");
    let texts: Vec<String> = old.iter().map(|&n| package.text_of(n)).collect();
    let now = codes(&texts);
    if now == wanted {
        return None;
    }
    package.remove(&old);
    for code in &wanted {
        // A region the book gives, such as en-GB, is kept.
        let written = texts.iter().find(|t| language(t) == *code).unwrap_or(code);
        let element = package.dublin("language", "", written);
        package.add(element);
    }
    let description = change("languages", &listed(&now), &listed(&wanted));
    Some((package.finish()?, description))
}

fn publisher(opf: &Opf, details: &Details) -> Option<(String, String)> {
    let wanted = one_line(details.publisher.as_deref()?);
    if wanted.is_empty() {
        return None;
    }
    single(opf, "publisher", "publisher", &wanted)
}

/// `YYYY`, `YYYY-MM` or `YYYY-MM-DD` from the start of a date.
fn date_of(text: &str) -> Option<&str> {
    let day = text.trim().split(['T', ' ']).next()?;
    let parts: Vec<&str> = day.split('-').collect();
    let digits = |s: &str, len| s.len() == len && s.bytes().all(|b| b.is_ascii_digit());
    let valid = match parts.as_slice() {
        [y] => digits(y, 4),
        [y, m] => digits(y, 4) && digits(m, 2),
        [y, m, d] => digits(y, 4) && digits(m, 2) && digits(d, 2),
        _ => false,
    };
    valid.then_some(day)
}

fn date(opf: &Opf, details: &Details) -> Option<(String, String)> {
    let wanted = date_of(details.date.as_deref()?)?;
    let mut package = Package::new(opf)?;
    let dates = package.entries("date");
    let event = |n: &&usize| package.attribute(**n, "event");
    let node = dates
        .iter()
        .find(|n| event(n).as_deref() == Some("publication"))
        .or_else(|| dates.iter().find(|n| event(n).is_none()))
        .copied();
    let text = node.map(|n| package.text_of(n)).unwrap_or_default();
    // calibre writes the year 101 for "unknown"
    let now = date_of(&text).filter(|d| !d.starts_with("0101"));
    if now == Some(wanted) {
        return None;
    }
    let description = change("date", now.unwrap_or(""), wanted);
    match node {
        Some(node) => package.set_text(node, wanted),
        None => {
            let element = package.dublin("date", "", wanted);
            package.add(element);
        }
    }
    Some((package.finish()?, description))
}

fn is_picture(item: &Item) -> bool {
    item.media_type.starts_with("image/") && item.media_type != "image/svg+xml"
}

/// The picture the book shows as its cover, found the way the library finds it.
fn current_cover(book: &Book) -> Option<Item> {
    let opf = &book.opf;
    let pictures: Vec<&Item> = opf
        .items
        .iter()
        .filter(|i| is_picture(i) && i.name.as_deref().is_some_and(|n| book.contains(n)))
        .collect();
    let has_property = |i: &&&Item| i.properties.iter().any(|p| p == "cover-image");
    let named = |i: &&&Item| {
        opf.cover_meta
            .as_deref()
            .is_some_and(|content| i.id == content || href::resolve(&opf.path, content) == i.name)
    };
    let looks = |i: &&&Item| {
        let name = i.name.as_deref().map_or("", href::basename);
        i.id.to_lowercase().contains("cover") || name.to_lowercase().contains("cover")
    };
    pictures
        .iter()
        .find(has_property)
        .or_else(|| pictures.iter().find(named))
        .or_else(|| pictures.iter().find(looks))
        .map(|i| (**i).clone())
}

fn kind_of(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some(("image/jpeg", "jpg")),
        [0x89, b'P', b'N', b'G', ..] => Some(("image/png", "png")),
        [b'G', b'I', b'F', b'8', ..] => Some(("image/gif", "gif")),
        _ => None,
    }
}

fn is_encrypted(book: &mut Book, name: &str) -> Result<bool> {
    if !book.contains(ENCRYPTION_FILE) {
        return Ok(false);
    }
    let text = book.text(ENCRYPTION_FILE)?;
    let tree = Tree::xml(&text.text);
    let found = tree.named("cipherreference").any(|node| {
        let uri = tree.attribute(node, "URI");
        uri.and_then(|uri| href::resolve("", &uri)).as_deref() == Some(name)
    });
    Ok(found)
}

/// Whether a page is nothing but a cover: the first, or the one the guide calls
/// the cover, with hardly any text.
fn is_cover_page(opf: &Opf, name: &str, text: &str) -> bool {
    let first = opf
        .spine
        .first()
        .and_then(|s| opf.item(&s.idref)?.name.as_deref());
    let guide = opf
        .guide
        .iter()
        .any(|g| g.kind == "cover" && g.name.as_deref() == Some(name));
    if first != Some(name) && !guide {
        return false;
    }
    let tree = Tree::html(text);
    let Some(body) = tree.named("body").next() else {
        return true;
    };
    let words: usize = tree
        .inner(body)
        .iter()
        .filter(|t| t.kind == TokenKind::Text)
        .map(|t| t.text(text).trim().chars().count())
        .sum();
    words < 200
}

/// Whether the text of the book shows a picture, other than on a cover page.
fn used_in_text(book: &mut Book, name: &str) -> Result<bool> {
    let base = href::basename(name).to_owned();
    let encoded = href::encode(&base);
    let mut names = book.styled_names();
    names.extend(book.css_names());
    for page in names {
        let text = book.text(&page)?;
        let text = &text.text;
        if (text.contains(&base) || text.contains(&encoded))
            && !is_cover_page(&book.opf, &page, text)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn set_cover(book: &mut Book, cover: &NewCover<'_>, changes: &mut Vec<Change>) -> Result<()> {
    let mut picture = cover.picture.to_vec();
    let current = current_cover(book);
    if let Some(item) = &current {
        let name = item.name.clone().unwrap_or_default();
        let old = book.bytes(&name)?;
        let kept = if old == cover.picture {
            Some(old.clone())
        } else {
            (cover.keep)(&old)
        };
        if let Some(smaller) = kept.as_deref().filter(|k| *k != old) {
            picture = smaller.to_vec();
        }
        let same = kept.as_ref() == Some(&old);
        let converted = || {
            if kind_of(&picture).is_some_and(|k| k.0 == item.media_type) {
                Some(picture.clone())
            } else if kept.is_some() {
                None
            } else {
                (cover.convert)(&item.media_type)
            }
        };
        let replacement = if same { None } else { converted() };
        if same || replacement.as_ref() == Some(&old) {
            // Right already; only a book that declares no cover is told.
            let declared = item.properties.iter().any(|p| p == "cover-image")
                || book.opf.cover_meta.as_deref() == Some(&item.id);
            if !declared && !item.id.is_empty() {
                declare(book, &item.id, changes)?;
            }
            return Ok(());
        }
        let may_replace = !item.id.is_empty()
            && !book.is_in_other_rendition(&name)
            && !is_encrypted(book, &name)?
            && !used_in_text(book, &name)?;
        if let Some(bytes) = replacement.filter(|_| may_replace) {
            book.put_picture(&name, bytes, changes, "new cover picture".into());
            return declare(book, &item.id, changes);
        }
    }

    let Some((media_type, extension)) = kind_of(&picture) else {
        book.warn(
            "cover",
            "not set: the picture is not a JPEG, PNG or GIF image",
        );
        return Ok(());
    };
    let package = book.opf.path.clone();
    let folder = match href::dirname(&package) {
        "" => String::new(),
        folder => format!("{folder}/"),
    };
    let name = (1..)
        .map(|n| match n {
            1 => format!("{folder}kashkol-cover.{extension}"),
            n => format!("{folder}kashkol-cover-{n}.{extension}"),
        })
        .find(|name| book.find_similar(name).is_none() && book.opf.item_named(name).is_none())
        .unwrap_or_default();
    book.put_picture(&name, picture, changes, "added the cover picture".into());
    let item = NewItem {
        name: name.clone(),
        media_type: media_type.into(),
        properties: Vec::new(),
    };
    book.edit_package(changes, "listed the cover picture", |opf| {
        opf.with_items(&[item])
    })?;
    let id = book
        .opf
        .item_named(&name)
        .map(|item| item.id.clone())
        .ok_or_else(|| invalid("the cover could not be listed"))?;
    declare(book, &id, changes)
}

/// Says which item is the cover, the EPUB 2 way and, in EPUB 3, that way too.
fn declare(book: &mut Book, id: &str, changes: &mut Vec<Change>) -> Result<()> {
    book.edit_package(changes, "declared the cover", |opf| {
        let mut package = Package::new(opf)?;
        let mut metas = package.named_meta("cover").into_iter();
        match metas.next() {
            Some(first) => {
                let content = package
                    .tree
                    .attributes(first)
                    .into_iter()
                    .find(|a| a.name == "content");
                match content {
                    Some(content) if content.value != id => {
                        package.edits.replace(content.value_range, escape(id));
                    }
                    Some(_) => {}
                    None => {
                        package.remove(&[first]);
                        let meta = format!("name=\"cover\" content=\"{}\"", escape(id));
                        let meta = package.meta(&meta, None);
                        package.add(meta);
                    }
                }
                let rest: Vec<usize> = metas.collect();
                package.remove(&rest);
            }
            None => {
                let meta = format!("name=\"cover\" content=\"{}\"", escape(id));
                let meta = package.meta(&meta, None);
                package.add(meta);
            }
        }
        if opf.epub3 {
            let items: Vec<usize> = package.tree.named("item").collect();
            for node in items {
                let ours = package.tree.attribute(node, "id").as_deref() == Some(id);
                let properties = package
                    .tree
                    .attributes(node)
                    .into_iter()
                    .find(|a| a.name == "properties");
                let mut words: Vec<&str> = properties
                    .as_ref()
                    .map_or(Vec::new(), |p| p.value.split_whitespace().collect());
                let has = words.contains(&"cover-image");
                if ours == has {
                    continue;
                }
                if ours {
                    words.push("cover-image");
                } else {
                    words.retain(|w| *w != "cover-image");
                }
                let value = words.join(" ");
                match &properties {
                    Some(p) if value.is_empty() => package.edits.delete(p.range.clone()),
                    Some(p) => package.edits.replace(p.value_range.clone(), value),
                    None => {
                        let at = package.tree.start(node).name.end;
                        package
                            .edits
                            .replace(at..at, format!(" properties=\"{value}\""));
                    }
                }
            }
        }
        package.finish()
    })
}
