//! Follows `modify.py` and `container.py` of calibre's "Modify ePub" plugin by
//! Grant Drake, GPL v3.

use crate::book::EpubPackage;
use crate::error::Result;
use crate::href::extension;
use crate::opf::NewItem;
use crate::report::Change;
use crate::tree::Tree;

pub(super) fn remove_missing(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    book.remove(book.missing_files(), changes)
}

pub(super) fn add_unmanifested(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    let mut items = Vec::new();
    for name in book.unmanifested_files() {
        let mut media_type = guess_media_type(&name).to_owned();
        let mut properties = Vec::new();
        if matches!(extension(&name).as_str(), "htm" | "html" | "xhtml" | "xht") {
            let page = book.text(&name)?;
            if page.text.contains("http://www.w3.org/1999/xhtml") {
                media_type = "application/xhtml+xml".into();
            }
            if book.opf.epub3 {
                let tree = Tree::html(&page.text);
                for (element, property) in
                    [("svg", "svg"), ("math", "mathml"), ("script", "scripted")]
                {
                    if tree.named(element).next().is_some() {
                        properties.push(property);
                    }
                }
            }
        }
        items.push(NewItem {
            name,
            media_type,
            properties,
        });
    }
    if items.is_empty() {
        return Ok(());
    }
    let added = items.iter().map(|item| item.name.as_str());
    let description = format!(
        "added to the manifest: {}",
        added.collect::<Vec<_>>().join(", ")
    );
    book.edit_package(changes, &description, |opf| opf.with_items(&items))
}

pub(super) fn remove_broken_toc_links(
    book: &mut EpubPackage,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let mut targets = Vec::new();
    if let Some(ncx) = book.ncx_name() {
        targets.extend(crate::toc::ncx_targets(&ncx, &book.text(&ncx)?.text));
    }
    if let Some(nav) = book.nav_name() {
        targets.extend(crate::toc::nav_targets(&nav, &book.text(&nav)?.text));
    }
    let broken: std::collections::HashSet<String> = targets
        .into_iter()
        .map(|(_, name)| name)
        .filter(|name| !book.is_toc_target(name))
        .collect();
    if !broken.is_empty() {
        book.prune_toc(changes, &|name| broken.contains(name))?;
    }
    if let Some(ncx) = book.ncx_name() {
        book.edit(&ncx, changes, |text| {
            Some((crate::toc::renumber(text)?, "renumbered playOrder".into()))
        })?;
    }
    Ok(())
}

pub(super) fn remove_non_dc(book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    let count = book.opf.non_dc_metadata_count();
    let description = format!("removed {count} metadata entries");
    book.edit_package(changes, &description, |opf| {
        opf.without_non_dc_metadata().map(|(text, _)| text)
    })
}

fn guess_media_type(name: &str) -> &'static str {
    match extension(name).as_str() {
        "xhtml" | "xht" => "application/xhtml+xml",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "ncx" => "application/x-dtbncx+xml",
        "xpgt" => "application/vnd.adobe-page-template+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "ttc" => "font/collection",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "js" | "mjs" => "text/javascript",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "mp4" | "m4v" => "video/mp4",
        "smil" => "application/smil+xml",
        "xml" => "application/xml",
        "txt" => "text/plain",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}
