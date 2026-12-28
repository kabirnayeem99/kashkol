//! The files of books, here and as they were sent to e-readers, so that a copy
//! on an e-reader can be told from other books

use crate::error::Result;
use crate::library::Library;
use crate::store;
use rusqlite::params;
use std::path::PathBuf;

/// A file that was sent to an e-reader
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentCopy {
    pub book_id: i64,
    /// From the e-reader's folder for books
    pub path: String,
    /// KOReader's partial MD5 of what was sent
    pub md5: String,
}

impl Library {
    pub fn remember_sent(&self, copy: &SentCopy) -> Result<()> {
        let _lock = self.lock()?;
        self.write(|tx| {
            store::read_metadata(tx, copy.book_id)?;
            tx.execute(
                "INSERT OR IGNORE INTO sent_files (book_id, path, md5) VALUES (?1, ?2, ?3)",
                params![copy.book_id, copy.path, copy.md5],
            )?;
            Ok(())
        })
    }

    pub fn sent_copies(&self) -> Result<Vec<SentCopy>> {
        let rows = self
            .db()
            .prepare_cached("SELECT book_id, path, md5 FROM sent_files")?
            .query_map([], |r| {
                Ok(SentCopy {
                    book_id: r.get(0)?,
                    path: r.get(1)?,
                    md5: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Every file of every book that is there
    pub fn book_files(&self) -> Result<Vec<(i64, PathBuf)>> {
        let rows = self
            .db()
            .prepare_cached("SELECT book_id, name FROM files WHERE missing = 0")?
            .query_map([], |r| {
                Ok((r.get(0)?, self.root().join(r.get::<_, String>(1)?)))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
}
