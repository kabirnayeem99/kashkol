//! Finds and reads KOReader's records over the connection

use super::connection::quote;
use super::SshDevice;
use crate::ereader_folder::disk_of;
use crate::kashkol::{self, KashkolRecord};
use crate::records::{self, Record, Stored, SAMPLES_KIB, SAMPLE_BYTES};
use crate::sidecar::sidecar_path;
use crate::{Error, Result};
use reading_records::store_layout::{HISTORY, IMPORTED_MARK, RECORDS, STORE_ON_DISK};
use std::collections::{HashMap, HashSet};

impl SshDevice {
    /// When each file was last changed, None for those that are not there
    pub(super) fn times(&self, paths: &[String]) -> Result<Vec<Option<i64>>> {
        let list: String = paths.iter().map(|path| format!("{path}\n")).collect();
        let ans = self.run(
            "while IFS= read -r f; do stat -c %Y \"$f\" 2>/dev/null || echo -; done",
            list.as_bytes(),
        )?;
        let ans = String::from_utf8_lossy(&ans);
        let mut lines = ans.lines();
        Ok(paths
            .iter()
            .map(|_| lines.next().and_then(|line| line.trim().parse().ok()))
            .collect())
    }

    pub(super) fn kashkol_records_of(&self, paths: &[&str]) -> Result<Vec<Option<KashkolRecord>>> {
        let none = vec![None; paths.len()];
        // Kashkol runs on Kindles only
        if self.info.name != "Kindle" || self.koreader.is_empty() {
            return Ok(none);
        }
        let disk = disk_of(&self.koreader);
        let store = format!("{disk}/{STORE_ON_DISK}");
        let done = format!("{store}/{IMPORTED_MARK}");
        let history = format!("{store}/{HISTORY}");
        let theirs = format!("{}/history.lua", self.koreader);
        let own: Vec<String> = paths
            .iter()
            .map(|path| {
                let full = format!("{}/{path}", self.folder);
                format!(
                    "{store}/{RECORDS}{}",
                    sidecar_path(&kashkol::one_path_for_kindle_disk(&full))
                )
            })
            .collect();
        let mut asked = vec![done.clone()];
        asked.extend(own.iter().cloned());
        let times = self.times(&asked)?;
        let Some(imported) = times[0] else {
            return Ok(none);
        };
        if times[1..].iter().all(Option::is_none) {
            return Ok(none);
        }
        let other_times: Vec<Option<i64>> = self
            .records(paths)?
            .into_iter()
            .map(|record| record.ok().flatten().map(|r| r.modified))
            .collect();
        let mut wanted: Vec<&str> = vec![&done, &history, &theirs];
        wanted.extend(
            own.iter()
                .zip(&times[1..])
                .filter(|(_, time)| time.is_some())
                .map(|(path, _)| path.as_str()),
        );
        let mut contents = self.cat(&wanted)?.into_iter();
        let mut next = || contents.next().flatten().unwrap_or_default();
        if !kashkol::is_store_ready(&next()) {
            return Ok(none);
        }
        let (history, theirs) = (
            kashkol::last_opened_times(&next()),
            kashkol::last_opened_times(&next()),
        );
        Ok(paths
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let modified = times[i + 1]?;
                // A file that is damaged or half written says nothing
                let sidecar = kashkol::parse_record(&next()).ok()?;
                let full = format!("{}/{path}", self.folder);
                let full = kashkol::one_path_for_kindle_disk(&full);
                let newer = kashkol::is_newer(
                    (history.get(full.as_ref()).copied(), modified),
                    (theirs.get(full.as_ref()).copied(), other_times[i]),
                );
                Some(KashkolRecord {
                    sidecar,
                    newer,
                    imported,
                })
            })
            .collect())
    }

    /// What calibre and Kashkol wrote about books that came by Wi-Fi
    pub(super) fn calibre_list(&self) -> Result<HashMap<String, serde_json::Value>> {
        let ans = self.run(
            &format!(
                "cd {} && cat metadata.calibre 2>/dev/null || cat .metadata.calibre 2>/dev/null; true",
                quote(&self.folder)
            ),
            &[],
        )?;
        let list: Vec<serde_json::Value> = serde_json::from_slice(&ans).unwrap_or_default();
        Ok(list
            .into_iter()
            .filter_map(|b| Some((b.get("lpath")?.as_str()?.to_owned(), b)))
            .collect())
    }

    /// The files with records of books in the folder for books, wherever
    /// KOReader can keep them
    fn record_files(&self) -> Result<HashSet<String>> {
        let folders = [
            format!("{}/", self.folder),
            format!("{}/{}{}/", self.koreader, records::BY_PATH, self.folder),
            format!("{}/{}/", self.koreader, records::BY_HASH),
        ];
        let folders: Vec<String> = folders.iter().map(|f| quote(f)).collect();
        let ans = self.run(
            &format!(
                "find {} -type f \\( -name 'metadata.*.lua' -o -name 'metadata.*.lua.old' \\) \
                 2>/dev/null; true",
                folders.join(" ")
            ),
            &[],
        )?;
        // The folder for books is given with the / it may not need
        Ok(String::from_utf8_lossy(&ans)
            .lines()
            .map(|path| path.replace("//", "/"))
            .collect())
    }

    /// The record KOReader would open of each of these books
    pub(super) fn records(&self, paths: &[&str]) -> Result<Vec<Result<Option<Record>>>> {
        // Anew each time, as books are read while the connection is open
        let there = self.record_files()?;
        let books: Vec<String> = paths
            .iter()
            .map(|path| format!("{}/{path}", self.folder))
            .collect();
        let by_hash = format!("{}/{}/", self.koreader, records::BY_HASH);
        // Only then is it worth reading the books
        let hashes = if there.iter().any(|f| f.starts_with(&by_hash)) {
            self.hashes(&books)?
        } else {
            vec![None; books.len()]
        };
        let candidates: Vec<Vec<String>> = books
            .iter()
            .zip(&hashes)
            .map(|(book, md5)| records::candidates(book, &self.koreader, md5.as_deref()))
            .collect();
        let mut stored = self.stored(
            candidates
                .iter()
                .flatten()
                .filter(|c| there.contains(*c))
                .map(String::as_str)
                .collect(),
        )?;
        Ok(candidates
            .iter()
            .map(|of| records::opened(of.iter().map(|path| stored.remove(path)).collect()))
            .collect())
    }

    fn stored(&self, paths: Vec<&str>) -> Result<HashMap<String, Stored>> {
        let times = self.order_of_change(&paths)?;
        let contents = self.cat(&paths)?;
        Ok(paths
            .into_iter()
            .zip(times)
            .zip(contents)
            .filter_map(|((path, modified), contents)| {
                let contents = contents?;
                Some((path.to_owned(), Stored { contents, modified }))
            })
            .collect())
    }

    /// When each file was changed. Where the e-reader has no `stat`, numbers
    /// that are only in the order of those times.
    fn order_of_change(&self, paths: &[&str]) -> Result<Vec<i64>> {
        let owned: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        if let Some(times) = self.times(&owned)?.into_iter().collect() {
            return Ok(times);
        }
        let quoted: Vec<String> = paths.iter().map(|p| quote(p)).collect();
        let ans = self.run(&format!("ls -1td -- {}; true", quoted.join(" ")), &[])?;
        let ans = String::from_utf8_lossy(&ans);
        let newest_first: Vec<&str> = ans.lines().collect();
        Ok(paths
            .iter()
            .map(|path| {
                let at = newest_first.iter().position(|line| line == path);
                at.map_or(0, |at| (newest_first.len() - at) as i64)
            })
            .collect())
    }

    /// The partial MD5 of each file, from the parts of it that KOReader reads
    pub(super) fn hashes(&self, paths: &[String]) -> Result<Vec<Option<String>>> {
        let offsets: Vec<String> = SAMPLES_KIB.iter().map(u64::to_string).collect();
        let read = format!(
            "for s in {}; do dd if=\"$f\" bs={SAMPLE_BYTES} skip=$s count=1 2>/dev/null; done; \
             [ -f \"$f\" ]",
            offsets.join(" ")
        );
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let samples = self.of_each(&read, &paths)?;
        Ok(samples
            .into_iter()
            .map(|s| Some(records::digest(&s?)))
            .collect())
    }

    /// None for those that could not be read
    pub(super) fn cat(&self, paths: &[&str]) -> Result<Vec<Option<Vec<u8>>>> {
        self.of_each("cat \"$f\" 2>/dev/null", paths)
    }

    /// The bytes `command` writes for each path, `$f`, or None where it fails
    fn of_each(&self, command: &str, paths: &[&str]) -> Result<Vec<Option<Vec<u8>>>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let list: String = paths.iter().map(|path| format!("{path}\n")).collect();
        let mark = format!("kashkol-{}", crate::device::random_id()?);
        let ans = self.run(
            &format!("while IFS= read -r f; do {command}; printf '\\n{mark} %s\\n' $?; done"),
            list.as_bytes(),
        )?;
        let mark = format!("\n{mark} ");
        let mut rest = ans.as_slice();
        paths
            .iter()
            .map(|_| {
                let end = rest
                    .windows(mark.len())
                    .position(|w| w == mark.as_bytes())
                    .ok_or(Error::Disconnected)?;
                let after = &rest[end + mark.len()..];
                let line = after
                    .iter()
                    .position(|b| *b == b'\n')
                    .ok_or(Error::Disconnected)?;
                let contents = (&after[..line] == b"0").then(|| rest[..end].to_vec());
                rest = &after[line + 1..];
                Ok(contents)
            })
            .collect()
    }
}
