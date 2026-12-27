use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::Path;

use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::{io_error, EpubError, Result};

pub(crate) const MIMETYPE: &str = "application/epub+zip";

#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub entries: usize,
    pub loaded_file: u64,
    pub total: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            entries: 50_000,
            loaded_file: 64 << 20,
            total: 4 << 30,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub name: String,
    pub index: usize,
}

pub(crate) struct Archive {
    zip: ZipArchive<BufReader<File>>,
    entries: Vec<Entry>,
    limits: Limits,
    mimetype_ok: bool,
}

pub(crate) enum Content<'a> {
    Original(usize),
    Replaced(usize, &'a [u8]),
    Added(&'a [u8]),
}

impl Archive {
    pub fn open(path: &Path, limits: Limits) -> Result<Self> {
        let file = File::open(path).map_err(|e| io_error("open", path, &e))?;
        let mut zip = ZipArchive::new(BufReader::new(file)).map_err(|e| match e {
            ZipError::Io(io) if io.kind() != std::io::ErrorKind::UnexpectedEof => {
                io_error("read", path, &io)
            }
            other => EpubError::NotAZip {
                message: other.to_string(),
            },
        })?;
        if zip.len() > limits.entries {
            return Err(EpubError::TooLarge {
                message: format!("it lists {} files", zip.len()),
            });
        }
        if zip.has_duplicate_names() {
            return Err(EpubError::NotAZip {
                message: "two files inside it have the same name".into(),
            });
        }
        if zip.has_overlapping_files().map_err(not_a_zip)? {
            return Err(EpubError::NotAZip {
                message: "files inside it overlap".into(),
            });
        }

        let mut entries = Vec::with_capacity(zip.len());
        let mut seen = HashSet::new();
        for index in 0..zip.len() {
            let entry = zip.by_index_raw(index).map_err(not_a_zip)?;
            // macOS tools write UTF-8 names without setting the zip's UTF-8 flag.
            let name = match std::str::from_utf8(entry.name_raw()) {
                Ok(name) => name.to_owned(),
                Err(_) => entry.name().map_err(not_a_zip)?.into_owned(),
            };
            if !is_safe_name(&name) || entry.is_symlink() {
                return Err(EpubError::UnsafePath { file: name });
            }
            if entry.is_dir() {
                continue;
            }
            if !seen.insert(name.clone()) {
                return Err(EpubError::NotAZip {
                    message: format!("it contains {name} twice"),
                });
            }
            entries.push(Entry { name, index });
        }

        let mut archive = Self {
            zip,
            entries,
            limits,
            mimetype_ok: false,
        };
        archive.mimetype_ok = archive.check_mimetype()?;
        Ok(archive)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn mimetype_ok(&self) -> bool {
        self.mimetype_ok
    }

    fn check_mimetype(&mut self) -> Result<bool> {
        let Some(entry) = self.entries.iter().find(|e| e.name == "mimetype").cloned() else {
            return Ok(false);
        };
        let raw = self.zip.by_index_raw(entry.index).map_err(not_a_zip)?;
        let placed = raw.header_start() == 0
            && raw.compression() == CompressionMethod::Stored
            && raw.size() == MIMETYPE.len() as u64;
        drop(raw);
        Ok(placed && self.read(&entry)? == MIMETYPE.as_bytes())
    }

    pub fn read(&mut self, entry: &Entry) -> Result<Vec<u8>> {
        let limit = self.limits.loaded_file;
        let mut file = self
            .zip
            .by_index(entry.index)
            .map_err(|e| corrupt(&entry.name, &e))?;
        let mut bytes = Vec::new();
        // The declared size can lie, so the limit applies to what really comes out.
        (&mut file)
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| corrupt(&entry.name, &e))?;
        if bytes.len() as u64 > limit {
            return Err(EpubError::TooLarge {
                message: format!("{} is over {} MB", entry.name, limit >> 20),
            });
        }
        Ok(bytes)
    }

    pub fn find_corrupt_files(&mut self) -> Result<Vec<EpubError>> {
        let mut remaining = self.limits.total;
        let mut problems = Vec::new();
        for entry in &self.entries {
            let result = self
                .zip
                .by_index(entry.index)
                .map_err(|e| corrupt(&entry.name, &e))
                .and_then(|file| {
                    std::io::copy(&mut file.take(remaining + 1), &mut std::io::sink())
                        .map_err(|e| corrupt(&entry.name, &e))
                });
            match result {
                Ok(size) if size > remaining => {
                    return Err(EpubError::TooLarge {
                        message: format!("it unpacks to over {} MB", self.limits.total >> 20),
                    })
                }
                Ok(size) => remaining -= size,
                Err(error) => problems.push(error),
            }
        }
        Ok(problems)
    }

    pub fn ensure_intact(&mut self) -> Result<()> {
        match self.find_corrupt_files()?.into_iter().next() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    pub fn write<W: Write + std::io::Seek>(
        &mut self,
        output: W,
        files: &[(&str, Content<'_>)],
    ) -> std::result::Result<W, ZipError> {
        let mut writer = ZipWriter::new(output);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        writer.start_file("mimetype", stored)?;
        writer.write_all(MIMETYPE.as_bytes())?;
        for (name, content) in files {
            match content {
                Content::Original(index) => {
                    let raw = self.zip.by_index_raw(*index)?;
                    writer.raw_copy_file_rename(raw, *name)?;
                }
                Content::Replaced(index, bytes) => {
                    let mut options = SimpleFileOptions::default()
                        .compression_method(CompressionMethod::Deflated);
                    if let Some(date) = self.zip.by_index_raw(*index)?.last_modified() {
                        options = options.last_modified_time(date);
                    }
                    writer.start_file(*name, options)?;
                    writer.write_all(bytes)?;
                }
                Content::Added(bytes) => {
                    let options = SimpleFileOptions::default()
                        .compression_method(CompressionMethod::Deflated);
                    writer.start_file(*name, options)?;
                    writer.write_all(bytes)?;
                }
            }
        }
        writer.finish()
    }
}

fn not_a_zip(error: ZipError) -> EpubError {
    EpubError::NotAZip {
        message: error.to_string(),
    }
}

fn corrupt(name: &str, error: &dyn std::error::Error) -> EpubError {
    EpubError::CorruptFile {
        file: name.to_owned(),
        message: error.to_string(),
    }
}

fn is_safe_name(name: &str) -> bool {
    let has_drive = name.as_bytes().get(1) == Some(&b':');
    !name.is_empty()
        && !has_drive
        && !name.contains('\0')
        && !name.starts_with(['/', '\\'])
        && !name.split(['/', '\\']).any(|part| part == "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_names() {
        for bad in [
            "../a",
            "a/../../b",
            "/etc/x",
            "\\x",
            "C:\\x",
            "a\\..\\b",
            "a\0",
            "",
        ] {
            assert!(!is_safe_name(bad), "{bad:?}");
        }
        for good in ["a", "OEBPS/a..b.xhtml", "کتاب/باب ۱.xhtml", "...x"] {
            assert!(is_safe_name(good), "{good:?}");
        }
    }

    fn zip_with(size: usize) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut writer = ZipWriter::new(file.reopen().unwrap());
        for name in ["a", "b"] {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(&vec![0; size]).unwrap();
        }
        writer.finish().unwrap();
        file
    }

    #[test]
    fn decompression_limits() {
        let file = zip_with(1000);
        let limits = Limits {
            entries: 2,
            loaded_file: 999,
            total: 1999,
        };
        let mut archive = Archive::open(file.path(), limits).unwrap();
        let entry = archive.entries()[0].clone();
        assert!(matches!(
            archive.read(&entry),
            Err(EpubError::TooLarge { .. })
        ));
        assert!(matches!(
            archive.ensure_intact(),
            Err(EpubError::TooLarge { .. })
        ));

        let few = Limits {
            entries: 1,
            ..Limits::default()
        };
        assert!(matches!(
            Archive::open(file.path(), few),
            Err(EpubError::TooLarge { .. })
        ));
        let mut fine = Archive::open(file.path(), Limits::default()).unwrap();
        assert_eq!(fine.ensure_intact(), Ok(()));
    }
}
