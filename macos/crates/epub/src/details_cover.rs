//! The cover of a book whose details are written

use crate::book::EpubPackage;
use crate::cover::{cover_name, CoverSources};
use crate::details::{declare, NewCover};
use crate::drm::ENCRYPTION_FILE;
use crate::error::{invalid, Result};
use crate::href;
use crate::markup::TokenKind;
use crate::opf::{Item, NewItem, Opf};
use crate::report::Change;
use crate::tree::Tree;
use epub_rules::cover::ManifestItem;

/// The picture the book shows as its cover, found the way the library finds it.
fn current_cover(book: &mut EpubPackage) -> Option<Item> {
    let first = book
        .opf
        .spine
        .first()
        .and_then(|s| book.opf.item(&s.idref)?.name.clone())
        .filter(|name| book.contains(name));
    let page = first.as_deref().and_then(|name| book.text(name).ok());
    let opf = &book.opf;
    let properties: Vec<String> = opf.items.iter().map(|i| i.properties.join(" ")).collect();
    let items: Vec<ManifestItem> = opf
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
    let sources = CoverSources {
        package: &opf.path,
        cover_meta: opf.cover_meta.as_deref(),
        epub3: opf.epub3,
        items: &items,
        first_page: first
            .as_deref()
            .zip(page.as_ref().map(|page| page.text.as_str())),
    };
    let found = cover_name(&sources, |name| book.contains(name))?;
    opf.item_named(&found).cloned()
}

fn kind_of(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some(("image/jpeg", "jpg")),
        [0x89, b'P', b'N', b'G', ..] => Some(("image/png", "png")),
        [b'G', b'I', b'F', b'8', ..] => Some(("image/gif", "gif")),
        _ => None,
    }
}

fn is_encrypted(book: &mut EpubPackage, name: &str) -> Result<bool> {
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
fn used_in_text(book: &mut EpubPackage, name: &str) -> Result<bool> {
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

pub(crate) fn set_cover(
    book: &mut EpubPackage,
    cover: &NewCover<'_>,
    changes: &mut Vec<Change>,
) -> Result<()> {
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
