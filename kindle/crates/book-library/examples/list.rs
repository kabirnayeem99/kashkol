//! Prints a listing, one tab-separated line per entry.
//!
//! `list [options] FOLDER`, with options named after KOReader's settings.

use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::ExitCode;

use book_library::{Kind, ListedStatus, MetadataFolder, Options, ReadingStatus, SortBy};

const SORTS: &[(&str, SortBy)] = &[
    ("strcoll", SortBy::Name),
    ("natural", SortBy::NaturalName),
    ("access", SortBy::LastRead),
    ("date", SortBy::DateModified),
    ("size", SortBy::Size),
    ("type", SortBy::Type),
    ("percent_unopened_first", SortBy::PercentUnopenedFirst),
    ("percent_unopened_last", SortBy::PercentUnopenedLast),
    ("percent_natural", SortBy::PercentFinishedLast),
    ("title", SortBy::Title),
    ("authors", SortBy::Authors),
    ("series", SortBy::Series),
    ("keywords", SortBy::Keywords),
    ("rating", SortBy::Rating),
];

fn parse() -> Option<(Options, PathBuf)> {
    let mut options = Options::default();
    let mut folder = None;
    let mut arguments = std::env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--sort") => {
                let name = arguments.next()?;
                options.sort = SORTS.iter().find(|(id, _)| name == *id)?.1;
            }
            Some("--reverse") => options.reverse = true,
            Some("--mixed") => options.mixed = true,
            Some("--flat") => options.flat = true,
            Some("--hidden") => options.show_hidden = true,
            Some("--unsupported") => options.show_unsupported = true,
            Some("--case-sensitive") => options.case_insensitive = false,
            Some("--details") => (options.with_stat, options.with_progress) = (true, true),
            Some("--unfinished") => {
                options.statuses = Some(vec![
                    ListedStatus::New,
                    ListedStatus::Marked(ReadingStatus::Reading),
                    ListedStatus::Marked(ReadingStatus::SetAside),
                ]);
            }
            Some("--metadata-folder") => {
                options.metadata_folder = match arguments.next()?.to_str()? {
                    "doc" => MetadataFolder::BesideBook,
                    "dir" => MetadataFolder::DataFolder,
                    "hash" => MetadataFolder::ContentHash,
                    _ => return None,
                };
            }
            Some("--data-dir") => options.data_folder = Some(arguments.next()?.into()),
            _ => folder = Some(argument.into()),
        }
    }
    Some((options, folder?))
}

fn run(options: &Options, folder: &std::path::Path) -> io::Result<()> {
    let listing = book_library::list(folder, options)?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    for entry in &listing.items {
        let kind = match entry.kind {
            Kind::Folder => "folder",
            Kind::Book => "book",
        };
        write!(out, "{kind}\t{}\t", u8::from(entry.opened))?;
        if let Some(percent) = entry.percent {
            write!(out, "{percent}")?;
        }
        write!(out, "\t")?;
        if let Some(status) = entry.status {
            match status {
                // The name the output has always had
                ListedStatus::Marked(ReadingStatus::SetAside) => write!(out, "OnHold")?,
                ListedStatus::Marked(word) => write!(out, "{word:?}")?,
                _ => write!(out, "{status:?}")?,
            }
        }
        write!(out, "\t")?;
        if let Some(d) = entry.dates {
            write!(out, "{} {} {}", d.size, d.modified, d.accessed)?;
        }
        write!(out, "\t")?;
        out.write_all(listing.path(entry).as_os_str().as_bytes())?;
        writeln!(out)?;
    }
    out.flush()
}

fn main() -> ExitCode {
    let Some((options, folder)) = parse() else {
        eprintln!("usage: list [--sort ID] [--reverse] [--mixed] [--flat] ... FOLDER");
        return ExitCode::from(2);
    };
    match run(&options, &folder) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("list: {error}");
            ExitCode::FAILURE
        }
    }
}
