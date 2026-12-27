//! Prints what `book-meta` reads from each file, as one line of JSON per file.
//!
//! Usage: `bookmeta [--covers DIRECTORY] FILE...`. With `--covers`, the cover of the
//! n-th file is written to `DIRECTORY/n`.

use std::env;
use std::fmt::Write;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::Instant;

use book_meta::{Book, read_file};

fn main() -> io::Result<()> {
    let mut arguments = env::args_os().skip(1).peekable();
    let covers = match arguments.next_if(|argument| argument == "--covers") {
        Some(_) => arguments.next().map(PathBuf::from),
        None => None,
    };
    for (number, path) in arguments.map(PathBuf::from).enumerate() {
        let start = Instant::now();
        let result = read_file(&path);
        let microseconds = start.elapsed().as_micros();
        let mut line = String::from("{");
        field(&mut line, "file", Some(&path.to_string_lossy()));
        match result {
            Ok(book) => {
                if let (Some(directory), Some(cover)) = (&covers, &book.cover) {
                    fs::write(directory.join(number.to_string()), &cover.data)?;
                }
                describe(&mut line, &book);
            }
            Err(why) => field(&mut line, "not_sure", Some(&why.to_string())),
        }
        println!("{line}\"microseconds\":{microseconds}}}");
    }
    Ok(())
}

fn describe(line: &mut String, book: &Book) {
    field(line, "title", book.title.as_deref());
    field(line, "authors", book.authors.as_deref());
    field(line, "series", book.series.as_deref());
    number(line, "series_index", book.series_index);
    field(line, "language", book.language.as_deref());
    field(line, "keywords", book.keywords.as_deref());
    field(line, "description", book.description.as_deref());
    field(line, "identifiers", book.identifiers.as_deref());
    number(line, "pages", book.pages.map(f64::from));
    let cover = book.cover.as_ref();
    field(
        line,
        "cover_type",
        cover.map(|cover| cover.kind.mime_type()),
    );
    number(
        line,
        "cover_bytes",
        cover.map(|cover| cover.data.len() as f64),
    );
}

fn number(line: &mut String, name: &str, value: Option<f64>) {
    match value.filter(|value| value.is_finite()) {
        Some(value) => *line += &format!("\"{name}\":{value},"),
        None => *line += &format!("\"{name}\":null,"),
    }
}

fn field(line: &mut String, name: &str, value: Option<&str>) {
    let Some(value) = value else {
        *line += &format!("\"{name}\":null,");
        return;
    };
    *line += &format!("\"{name}\":\"");
    for c in value.chars() {
        match c {
            '"' | '\\' => line.extend(['\\', c]),
            // Writing to a String cannot fail.
            c if c < ' ' => _ = write!(line, "\\u{:04x}", u32::from(c)),
            c => line.push(c),
        }
    }
    *line += "\",";
}
