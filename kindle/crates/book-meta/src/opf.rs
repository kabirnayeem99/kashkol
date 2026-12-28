//! The metadata and cover candidates of an OPF, read as crengine's `ImportEpubDocument` does.

use crate::path;
use crate::tree::{Node, Tree};
use crate::xml::{self, Mode};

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
    pub cover_images: Vec<String>,
    /// The first page of the book, which may show the cover when the above do not.
    pub cover_page: Option<String>,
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
    package.authors = all("creator");
    package.keywords = all("subject");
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

    if epub3 {
        package.cover_images.extend(
            items()
                .find(|item| item.attribute("properties") == "cover-image")
                .map(href),
        );
    }
    if !cover_id.is_empty() {
        package.cover_images.extend(by_id(cover_id));
    }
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
