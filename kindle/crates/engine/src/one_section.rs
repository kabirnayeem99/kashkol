//! A document of one section of a book, ready before the whole of it is laid out.

use crate::{section, Document, Error, PageStyle, Result};
use std::path::Path;

/// The section to open alone
#[derive(Debug, Clone, Copy)]
pub enum WhichSection<'a> {
    /// Counted from 1
    Number(usize),
    /// The one a place is in, the first for an empty place
    Place(&'a str),
}

/// What a document from `open_section` holds
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OneSection {
    /// Counted from 1, of `count`
    pub number: usize,
    pub count: usize,
    pub first_page: u32,
    pub last_page: u32,
}

/// The number of the section a place or a link in the book is in, from 1.
pub fn section_of(place: &str) -> Option<usize> {
    match place.strip_prefix("#_doc_fragment_") {
        Some(rest) => {
            let end = rest.find(|c: char| !c.is_ascii_digit());
            let number: usize = rest[..end.unwrap_or(rest.len())].parse().ok()?;
            Some(number + 1)
        }
        None => section::of_place(place),
    }
}

impl Document {
    /// Only one section of the book, ready in a moment however large the book
    /// is, for the first opening, before the whole of it has been laid out and
    /// saved. Its pages look as they do in the whole book, and places in it are
    /// places in the whole book. None for books that have one section or are
    /// not plain EPUBs, and for very small and very large files: open them whole.
    ///
    /// `section()` says which pages are the section's; the others are empty.
    /// `turn` stops at its first and last page: open the next or the previous
    /// section there. Page numbers are not the whole book's, contents and search
    /// know only this section, and footnotes kept in other files are missing.
    pub fn open_section(
        path: &Path,
        style: &PageStyle,
        language: &str,
        dom_version: Option<u32>,
        which: WhichSection,
    ) -> Result<Option<Document>> {
        let Some(book) = section::Book::read(path) else {
            return Ok(None);
        };
        let number = match which {
            WhichSection::Number(number) => number,
            WhichSection::Place("") => 1,
            WhichSection::Place(place) => section::of_place(place).ok_or(Error::CannotOpen)?,
        };
        let count = book.sections();
        let Some(bytes) = number.checked_sub(1).and_then(|n| book.only(n)) else {
            return Ok(None);
        };
        let mut doc = Self::start(
            path,
            style,
            language,
            dom_version,
            None,
            Some((number, bytes)),
        )?;
        doc.section = Some((number, count));
        Ok(Some(doc))
    }

    /// The section of a document from `open_section`, and its pages in the
    /// current style
    pub fn section(&self) -> Option<OneSection> {
        let (number, count) = self.section?;
        let pages = self.page_count().ok()?;
        // The empty sections before it take no page of their own, those after
        // it one each
        let mut end = pages;
        if number < count {
            let mut low = 1;
            while low < end {
                let middle = (low + end) / 2;
                let at = section::of_place(&self.raw_place(middle).ok()?);
                match at.is_some_and(|n| n > number) {
                    true => end = middle,
                    false => low = middle + 1,
                }
            }
        }
        Some(OneSection {
            number,
            count,
            first_page: 0,
            last_page: end.saturating_sub(1),
        })
    }

    /// In a single section, the top of its first page is in an empty section
    /// before it: the start of the section itself is given instead
    pub(crate) fn own_place(&self, place: String) -> String {
        match self.section {
            Some((number, _)) if section::of_place(&place).is_some_and(|n| n < number) => {
                // In the form the book's other places have
                match place.starts_with("/body[1]") {
                    true => format!("/body[1]/DocFragment[{number}]/body[1].0"),
                    false => format!("/body/DocFragment[{number}]/body.0"),
                }
            }
            _ => place,
        }
    }
}
