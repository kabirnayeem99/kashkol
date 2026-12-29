//! Writes the library's covers and details into its EPUB files. Without
//! `--write` it only lists what would change.

use kashkol_core::BookTools;
use kashkol_library::Library;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: kashkol-write-details <library folder> [--write] [--book ID]...";

fn run() -> Result<bool, String> {
    let mut args = std::env::args_os().skip(1);
    let mut folder = None;
    let mut write = false;
    let mut ids = Vec::new();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--write") => write = true,
            Some("--book") => {
                let id = args.next().and_then(|v| v.to_str()?.parse::<i64>().ok());
                ids.push(id.ok_or(USAGE)?);
            }
            Some(a) if a.starts_with('-') => return Err(USAGE.into()),
            _ if folder.is_none() => folder = Some(PathBuf::from(arg)),
            _ => return Err(USAGE.into()),
        }
    }
    let library = Library::open(folder.ok_or(USAGE)?).map_err(|e| e.to_string())?;
    let tools = BookTools::new(library);

    let (mut changed, mut unchanged, mut failed, mut without) = (0u32, 0u32, 0u32, 0u32);
    let mut bytes = 0u64;
    let mut show = |id: i64, title: &str, result: kashkol_core::Result<_>| match result {
        Ok(Some(book)) => {
            let book: kashkol_core::WrittenDetails = book;
            if book.changes.is_empty() {
                unchanged += 1;
            } else {
                changed += 1;
                bytes += book.original_bytes;
            }
            if !book.changes.is_empty() || !book.warnings.is_empty() {
                println!("#{id} {title}");
                for change in &book.changes {
                    println!("  {change}");
                }
                for warning in &book.warnings {
                    println!("  warning: {warning}");
                }
            }
        }
        Ok(None) => without += 1,
        Err(e) => {
            failed += 1;
            println!("#{id} {title}\n  left alone: {e}");
        }
    };
    if ids.is_empty() {
        tools
            .write_all_details(write, |book, result| show(book.id, &book.title, result))
            .map_err(|e| e.to_string())?;
    } else {
        for id in ids {
            let result = tools.write_details_into_book(id, write);
            let title = match &result {
                Ok(Some(book)) => book.title.clone(),
                _ => String::new(),
            };
            show(id, &title, result);
        }
    }

    let done = if write { "changed" } else { "would change" };
    println!(
        "\n{done}: {changed}, already right: {unchanged}, left alone: {failed}, without an EPUB: {without}"
    );
    println!(
        "first originals {}: {} MB",
        if write { "kept" } else { "to be kept" },
        bytes.div_ceil(1_000_000)
    );
    if !write && changed > 0 {
        println!("Nothing was written. Run again with --write to write.");
    }
    Ok(failed == 0)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}
