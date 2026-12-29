//! Lists the books on the e-reader, sends them there and deletes them.

use super::connection::quote;
use super::SshDevice;
use crate::device::{check_path, EReaderBook, SPARE_SPACE};
use crate::ereader_folder::listed_books;
use crate::records::FORMATS;
use crate::{BookToSend, Error, Result};
use std::fs::File;
use std::io::{Read, Write};

const CHUNK: usize = 64 * 1024;

pub(super) const PART: &str = ".kashkol-";

/// `df -k` counts in these
const BYTES_PER_KILOBYTE: u64 = 1024;

impl SshDevice {
    pub(super) fn list(&self) -> Result<Vec<u8>> {
        let names: Vec<String> = FORMATS.iter().map(|f| format!("-iname '*.{f}'")).collect();
        let find = format!(
            "find . \\( -name '.?*' -o -name koreader \\) -prune -o -type f \\( {} \\)",
            names.join(" -o ")
        );
        // Not every e-reader has `stat`. `ls` starts once for each book, but
        // unlike `wc` it does not read them.
        self.run(
            &format!(
                "cd {} && if find . -prune -exec stat -c '%s %n' {{}} + >/dev/null 2>&1; \
                 then {find} -exec stat -c '%s %n' {{}} +; \
                 else {find} -print | while IFS= read -r f; do \
                 ls -lnd \"$f\" | {{ read -r a b c d size rest; printf '%s %s\\n' \"$size\" \"$f\"; }}; done; fi; true",
                quote(&self.folder)
            ),
            &[],
        )
    }

    pub(super) fn book_list(&self) -> Result<Vec<EReaderBook>> {
        let list = self.list()?;
        let known = self.calibre_list()?;
        Ok(listed_books(&list, &known))
    }

    pub(super) fn free_bytes(&self) -> Result<u64> {
        let ans = self.run(&format!("df -k {}", quote(&self.folder)), &[])?;
        free_from_df(&String::from_utf8_lossy(&ans))
            .ok_or_else(|| Error::Protocol("no free space in the answer".into()))
    }

    pub(super) fn send(&self, book: &BookToSend, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
        let invalid = |reason: &str| Error::InvalidBook {
            path: book.path_on_ereader.clone(),
            reason: reason.into(),
        };
        check_path(&book.path_on_ereader, &self.info.accepted_extensions).map_err(invalid)?;
        let mut file = File::open(&book.file)?;
        let size = file.metadata()?.len();
        if size == 0 {
            return Err(invalid("the file is empty"));
        }
        let free = self.free_bytes()?;
        if free < size + SPARE_SPACE {
            return Err(Error::NoSpace { needed: size, free });
        }
        self.put(book, &mut file, size, progress)
    }

    pub(super) fn put(
        &self,
        book: &BookToSend,
        file: &mut File,
        size: u64,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<()> {
        let path = &book.path_on_ereader;
        let folder = path.rsplit_once('/').map_or(".", |(folder, _)| folder);
        let part = format!("{folder}/{PART}{}.part", crate::device::random_id()?);
        let (part, folder) = (quote(&part), quote(folder));
        let mut child = self
            .command(&format!(
                "cd {} && mkdir -p {folder} && {{ cat > {part} && [ $(wc -c < {part}) -eq {size} ] \
                 && mv -f {part} {} || {{ rm -f {part}; exit 4; }}; }}",
                quote(&self.folder),
                quote(&format!("./{path}")),
            ))
            .spawn()?;
        let mut stdin = child.stdin.take();
        let mut buffer = vec![0; CHUNK];
        let mut sent = 0;
        while let Some(out) = &mut stdin {
            let got = file.read(&mut buffer)?;
            if got == 0 {
                break;
            }
            // Why it broke off is what the end of the command tells
            if out.write_all(&buffer[..got]).is_err() {
                break;
            }
            sent += got as u64;
            progress(sent.min(size), size);
        }
        drop(stdin);
        let output = child.wait_with_output()?;
        if output.status.success() {
            return Ok(());
        }
        match self.failed(output.status, &output.stderr) {
            Error::Protocol(message) => Err(Error::Refused {
                path: path.clone(),
                message: if message.is_empty() {
                    "not all of the book arrived".into()
                } else {
                    message
                },
            }),
            e => Err(e),
        }
    }

    pub(super) fn flush(&self) -> Result<()> {
        self.run("sync", &[]).map(|_| ())
    }

    pub(super) fn remove_books(&self, paths: &[String]) -> Result<()> {
        let mut list = String::new();
        for path in paths {
            check_path(path, &self.info.accepted_extensions).map_err(|reason| {
                Error::InvalidBook {
                    path: path.clone(),
                    reason: reason.into(),
                }
            })?;
            if path.contains('\n') {
                return Err(Error::Protocol("a name with more than one line".into()));
            }
            list.push_str(path);
            list.push('\n');
        }
        self.run(
            &format!(
                "cd {} && while IFS= read -r f; do rm -f \"./$f\" || exit 1; done",
                quote(&self.folder)
            ),
            list.as_bytes(),
        )
        .map(|_| ())
    }
}

/// The number before the first percentage. Long device names push the numbers
/// to a line of their own.
fn free_from_df(text: &str) -> Option<u64> {
    let words: Vec<&str> = text
        .lines()
        .skip(1)
        .flat_map(str::split_whitespace)
        .collect();
    let percent = words.iter().position(|w| w.ends_with('%'))?;
    let kilobytes: u64 = words.get(percent.checked_sub(1)?)?.parse().ok()?;
    Some(kilobytes * BYTES_PER_KILOBYTE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_space_from_df() {
        let kindle = "Filesystem           1K-blocks      Used Available Use% Mounted on\nfsp       6605804   1202320   5403484  18% /mnt/us\n";
        assert_eq!(free_from_df(kindle), Some(5_403_484 * 1024));
        let long = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/a-very-long-name\n   100 40 60 40% /mnt\n";
        assert_eq!(free_from_df(long), Some(60 * 1024));
        assert_eq!(free_from_df("df: no\n"), None);
    }
}
