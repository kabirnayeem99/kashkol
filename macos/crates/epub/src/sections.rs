//! The text of a book, one part per spine document, for searching in it

use std::collections::HashMap;
use std::path::Path;

use crate::book::EpubPackage;
use crate::error::Result;
use crate::href;
use crate::markup::{decode_entities, TokenKind};
use crate::text::body_text;
use crate::tree::Tree;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// From the table of contents, empty before its first entry
    pub chapter: String,
    pub text: String,
}

pub fn book_sections(path: &Path) -> Result<Vec<Section>> {
    let mut book = EpubPackage::open(path)?;
    let titles = titles(&mut book);
    let (main, extra): (Vec<_>, Vec<_>) = book.opf.spine.iter().partition(|s| s.linear);
    let names: Vec<String> = main
        .into_iter()
        .chain(extra)
        .filter_map(|s| book.opf.item(&s.idref)?.name.clone())
        .filter_map(|name| book.find_similar(&name).map(str::to_owned))
        .collect();

    let mut sections = Vec::new();
    let mut chapter = String::new();
    let mut failure = None;
    for name in names {
        if let Some(title) = titles.get(&name) {
            chapter.clone_from(title);
        }
        // One damaged chapter does not hide the others
        match book.text(&name) {
            Ok(source) => sections.push(Section {
                chapter: chapter.clone(),
                text: body_text(&source.text),
            }),
            Err(e) => failure = Some(e),
        }
    }
    match failure {
        Some(e) if sections.is_empty() => Err(e),
        _ => Ok(sections),
    }
}

/// The first entry of the table of contents for each file, from the EPUB 3 nav
/// or else the NCX
fn titles(book: &mut EpubPackage) -> HashMap<String, String> {
    let mut entries = Vec::new();
    if let Some((path, source)) = book
        .nav_name()
        .and_then(|name| Some((name.clone(), book.text(&name).ok()?)))
    {
        let tree = Tree::html(&source.text);
        let navs: Vec<usize> = tree.named("nav").collect();
        let is_toc = |nav: &&usize| {
            let kind = tree.attribute(**nav, "epub:type").unwrap_or_default();
            kind.split_whitespace().any(|k| k == "toc")
        };
        let toc = navs.iter().find(is_toc).or(navs.first()).copied();
        for link in tree.named("a") {
            if toc.is_some_and(|nav| tree.range(nav).contains(&tree.range(link).start)) {
                let target = tree.attribute(link, "href");
                let target = target.and_then(|t| href::resolve(&path, &t));
                entries.extend(target.map(|t| (t, text_of(&tree, link))));
            }
        }
    }
    if entries.is_empty() {
        if let Some((path, source)) = book
            .ncx_name()
            .and_then(|name| Some((name.clone(), book.text(&name).ok()?)))
        {
            let tree = Tree::xml(&source.text);
            for point in tree.named("navpoint") {
                let target = tree.children(point, "content").next();
                let target = target.and_then(|c| tree.attribute(c, "src"));
                let target = target.and_then(|t| href::resolve(&path, &t));
                let label = tree.children(point, "navlabel").next();
                entries.extend(target.zip(label.map(|l| text_of(&tree, l))));
            }
        }
    }
    let mut titles = HashMap::new();
    for (name, title) in entries {
        if let Some(name) = book.find_similar(&name) {
            if !title.is_empty() {
                titles.entry(name.to_owned()).or_insert(title);
            }
        }
    }
    titles
}

fn text_of(tree: &Tree<'_>, node: usize) -> String {
    let mut text = String::new();
    for token in tree.inner(node) {
        if token.kind == TokenKind::Text {
            text.push_str(&decode_entities(token.text(tree.source)));
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn epub(files: &[(&str, &str)]) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut zip = zip::ZipWriter::new(file.reopen().unwrap());
        for (name, contents) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(contents.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        file
    }

    const CONTAINER: &str = r#"<container><rootfiles><rootfile full-path="o/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

    fn chapters(toc: (&str, &str)) -> Vec<(String, String)> {
        let items: String = (0..4)
            .map(|i| {
                format!(r#"<item id="c{i}" href="c{i}.html" media-type="application/xhtml+xml"/>"#)
            })
            .collect();
        let refs: String = (0..4)
            .map(|i| format!(r#"<itemref idref="c{i}"/>"#))
            .collect();
        let properties = if toc.0 == "nav.xhtml" {
            "properties=\"nav\""
        } else {
            ""
        };
        let opf = format!(
            r#"<package><manifest>{items}<item id="t" href="{}" {properties} media-type="x"/></manifest><spine toc="t">{refs}</spine></package>"#,
            toc.0
        );
        let pages: Vec<(String, String)> = (0..4)
            .map(|i| {
                (
                    format!("o/c{i}.html"),
                    format!("<body><p>Text {i}</p></body>"),
                )
            })
            .collect();
        let toc_name = format!("o/{}", toc.0);
        let mut files = vec![
            ("META-INF/container.xml", CONTAINER),
            ("o/book.opf", opf.as_str()),
            (toc_name.as_str(), toc.1),
        ];
        files.extend(pages.iter().map(|(n, c)| (n.as_str(), c.as_str())));
        let file = epub(&files);
        let sections = book_sections(file.path()).unwrap();
        sections
            .into_iter()
            .map(|s| (s.chapter, s.text.trim().to_owned()))
            .collect()
    }

    #[test]
    fn chapters_from_nav_and_ncx() {
        let expected = [
            ("", "Text 0"),
            ("One & more", "Text 1"),
            ("One & more", "Text 2"),
            ("باب دوم", "Text 3"),
        ]
        .map(|(a, b)| (a.to_owned(), b.to_owned()));
        let nav = r#"<nav epub:type="landmarks"><a href="c0.html">Start</a></nav><nav epub:type="toc"><ol><li><a href="c1.html"><span>One &amp;</span> more</a></li><li><a href="c1.html#x">Later</a></li><li><a href="c3.html">باب دوم</a></li></ol></nav>"#;
        assert_eq!(chapters(("nav.xhtml", nav)), expected);
        let ncx = r#"<ncx><navMap><navPoint><navLabel><text>One &amp; more</text></navLabel><content src="c1.html"/><navPoint><navLabel><text>Later</text></navLabel><content src="c1.html#x"/></navPoint></navPoint><navPoint><navLabel><text>باب دوم</text></navLabel><content src="c3.html"/></navPoint></navMap></ncx>"#;
        assert_eq!(chapters(("toc.ncx", ncx)), expected);
    }
}
