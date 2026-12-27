//! For databases that are not the library's own

use crate::Result;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

/// Also takes in what its journal still holds
pub fn check_database(path: &Path) -> std::result::Result<(), String> {
    let check = || -> rusqlite::Result<String> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
    };
    match check().map_err(|e| e.to_string())? {
        verdict if verdict == "ok" => Ok(()),
        verdict => Err(verdict),
    }
}

/// As part of a file name, such as `2026-01-31 18.05.09`
pub fn local_time() -> Result<String> {
    let db = Connection::open_in_memory()?;
    Ok(db.query_row(
        "SELECT strftime('%Y-%m-%d %H.%M.%S', 'now', 'localtime')",
        [],
        |r| r.get(0),
    )?)
}
