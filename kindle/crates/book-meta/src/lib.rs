//! Reads a book's details and cover from an EPUB, giving the values that KOReader and its
//! Project: Title plugin show. Only the ZIP directory and the few entries needed are read.
//!
//! Whenever the answer might differ from the book engine's, the result is [`NotSure`], and
//! the caller should ask the engine instead.

mod cover_page;
mod image;
mod opf;
mod pages;
mod path;
mod tree;
mod xml;
mod zip;

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::Path;

pub use image::ImageKind;

use epub_rules::cover_page::MAX_COVER_PAGE_BYTES;
use image::Verdict;
use tree::Tree;
use xml::Handler;
use zip::Archive;

/// The largest unpacked OPF, `container.xml` or `encryption.xml` that is read.
pub const MAX_XML_BYTES: u64 = 2 << 20;
/// The largest unpacked cover image that is read: the size the ZIP directory
/// gives must be within it, and no more than that size is ever unpacked.
pub const MAX_COVER_BYTES: u64 = 5 << 20;
/// The most entries a ZIP may have.
pub const MAX_ENTRIES: usize = zip::MAX_ENTRIES;
/// The deepest XML nesting that is accepted.
pub const MAX_XML_DEPTH: usize = xml::MAX_DEPTH;

const OPF_MEDIA_TYPE: &str = "application/oebps-package+xml";

/// A book's details. Text is exactly as KOReader holds it, so it may carry spaces at
/// either end; a missing or empty value is `None`.
#[derive(Debug, Default, PartialEq)]
pub struct Book {
    pub title: Option<String>,
    /// Several authors are separated by newlines.
    pub authors: Option<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    pub language: Option<String>,
    /// Several keywords are separated by newlines.
    pub keywords: Option<String>,
    /// May contain HTML markup.
    pub description: Option<String>,
    /// One `scheme:value` or plain value per line.
    pub identifiers: Option<String>,
    pub pages: Option<u32>,
    pub cover: Option<Cover>,
    /// There is a cover, over [`MAX_COVER_BYTES`] by the size the ZIP directory gives.
    pub cover_refused: bool,
}

/// The cover image as stored in the book, not decoded.
#[derive(PartialEq)]
pub struct Cover {
    pub kind: ImageKind,
    pub data: Vec<u8>,
}

impl fmt::Debug for Cover {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Cover({:?}, {} bytes)", self.kind, self.data.len())
    }
}

/// Why this library will not answer for a file.
#[derive(Debug, PartialEq, Eq)]
pub enum NotSure {
    /// The file could not be opened or read.
    Io(io::ErrorKind),
    /// Not a ZIP with the EPUB `mimetype` entry.
    NotEpub,
    Damaged(&'static str),
    /// A ZIP entry is password protected.
    Encrypted,
    /// `META-INF/encryption.xml` uses something other than font obfuscation.
    Drm,
    /// A ZIP feature that is not handled here.
    Unsupported(&'static str),
    /// Text in an encoding that crengine would guess at.
    Encoding,
    /// Over one of the fixed limits.
    TooLarge(&'static str),
}

impl fmt::Display for NotSure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotSure::Io(kind) => write!(f, "cannot read the file: {kind}"),
            NotSure::NotEpub => f.write_str("not an EPUB"),
            NotSure::Damaged(why) => write!(f, "damaged: {why}"),
            NotSure::Encrypted => f.write_str("encrypted ZIP entry"),
            NotSure::Drm => f.write_str("protected by DRM"),
            NotSure::Unsupported(what) => write!(f, "unsupported ZIP feature: {what}"),
            NotSure::Encoding => f.write_str("unsupported text encoding"),
            NotSure::TooLarge(what) => write!(f, "over the limit: {what}"),
        }
    }
}

impl std::error::Error for NotSure {}

impl From<io::Error> for NotSure {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::UnexpectedEof => NotSure::Damaged("the file ends early"),
            kind => NotSure::Io(kind),
        }
    }
}

/// Reads the EPUB at `path`.
pub fn read_file(path: &Path) -> Result<Book, NotSure> {
    // Opening a pipe would block, so look first.
    if !fs::metadata(path)?.is_file() {
        return Err(NotSure::NotEpub);
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    read(File::open(path)?, &name)
}

/// Reads an EPUB from `source`. `file_name` can carry the page count, as in `P(123)`.
pub fn read(source: impl Read + Seek, file_name: &str) -> Result<Book, NotSure> {
    let mut archive = Archive::open(source)?;
    check_mimetype(&mut archive)?;
    let opf_path = root_file(&mut archive)?;
    check_encryption(&mut archive)?;

    let opf_index = find(&archive, &opf_path)?.ok_or(NotSure::Damaged("no OPF file"))?;
    let opf = archive.read(opf_index, MAX_XML_BYTES, "OPF")?;
    let package = opf::read(&Tree::parse(&opf)?);
    let pages = pages::from_file_name(file_name).or_else(|| {
        pages::is_epub(file_name)
            .then(|| calibre_pages(&mut archive, opf_index, &opf))
            .flatten()
    });
    drop(opf);

    let (cover, cover_refused) =
        find_cover(&mut archive, path::directory(&opf_path, ""), &package)?;
    let (series, series_index) = series(&package.series_name, &package.series_number);
    let present = |text: String| (!text.is_empty()).then_some(text);
    Ok(Book {
        title: present(package.title),
        authors: present(package.authors),
        series,
        series_index,
        language: present(package.language),
        keywords: present(package.keywords),
        description: present(package.description),
        identifiers: present(package.identifiers),
        pages,
        cover,
        cover_refused,
    })
}

/// Looks up an entry. A miss is not trusted when the ZIP has names in an old code page,
/// which crengine would convert before comparing.
fn find<R: Read + Seek>(archive: &Archive<R>, path: &str) -> Result<Option<usize>, NotSure> {
    let found = archive.find(path);
    if found.is_none()
        && !path.is_ascii()
        && archive
            .entries()
            .iter()
            .any(|entry| std::str::from_utf8(&entry.name).is_err())
    {
        return Err(NotSure::Unsupported("file names that are not UTF-8"));
    }
    Ok(found)
}

fn check_mimetype<R: Read + Seek>(archive: &mut Archive<R>) -> Result<(), NotSure> {
    let index = archive.find("mimetype").ok_or(NotSure::NotEpub)?;
    /// The sizes crengine takes a `mimetype` entry to have.
    const MIMETYPE_BYTES: std::ops::Range<u64> = 5..100;
    const PRINTABLE_ASCII: std::ops::Range<u8> = 32..128;
    if !MIMETYPE_BYTES.contains(&archive.entries()[index].size) {
        return Err(NotSure::NotEpub);
    }
    let data = archive.read(index, MIMETYPE_BYTES.end, "mimetype")?;
    let printable = data.split(|b| !PRINTABLE_ASCII.contains(b)).next();
    if printable != Some(b"application/epub+zip") {
        return Err(NotSure::NotEpub);
    }
    Ok(())
}

/// The OPF path named by `META-INF/container.xml`.
fn root_file<R: Read + Seek>(archive: &mut Archive<R>) -> Result<String, NotSure> {
    let index = archive
        .find("META-INF/container.xml")
        .ok_or(NotSure::Damaged("no container.xml"))?;
    let data = archive.read(index, MAX_XML_BYTES, "container.xml")?;
    let tree = Tree::parse(&data)?;
    tree.find(&["container", "rootfiles", "rootfile"])
        .filter(|node| node.attribute("media-type") == OPF_MEDIA_TYPE)
        .map(|node| node.attribute("full-path").to_owned())
        .filter(|path| !path.is_empty())
        .ok_or(NotSure::Damaged("container.xml names no OPF"))
}

/// Accepts obfuscated fonts, which leave the metadata and cover readable.
fn check_encryption<R: Read + Seek>(archive: &mut Archive<R>) -> Result<(), NotSure> {
    const FONT_OBFUSCATION: [&str; 2] = [
        "http://ns.adobe.com/pdf/enc#RC",
        "http://www.idpf.org/2008/embedding",
    ];

    #[derive(Default)]
    struct Algorithms {
        in_method: bool,
        protected: bool,
    }
    impl Handler for Algorithms {
        fn open(&mut self, name: &str) -> Result<(), NotSure> {
            self.in_method |= name == "EncryptionMethod";
            Ok(())
        }
        fn attribute(&mut self, name: &str, value: String) -> Result<(), NotSure> {
            if self.in_method && name == "Algorithm" {
                self.protected |= !FONT_OBFUSCATION.contains(&value.as_str());
            }
            Ok(())
        }
        fn close(&mut self, name: &str) -> Result<(), NotSure> {
            self.in_method &= name != "EncryptionMethod";
            Ok(())
        }
        fn text(&mut self, _: String) -> Result<(), NotSure> {
            Ok(())
        }
    }

    let Some(index) = archive.find("META-INF/encryption.xml") else {
        return Ok(());
    };
    let data = archive.read(index, MAX_XML_BYTES, "encryption.xml")?;
    let mut algorithms = Algorithms::default();
    xml::parse(&xml::decode(&data)?, false, &mut algorithms)?;
    if algorithms.protected {
        return Err(NotSure::Drm);
    }
    Ok(())
}

/// The plugin reads `#pages` from the first `.opf` in the ZIP, which it names to `unzip`
/// by the last word of its path. Any failure just means no page count.
fn calibre_pages<R: Read + Seek>(
    archive: &mut Archive<R>,
    opf_index: usize,
    opf: &[u8],
) -> Option<u32> {
    let listed = archive
        .entries()
        .iter()
        .find(|entry| entry.name.ends_with(b".opf"))?;
    let word = listed.name.rsplit(u8::is_ascii_whitespace).next()?.to_vec();
    let index = archive
        .entries()
        .iter()
        .position(|entry| entry.name == word)?;
    if index == opf_index {
        return pages::from_opf(opf);
    }
    pages::from_opf(&archive.read(index, MAX_XML_BYTES, "OPF").ok()?)
}

/// What became of one cover candidate.
enum Candidate {
    /// Missing or broken: try the next one.
    Rejected,
    /// crengine settles on it, whether or not it turns out to be a picture.
    Chosen(Option<Cover>),
    /// Too large: no cover, and the rest of the book stands.
    Refused,
}

fn try_cover<R: Read + Seek>(archive: &mut Archive<R>, path: &str) -> Result<Candidate, NotSure> {
    let Some(index) = find(archive, path)? else {
        return Ok(Candidate::Rejected);
    };
    let data = match archive.read(index, MAX_COVER_BYTES, "cover") {
        Err(NotSure::TooLarge(_)) => return Ok(Candidate::Refused),
        data => data?,
    };
    Ok(match image::inspect(&data) {
        Verdict::Image(kind) => Candidate::Chosen(Some(Cover { kind, data })),
        Verdict::Broken => Candidate::Rejected,
        Verdict::Unknown => Candidate::Chosen(None),
    })
}

/// Tries the declared covers, the image on the first page, then images named as covers.
fn find_cover<R: Read + Seek>(
    archive: &mut Archive<R>,
    base: &str,
    package: &opf::Package,
) -> Result<(Option<Cover>, bool), NotSure> {
    for href in &package.declared_covers {
        match try_cover(archive, &path::combine(base, href))? {
            Candidate::Chosen(cover) => return Ok((cover, false)),
            Candidate::Refused => return Ok((None, true)),
            Candidate::Rejected => {}
        }
    }
    if let Some(page) = &package.cover_page {
        match first_page_cover(archive, &path::combine(base, page))? {
            Candidate::Chosen(cover) => return Ok((cover, false)),
            Candidate::Refused => return Ok((None, true)),
            Candidate::Rejected => {}
        }
    }
    for href in &package.named_covers {
        match try_cover(archive, &path::combine(base, href))? {
            Candidate::Chosen(cover) => return Ok((cover, false)),
            Candidate::Refused => return Ok((None, true)),
            Candidate::Rejected => {}
        }
    }
    Ok((None, false))
}

fn first_page_cover<R: Read + Seek>(
    archive: &mut Archive<R>,
    page: &str,
) -> Result<Candidate, NotSure> {
    let Some(index) = find(archive, page)? else {
        return Ok(Candidate::Rejected);
    };
    if archive.entries()[index].size > MAX_COVER_PAGE_BYTES {
        return Ok(Candidate::Rejected);
    }
    let data = archive.read(index, MAX_COVER_PAGE_BYTES, "cover page")?;
    let Some(reference) = cover_page::image_reference(&data) else {
        return Ok(Candidate::Rejected);
    };
    let base = path::directory(page, "./");
    let mut image = path::combine(base, &reference);
    if find(archive, &image)?.is_none() {
        image = path::combine(base, &path::percent_decode(&reference));
    }
    try_cover(archive, &image)
}

/// Joins name and number as crengine does, then splits them as KOReader does, so that a
/// `#` in either behaves the same way.
fn series(name: &str, number: &str) -> (Option<String>, Option<f64>) {
    if name.is_empty() {
        return (None, None);
    }
    let joined = if number.is_empty() {
        name.to_owned()
    } else {
        format!("{name} #{number}")
    };
    if let Some((name, number)) = joined.rsplit_once(" #") {
        let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
        let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
        if !whole.is_empty() && digits(whole) && digits(fraction) {
            return (Some(name.to_owned()), number.parse().ok());
        }
    }
    (Some(joined), None)
}
