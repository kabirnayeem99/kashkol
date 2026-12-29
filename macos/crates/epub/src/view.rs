//! A read-only look into a book, for showing it in a web browser. What comes
//! out of a book is not to be trusted.

use std::path::Path;

use crate::archive::{Archive, Limits};
use crate::book::{drm_scheme, EpubPackage};
use crate::decode::declare_utf8;
use crate::error::{EpubError, Result};
use crate::href::{self, extension};
use crate::markup::{tokenize, Edits, TokenKind};
use crate::tree::Tree;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentsEntry {
    pub title: String,
    pub name: String,
    pub fragment: Option<String>,
    pub depth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionFile {
    pub name: String,
    pub linear: bool,
}

pub struct Resource {
    pub media_type: &'static str,
    pub bytes: Vec<u8>,
}

pub struct WebBook {
    book: EpubPackage,
    spine: Vec<SectionFile>,
    toc: Vec<ContentsEntry>,
    rtl: bool,
}

impl WebBook {
    pub fn open(path: &Path) -> Result<Self> {
        let mut archive = Archive::open(path, Limits::default())?;
        if let Some(scheme) = drm_scheme(&mut archive)? {
            return Err(EpubError::DrmProtected { scheme });
        }
        let mut book = EpubPackage::from_archive(archive)?;
        let spine: Vec<SectionFile> = book
            .opf
            .spine
            .iter()
            .filter_map(|itemref| {
                let item = book.opf.item(&itemref.idref)?;
                let name = book.find_similar(item.name.as_deref()?)?;
                Some(SectionFile {
                    name: name.to_owned(),
                    linear: itemref.linear,
                })
            })
            .collect();
        let rtl = {
            let tree = Tree::xml(&book.opf.text);
            let direction = tree
                .named("spine")
                .next()
                .and_then(|s| tree.attribute(s, "page-progression-direction"));
            direction.as_deref() == Some("rtl")
        };
        let toc = contents(&mut book);
        Ok(Self {
            book,
            spine,
            toc,
            rtl,
        })
    }

    pub fn spine(&self) -> &[SectionFile] {
        &self.spine
    }

    pub fn contents(&self) -> &[ContentsEntry] {
        &self.toc
    }

    pub fn is_right_to_left(&self) -> bool {
        self.rtl
    }

    /// A file of the book by its name in the archive. Only pages, style
    /// sheets, images and fonts, anything else is refused.
    pub fn resource(&mut self, name: &str) -> Option<Resource> {
        if !self.book.contains(name) {
            return None;
        }
        let listed = self
            .book
            .opf
            .item_named(name)
            .map(|i| i.media_type.clone())
            .unwrap_or_default();
        let media_type = media_type(name, &listed)?;
        let bytes = if is_markup(media_type) || media_type == "text/css" {
            let decoded = self.book.text(name).ok()?;
            let text = if is_markup(media_type) {
                without_outside_links(&decoded.text)
            } else {
                decoded.text.clone()
            };
            if decoded.encoding != encoding_rs::UTF_8 {
                declare_utf8(&text).into_bytes()
            } else {
                text.into_bytes()
            }
        } else {
            let entry = self.book.archive().entries().iter();
            let entry = entry.into_iter().find(|e| e.name == name)?.clone();
            self.book.archive().read(&entry).ok()?
        };
        Some(Resource { media_type, bytes })
    }
}

fn is_markup(media_type: &str) -> bool {
    matches!(media_type, "application/xhtml+xml" | "text/html")
}

fn media_type(name: &str, listed: &str) -> Option<&'static str> {
    let by_extension = match extension(name).as_str() {
        "xhtml" | "xht" => "application/xhtml+xml",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "ttc" => "font/collection",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        _ => "",
    };
    let listed = match listed {
        "application/xhtml+xml" => "application/xhtml+xml",
        "text/html" => "text/html",
        _ => "",
    };
    [listed, by_extension].into_iter().find(|t| !t.is_empty())
}

/// The browser is told not to fetch anything from elsewhere, but hints such as
/// `preconnect` and redirects are not covered by that everywhere.
fn without_outside_links(source: &str) -> String {
    let tree = Tree::html(source);
    let mut edits = Edits::default();
    for node in tree.named("link") {
        let rel = tree.attribute(node, "rel").unwrap_or_default();
        let sheet = rel
            .split_whitespace()
            .any(|r| r.eq_ignore_ascii_case("stylesheet"));
        if !sheet {
            edits.delete(tree.start(node).range.clone());
        }
    }
    for node in tree.named("meta") {
        if tree
            .attribute(node, "http-equiv")
            .is_some_and(|v| v.eq_ignore_ascii_case("refresh"))
        {
            edits.delete(tree.start(node).range.clone());
        }
    }
    edits.apply(source).unwrap_or_else(|| source.to_owned())
}

fn inner_text(tree: &Tree<'_>, node: usize) -> String {
    let text: String = tree
        .inner(node)
        .iter()
        .filter(|t| t.kind == TokenKind::Text)
        .map(|t| t.text(tree.source))
        .collect();
    let text = html_escape::decode_html_entities(&text);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn ancestors(tree: &Tree<'_>, node: usize, name: &str) -> usize {
    let parents = std::iter::successors(tree.nodes[node].parent, |p| tree.nodes[*p].parent);
    parents.filter(|p| tree.nodes[*p].name == name).count()
}

fn entry(
    book: &EpubPackage,
    from: &str,
    link: &str,
    title: String,
    depth: usize,
) -> Option<ContentsEntry> {
    let name = book.find_similar(&href::resolve(from, link)?)?.to_owned();
    let fragment = link.split_once('#').map(|(_, f)| href::decode(f));
    (!title.is_empty()).then_some(ContentsEntry {
        title,
        name,
        fragment,
        depth,
    })
}

/// From the EPUB 3 navigation file, or else from the NCX
fn contents(book: &mut EpubPackage) -> Vec<ContentsEntry> {
    let mut found = Vec::new();
    if let Some((nav, text)) = book
        .nav_name()
        .and_then(|n| Some((n.clone(), book.text(&n).ok()?)))
    {
        let tree = Tree::html(&text.text);
        let toc = tree
            .named("nav")
            .find(|n| {
                tree.attribute(*n, "epub:type")
                    .is_some_and(|t| t.split_whitespace().any(|t| t == "toc"))
            })
            .or_else(|| tree.named("nav").next());
        if let Some(toc) = toc {
            let range = tree.range(toc);
            found = tree
                .named("a")
                .filter(|a| range.contains(&tree.start(*a).range.start))
                .filter_map(|a| {
                    let link = tree.attribute(a, "href")?;
                    let depth = ancestors(&tree, a, "li").saturating_sub(1);
                    entry(book, &nav, &link, inner_text(&tree, a), depth)
                })
                .collect();
        }
    }
    if !found.is_empty() {
        return found;
    }
    let Some((ncx, text)) = book
        .ncx_name()
        .and_then(|n| Some((n.clone(), book.text(&n).ok()?)))
    else {
        return found;
    };
    let tree = Tree::xml(&text.text);
    tree.named("navpoint")
        .filter_map(|point| {
            let title = tree
                .children(point, "navlabel")
                .next()
                .and_then(|l| tree.children(l, "text").next())
                .map(|t| inner_text(&tree, t))?;
            let content = tree.children(point, "content").next()?;
            let link = tree.attribute(content, "src")?;
            entry(
                book,
                &ncx,
                &link,
                title,
                ancestors(&tree, point, "navpoint"),
            )
        })
        .collect()
}

const ALLOWED: &[&str] = &[
    "p",
    "br",
    "hr",
    "div",
    "span",
    "b",
    "strong",
    "i",
    "em",
    "u",
    "s",
    "sub",
    "sup",
    "small",
    "blockquote",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "pre",
    "code",
    "table",
    "thead",
    "tbody",
    "tr",
    "th",
    "td",
];
const MAX_DEPTH: usize = 40;

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}') => {}
            c => out.push(c),
        }
    }
}

/// A description from a book or calibre, made harmless: only the tags of
/// [`ALLOWED`], without any attribute but the writing direction. Well-formed,
/// so it can go into XML as well.
pub fn safe_html(source: &str) -> String {
    let tokens = tokenize(source);
    let mut out = String::new();
    let is_markup = tokens
        .iter()
        .any(|t| matches!(t.kind, TokenKind::Start { .. }));
    if !is_markup {
        let text = html_escape::decode_html_entities(source).replace("\r\n", "\n");
        for paragraph in text.split("\n\n").filter(|p| !p.trim().is_empty()) {
            out.push_str("<p>");
            escape(paragraph.trim(), &mut out);
            out.push_str("</p>");
        }
        return out;
    }
    let tree = Tree::html(source);
    let directions: std::collections::HashMap<usize, String> = (0..tree.nodes.len())
        .filter_map(|n| {
            let dir = tree.attribute(n, "dir")?.to_ascii_lowercase();
            matches!(dir.as_str(), "ltr" | "rtl" | "auto").then(|| (tree.nodes[n].token, dir))
        })
        .collect();
    let mut open: Vec<String> = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::Text => escape(
                &html_escape::decode_html_entities(token.text(source)),
                &mut out,
            ),
            TokenKind::Start { self_closing } => {
                let name = token.local_name(source);
                if !ALLOWED.contains(&name.as_str()) || open.len() >= MAX_DEPTH {
                    continue;
                }
                out.push('<');
                out.push_str(&name);
                if let Some(dir) = directions.get(&index) {
                    out.push_str(&format!(" dir=\"{dir}\""));
                }
                if name == "br" || name == "hr" {
                    out.push_str("/>");
                } else if self_closing {
                    out.push_str(&format!("></{name}>"));
                } else {
                    out.push('>');
                    open.push(name);
                }
            }
            TokenKind::End => {
                let name = token.local_name(source);
                if let Some(depth) = open.iter().rposition(|n| *n == name) {
                    for name in open.drain(depth..).rev() {
                        out.push_str(&format!("</{name}>"));
                    }
                }
            }
            _ => {}
        }
    }
    for name in open.iter().rev() {
        out.push_str(&format!("</{name}>"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_are_made_harmless() {
        let dirty = "<p onclick=\"x()\" dir=\"RTL\">a &amp; <b>b<script>alert(1)</script></p>\
            <img src=x onerror=y><a href=\"javascript:z\">link</a><style>p{}</style><!-- c --></div>";
        assert_eq!(safe_html(dirty), "<p dir=\"rtl\">a &amp; <b>b</b></p>link");
        assert_eq!(
            safe_html("one < two\n\nthree"),
            "<p>one &lt; two</p><p>three</p>"
        );
        assert_eq!(safe_html("<ul><li>x<br>"), "<ul><li>x<br/></li></ul>");
        for bad in [
            "<<script>script>x",
            "<p <script>>y</p>",
            "<svg><script href=a />",
        ] {
            let clean = safe_html(bad);
            assert!(
                !clean.contains("<script") && !clean.contains("<svg"),
                "{clean}"
            );
        }
    }

    #[test]
    fn hints_to_fetch_go() {
        let page = "<head><link rel=\"preconnect\" href=\"http://x\"/><meta http-equiv=\"Refresh\" content=\"0\"/><link rel=\"stylesheet\" href=\"a.css\"/></head>";
        assert_eq!(
            without_outside_links(page),
            "<head><link rel=\"stylesheet\" href=\"a.css\"/></head>"
        );
    }
}
