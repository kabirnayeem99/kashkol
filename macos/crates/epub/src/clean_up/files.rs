//! Follows `modify.py` and `container.py` of calibre's "Modify ePub" plugin by
//! Grant Drake, GPL v3.

use std::collections::HashSet;

use crate::book::{EpubPackage, Leftover, IMAGE_EXTENSIONS};
use crate::css::{self, AtRule};
use crate::error::Result;
use crate::href::{self, basename, extension};
use crate::markup::{attributes, tokenize, Edits, TokenKind};
use crate::report::Change;
use crate::tree::Tree;

pub(super) fn remove_leftovers(
    book: &mut EpubPackage,
    kind: Leftover,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let mut names = book.names();
    names.retain(|name| Leftover::of(name) == Some(kind));
    book.remove(names, changes)
}

pub(super) fn zero_xpgt_margins(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    for name in book.page_template_names() {
        book.edit(&name, changes, |source| {
            let mut edits = Edits::default();
            for token in tokenize(source) {
                if !matches!(token.kind, TokenKind::Start { .. }) {
                    continue;
                }
                for attribute in attributes(source, &token) {
                    if matches!(
                        attribute.name.as_str(),
                        "margin-left" | "margin-right" | "margin-top" | "margin-bottom"
                    ) {
                        edits.delete(attribute.range);
                    }
                }
            }
            let count = edits.len();
            Some((edits.apply(source)?, format!("removed {count} margins")))
        })?;
    }
    Ok(())
}

pub(super) fn remove_xpgt(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    book.remove(book.page_template_names(), changes)?;
    for name in book.html_names() {
        book.edit(&name, changes, |source| {
            let tree = Tree::html(source);
            let mut edits = Edits::default();
            for link in tree.named("link") {
                let target = tree.attribute(link, "href").unwrap_or_default();
                if extension(target.split(['#', '?']).next().unwrap_or_default()) == "xpgt" {
                    edits.delete_line(source, tree.range(link));
                }
            }
            Some((edits.apply(source)?, "removed page template link".into()))
        })?;
    }
    remove_css_rules(book, AtRule::XpgtImport, "page template @import", changes)
}

pub(super) fn remove_fonts(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    book.remove(book.font_names(), changes)?;
    remove_css_rules(book, AtRule::FontFace, "@font-face", changes)
}

fn remove_css_rules(
    book: &mut EpubPackage,
    rule: AtRule,
    label: &str,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let describe = |count: usize| format!("removed {count} {label} rules");
    for name in book.css_names() {
        book.edit(&name, changes, |source| {
            let (text, count) = css::remove_rules(source, rule)?;
            Some((text, describe(count)))
        })?;
    }
    for name in book.styled_names() {
        book.edit(&name, changes, |source| {
            let tree = Tree::html(source);
            let mut edits = Edits::default();
            let mut total = 0;
            for style in tree.named("style") {
                for token in tree.inner(style) {
                    if let Some((text, count)) = css::remove_rules(token.text(source), rule) {
                        edits.replace(token.range.clone(), text);
                        total += count;
                    }
                }
            }
            Some((edits.apply(source)?, describe(total)))
        })?;
    }
    Ok(())
}

pub(super) fn remove_page_maps(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    remove_google_page_maps(book, changes)?;
    book.remove(book.page_map_names(), changes)?;
    remove_page_map_link(book, changes)
}

pub(super) fn remove_google_page_maps(
    book: &mut EpubPackage,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let mut maps = Vec::new();
    for name in book.page_map_names() {
        let text = &book.text(&name)?.text;
        if text
            .match_indices('#')
            .any(|(i, _)| is_google_id(&text[i + 1..]))
        {
            maps.push(name);
        }
    }
    if maps.is_empty() {
        return Ok(());
    }
    for name in book.html_names() {
        book.edit(&name, changes, |source| {
            let tree = Tree::html(source);
            let mut edits = Edits::default();
            for anchor in tree.named("a") {
                let is_empty = tree.inner(anchor).is_empty();
                let id = tree.attribute(anchor, "id").unwrap_or_default();
                if !is_empty || !is_google_id(&id) || tree.attributes(anchor).len() != 1 {
                    continue;
                }
                let target = match tree.nodes[anchor].parent {
                    Some(parent) if is_wrapper(&tree, parent, anchor) => parent,
                    _ => anchor,
                };
                edits.delete(tree.range(target));
            }
            let count = edits.len();
            let text = edits.apply(source)?;
            Some((text, format!("removed {count} Google Play anchors")))
        })?;
    }
    book.remove(maps, changes)?;
    remove_page_map_link(book, changes)
}

fn remove_page_map_link(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    book.edit_package(changes, "removed page map from the spine", |opf| {
        opf.without_page_map()
    })
}

fn is_google_id(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("GBS.") else {
        return false;
    };
    let mut numbers = rest.splitn(2, '.');
    let is_number =
        |part: Option<&str>| part.is_some_and(|p| p.starts_with(|c: char| c.is_ascii_digit()));
    let first = numbers.next();
    first.is_some_and(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        && is_number(numbers.next())
}

fn is_wrapper(tree: &Tree<'_>, node: usize, anchor: usize) -> bool {
    let attributes = tree.attributes(node);
    let only_hidden = attributes.is_empty()
        || (attributes.len() == 1
            && attributes[0].name == "style"
            && attributes[0].value.replace(' ', "") == "display:none;");
    let inside = tree.range(anchor);
    tree.nodes[node].name == "div"
        && only_hidden
        && tree
            .inner(node)
            .iter()
            .all(|t| inside.contains(&t.range.start) || t.text(tree.source).trim().is_empty())
}

pub(super) fn remove_legacy_jackets(
    book: &mut EpubPackage,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let mut jackets = Vec::new();
    for name in book.names() {
        if name.contains("jacket") && name.ends_with(".xhtml") {
            let page = book.text(&name)?;
            if is_legacy_jacket(&Tree::html(&page.text)) {
                jackets.push(name);
            }
        }
    }
    book.remove(jackets, changes)
}

fn is_legacy_jacket(tree: &Tree<'_>) -> bool {
    let is_current = tree.named("meta").any(|node| {
        tree.attribute(node, "name").as_deref() == Some("calibre-content")
            && tree.attribute(node, "content").as_deref() == Some("jacket")
    });
    let has_old_heading = tree.named("h1").chain(tree.named("h2")).any(|node| {
        tree.attribute(node, "class")
            .is_some_and(|c| c.starts_with("calibrerescale"))
    });
    has_old_heading && !is_current
}

pub(super) fn remove_broken_covers(
    book: &mut EpubPackage,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let pages = broken_image_pages(book)?;
    book.remove(pages, changes)
}

pub(crate) fn broken_image_pages(book: &mut EpubPackage) -> Result<Vec<String>> {
    if book.image_names().is_empty() {
        return Ok(Vec::new());
    }
    let nav = book.nav_name();
    let mut pages = Vec::new();
    for name in book.html_names() {
        let page = book.text(&name)?;
        if Some(&name) != nav.as_ref() && has_only_broken_images(book, &name, &page.text) {
            pages.push(name);
        }
    }
    Ok(pages)
}

fn has_only_broken_images(book: &EpubPackage, name: &str, source: &str) -> bool {
    const CONTENT: &[&str] = &[
        "video", "audio", "object", "iframe", "embed", "math", "canvas", "path", "rect", "circle",
        "line", "polygon", "polyline", "ellipse", "use",
    ];
    let tree = Tree::html(source);
    let mut images = 0;
    for node in 0..tree.nodes.len() {
        let link = match tree.nodes[node].name.as_str() {
            "img" => tree.attribute(node, "src"),
            "image" => tree
                .attribute(node, "xlink:href")
                .or_else(|| tree.attribute(node, "href")),
            other if CONTENT.contains(&other) => return false,
            _ => continue,
        };
        let Some(link) = link else { continue };
        let broken = href::resolve(name, &link).is_some_and(|t| book.find_similar(&t).is_none());
        if !broken {
            return false;
        }
        images += 1;
    }
    images > 0 && crate::text::body_strings(source).is_empty()
}

pub(super) fn remove_unused_images(
    book: &mut EpubPackage,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let mut candidates = book.image_names();
    candidates.retain(|name| !book.is_in_other_rendition(name));
    if candidates.is_empty() {
        return Ok(());
    }
    let used = ImageUses::collect(book)?;
    candidates.retain(|name| !used.contains(name));
    book.remove(candidates, changes)
}

#[derive(Default)]
struct ImageUses {
    names: HashSet<String>,
    code: String,
}

impl ImageUses {
    fn collect(book: &mut EpubPackage) -> Result<Self> {
        let mut uses = Self::default();
        let opf = &book.opf;
        let spine = opf.spine.iter().filter_map(|s| opf.item(&s.idref));
        let fallbacks = opf
            .items
            .iter()
            .filter_map(|i| opf.item(i.fallback.as_deref()?));
        let covers = opf.declared_covers().into_iter();
        let marked = covers.chain(spine).chain(fallbacks);
        let names: Vec<String> = marked
            .filter_map(|item| item.name.clone())
            .chain(opf.guide.iter().filter_map(|g| g.name.clone()))
            .collect();
        for name in names {
            uses.names.insert(name.to_lowercase());
        }
        for name in book.names() {
            match extension(&name).as_str() {
                "css" | "js" | "mjs" => {
                    let text = book.text(&name)?;
                    uses.add_code(&text.text);
                }
                "opf" => {}
                "html" | "htm" | "xhtml" | "xht" | "svg" | "ncx" | "xml" | "smil" => {
                    uses.add_markup(&name, &book.text(&name)?.text);
                }
                _ => {}
            }
        }
        for name in book.html_names() {
            uses.add_markup(&name, &book.text(&name)?.text);
        }
        Ok(uses)
    }

    fn add_code(&mut self, code: &str) {
        self.code.push_str(&code.to_lowercase());
        self.code.push_str(&href::decode(code).to_lowercase());
    }

    fn add_markup(&mut self, page: &str, source: &str) {
        for token in tokenize(source) {
            match token.kind {
                TokenKind::RawText => self.add_code(token.text(source)),
                TokenKind::Instruction if token.text(source).contains("stylesheet") => {
                    self.add_code(token.text(source));
                }
                TokenKind::Start { .. } => {
                    for attribute in attributes(source, &token) {
                        self.add_attribute(page, &attribute.name, &attribute.value);
                    }
                }
                _ => {}
            }
        }
    }

    fn add_attribute(&mut self, page: &str, name: &str, value: &str) {
        let looks_like_image = |link: &str| {
            let path = link.split(['#', '?']).next().unwrap_or_default();
            IMAGE_EXTENSIONS.contains(&extension(path).as_str())
        };
        if value.contains("url(") || name == "style" || name.starts_with("on") {
            self.add_code(value);
        } else if name == "srcset" {
            for link in value.split(',').filter_map(|s| s.split_whitespace().next()) {
                self.add_link(page, link);
            }
        } else if looks_like_image(value) {
            self.add_link(page, value);
        }
    }

    fn add_link(&mut self, page: &str, link: &str) {
        if let Some(name) = href::resolve(page, link) {
            self.names.insert(name.to_lowercase());
        }
    }

    fn contains(&self, image: &str) -> bool {
        let image = image.to_lowercase();
        self.names.contains(&image) || self.code.contains(basename(&image))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_ids() {
        assert!(is_google_id("GBS.0012.03"));
        assert!(is_google_id("GBS.1.2\"/>"));
        assert!(!is_google_id("GBS.1"));
        assert!(!is_google_id("GBS.x.1"));
        assert!(!is_google_id("other"));
    }
}
