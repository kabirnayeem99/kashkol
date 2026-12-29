//! Parts follow calibre's "Modify ePub" plugin by Grant Drake, GPL v3.

use std::collections::HashSet;

use crate::cover::meta_link;
use crate::error::{invalid, Result};
use crate::href;
use crate::markup::{Edits, TokenKind};
use crate::tree::Tree;
use epub_rules::cover::{cover_items, ManifestItem};

#[derive(Debug, Clone)]
pub(crate) struct Item {
    pub id: String,
    pub name: Option<String>,
    pub media_type: String,
    pub properties: Vec<String>,
    pub fallback: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct SpineItem {
    pub idref: String,
    pub linear: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct GuideReference {
    pub kind: String,
    pub name: Option<String>,
}

#[derive(Debug)]
pub(crate) struct Opf {
    pub path: String,
    pub text: String,
    pub epub3: bool,
    pub items: Vec<Item>,
    pub spine: Vec<SpineItem>,
    pub spine_toc: Option<String>,
    pub guide: Vec<GuideReference>,
    pub cover_meta: Option<String>,
}

impl Opf {
    pub fn parse(path: &str, text: String) -> Result<Self> {
        let tree = Tree::xml(&text);
        let package = tree
            .named("package")
            .next()
            .ok_or_else(|| invalid("the package file has no <package> element"))?;
        let manifest = tree
            .children(package, "manifest")
            .next()
            .ok_or_else(|| invalid("the package file has no manifest"))?;
        let spine = tree
            .children(package, "spine")
            .next()
            .ok_or_else(|| invalid("the package file has no spine"))?;

        let items = tree
            .children(manifest, "item")
            .filter_map(|node| {
                let link = tree.attribute(node, "href")?;
                Some(Item {
                    id: tree.attribute(node, "id").unwrap_or_default(),
                    name: href::resolve_manifest(path, &link),
                    media_type: tree
                        .attribute(node, "media-type")
                        .unwrap_or_default()
                        .to_ascii_lowercase(),
                    properties: words(tree.attribute(node, "properties")),
                    fallback: tree.attribute(node, "fallback"),
                })
            })
            .collect();
        let spine_items = tree
            .children(spine, "itemref")
            .filter_map(|node| {
                Some(SpineItem {
                    idref: tree.attribute(node, "idref")?,
                    linear: tree.attribute(node, "linear").as_deref() != Some("no"),
                })
            })
            .collect();
        let guide = tree
            .named("reference")
            .filter(|node| tree.has_ancestor(*node, "guide"))
            .filter_map(|node| {
                Some(GuideReference {
                    kind: tree
                        .attribute(node, "type")
                        .unwrap_or_default()
                        .to_ascii_lowercase(),
                    name: href::resolve(path, &tree.attribute(node, "href")?),
                })
            })
            .collect();
        let cover_meta = tree
            .named("meta")
            .find(|node| tree.attribute(*node, "name").as_deref() == Some("cover"))
            .and_then(|node| tree.attribute(node, "content"));

        Ok(Self {
            path: path.to_owned(),
            epub3: tree
                .attribute(package, "version")
                .is_some_and(|v| v.trim_start().starts_with('3')),
            items,
            spine: spine_items,
            spine_toc: tree.attribute(spine, "toc"),
            guide,
            cover_meta,
            text,
        })
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn item_named(&self, name: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.name.as_deref() == Some(name))
    }

    /// Asks with the manifest as the shared cover rule takes it
    pub fn with_manifest<T>(&self, ask: impl FnOnce(&[ManifestItem]) -> T) -> T {
        let properties: Vec<String> = self.items.iter().map(|i| i.properties.join(" ")).collect();
        let items: Vec<ManifestItem> = self
            .items
            .iter()
            .zip(&properties)
            .map(|(item, properties)| ManifestItem {
                id: &item.id,
                href: item.name.as_deref().unwrap_or_default(),
                media_type: &item.media_type,
                properties,
            })
            .collect();
        ask(&items)
    }

    /// The pictures the package declares as its cover, the one to take first at
    /// the front
    pub fn declared_covers(&self) -> Vec<&Item> {
        let meta = self.cover_meta.as_deref().unwrap_or_default();
        let link = meta_link(&self.path, meta);
        let found = self.with_manifest(|items| cover_items(items, meta, &link, self.epub3));
        found.declared.iter().map(|&at| &self.items[at]).collect()
    }

    /// Whether the `cover` meta names no item of the manifest at all
    pub fn cover_meta_is_lost(&self) -> bool {
        self.cover_meta.as_deref().is_some_and(|meta| {
            let named = href::resolve(&self.path, meta);
            self.item(meta).is_none() && named.and_then(|name| self.item_named(&name)).is_none()
        })
    }

    pub fn without_items(&self, remove: &dyn Fn(&Item) -> bool) -> Option<String> {
        let tree = Tree::xml(&self.text);
        let mut edits = Edits::default();
        let ids: HashSet<&str> = self
            .items
            .iter()
            .filter(|i| remove(i))
            .map(|i| i.id.as_str())
            .collect();
        let names: HashSet<&str> = self
            .items
            .iter()
            .filter(|i| remove(i))
            .filter_map(|i| i.name.as_deref())
            .collect();
        let points_to_removed = |node: usize| {
            tree.attribute(node, "href")
                .and_then(|link| href::resolve_manifest(&self.path, &link))
                .is_some_and(|name| names.contains(name.as_str()))
        };

        for id in 0..tree.nodes.len() {
            let attribute = |name| tree.attribute(id, name).unwrap_or_default();
            let remove_node = match tree.nodes[id].name.as_str() {
                "item" => points_to_removed(id),
                "itemref" => ids.contains(attribute("idref").as_str()),
                "reference" => points_to_removed(id),
                "guide" => {
                    let mut references = tree.children(id, "reference").peekable();
                    references.peek().is_some() && references.all(points_to_removed)
                }
                "meta" => {
                    let refined = attribute("refines");
                    (attribute("name") == "cover" && ids.contains(attribute("content").as_str()))
                        || refined.strip_prefix('#').is_some_and(|r| ids.contains(r))
                }
                _ => false,
            };
            if remove_node {
                edits.delete_line(&self.text, tree.range(id));
                continue;
            }
            let references: &[&str] = match tree.nodes[id].name.as_str() {
                "item" => &["fallback", "media-overlay"],
                "spine" => &["toc"],
                _ => continue,
            };
            for attribute in tree.attributes(id) {
                if references.contains(&attribute.name.as_str())
                    && ids.contains(attribute.value.as_str())
                {
                    edits.delete(attribute.range);
                }
            }
        }
        edits.apply(&self.text)
    }

    pub fn with_items(&self, items: &[NewItem]) -> Option<String> {
        let tree = Tree::xml(&self.text);
        let manifest = tree.named("manifest").next()?;
        let mut used: HashSet<String> = (0..tree.nodes.len())
            .filter_map(|id| tree.attribute(id, "id"))
            .collect();
        let start = tree.start(manifest);
        let name = &self.text[start.name.clone()];
        let prefix = &name[..name.len() - "manifest".len()];

        let mut added = String::new();
        let mut number = 1;
        for item in items {
            while !used.insert(format!("id{number}")) {
                number += 1;
            }
            let properties = if item.properties.is_empty() {
                String::new()
            } else {
                format!(" properties=\"{}\"", item.properties.join(" "))
            };
            added.push_str(&format!(
                "  <{prefix}item href=\"{}\" id=\"id{number}\" media-type=\"{}\"{properties}/>\n",
                href::relative(&self.path, &item.name),
                item.media_type,
            ));
        }
        let mut edits = Edits::default();
        match tree.nodes[manifest].end {
            Some(end) => {
                let at = tree.tokens[end].range.start;
                let line = self.text[..at].trim_end_matches([' ', '\t']).len();
                if self.text[..line].ends_with('\n') {
                    edits.replace(line..line, added);
                } else {
                    edits.replace(at..at, format!("\n{added}"));
                }
            }
            None => {
                let tag = start.text(&self.text).trim_end_matches("/>");
                edits.replace(
                    start.range.clone(),
                    format!("{tag}>\n{added}</{prefix}manifest>"),
                );
            }
        }
        edits.apply(&self.text)
    }

    pub fn without_property(&self, name: &str, property: &str) -> Option<String> {
        let tree = Tree::xml(&self.text);
        let mut edits = Edits::default();
        for node in tree.named("item") {
            let attributes = tree.attributes(node);
            let matches = attributes.iter().any(|a| {
                a.name == "href"
                    && href::resolve_manifest(&self.path, &a.value).as_deref() == Some(name)
            });
            if !matches {
                continue;
            }
            for attribute in attributes.into_iter().filter(|a| a.name == "properties") {
                let kept: Vec<&str> = attribute
                    .value
                    .split_whitespace()
                    .filter(|word| *word != property)
                    .collect();
                if kept.is_empty() {
                    edits.delete(attribute.range);
                } else if kept.len() != attribute.value.split_whitespace().count() {
                    edits.replace(attribute.value_range, kept.join(" "));
                }
            }
        }
        edits.apply(&self.text)
    }

    pub fn without_page_map(&self) -> Option<String> {
        let tree = Tree::xml(&self.text);
        let mut edits = Edits::default();
        for spine in tree.named("spine") {
            for attribute in tree.attributes(spine) {
                if attribute.name == "page-map" {
                    edits.delete(attribute.range);
                }
            }
        }
        edits.apply(&self.text)
    }

    /// The package text without metadata outside the Dublin Core namespace, and how
    /// many entries were removed.
    ///
    /// Ported from `_remove_non_dc_elements` in Modify ePub by Grant Drake, except
    /// that entries which change how the book is shown are kept: the cover, fixed
    /// layout (`rendition:`) and media overlays (`media:`).
    pub fn without_non_dc_metadata(&self) -> Option<(String, usize)> {
        let tree = Tree::xml(&self.text);
        let mut edits = Edits::default();
        let metadata = tree.named("metadata").next()?;
        for child in &tree.nodes[metadata].children {
            if !self.keeps_metadata(&tree, *child) {
                edits.delete_line(&self.text, tree.range(*child));
            }
        }
        let count = edits.len();
        edits.apply(&self.text).map(|text| (text, count))
    }

    pub fn non_dc_metadata_count(&self) -> usize {
        self.without_non_dc_metadata().map_or(0, |(_, count)| count)
    }

    fn keeps_metadata(&self, tree: &Tree<'_>, node: usize) -> bool {
        let token = tree.start(node);
        if !matches!(token.kind, TokenKind::Start { .. }) {
            return false;
        }
        if tree.nodes[node].name == "dc-metadata" {
            return true;
        }
        let is_dc = match tree.namespace(node) {
            Some(namespace) => namespace.starts_with("http://purl.org/dc/"),
            None => self.text[token.name.clone()].starts_with("dc:"),
        };
        if is_dc {
            return true;
        }
        let property = tree.attribute(node, "property").unwrap_or_default();
        if property == "dcterms:modified"
            || property.starts_with("rendition:")
            || property.starts_with("media:")
        {
            return true;
        }
        tree.attribute(node, "name").as_deref() == Some("cover")
            && !self.declared_covers().is_empty()
    }
}

pub(crate) struct NewItem {
    pub name: String,
    pub media_type: String,
    pub properties: Vec<&'static str>,
}

fn words(value: Option<String>) -> Vec<String> {
    value
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covers(version: &str, manifest: &str) -> Vec<String> {
        let text = format!(
            r#"<package version="{version}"><metadata><meta name="cover" content="old"/></metadata>
            <manifest>{manifest}</manifest><spine/></package>"#
        );
        let opf = Opf::parse("o/c.opf", text).unwrap();
        let declared = opf.declared_covers();
        declared.iter().map(|item| item.id.clone()).collect()
    }

    #[test]
    fn the_tools_take_the_same_declared_cover_as_the_library() {
        let both = r#"<item id="new" href="new.jpg" media-type="image/jpeg" properties="cover-image"/>
            <item id="old" href="old.jpg" media-type="image/jpeg"/>"#;
        assert_eq!(covers("2.0", both), ["old", "new"]);
        assert_eq!(covers("3.0", both), ["new", "old"]);
    }

    #[test]
    fn a_page_is_not_taken_for_the_cover_picture() {
        let page = r#"<item id="old" href="c.xhtml" media-type="application/xhtml+xml"/>"#;
        assert!(covers("2.0", page).is_empty());
    }
}
