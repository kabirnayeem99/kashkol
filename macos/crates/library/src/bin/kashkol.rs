use clap::{Args, Parser, Subcommand, ValueEnum};
use kashkol_library::{
    shown_percent, Book, CustomValue, DetailsChange, Error, HalfStars, ImportOptions, ImportPhase,
    Library, Progress, ReadingStatus, SearchQuery, SortBy,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::{self, ErrorKind, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "kashkol", version, about = "A small book library")]
struct Cli {
    /// The library folder
    #[arg(
        short,
        long,
        global = true,
        env = "KASHKOL_LIBRARY",
        default_value = "."
    )]
    library: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Make the library folder into a library
    Init,
    /// Copy everything from a calibre library, which is only read
    ImportCalibre {
        calibre: PathBuf,
        /// Also copy the ORIGINAL_* backups calibre made when converting
        #[arg(long)]
        include_originals: bool,
        /// Bring back books deleted here after an earlier import
        #[arg(long)]
        include_deleted: bool,
        #[arg(long)]
        json: bool,
    },
    /// Copy book files into the library
    Add {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Find new, renamed and missing files
    #[command(name = "rescan")]
    Scan {
        #[arg(long)]
        json: bool,
    },
    /// List all books
    List(ListArgs),
    /// Find books, e.g. `dune author:herbert tag:"science fiction"`
    Search {
        #[arg(required = true)]
        query: Vec<String>,
        #[command(flatten)]
        list: ListArgs,
    },
    /// Show everything about a book
    Show {
        id: i64,
        #[arg(long)]
        json: bool,
    },
    /// Change metadata, an empty value clears it
    Set(Box<SetArgs>),
    /// Move books to the trash inside the library
    Delete {
        #[arg(required = true)]
        ids: Vec<i64>,
    },
}

#[derive(Args)]
struct ListArgs {
    #[arg(long, value_enum, default_value = "title")]
    sort: Sort,
    #[arg(long)]
    descending: bool,
    #[arg(long, default_value_t = 0)]
    offset: u32,
    #[arg(long)]
    limit: Option<u32>,
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Sort {
    Title,
    Author,
    Series,
    Added,
    Modified,
    Pubdate,
    Rating,
    LastRead,
    Percent,
    Pages,
}

#[derive(Clone, Copy, ValueEnum)]
enum Status {
    Unread,
    Reading,
    Finished,
    #[value(name = "on-hold")]
    SetAside,
}

#[derive(Args)]
struct SetArgs {
    id: i64,
    #[arg(long)]
    title: Option<String>,
    /// Repeat for several, replaces all
    #[arg(long = "author")]
    authors: Option<Vec<String>>,
    /// Repeat for several, replaces all
    #[arg(long = "tag")]
    tags: Option<Vec<String>>,
    #[arg(long)]
    series: Option<String>,
    #[arg(long)]
    series_index: Option<f64>,
    /// In half stars, 1 to 10
    #[arg(long)]
    rating: Option<u8>,
    #[arg(long)]
    publisher: Option<String>,
    /// YYYY, YYYY-MM or YYYY-MM-DD
    #[arg(long)]
    pubdate: Option<String>,
    /// Repeat for several, replaces all
    #[arg(long = "language")]
    languages: Option<Vec<String>>,
    #[arg(long)]
    description: Option<String>,
    /// type=value, repeat for several, replaces all
    #[arg(long = "identifier", value_parser = pair)]
    identifiers: Option<Vec<(String, String)>>,
    /// An image file
    #[arg(long)]
    cover: Option<PathBuf>,
    /// label=value, the value as in `show --json` or empty to clear it
    #[arg(long = "custom", value_parser = pair)]
    custom: Vec<(String, String)>,
    #[arg(long, value_enum)]
    status: Option<Status>,
    /// How much was read, 0 to 100
    #[arg(long)]
    percent: Option<f64>,
}

fn pair(text: &str) -> Result<(String, String), String> {
    text.split_once('=')
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .ok_or_else(|| "expected name=value".to_owned())
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error(transparent)]
    Library(#[from] Error),
    #[error("could not write the output: {0}")]
    Output(#[from] io::Error),
    #[error("could not write JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("could not read {0}: {1}")]
    Input(PathBuf, io::Error),
    #[error("custom value for {0}: {1}")]
    CustomValue(String, serde_json::Error),
    #[error("{0} of {1} failed")]
    Partly(usize, usize),
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        // Such as `kashkol list | head`
        Err(CliError::Output(e)) if e.kind() == ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(io::stderr(), "kashkol: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), CliError> {
    let mut out = io::stdout().lock();
    if let Command::Init = cli.command {
        let library = Library::create(cli.library)?;
        writeln!(out, "Made a library in {}", library.folder().display())?;
        return Ok(());
    }
    let library = Library::open(cli.library)?;
    match cli.command {
        Command::Init => {}
        Command::ImportCalibre {
            calibre,
            include_originals,
            include_deleted,
            json,
        } => {
            let options = ImportOptions {
                calibre_backup_formats: include_originals,
                include_deleted,
            };
            import(&library, calibre, options, json, &mut out)?;
        }
        Command::Add { files, json } => add(&library, files, json, &mut out)?,
        Command::Scan { json } => scan(&library, json, &mut out)?,
        Command::List(args) => list(&library, String::new(), args, &mut out)?,
        Command::Search { query, list: args } => list(&library, joined(&query), args, &mut out)?,
        Command::Show { id, json } => show(&library, id, json, &mut out)?,
        Command::Set(args) => {
            let book = set(&library, *args)?;
            print_line(&mut out, &book)?;
        }
        Command::Delete { ids } => {
            for id in ids {
                let deleted = library.delete(id)?;
                let folder = deleted.trash_folder.display();
                writeln!(out, "Moved {} to {folder}", deleted.title)?;
            }
        }
    }
    Ok(())
}

/// The shell has eaten the quotes of `author:"two words"`, so an argument with
/// spaces gets them back. One argument alone is taken as the whole query.
fn joined(args: &[String]) -> String {
    if let [one] = args {
        return one.clone();
    }
    let quoted = args.iter().map(|arg| {
        if !arg.contains(char::is_whitespace) || arg.contains('"') {
            return arg.clone();
        }
        match arg.split_once(':') {
            Some((prefix, value)) if !prefix.contains(char::is_whitespace) => {
                format!("{prefix}:\"{value}\"")
            }
            _ => format!("\"{arg}\""),
        }
    });
    quoted.collect::<Vec<_>>().join(" ")
}

fn print_json(out: &mut impl Write, value: &impl Serialize) -> Result<(), CliError> {
    let text = serde_json::to_string_pretty(value)?;
    writeln!(out, "{text}")?;
    Ok(())
}

fn print_line(out: &mut impl Write, book: &Book) -> io::Result<()> {
    let formats: Vec<&str> = book.files.iter().map(|f| f.format.as_str()).collect();
    writeln!(
        out,
        "{}\t{}\t{}\t{}",
        book.id,
        book.title,
        book.authors.join(" & "),
        formats.join(",")
    )
}

fn import(
    library: &Library,
    calibre: PathBuf,
    options: ImportOptions,
    json: bool,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let show_progress = io::stderr().is_terminal();
    let report = library.import_calibre(
        calibre,
        options,
        Box::new(move |p| {
            if show_progress && p.phase == ImportPhase::CopyingBooks {
                let _ = write!(io::stderr(), "\r{} of {}", p.done, p.total);
                if p.done == p.total {
                    let _ = writeln!(io::stderr());
                }
            }
            true
        }),
    )?;
    if json {
        return print_json(out, &report);
    }
    writeln!(
        out,
        "{} in calibre: {} imported, {} imported before, {} matched with books here",
        plurals::counted(report.books_found as u64, "book"),
        report.books_imported,
        report.books_already_imported,
        report.books_matched
    )?;
    writeln!(
        out,
        "{}, {} and {}",
        plurals::counted(report.files_copied as u64, "file"),
        plurals::counted(report.covers_copied as u64, "cover"),
        plurals::counted(report.custom_columns as u64, "custom column")
    )?;
    if !report.skipped.is_empty() {
        writeln!(out, "Skipped:")?;
    }
    for item in &report.skipped {
        let format = item.format.as_deref().unwrap_or("-");
        writeln!(
            out,
            "  {}\t{}\t{format}\t{}",
            item.calibre_id, item.title, item.reason
        )?;
    }
    Ok(())
}

fn add(
    library: &Library,
    files: Vec<PathBuf>,
    json: bool,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let total = files.len();
    let mut outcomes = Vec::new();
    for file in files {
        match library.add(file) {
            Ok(outcome) => outcomes.push(outcome),
            Err(e) => writeln!(io::stderr(), "kashkol: {e}")?,
        }
    }
    if json {
        print_json(out, &outcomes)?;
    } else {
        for outcome in &outcomes {
            writeln!(
                out,
                "{}\t{:?}\t{}",
                outcome.book_id, outcome.kind, outcome.file_name
            )?;
            if let Some(warning) = &outcome.warning {
                writeln!(out, "\t{warning}")?;
            }
        }
    }
    match total - outcomes.len() {
        0 => Ok(()),
        failed => Err(CliError::Partly(failed, total)),
    }
}

fn scan(library: &Library, json: bool, out: &mut impl Write) -> Result<(), CliError> {
    let report = library.scan()?;
    if json {
        return print_json(out, &report);
    }
    writeln!(out, "{} unchanged", report.unchanged)?;
    for book in &report.adopted {
        writeln!(out, "new\t{}", book.file_name)?;
        if let Some(warning) = &book.warning {
            writeln!(out, "\t{warning}")?;
        }
    }
    for (old, new) in &report.renamed {
        writeln!(out, "renamed\t{old}\t{new}")?;
    }
    for (label, names) in [
        ("changed", &report.changed),
        ("returned", &report.returned),
        ("missing", &report.missing),
        ("ignored", &report.ignored),
    ] {
        for name in names {
            writeln!(out, "{label}\t{name}")?;
        }
    }
    for (label, problems) in [
        ("duplicate", &report.duplicates),
        ("problem", &report.problems),
    ] {
        for problem in problems {
            writeln!(out, "{label}\t{}\t{}", problem.file_name, problem.reason)?;
        }
    }
    Ok(())
}

fn list(
    library: &Library,
    text: String,
    args: ListArgs,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let page = library.search(SearchQuery {
        text,
        sort: match args.sort {
            Sort::Title => SortBy::Title,
            Sort::Author => SortBy::Author,
            Sort::Series => SortBy::Series,
            Sort::Added => SortBy::Added,
            Sort::Modified => SortBy::Modified,
            Sort::Pubdate => SortBy::Pubdate,
            Sort::Rating => SortBy::Rating,
            Sort::LastRead => SortBy::LastRead,
            Sort::Percent => SortBy::Progress,
            Sort::Pages => SortBy::Pages,
        },
        descending: args.descending,
        offset: args.offset,
        limit: args.limit,
    })?;
    if args.json {
        return print_json(out, &page);
    }
    for book in &page.books {
        print_line(out, book)?;
    }
    Ok(())
}

/// The word printed for a status, which scripts may read
fn status_word(status: ReadingStatus) -> String {
    format!("{status:?}").replace("SetAside", "OnHold")
}

fn show(library: &Library, id: i64, json: bool, out: &mut impl Write) -> Result<(), CliError> {
    let book = library.book(id)?;
    let highlights = library.highlights(id)?;
    if json {
        let all = serde_json::json!({ "book": book, "highlights": highlights });
        return print_json(out, &all);
    }
    let mut field = |name: &str, value: String| -> io::Result<()> {
        if value.is_empty() {
            return Ok(());
        }
        writeln!(out, "{name:<12} {value}")
    };
    field("title", book.title)?;
    field("authors", book.authors.join(" & "))?;
    let index = book
        .series_index
        .map(|i| format!(" [{}]", kashkol_library::series_number(i)));
    field(
        "series",
        book.series
            .map(|s| s + &index.unwrap_or_default())
            .unwrap_or_default(),
    )?;
    field("tags", book.tags.join(", "))?;
    let rating = book
        .rating_half_stars
        .map(|r| format!("{} of 5", r.stars()));
    field("rating", rating.unwrap_or_default())?;
    field("publisher", book.publisher.unwrap_or_default())?;
    field("published", book.pubdate.unwrap_or_default())?;
    field("languages", book.languages.join(", "))?;
    field(
        "pages",
        book.pages.map(|p| p.to_string()).unwrap_or_default(),
    )?;
    field(
        "words",
        book.words.map(|w| w.to_string()).unwrap_or_default(),
    )?;
    for (kind, value) in &book.identifiers {
        field(kind, value.clone())?;
    }
    for (label, value) in &book.custom {
        field(label, serde_json::to_string(value)?)?;
    }
    let progress = book
        .reading
        .progress
        .map(|p| format!(", {}%", shown_percent(p)));
    field(
        "reading",
        format!(
            "{}{}",
            status_word(book.reading.status),
            progress.unwrap_or_default()
        ),
    )?;
    field("review", book.reading.review.unwrap_or_default())?;
    if let Some(cover) = book.cover {
        field("cover", cover.display().to_string())?;
    }
    for file in &book.files {
        let missing = if file.missing { " (missing)" } else { "" };
        field("file", format!("{}{missing}", file.path.display()))?;
    }
    for highlight in highlights {
        field("highlight", highlight.text)?;
    }
    field("description", book.description.unwrap_or_default())?;
    Ok(())
}

fn set(library: &Library, args: SetArgs) -> Result<Book, CliError> {
    let id = args.id;
    let cover = args
        .cover
        .map(|path| std::fs::read(&path).map_err(|e| CliError::Input(path, e)))
        .transpose()?;
    let custom = args
        .custom
        .into_iter()
        .map(|(label, json)| {
            let value = (!json.is_empty())
                .then(|| serde_json::from_str::<CustomValue>(&json))
                .transpose()
                .map_err(|e| CliError::CustomValue(label.clone(), e))?;
            Ok((label, value))
        })
        .collect::<Result<Vec<_>, CliError>>()?;

    let mut book = library.update(
        id,
        DetailsChange {
            title: args.title,
            authors: args.authors,
            tags: args.tags,
            series: args.series,
            series_index: args.series_index,
            rating_half_stars: args.rating.map(HalfStars),
            publisher: args.publisher,
            pubdate: args.pubdate,
            languages: args.languages,
            description: args.description,
            identifiers: args
                .identifiers
                .map(|all| all.into_iter().collect::<BTreeMap<_, _>>()),
        },
    )?;
    if let Some(image) = cover {
        book = library.set_cover(id, Some(image))?;
    }
    for (label, value) in custom {
        book = library.set_custom_value(id, label, value)?;
    }
    if args.status.is_some() || args.percent.is_some() {
        let mut state = book.reading;
        if let Some(status) = args.status {
            state.status = match status {
                Status::Unread => ReadingStatus::Unread,
                Status::Reading => ReadingStatus::Reading,
                Status::Finished => ReadingStatus::Finished,
                Status::SetAside => ReadingStatus::SetAside,
            };
        }
        state.progress = args.percent.map(Progress).or(state.progress);
        book = library.set_reading_summary(id, state)?;
    }
    Ok(book)
}
