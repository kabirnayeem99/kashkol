//! The table of contents of a book

use crate::book::EpubPackage;
use crate::href;
use crate::markup::TokenKind;
use crate::tree::Tree;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentsEntry {
    pub title: String,
    pub name: String,
    pub fragment: Option<String>,
    pub depth: usize,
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
pub(crate) fn contents(book: &mut EpubPackage) -> Vec<ContentsEntry> {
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
