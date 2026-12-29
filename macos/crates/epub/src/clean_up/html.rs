//! Follows `modify.py` and `container.py` of calibre's "Modify ePub" plugin by
//! Grant Drake, GPL v3.

use encoding_rs::UTF_8;

use crate::book::EpubPackage;
use crate::decode::{charset_metas, declare_utf8};
use crate::drm;
use crate::error::Result;
use crate::markup::{Edits, TokenKind};
use crate::report::Change;
use crate::script;
use crate::tree::Tree;

pub(super) fn remove_drm_metas(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    for name in book.html_names() {
        book.edit(&name, changes, |source| {
            let tree = Tree::html(source);
            let mut edits = Edits::default();
            for meta in drm::drm_metas(&tree) {
                edits.delete_line(source, tree.range(meta));
            }
            Some((edits.apply(source)?, "removed Adobe DRM meta tag".into()))
        })?;
    }
    Ok(())
}

pub(super) fn encode_utf8(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    for name in book.html_names() {
        let encoding = book.text(&name)?.encoding;
        book.edit(&name, changes, |source| {
            let text = normalise_encoding(source);
            let converted = encoding != UTF_8;
            if !converted && text == source {
                return None;
            }
            let description = if converted {
                format!("converted from {} to UTF-8", encoding.name())
            } else {
                "normalised the encoding declaration".into()
            };
            Some((text, description))
        })?;
    }
    Ok(())
}

fn normalise_encoding(source: &str) -> String {
    let mut edits = Edits::default();
    for meta in charset_metas(source) {
        let end = source[meta.end..]
            .strip_prefix("</meta>")
            .map_or(meta.end, |_| meta.end + "</meta>".len());
        edits.delete_line(source, meta.start..end);
    }
    let text = edits.apply(source).unwrap_or_else(|| source.to_owned());
    let text = declare_utf8(&text);
    let body = text.trim_start();
    if body.starts_with("<?xml") {
        return body.to_owned();
    }
    format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n{body}")
}

pub(super) fn remove_javascript(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    for name in book.styled_names() {
        let mut still_scripted = false;
        let before = changes.len();
        book.edit(&name, changes, |source| {
            let tree = Tree::html(source);
            let mut edits = Edits::default();
            for node in script::scripts(&tree) {
                edits.delete_line(source, tree.range(node));
            }
            let count = edits.len();
            let text = edits.apply(source)?;
            still_scripted = script::is_scripted(&text);
            Some((text, format!("removed {count} scripts")))
        })?;
        if changes.len() > before && !still_scripted {
            book.edit_package(changes, "removed the scripted property", |opf| {
                opf.without_property(&name, "scripted")
            })?;
        }
    }
    book.remove(book.script_names(), changes)
}

pub(super) fn smarten_punctuation(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    for name in book.html_names() {
        book.edit(&name, changes, |source| {
            let (text, count) = super::smarten::smarten(source)?;
            Some((text, format!("smartened {count} punctuation marks")))
        })?;
    }
    Ok(())
}

/// Port of `_strip_kobo` in the plugin, without its side effect of rewriting empty
/// elements as self-closing ones.
pub(super) fn strip_kobo(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    for name in book.html_names() {
        book.edit(&name, changes, |source| {
            let tree = Tree::html(source);
            let mut edits = Edits::default();
            for node in 0..tree.nodes.len() {
                if is_kobo_head_element(&tree, node) {
                    edits.delete_line(source, tree.range(node));
                } else if tree.nodes[node].name == "span"
                    && tree
                        .attribute(node, "id")
                        .is_some_and(|id| id.starts_with("kobo."))
                {
                    unwrap(&tree, node, &mut edits);
                }
            }
            Some((edits.apply(source)?, "removed Kobo markup".into()))
        })?;
    }
    let mut files = book.names();
    files.retain(|name| {
        let lower = name.to_lowercase();
        lower.ends_with("js/kobo.js") || lower.ends_with("css/kobo.css") || lower == "rights.xml"
    });
    book.remove(files, changes)
}

fn is_kobo_head_element(tree: &Tree<'_>, node: usize) -> bool {
    let token = tree.start(node);
    if token.kind == TokenKind::Comment {
        return token
            .text(tree.source)
            .eq_ignore_ascii_case("<!-- kobo-style -->");
    }
    let ends_with = |attribute: &str, endings: [&str; 2]| {
        tree.attribute(node, attribute).is_some_and(|value| {
            let value = value.to_lowercase();
            endings.iter().any(|ending| value.ends_with(ending))
        })
    };
    match tree.nodes[node].name.as_str() {
        "script" => ends_with("src", ["js/kobo.js", "js/kobo-android.js"]),
        "link" => ends_with("href", ["css/kobo.css", "css/kobo-android.css"]),
        "style" => tree
            .attribute(node, "id")
            .is_some_and(|id| id.to_lowercase().starts_with("kobo")),
        _ => false,
    }
}

fn unwrap(tree: &Tree<'_>, node: usize, edits: &mut Edits) {
    let start = tree.start(node);
    match tree.nodes[node].end {
        Some(end) => {
            edits.delete(start.range.clone());
            edits.delete(tree.tokens[end].range.clone());
        }
        None if start.kind == (TokenKind::Start { self_closing: true }) => {
            edits.delete(start.range.clone());
        }
        // Never closed: the plugin would guess, but any guess can break the page.
        None => {}
    }
}

/// Port of `_strip_spans` in the plugin. Hidden empty elements are kept if they have an
/// id, because links may lead to them.
pub(super) fn strip_spans(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    for name in book.html_names() {
        book.edit(&name, changes, |source| {
            let mut text = strip_spans_once(source)?;
            while let Some(next) = strip_spans_once(&text) {
                text = next;
            }
            Some((text, "removed needless inline tags".into()))
        })?;
    }
    Ok(())
}

fn strip_spans_once(source: &str) -> Option<String> {
    const INLINE: &[&str] = &["b", "i", "u", "a", "em", "strong", "span", "big", "small"];
    let tree = Tree::html(source);
    let mut edits = Edits::default();
    for node in 0..tree.nodes.len() {
        let token = tree.start(node);
        if token.kind == TokenKind::Instruction {
            if token.text(source).starts_with("<?dp") {
                edits.delete_line(source, token.range.clone());
            }
            continue;
        }
        if token.kind == TokenKind::Comment {
            continue;
        }
        let name = tree.nodes[node].name.as_str();
        let attributes = tree.attributes(node);
        let is_empty = match tree.nodes[node].end {
            Some(_) => tree.inner(node).is_empty(),
            None => token.kind == (TokenKind::Start { self_closing: true }),
        };
        let is_hidden = attributes.iter().any(|a| {
            a.name == "style" && a.value.replace(' ', "").trim_end_matches(';') == "display:none"
        });
        let is_target = attributes
            .iter()
            .any(|a| a.name == "id" || a.name == "name");
        if (attributes.is_empty() && is_empty && INLINE.contains(&name))
            || (is_empty && is_hidden && !is_target)
        {
            edits.delete(tree.range(node));
        } else if name == "span" && attributes.is_empty() {
            unwrap(&tree, node, &mut edits);
        }
    }
    edits.apply(source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans() {
        let all = |source: &str| {
            let mut text = source.to_owned();
            while let Some(next) = strip_spans_once(&text) {
                text = next;
            }
            text
        };
        assert_eq!(
            all("<p><span>a <span class=\"x\">b</span></span><b><i></i></b>c<br/></p>"),
            "<p>a <span class=\"x\">b</span>c<br/></p>"
        );
        assert_eq!(
            all("<a id=\"x\"></a><td></td>"),
            "<a id=\"x\"></a><td></td>"
        );
        assert_eq!(all("<b> </b>"), "<b> </b>");
        assert_eq!(all("a<span>b"), "a<span>b");
        assert_eq!(
            all("<div style=\"display: none;\"></div><div id=\"t\" style=\"display:none\"/><?dp n=\"1\"?>"),
            "<div id=\"t\" style=\"display:none\"/>"
        );
    }

    #[test]
    fn encoding_declarations() {
        let clean = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<html><head/></html>";
        assert_eq!(normalise_encoding(clean), clean);
        assert_eq!(
            normalise_encoding("<html><head>\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=big5\"/>\n<title/></head></html>"),
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<html><head>\n<title/></head></html>"
        );
    }
}
