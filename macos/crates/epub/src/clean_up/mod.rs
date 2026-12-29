//! Cleaning up a book.
//!
//! What each action means and the order they run in come from calibre's "Modify ePub"
//! plugin by Grant Drake (GPL v3), mainly `modify.py` and `container.py`. The plugin
//! rewrites files through an XML library and regular expressions; here only the
//! affected ranges of the original text change.

mod files;
mod html;
mod manifest;
mod smarten;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::book::{EpubPackage, Leftover};
use crate::error::{invalid, Result};
use crate::report::{Action, ActionReport, Change, CleanUpReport};
pub(crate) use files::broken_image_pages;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CleanUpOptions {
    pub remove_itunes_files: bool,
    pub remove_calibre_bookmarks: bool,
    pub remove_os_artifacts: bool,
    pub remove_unused_images: bool,
    pub strip_kobo: bool,
    pub strip_spans: bool,
    pub remove_missing_files: bool,
    pub add_unmanifested_files: bool,
    pub remove_unmanifested_files: bool,
    pub zero_xpgt_margins: bool,
    pub remove_xpgt_files: bool,
    pub remove_drm_meta_tags: bool,
    pub remove_page_map: bool,
    pub remove_gp_page_map: bool,
    pub remove_broken_ncx_links: bool,
    pub remove_legacy_jackets: bool,
    pub remove_broken_covers: bool,
    pub remove_non_dc_elements: bool,
    pub encode_html_utf8: bool,
    pub remove_embedded_fonts: bool,
    pub smarten_punctuation: bool,
    pub remove_javascript: bool,
}

impl Default for CleanUpOptions {
    fn default() -> Self {
        Self {
            remove_itunes_files: true,
            remove_calibre_bookmarks: true,
            remove_os_artifacts: true,
            remove_unused_images: true,
            strip_kobo: true,
            strip_spans: true,
            remove_missing_files: true,
            add_unmanifested_files: true,
            remove_unmanifested_files: true,
            zero_xpgt_margins: true,
            remove_xpgt_files: true,
            remove_drm_meta_tags: true,
            remove_page_map: true,
            remove_gp_page_map: true,
            remove_broken_ncx_links: true,
            remove_legacy_jackets: true,
            remove_broken_covers: true,
            remove_non_dc_elements: true,
            encode_html_utf8: true,
            remove_embedded_fonts: true,
            smarten_punctuation: true,
            remove_javascript: true,
        }
    }
}

impl CleanUpOptions {
    pub fn none() -> Self {
        Self {
            remove_itunes_files: false,
            remove_calibre_bookmarks: false,
            remove_os_artifacts: false,
            remove_unused_images: false,
            strip_kobo: false,
            strip_spans: false,
            remove_missing_files: false,
            add_unmanifested_files: false,
            remove_unmanifested_files: false,
            zero_xpgt_margins: false,
            remove_xpgt_files: false,
            remove_drm_meta_tags: false,
            remove_page_map: false,
            remove_gp_page_map: false,
            remove_broken_ncx_links: false,
            remove_legacy_jackets: false,
            remove_broken_covers: false,
            remove_non_dc_elements: false,
            encode_html_utf8: false,
            remove_embedded_fonts: false,
            smarten_punctuation: false,
            remove_javascript: false,
        }
    }

    fn actions(&self) -> Vec<Action> {
        let remove_unmanifested = self.remove_unmanifested_files && !self.add_unmanifested_files;
        [
            (self.remove_missing_files, Action::RemoveMissingFiles),
            (self.add_unmanifested_files, Action::AddUnmanifestedFiles),
            (remove_unmanifested, Action::RemoveUnmanifestedFiles),
            (self.remove_broken_ncx_links, Action::RemoveBrokenNcxLinks),
            (
                self.zero_xpgt_margins && !self.remove_xpgt_files,
                Action::ZeroXpgtMargins,
            ),
            (self.remove_xpgt_files, Action::RemoveXpgtFiles),
            (self.remove_page_map, Action::RemovePageMap),
            (self.remove_gp_page_map, Action::RemoveGpPageMap),
            (self.remove_drm_meta_tags, Action::RemoveDrmMetaTags),
            (self.remove_legacy_jackets, Action::RemoveLegacyJackets),
            (self.remove_broken_covers, Action::RemoveBrokenCovers),
            (self.remove_non_dc_elements, Action::RemoveNonDcElements),
            (self.encode_html_utf8, Action::EncodeHtmlUtf8),
            (self.remove_embedded_fonts, Action::RemoveEmbeddedFonts),
            (self.remove_javascript, Action::RemoveJavascript),
            (self.smarten_punctuation, Action::SmartenPunctuation),
            (self.strip_kobo, Action::StripKobo),
            (self.remove_itunes_files, Action::RemoveItunesFiles),
            (
                self.remove_calibre_bookmarks,
                Action::RemoveCalibreBookmarks,
            ),
            (self.remove_os_artifacts, Action::RemoveOsArtifacts),
            (self.remove_unused_images, Action::RemoveUnusedImages),
            (self.strip_spans, Action::StripSpans),
        ]
        .into_iter()
        .filter_map(|(enabled, action)| enabled.then_some(action))
        .collect()
    }
}

/// Cleans the EPUB at `input` and writes the result to `output`, which must not exist
/// yet. The input is never changed, and `output` only appears once it is complete.
///
/// If no action finds anything to do, `output` is an exact copy of the input.
pub fn clean_up_book(
    input: PathBuf,
    output: PathBuf,
    options: CleanUpOptions,
) -> Result<CleanUpReport> {
    let mut book = EpubPackage::open(&input)?;
    book.archive().ensure_intact()?;
    let package = book.opf.path.clone();
    if book.text(&package)?.lossy {
        return Err(invalid(format!("{package} is not in a readable encoding")));
    }

    let mut actions = Vec::new();
    for action in options.actions() {
        let mut changes = Vec::new();
        run(action, &mut book, &mut changes)?;
        actions.push(ActionReport { action, changes });
    }
    if book.is_changed() && book.contains("META-INF/signatures.xml") {
        book.warn(
            "META-INF/signatures.xml",
            "the book was digitally signed; the signature no longer matches",
        );
    }

    let report = CleanUpReport {
        changed: book.is_changed() || !book.mimetype_ok(),
        mimetype_repaired: !book.mimetype_ok(),
        actions,
        warnings: std::mem::take(&mut book.warnings),
    };
    book.save(&input, &output)?;
    Ok(report)
}

fn run(action: Action, book: &mut EpubPackage, changes: &mut Vec<Change>) -> Result<()> {
    match action {
        Action::RemoveMissingFiles => manifest::remove_missing(book, changes),
        Action::AddUnmanifestedFiles => manifest::add_unmanifested(book, changes),
        Action::RemoveUnmanifestedFiles => book.remove(book.unmanifested_files(), changes),
        Action::RemoveBrokenNcxLinks => manifest::remove_broken_toc_links(book, changes),
        Action::ZeroXpgtMargins => files::zero_xpgt_margins(book, changes),
        Action::RemoveXpgtFiles => files::remove_xpgt(book, changes),
        Action::RemovePageMap => files::remove_page_maps(book, changes),
        Action::RemoveGpPageMap => files::remove_google_page_maps(book, changes),
        Action::RemoveDrmMetaTags => html::remove_drm_metas(book, changes),
        Action::RemoveLegacyJackets => files::remove_legacy_jackets(book, changes),
        Action::RemoveBrokenCovers => files::remove_broken_covers(book, changes),
        Action::RemoveNonDcElements => manifest::remove_non_dc(book, changes),
        Action::EncodeHtmlUtf8 => html::encode_utf8(book, changes),
        Action::RemoveEmbeddedFonts => files::remove_fonts(book, changes),
        Action::RemoveJavascript => html::remove_javascript(book, changes),
        Action::SmartenPunctuation => html::smarten_punctuation(book, changes),
        Action::StripKobo => html::strip_kobo(book, changes),
        Action::RemoveItunesFiles => files::remove_leftovers(book, Leftover::Itunes, changes),
        Action::RemoveCalibreBookmarks => {
            files::remove_leftovers(book, Leftover::CalibreBookmarks, changes)
        }
        Action::RemoveOsArtifacts => {
            files::remove_leftovers(book, Leftover::OperatingSystem, changes)
        }
        Action::RemoveUnusedImages => files::remove_unused_images(book, changes),
        Action::StripSpans => html::strip_spans(book, changes),
    }
}
