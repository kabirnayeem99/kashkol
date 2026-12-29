use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use encoding_rs::UTF_8;
use unicode_normalization::UnicodeNormalization;

use crate::archive::{Archive, Content, Entry, Limits};
use crate::decode::{declare_utf8, decode, Decoded};
use crate::drm;
use crate::error::{invalid, io_error, EpubError, Result};
use crate::href::{self, extension};
use crate::markup::Edits;
use crate::opf::Opf;
use crate::report::{Change, Warning};
use crate::toc::{self, Pruned};
use crate::tree::Tree;

const CONTAINER_FILE: &str = "META-INF/container.xml";
const OPF_TYPE: &str = "application/oebps-package+xml";
/// The place in the archive of a file that is not in it yet; sorts them last.
const ADDED: usize = usize::MAX;

pub(crate) const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "bmp", "svg", "webp"];
const FONT_EXTENSIONS: &[&str] = &["ttf", "otf", "ttc", "woff", "woff2"];
const NOT_HTML_EXTENSIONS: &[&str] = &["opf", "xpgt", "ncx", "css"];

pub(crate) struct EpubPackage {
    archive: Archive,
    files: BTreeMap<String, Entry>,
    texts: HashMap<String, Arc<Decoded>>,
    edited: BTreeSet<String>,
    /// Pictures that were replaced or added
    pictures: BTreeMap<String, Vec<u8>>,
    removed: bool,
    pub opf: Opf,
    other_renditions: HashSet<String>,
    pub warnings: Vec<Warning>,
}

impl EpubPackage {
    pub fn open(path: &Path) -> Result<Self> {
        let mut archive = Archive::open(path, Limits::default())?;
        if let Some(scheme) = drm_scheme(&mut archive)? {
            return Err(EpubError::DrmProtected { scheme });
        }
        Self::from_archive(archive)
    }

    pub fn from_archive(mut archive: Archive) -> Result<Self> {
        let container = archive_file(&archive, CONTAINER_FILE)
            .ok_or_else(|| invalid("META-INF/container.xml is missing"))?;
        let container = decode(&archive.read(&container)?).text;
        let mut packages = package_paths(&container).into_iter();
        let path = packages
            .next()
            .ok_or_else(|| invalid("META-INF/container.xml does not name a package file"))?;
        let opf = read_package(&mut archive, &path)?;

        let mut other_renditions = HashSet::new();
        for other in packages.filter(|p| *p != path) {
            let package = read_package(&mut archive, &other)?;
            other_renditions.extend(package.items.into_iter().filter_map(|i| i.name));
        }
        for item in &opf.items {
            if let Some(name) = &item.name {
                other_renditions.remove(name);
            }
        }
        let files = archive
            .entries()
            .iter()
            .map(|e| (e.name.clone(), e.clone()))
            .collect();
        Ok(Self {
            archive,
            files,
            texts: HashMap::new(),
            edited: BTreeSet::new(),
            pictures: BTreeMap::new(),
            removed: false,
            opf,
            other_renditions,
            warnings: Vec::new(),
        })
    }

    pub fn names(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.files.contains_key(name)
    }

    pub fn is_changed(&self) -> bool {
        self.removed || !self.edited.is_empty() || !self.pictures.is_empty()
    }

    /// The bytes of a file as the book has it now.
    pub fn bytes(&mut self, name: &str) -> Result<Vec<u8>> {
        if let Some(picture) = self.pictures.get(name) {
            return Ok(picture.clone());
        }
        let entry = self
            .files
            .get(name)
            .ok_or_else(|| invalid(format!("{name} is missing")))?;
        self.archive.read(entry)
    }

    /// Gives a file new bytes, adding it if the book has none of that name.
    pub fn put_picture(
        &mut self,
        name: &str,
        bytes: Vec<u8>,
        changes: &mut Vec<Change>,
        description: String,
    ) {
        self.files.entry(name.to_owned()).or_insert_with(|| Entry {
            name: name.to_owned(),
            index: ADDED,
        });
        self.pictures.insert(name.to_owned(), bytes);
        changes.push(Change {
            file: name.to_owned(),
            description,
        });
    }

    pub fn mimetype_ok(&self) -> bool {
        self.archive.mimetype_ok()
    }

    pub fn archive(&mut self) -> &mut Archive {
        &mut self.archive
    }

    pub fn is_in_other_rendition(&self, name: &str) -> bool {
        self.other_renditions.contains(name)
    }

    pub fn find_similar(&self, name: &str) -> Option<&str> {
        if let Some((found, _)) = self.files.get_key_value(name) {
            return Some(found);
        }
        let wanted = folded(name);
        let mut matches = self.files.keys().filter(|n| folded(n) == wanted);
        match (matches.next(), matches.next()) {
            (Some(found), None) => Some(found),
            _ => None,
        }
    }

    pub fn missing_files(&self) -> Vec<String> {
        let names: BTreeSet<&String> = self
            .opf
            .items
            .iter()
            .filter_map(|i| i.name.as_ref())
            .collect();
        names
            .into_iter()
            .filter(|name| self.find_similar(name).is_none())
            .cloned()
            .collect()
    }

    /// Files that should be in the manifest but are not. Files in `META-INF`, package
    /// files and leftovers of other programs never belong there.
    pub fn unmanifested_files(&self) -> Vec<String> {
        let listed: HashSet<&str> = self
            .opf
            .items
            .iter()
            .filter_map(|i| self.find_similar(i.name.as_deref()?))
            .collect();
        self.files
            .keys()
            .filter(|name| {
                *name != "mimetype"
                    && !name.starts_with("META-INF/")
                    && extension(name) != "opf"
                    && !listed.contains(name.as_str())
                    && !self.is_in_other_rendition(name)
                    && Leftover::of(name).is_none()
            })
            .cloned()
            .collect()
    }

    fn media_type(&self, name: &str) -> &str {
        self.opf.item_named(name).map_or("", |i| &i.media_type)
    }

    fn names_where(&self, test: impl Fn(&str, &str) -> bool) -> Vec<String> {
        self.files
            .keys()
            .filter(|name| test(name, self.media_type(name)))
            .cloned()
            .collect()
    }

    pub fn html_names(&self) -> Vec<String> {
        self.names_where(is_html)
    }

    pub fn styled_names(&self) -> Vec<String> {
        self.names_where(|name, media| is_html(name, media) || extension(name) == "svg")
    }

    pub fn css_names(&self) -> Vec<String> {
        self.names_where(|name, media| extension(name) == "css" || media == "text/css")
    }

    pub fn font_names(&self) -> Vec<String> {
        self.names_where(|name, media| {
            FONT_EXTENSIONS.contains(&extension(name).as_str())
                || media.starts_with("font/")
                || media.starts_with("application/font-")
                || media.starts_with("application/x-font")
                || media == "application/vnd.ms-opentype"
        })
    }

    pub fn script_names(&self) -> Vec<String> {
        self.names_where(|name, media| {
            matches!(extension(name).as_str(), "js" | "mjs") || media.ends_with("javascript")
        })
    }

    pub fn page_template_names(&self) -> Vec<String> {
        self.names_where(|name, media| {
            extension(name) == "xpgt"
                || matches!(
                    media,
                    "application/adobe-page-template+xml"
                        | "application/vnd.adobe-page-template+xml"
                        | "application/vnd.adobe.page-template+xml"
                )
        })
    }

    pub fn page_map_names(&self) -> Vec<String> {
        self.names_where(|_, media| media == "application/oebps-page-map+xml")
    }

    pub fn image_names(&self) -> Vec<String> {
        self.names_where(|name, _| IMAGE_EXTENSIONS.contains(&extension(name).as_str()))
    }

    pub fn ncx_name(&self) -> Option<String> {
        let from_spine = self
            .opf
            .spine_toc
            .as_deref()
            .and_then(|id| self.opf.item(id));
        from_spine
            .or_else(|| {
                let mut items = self.opf.items.iter();
                items.find(|i| i.media_type == "application/x-dtbncx+xml")
            })
            .and_then(|item| item.name.clone())
            .filter(|name| self.contains(name))
            .or_else(|| self.files.keys().find(|n| extension(n) == "ncx").cloned())
    }

    pub fn nav_name(&self) -> Option<String> {
        self.opf
            .items
            .iter()
            .find(|i| i.properties.iter().any(|p| p == "nav"))
            .and_then(|i| i.name.clone())
            .filter(|name| self.contains(name))
    }

    pub fn is_toc_target(&self, name: &str) -> bool {
        let name = self.find_similar(name).unwrap_or(name);
        self.contains(name)
            && self.opf.items.iter().any(|item| {
                let listed = item.name.as_deref().and_then(|n| self.find_similar(n));
                listed == Some(name)
                    && (is_html(name, &item.media_type)
                        || matches!(
                            item.media_type.as_str(),
                            "image/svg+xml" | "application/x-dtbook+xml"
                        ))
            })
    }

    pub fn text(&mut self, name: &str) -> Result<Arc<Decoded>> {
        if let Some(text) = self.texts.get(name) {
            return Ok(Arc::clone(text));
        }
        let entry = self
            .files
            .get(name)
            .ok_or_else(|| invalid(format!("{name} is missing")))?;
        let decoded = Arc::new(decode(&self.archive.read(entry)?));
        self.texts.insert(name.to_owned(), Arc::clone(&decoded));
        Ok(decoded)
    }

    pub fn edit(
        &mut self,
        name: &str,
        changes: &mut Vec<Change>,
        edit: impl FnOnce(&str) -> Option<(String, String)>,
    ) -> Result<()> {
        let decoded = self.text(name)?;
        let Some((text, description)) = edit(&decoded.text) else {
            return Ok(());
        };
        if decoded.lossy {
            self.warn(
                name,
                format!(
                    "left as it was because its encoding is unclear (would have: {description})"
                ),
            );
            return Ok(());
        }
        let text = if decoded.encoding == UTF_8 {
            text
        } else {
            declare_utf8(&text)
        };
        if name == self.opf.path {
            self.opf = Opf::parse(name, text.clone())?;
        }
        let decoded = Decoded {
            text,
            encoding: UTF_8,
            lossy: false,
        };
        self.texts.insert(name.to_owned(), Arc::new(decoded));
        self.edited.insert(name.to_owned());
        changes.push(Change {
            file: name.to_owned(),
            description,
        });
        Ok(())
    }

    pub fn edit_package(
        &mut self,
        changes: &mut Vec<Change>,
        description: &str,
        edit: impl FnOnce(&Opf) -> Option<String>,
    ) -> Result<()> {
        let Some(text) = edit(&self.opf) else {
            return Ok(());
        };
        let path = self.opf.path.clone();
        self.edit(&path, changes, |_| Some((text, description.to_owned())))
    }

    pub fn warn(&mut self, file: &str, message: impl Into<String>) {
        self.warnings.push(Warning {
            file: file.to_owned(),
            message: message.into(),
        });
    }

    /// Removes files or manifest entries, and everything that refers to them: spine,
    /// guide, tables of contents, links in pages, and encryption entries.
    ///
    /// The last page of a book is never removed.
    pub fn remove(&mut self, names: Vec<String>, changes: &mut Vec<Change>) -> Result<()> {
        let mut names: HashSet<String> = names.into_iter().collect();
        self.keep_last_page(&mut names);
        if names.is_empty() {
            return Ok(());
        }
        let is_removed = |name: &str| names.contains(name);
        let pages: HashSet<String> = names
            .iter()
            .filter(|name| is_html(name, self.media_type(name)))
            .cloned()
            .collect();

        self.edit_package(changes, "removed references to deleted files", |opf| {
            opf.without_items(&|item| item.name.as_deref().is_some_and(is_removed))
        })?;
        let mut sorted: Vec<&String> = names.iter().collect();
        sorted.sort();
        for name in sorted {
            self.texts.remove(name);
            self.edited.remove(name);
            let existed = self.files.remove(name).is_some();
            self.removed |= existed;
            changes.push(Change {
                file: name.clone(),
                description: if existed {
                    "removed file".into()
                } else {
                    "removed manifest entry of a missing file".into()
                },
            });
        }
        if !pages.is_empty() {
            self.prune_toc(changes, &|name| pages.contains(name))?;
            self.unlink_pages(&pages, changes)?;
        }
        self.prune_encryption(&is_removed, changes)
    }

    fn keep_last_page(&mut self, names: &mut HashSet<String>) {
        let pages: Vec<String> = self
            .opf
            .spine
            .iter()
            .filter_map(|s| self.opf.item(&s.idref)?.name.clone())
            .collect();
        if !pages.is_empty() && pages.iter().all(|page| names.contains(page)) {
            for page in pages {
                if names.remove(&page) {
                    self.warn(
                        &page,
                        "not removed because the book would have no pages left",
                    );
                }
            }
        }
    }

    pub fn prune_toc(
        &mut self,
        changes: &mut Vec<Change>,
        broken: &dyn Fn(&str) -> bool,
    ) -> Result<()> {
        type Prune = fn(&str, &str, &dyn Fn(&str) -> bool) -> Pruned;
        let tables: [(Option<String>, Prune); 2] = [
            (self.ncx_name(), toc::prune_ncx),
            (self.nav_name(), toc::prune_nav),
        ];
        for (name, prune) in tables {
            let Some(name) = name else { continue };
            let source = self.text(&name)?;
            match prune(&name, &source.text, broken) {
                Pruned::Unchanged => {}
                Pruned::Changed(text, count) => {
                    let description = format!("removed {count} table of contents entries");
                    self.edit(&name, changes, |_| Some((text, description)))?;
                }
                Pruned::AllBroken => self.warn(
                    &name,
                    "table of contents left alone because every entry is broken",
                ),
            }
        }
        Ok(())
    }

    fn unlink_pages(&mut self, pages: &HashSet<String>, changes: &mut Vec<Change>) -> Result<()> {
        for name in self.html_names() {
            self.edit(&name, changes, |source| {
                let tree = Tree::html(source);
                let mut edits = Edits::default();
                for link in tree.named("a") {
                    for attribute in tree.attributes(link) {
                        let target = href::resolve(&name, &attribute.value);
                        if attribute.name == "href" && target.is_some_and(|t| pages.contains(&t)) {
                            edits.delete(attribute.range);
                        }
                    }
                }
                let count = edits.len();
                let text = edits.apply(source)?;
                Some((text, format!("removed {count} links to deleted pages")))
            })?;
        }
        Ok(())
    }

    fn prune_encryption(
        &mut self,
        is_removed: &dyn Fn(&str) -> bool,
        changes: &mut Vec<Change>,
    ) -> Result<()> {
        if !self.contains(drm::ENCRYPTION_FILE) {
            return Ok(());
        }
        let source = self.text(drm::ENCRYPTION_FILE)?;
        match drm::prune(&source.text, is_removed) {
            None => Ok(()),
            Some((text, true)) => self.edit(drm::ENCRYPTION_FILE, changes, |_| {
                Some((text, "removed entries of deleted fonts".into()))
            }),
            Some((_, false)) => {
                self.files.remove(drm::ENCRYPTION_FILE);
                self.texts.remove(drm::ENCRYPTION_FILE);
                self.edited.remove(drm::ENCRYPTION_FILE);
                self.removed = true;
                changes.push(Change {
                    file: drm::ENCRYPTION_FILE.into(),
                    description: "removed file, it only listed deleted fonts".into(),
                });
                Ok(())
            }
        }
    }

    pub fn save(mut self, input: &Path, output: &Path) -> Result<()> {
        let exists = || EpubError::OutputExists {
            path: output.display().to_string(),
        };
        if output.symlink_metadata().is_ok() {
            return Err(exists());
        }
        let write_error = |e: &std::io::Error| io_error("write", output, e);
        let directory = match output.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir,
            _ => Path::new("."),
        };
        let temporary = tempfile::Builder::new()
            .prefix(".kashkol-")
            .suffix(".tmp")
            .tempfile_in(directory)
            .map_err(|e| write_error(&e))?;

        if self.is_changed() || !self.mimetype_ok() {
            let mut entries: Vec<&Entry> = self
                .files
                .values()
                .filter(|entry| entry.name != "mimetype")
                .collect();
            entries.sort_by_key(|entry| entry.index);
            let files: Vec<(&str, Content<'_>)> = entries
                .into_iter()
                .map(|entry| {
                    let content = match self.texts.get(&entry.name) {
                        _ if self.pictures.contains_key(&entry.name) => {
                            let bytes = &self.pictures[&entry.name];
                            if entry.index == ADDED {
                                Content::Added(bytes)
                            } else {
                                Content::Replaced(entry.index, bytes)
                            }
                        }
                        Some(text) if self.edited.contains(&entry.name) => {
                            Content::Replaced(entry.index, text.text.as_bytes())
                        }
                        _ => Content::Original(entry.index),
                    };
                    (entry.name.as_str(), content)
                })
                .collect();
            self.archive
                .write(std::io::BufWriter::new(temporary.as_file()), &files)
                .map_err(std::io::Error::from)
                .and_then(|writer| writer.into_inner().map_err(|e| e.into_error()))
                .map_err(|e| write_error(&e))?;
            let mut written = Archive::open(temporary.path(), Limits::default())?;
            written.ensure_intact()?;
            Self::from_archive(written)?;
        } else {
            let mut source = std::fs::File::open(input).map_err(|e| io_error("open", input, &e))?;
            std::io::copy(&mut source, &mut temporary.as_file()).map_err(|e| write_error(&e))?;
        }

        let permissions = std::fs::metadata(input)
            .map_err(|e| io_error("read", input, &e))?
            .permissions();
        temporary
            .as_file()
            .set_permissions(permissions)
            .and_then(|()| temporary.as_file().sync_all())
            .map_err(|e| write_error(&e))?;
        temporary
            .persist_noclobber(output)
            .map(|_| ())
            .map_err(|e| match e.error.kind() {
                std::io::ErrorKind::AlreadyExists => exists(),
                _ => write_error(&e.error),
            })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leftover {
    Itunes,
    CalibreBookmarks,
    OperatingSystem,
}

impl Leftover {
    pub fn of(name: &str) -> Option<Self> {
        let lower = name.to_lowercase();
        match href::basename(&lower) {
            "itunesmetadata.plist" | "itunesartwork" => Some(Self::Itunes),
            "calibre_bookmarks.txt" if lower.ends_with("meta-inf/calibre_bookmarks.txt") => {
                Some(Self::CalibreBookmarks)
            }
            ".ds_store" | "thumbs.db" => Some(Self::OperatingSystem),
            base if base.starts_with("._") || lower.starts_with("__macosx/") => {
                Some(Self::OperatingSystem)
            }
            _ => None,
        }
    }
}

fn is_html(name: &str, media_type: &str) -> bool {
    let ext = extension(name);
    let ext = ext.as_str();
    (media_type.contains("html") || media_type == "text/x-oeb1-document")
        && ![IMAGE_EXTENSIONS, FONT_EXTENSIONS, NOT_HTML_EXTENSIONS]
            .iter()
            .any(|list| list.contains(&ext))
}

fn folded(name: &str) -> String {
    name.nfc().flat_map(char::to_lowercase).collect()
}

pub(crate) fn drm_scheme(archive: &mut Archive) -> Result<Option<String>> {
    match archive_file(archive, drm::ENCRYPTION_FILE) {
        Some(entry) => drm::find_drm(&decode(&archive.read(&entry)?).text),
        None => Ok(None),
    }
}

fn archive_file(archive: &Archive, name: &str) -> Option<Entry> {
    archive
        .entries()
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(name))
        .cloned()
}

fn package_paths(container: &str) -> Vec<String> {
    let tree = Tree::xml(container);
    let mut paths = Vec::new();
    for node in tree.named("rootfile") {
        let media_type = tree.attribute(node, "media-type");
        if media_type.is_some_and(|m| m.trim() == OPF_TYPE) {
            if let Some(path) = tree.attribute(node, "full-path") {
                paths.push(path);
            }
        }
    }
    paths
}

fn read_package(archive: &mut Archive, path: &str) -> Result<Opf> {
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name == path)
        .cloned()
        .ok_or_else(|| invalid(format!("the package file {path} is missing")))?;
    Opf::parse(path, decode(&archive.read(&entry)?).text)
}
