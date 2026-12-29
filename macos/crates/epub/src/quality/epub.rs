//! The checks follow calibre's "Quality Check" plugin by Grant Drake, GPL v3.

use std::path::PathBuf;

use encoding_rs::UTF_8;

use super::{Finding, FindingKind, Severity};
use crate::archive::{Archive, Limits};
use crate::book::{drm_scheme, EpubPackage, Leftover};
use crate::clean_up::broken_image_pages;
use crate::css::{self, AtRule};
use crate::error::{EpubError, Result};
use crate::script;
use crate::toc::{nav_targets, ncx_targets};
use crate::tree::Tree;

pub fn check_epub(path: PathBuf) -> Result<Vec<Finding>> {
    let mut findings = Vec::new();
    let mut archive = match Archive::open(&path, Limits::default()) {
        Ok(archive) => archive,
        Err(error) => return as_finding(error).map(|finding| vec![finding]),
    };
    if !archive.mimetype_ok() {
        findings.push(Finding::new(
            FindingKind::InvalidMimetype,
            Severity::Warning,
            "The mimetype file is missing, compressed or not first, so some readers may refuse the book.",
        ));
    }
    match archive.find_corrupt_files() {
        Ok(errors) => {
            for error in errors {
                findings.push(as_finding(error)?);
            }
        }
        Err(error) => {
            findings.push(as_finding(error)?);
            return Ok(findings);
        }
    }

    let protected = match drm_scheme(&mut archive) {
        Ok(scheme) => scheme.is_some(),
        Err(error) => {
            findings.push(as_finding(error)?);
            false
        }
    };
    if protected {
        findings.push(Finding::new(
            FindingKind::DrmProtected,
            Severity::Error,
            "The book is DRM protected.",
        ));
    }

    let mut book = match EpubPackage::from_archive(archive) {
        Ok(book) => book,
        Err(error) => {
            findings.push(as_finding(error)?);
            return Ok(findings);
        }
    };
    check_files(&book, &mut findings);
    check_marked_cover(&book, &mut findings);
    if !protected {
        for check in [
            check_toc,
            check_cover_pages,
            check_scripts,
            check_font_rules,
            check_encoding,
        ] {
            if let Err(error) = check(&mut book, &mut findings) {
                let finding = as_finding(error)?;
                if !findings.contains(&finding) {
                    findings.push(finding);
                }
            }
        }
    }
    Ok(findings)
}

fn as_finding(error: EpubError) -> Result<Finding> {
    let message = error.to_string();
    let kind = match &error {
        EpubError::Io { .. } | EpubError::OutputExists { .. } => return Err(error),
        EpubError::NotAZip { .. } => FindingKind::InvalidZip,
        EpubError::InvalidEpub { .. } => FindingKind::InvalidContainer,
        EpubError::CorruptFile { file, .. } => {
            return Ok(Finding::about(
                FindingKind::DamagedFile,
                Severity::Error,
                file,
                format!("{message}."),
            ))
        }
        EpubError::UnsafePath { .. } | EpubError::TooLarge { .. } => FindingKind::UnsafeContent,
        EpubError::DrmProtected { .. } => FindingKind::DrmProtected,
    };
    let mut chars = message.chars();
    let capitalised = chars.next().map(|c| c.to_uppercase().to_string());
    let message = format!("{}{}.", capitalised.unwrap_or_default(), chars.as_str());
    Ok(Finding::new(kind, Severity::Error, message))
}

fn check_files(book: &EpubPackage, findings: &mut Vec<Finding>) {
    for name in book.missing_files() {
        findings.push(Finding::about(
            FindingKind::MissingManifestFile,
            Severity::Error,
            &name,
            format!("{name} is listed in the manifest but is not in the book."),
        ));
    }
    for name in book.unmanifested_files() {
        findings.push(Finding::about(
            FindingKind::UnmanifestedFile,
            Severity::Warning,
            &name,
            format!("{name} is in the book but not listed in the manifest."),
        ));
    }
    for name in book.names() {
        let (kind, what) = match Leftover::of(&name) {
            Some(Leftover::Itunes) => (FindingKind::ItunesFile, "iTunes"),
            Some(Leftover::CalibreBookmarks) => (FindingKind::CalibreBookmarks, "calibre's viewer"),
            Some(Leftover::OperatingSystem) => (FindingKind::OsArtifact, "the operating system"),
            None => continue,
        };
        findings.push(Finding::about(
            kind,
            Severity::Info,
            &name,
            format!("{name} was left behind by {what}."),
        ));
    }
    for name in book.font_names() {
        findings.push(Finding::about(
            FindingKind::EmbeddedFont,
            Severity::Info,
            &name,
            format!("{name} is an embedded font."),
        ));
    }
    for name in book.script_names() {
        findings.push(Finding::about(
            FindingKind::Javascript,
            Severity::Warning,
            &name,
            format!("{name} is a JavaScript file."),
        ));
    }
}

fn check_marked_cover(book: &EpubPackage, findings: &mut Vec<Finding>) {
    let opf = &book.opf;
    let guide = opf.guide.iter().find(|g| g.kind == "cover");
    let covers = opf.declared_covers();
    let exists = |name: &Option<String>| {
        name.as_deref()
            .is_none_or(|name| book.find_similar(name).is_some())
    };
    let gone = !covers.is_empty() && covers.iter().all(|item| !exists(&item.name));
    let problem = if gone {
        Some("The cover image listed in the book does not exist.")
    } else if covers.is_empty() && opf.cover_meta_is_lost() {
        Some("The book names a cover image that is not in its manifest.")
    } else if guide.is_some_and(|reference| !exists(&reference.name)) {
        Some("The cover page listed in the guide does not exist.")
    } else {
        None
    };
    if let Some(message) = problem {
        findings.push(Finding::new(
            FindingKind::BrokenCover,
            Severity::Error,
            message,
        ));
    } else if covers.is_empty() && guide.is_none() {
        findings.push(Finding::new(
            FindingKind::MissingCover,
            Severity::Warning,
            "The book does not say which image is its cover.",
        ));
    }
}

fn check_cover_pages(book: &mut EpubPackage, findings: &mut Vec<Finding>) -> Result<()> {
    for name in broken_image_pages(book)? {
        findings.push(Finding::about(
            FindingKind::BrokenCover,
            Severity::Error,
            &name,
            format!("{name} shows only an image that does not exist."),
        ));
    }
    Ok(())
}

fn check_toc(book: &mut EpubPackage, findings: &mut Vec<Finding>) -> Result<()> {
    let (ncx, nav) = (book.ncx_name(), book.nav_name());
    if ncx.is_none() && nav.is_none() {
        findings.push(Finding::new(
            FindingKind::MissingToc,
            Severity::Warning,
            "The book has no table of contents.",
        ));
    }
    let mut links = Vec::new();
    if let Some(name) = ncx {
        let targets = ncx_targets(&name, &book.text(&name)?.text);
        links.push((name, targets));
    }
    if let Some(name) = nav {
        let targets = nav_targets(&name, &book.text(&name)?.text);
        links.push((name, targets));
    }
    for (name, targets) in links {
        for (link, target) in targets {
            if !book.is_toc_target(&target) {
                findings.push(Finding::about(
                    FindingKind::BrokenTocLink,
                    Severity::Error,
                    &name,
                    format!("A table of contents entry leads to {link}, which is not a page of the book."),
                ));
            }
        }
    }
    Ok(())
}

fn check_scripts(book: &mut EpubPackage, findings: &mut Vec<Finding>) -> Result<()> {
    for name in book.styled_names() {
        let page = book.text(&name)?;
        if !script::scripts(&Tree::html(&page.text)).is_empty() {
            findings.push(Finding::about(
                FindingKind::Javascript,
                Severity::Warning,
                &name,
                format!("{name} contains JavaScript."),
            ));
        }
    }
    Ok(())
}

fn check_font_rules(book: &mut EpubPackage, findings: &mut Vec<Finding>) -> Result<()> {
    let mut names = Vec::new();
    for name in book.css_names() {
        if css::remove_rules(&book.text(&name)?.text, AtRule::FontFace).is_some() {
            names.push(name);
        }
    }
    for name in book.styled_names() {
        let page = book.text(&name)?;
        let tree = Tree::html(&page.text);
        let has_rule = tree.named("style").any(|style| {
            let rules = |text| css::remove_rules(text, AtRule::FontFace);
            tree.inner(style)
                .iter()
                .any(|t| rules(t.text(&page.text)).is_some())
        });
        if has_rule {
            names.push(name);
        }
    }
    for name in names {
        findings.push(Finding::about(
            FindingKind::EmbeddedFont,
            Severity::Info,
            &name,
            format!("{name} loads an embedded font."),
        ));
    }
    Ok(())
}

fn check_encoding(book: &mut EpubPackage, findings: &mut Vec<Finding>) -> Result<()> {
    for name in book.html_names() {
        let page = book.text(&name)?;
        let message = if page.lossy {
            format!("{name} contains characters that cannot be read in its declared encoding.")
        } else if page.encoding != UTF_8 {
            format!("{name} is encoded as {}, not UTF-8.", page.encoding.name())
        } else {
            continue;
        };
        let severity = if page.lossy {
            Severity::Error
        } else {
            Severity::Warning
        };
        findings.push(Finding::about(
            FindingKind::NonUtf8Html,
            severity,
            &name,
            message,
        ));
    }
    Ok(())
}
