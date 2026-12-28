//! Highlights as plain text or Markdown, one book at a time, so that a whole
//! library needs no more memory than its largest book.

use crate::error::{IoContext, Result};
use crate::safe::{self, Existing};
use crate::{Highlight, ReadingRecord, RecordFolders};
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Markdown,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Text => "txt",
            Format::Markdown => "md",
        }
    }
}

#[derive(Debug, Default)]
pub struct Exported {
    pub books: usize,
    pub highlights: usize,
    /// Books whose highlights could not be read
    pub failed: Vec<String>,
}

/// A name for the export of one book that FAT accepts, as KOReader makes them
pub fn file_name(title: &str, format: Format) -> String {
    const MAX_BYTES: usize = 200;
    let mut name: String = title
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let mut end = name.len().min(MAX_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name.truncate(end);
    let name = name.trim_start().trim_end_matches(['.', ' ']);
    let name = if name.is_empty() { "highlights" } else { name };
    format!("{name}.{}", format.extension())
}

/// Title and authors, from what KOReader saved or else the file name
pub fn title_and_authors(book: &ReadingRecord) -> (String, String) {
    let props = book.table().table("doc_props");
    let prop = |name| {
        props
            .and_then(|p| p.str(name))
            .map(|s| s.trim().replace('\n', ", "))
            .filter(|s| !s.is_empty())
    };
    let title = prop("title").unwrap_or_else(|| {
        Path::new(book.path())
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
    });
    (title, prop("authors").unwrap_or_default())
}

/// Nothing is written for a book without highlights. Returns how many.
pub fn write_book(book: &ReadingRecord, format: Format, out: &mut impl Write) -> io::Result<usize> {
    let highlights = book.highlights();
    if highlights.is_empty() {
        return Ok(0);
    }
    let (title, authors) = title_and_authors(book);
    match format {
        Format::Markdown => writeln!(out, "# {}\n", escape(&title))?,
        Format::Text => writeln!(out, "{title}")?,
    }
    if !authors.is_empty() {
        match format {
            Format::Markdown => writeln!(out, "*{}*\n", escape(&authors))?,
            Format::Text => writeln!(out, "{authors}")?,
        }
    }
    if format == Format::Text {
        writeln!(out)?;
    }
    let mut chapter = None;
    for h in &highlights {
        if h.chapter != chapter {
            chapter.clone_from(&h.chapter);
            if let Some(chapter) = &chapter {
                match format {
                    Format::Markdown => writeln!(out, "## {}\n", escape(chapter))?,
                    Format::Text => writeln!(out, "== {chapter} ==\n")?,
                }
            }
        }
        write_highlight(h, format, out)?;
    }
    Ok(highlights.len())
}

fn write_highlight(h: &Highlight, format: Format, out: &mut impl Write) -> io::Result<()> {
    for line in h.text.lines() {
        match format {
            Format::Markdown => writeln!(out, "> {}", escape(line))?,
            Format::Text => writeln!(out, "{line}")?,
        }
    }
    if let Some(note) = &h.note {
        writeln!(out)?;
        for line in note.lines() {
            match format {
                Format::Markdown => writeln!(out, "{}", escape(line))?,
                Format::Text => writeln!(out, "Note: {line}")?,
            }
        }
    }
    let mut about = Vec::new();
    if let Some(page) = h.page {
        about.push(format!("page {page}"));
    }
    if let Some(created) = &h.created {
        about.push(created.clone());
    }
    if !about.is_empty() {
        writeln!(out, "\n— {}", about.join(", "))?;
    }
    writeln!(out)
}

/// Keeps a book's words from being read as Markdown or HTML
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        let starts_block = i == 0 && matches!(c, '#' | '-' | '+' | '>' | '=');
        // "1." at the start of a line would become a list
        let numbered = c == '.' && i > 0 && text[..i].bytes().all(|b| b.is_ascii_digit());
        if starts_block || numbered || matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// One file for one book. Nothing is made if it has no highlights.
pub fn book_to_file(book: &ReadingRecord, format: Format, path: &Path) -> Result<usize> {
    let count = book.highlights().len();
    if count > 0 {
        to_file(path, |out| write_book(book, format, out).map(drop))?;
    }
    Ok(count)
}

/// One file for all the books at these paths
pub fn all_to_file<'a>(
    folders: &RecordFolders,
    books: impl IntoIterator<Item = &'a str>,
    format: Format,
    path: &Path,
) -> Result<Exported> {
    let mut done = Exported::default();
    to_file(path, |out| {
        for book in books {
            match folders.open(book) {
                Ok(book) => {
                    let count = write_book(&book, format, out)?;
                    done.books += usize::from(count > 0);
                    done.highlights += count;
                }
                Err(_) => done.failed.push(book.to_owned()),
            }
        }
        Ok(())
    })?;
    Ok(done)
}

fn to_file(
    path: &Path,
    fill: impl FnOnce(&mut BufWriter<&mut File>) -> io::Result<()>,
) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).context("create", folder)?;
    }
    safe::write_with(path, Existing::Replace, |file| {
        let mut out = BufWriter::new(file);
        fill(&mut out)?;
        out.flush()
    })
}
