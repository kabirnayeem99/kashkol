use crate::error::{Error, IoContext, Result};
use crate::fsops::{exists, Stamp};
use rusqlite::Connection;
use std::fs;
use std::path::Path;
use std::time::Duration;
use tempfile::TempDir;

const COMPANIONS: [&str; 3] = ["", "-wal", "-journal"];
const ATTEMPTS: u32 = 10;

pub(super) struct Snapshot {
    pub conn: Connection,
    _dir: TempDir,
}

pub(super) fn take(calibre: &Path) -> Result<Snapshot> {
    if !calibre.join("metadata.db").is_file() {
        return Err(Error::NotACalibreLibrary(calibre.to_owned()));
    }
    let mut problem = "it is changing all the time".to_owned();
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(200));
        }
        let before = stamps(calibre)?;
        let dir = tempfile::tempdir().context("create", &std::env::temp_dir())?;
        let mut complete = true;
        for (name, stamp) in &before {
            if stamp.is_some() {
                let from = calibre.join(name);
                match fs::copy(&from, dir.path().join(name)) {
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => complete = false,
                    Err(e) => return Err(e).context("copy", &from),
                }
            }
        }
        if !complete || stamps(calibre)? != before {
            continue;
        }
        match open(&dir.path().join("metadata.db")) {
            Ok(conn) => return Ok(Snapshot { conn, _dir: dir }),
            Err(e) => problem = e,
        }
    }
    Err(Error::Calibre(problem))
}

fn stamps(calibre: &Path) -> Result<Vec<(String, Option<Stamp>)>> {
    COMPANIONS
        .iter()
        .map(|suffix| {
            let name = format!("metadata.db{suffix}");
            let path = calibre.join(&name);
            let stamp = if exists(&path)? {
                Stamp::of(&path).ok()
            } else {
                None
            };
            Ok((name, stamp))
        })
        .collect()
}

fn open(copy: &Path) -> std::result::Result<Connection, String> {
    let conn = Connection::open(copy).map_err(|e| e.to_string())?;
    let verdict: String = conn
        .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if verdict == "ok" {
        Ok(conn)
    } else {
        Err(verdict)
    }
}
