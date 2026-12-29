//! The metadata and cover candidates of an OPF, read as crengine's `ImportEpubDocument` does.

use crate::path;
use crate::tree::{Node, Tree};
use crate::xml::{self, Mode};
use epub_rules::cover::{ManifestItem, cover_items};
use epub_rules::creators::{is_author_role, is_real_name, keep_authors};

#[derive(Default)]
pub(crate) struct Package {
    pub title: String,
    pub authors: String,
    pub language: String,
    pub keywords: String,
    pub description: String,
    pub identifiers: String,
    pub series_name: String,
    pub series_number: String,
    /// Manifest paths, still relative to the OPF, to try in this order.
    pub declared_covers: Vec<String>,
    /// The first page of the book, which may show the cover when the above do not.
    pub cover_page: Option<String>,
    /// Manifest paths to try when the first page shows none.
    pub named_covers: Vec<String>,
}

pub(crate) fn read(tree: &Tree) -> Package {
    let mut package = Package::default();
    let epub3 = tree
        .find(&["package"])
        .is_some_and(|node| node.attribute("version") >= "3");
    let metadata: Vec<Node> = tree
        .find(&["package", "metadata"])
        .map(|node| node.elements().collect())
        .unwrap_or_default();
    let named = |name: &'static str| metadata.iter().copied().filter(move |n| n.name() == name);
    let first = |name| named(name).next().map(Node::text).unwrap_or_default();
    // Joined with newlines, keeping empty values, as KOReader receives them.
    let all = |name| {
        let values: Vec<String> = named(name)
            .map(|node| xml::trim(&node.text()).to_owned())
            .collect();
        values.join("\n")
    };

    package.title = first("title");
    package.language = first("language");
    package.description = first("description");
    package.keywords = all("subject");
    package.authors = authors(&metadata);
    package.identifiers = named("identifier")
        .map(|node| {
            let value = node.text();
            match node.attribute("scheme") {
                "" => xml::trim(&value).to_owned(),
                scheme => format!("{scheme}:{}", xml::trim(&value)),
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    let mut cover_id = "";
    let mut has_series = false;
    let mut has_index = false;
    for meta in named("meta") {
        if has_index && !cover_id.is_empty() {
            break;
        }
        let name = meta.attribute("name");
        if cover_id.is_empty() && name == "cover" {
            cover_id = meta.attribute("content");
        } else if !has_series && name == "calibre:series" {
            package.series_name = unescape_again(meta.attribute("content"));
            has_series = true;
        } else if has_series && name == "calibre:series_index" {
            package.series_number = unescape_again(meta.attribute("content"));
            has_index = true;
        }
    }
    if epub3 && !has_series {
        read_collection(named("meta"), &mut package);
    }

    let manifest: Vec<Node> = tree
        .find(&["package", "manifest"])
        .map(|node| node.elements().collect())
        .unwrap_or_default();
    let items = || {
        manifest.iter().copied().filter(|item| {
            item.name() == "item"
                && !item.attribute("href").is_empty()
                && !item.attribute("id").is_empty()
        })
    };
    let href = |item: Node| path::percent_decode(item.attribute("href"));
    let by_id = |id: &str| items().find(|item| item.attribute("id") == id).map(href);

    let listed: Vec<Node> = manifest
        .iter()
        .copied()
        .filter(|item| item.name() == "item" && !item.attribute("href").is_empty())
        .collect();
    let candidates: Vec<ManifestItem> = listed
        .iter()
        .map(|item| ManifestItem {
            id: item.attribute("id"),
            href: item.attribute("href"),
            media_type: item.attribute("media-type"),
            properties: item.attribute("properties"),
        })
        .collect();
    let covers = cover_items(&candidates, cover_id, cover_id, epub3);
    package.declared_covers = covers.declared.iter().map(|&at| href(listed[at])).collect();
    package.named_covers = covers.named.iter().map(|&at| href(listed[at])).collect();
    // crengine counts text pieces too, so any spine written on several lines qualifies.
    package.cover_page = tree
        .find(&["package", "spine"])
        .filter(|spine| spine.child_count() > 1)
        .and_then(|spine| spine.elements().find(|n| n.name() == "itemref"))
        .map(|itemref| itemref.attribute("idref"))
        .filter(|id| !id.is_empty())
        .and_then(by_id);
    package
}

/// The authors among the creators, one per line.
fn authors(metadata: &[Node]) -> String {
    // EPUB 3 gives a role in a `meta` that refines the creator.
    let refined_role = |id: &str| {
        metadata
            .iter()
            .filter(|m| m.name() == "meta" && m.attribute("property") == "role")
            .find(|m| {
                let refines = m.attribute("refines");
                refines.strip_prefix('#').unwrap_or(refines) == id
            })
            .map(|m| m.text())
    };
    let is_author = |creator: Node| match creator.attribute("role") {
        "" => {
            let id = creator.attribute("id");
            let role = (!id.is_empty()).then(|| refined_role(id)).flatten();
            is_author_role(role.as_deref().map(xml::trim))
        }
        role => is_author_role(Some(role)),
    };
    let mut creators: Vec<(String, bool)> = metadata
        .iter()
        .filter(|node| node.name() == "creator")
        .map(|&node| (xml::trim(&node.text()).to_owned(), is_author(node)))
        .filter(|(name, _)| !name.is_empty())
        .collect();
    keep_authors(&mut creators, |creator| creator.1);
    let names: Vec<String> = creators
        .into_iter()
        .map(|creator| creator.0)
        .filter(|name| is_real_name(name))
        .collect();
    names.join("\n")
}

/// The EPUB 3 way of naming a series.
fn read_collection<'a>(metas: impl Iterator<Item = Node<'a>>, package: &mut Package) {
    let mut series_id = None;
    // A "set" is a list the book is on, such as of the best novels, not a
    // series it is a part of.
    let metas: Vec<_> = metas.collect();
    let sets: Vec<_> = metas
        .iter()
        .filter(|m| m.attribute("property") == "collection-type" && xml::trim(&m.text()) == "set")
        .map(|m| {
            let refines = m.attribute("refines");
            refines.strip_prefix('#').unwrap_or(refines).to_owned()
        })
        .collect();
    for meta in metas {
        let property = meta.attribute("property");
        match series_id {
            None if property == "belongs-to-collection"
                && !sets.iter().any(|set| *set == meta.attribute("id")) =>
            {
                package.series_name = unescape_again(xml::trim(&meta.text()));
                series_id = Some(meta.attribute("id"));
            }
            Some(id) if property == "group-position" => {
                let refines = meta.attribute("refines");
                if refines.strip_prefix('#').unwrap_or(refines) == id {
                    package.series_number = unescape_again(xml::trim(&meta.text()));
                    break;
                }
            }
            _ => {}
        }
    }
}

/// crengine decodes series values a second time, which also tidies their spaces.
fn unescape_again(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    xml::unescape_into(&mut out, text, Mode::Text);
    out
}
