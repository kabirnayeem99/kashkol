//! Which picture of a book is its cover: the shared rule, asked with what this
//! app's parser read

use crate::href;
use crate::markup::{attributes, local_name, tokenize, TokenKind};
use epub_rules::cover::{cover_items, ManifestItem};
use epub_rules::cover_page::{is_page, CoverPage, MAX_COVER_PAGE_BYTES};

/// What the package and the archive say about the cover
pub struct CoverSources<'a> {
    /// The package file's name in the archive
    pub package: &'a str,
    pub cover_meta: Option<&'a str>,
    pub epub3: bool,
    /// The manifest, with each `href` as its name in the archive
    pub items: &'a [ManifestItem<'a>],
    /// The name and text of the first page in reading order
    pub first_page: Option<(&'a str, &'a str)>,
}

/// The name in the archive of the picture that is the cover. Only what is in
/// the archive counts.
pub fn cover_name(sources: &CoverSources, contains: impl Fn(&str) -> bool) -> Option<String> {
    let meta = sources.cover_meta.unwrap_or_default();
    let link = meta_link(sources.package, meta);
    let found = cover_items(sources.items, meta, &link, sources.epub3);
    let there = |places: &[usize]| {
        places
            .iter()
            .map(|&at| sources.items[at].href)
            .find(|name| contains(name))
            .map(str::to_owned)
    };
    let shown = || -> Option<String> {
        let (page, text) = sources.first_page?;
        let name = href::resolve(page, &page_picture(text)?)?;
        contains(&name).then_some(name)
    };
    there(&found.declared)
        .or_else(shown)
        .or_else(|| there(&found.named))
}

/// The `cover` meta as a link to compare with the items, which are names in the
/// archive; empty without one
pub(crate) fn meta_link(package: &str, meta: &str) -> String {
    href::resolve(package, meta)
        .filter(|_| !meta.is_empty())
        .map(|name| href::encode(&name))
        .unwrap_or_default()
}

/// The link of the picture of a page that is a cover
fn page_picture(text: &str) -> Option<String> {
    if text.len() as u64 > MAX_COVER_PAGE_BYTES || !is_page(text) {
        return None;
    }
    let mut page = CoverPage::default();
    for token in tokenize(text) {
        match token.kind {
            TokenKind::Start { self_closing } => {
                let name = token.local_name(text);
                page.open(&name);
                for attribute in attributes(text, &token) {
                    let key = local_name(&attribute.name).to_ascii_lowercase();
                    page.attribute(&key, attribute.value);
                }
                if self_closing {
                    page.close(&name);
                }
            }
            TokenKind::End => page.close(&token.local_name(text)),
            TokenKind::Text | TokenKind::Cdata | TokenKind::RawText => {
                page.text(token.text(text).trim().is_empty());
            }
            _ => {}
        }
    }
    page.picture()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<html><head><title>T</title></head><body>
        <div><svg><image xlink:href="../i/front%20page.jpg"/></svg></div></body></html>"#;

    fn item<'a>(id: &'a str, href: &'a str) -> ManifestItem<'a> {
        ManifestItem {
            id,
            href,
            media_type: "image/jpeg",
            properties: "",
        }
    }

    fn found(items: &[ManifestItem], cover_meta: Option<&str>) -> Option<String> {
        let sources = CoverSources {
            package: "o/c.opf",
            cover_meta,
            epub3: false,
            items,
            first_page: Some(("o/t/a.xhtml", PAGE)),
        };
        cover_name(&sources, |name| name != "o/i/gone.jpg")
    }

    #[test]
    fn the_first_page_comes_before_a_name() {
        let items = [item("cover", "o/i/cover.jpg")];
        assert_eq!(found(&items, None).as_deref(), Some("o/i/front page.jpg"));
    }

    #[test]
    fn the_meta_comes_before_the_first_page() {
        let items = [item("a", "o/i/a b.jpg")];
        let cover = found(&items, Some("i/a%20b.jpg"));
        assert_eq!(cover.as_deref(), Some("o/i/a b.jpg"));
    }

    #[test]
    fn a_picture_that_is_not_there_is_passed_over() {
        let items = [item("c", "o/i/gone.jpg")];
        let cover = found(&items, Some("c"));
        assert_eq!(cover.as_deref(), Some("o/i/front page.jpg"));
    }
}
