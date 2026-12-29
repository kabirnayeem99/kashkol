//! Finds the files of KOReader and Kashkol that a backup copies. They are only read.

use super::connection::quote;
use super::SshDevice;
use crate::ereader_folder::{disk_of, files_listed, KEPT};
use crate::link::KoreaderFile;
use crate::{Error, Result};
use reading_records::store_layout::STORE_ON_DISK;

impl SshDevice {
    pub(super) fn backup_list(&self) -> Result<Vec<KoreaderFile>> {
        if self.koreader.is_empty() {
            return Err(Error::Protocol("KOReader was not found there".into()));
        }
        let disk = disk_of(&self.koreader);
        // Covers that KOReader can make again are left out, as they are large
        let ans = self.run(
            &format!(
                "cd {} && find {KEPT} -type f ! -name 'bookinfo_cache*' ! -name '*-shm' 2>/dev/null | sed 's#^#'{}'/#'; \
                 find {} -name koreader -prune -o -type f \\( -name 'metadata.*.lua' -o -name custom_metadata.lua \\) -print 2>/dev/null; \
                 find {} -type f ! -name '*-shm' ! -name '*.part' ! -name '*.before-merge' 2>/dev/null; true",
                quote(&self.koreader),
                quote(&self.koreader),
                quote(&format!("{disk}/")),
                quote(&format!("{disk}/{STORE_ON_DISK}")),
            ),
            &[],
        )?;
        let files = files_listed(&ans, disk);
        if files.is_empty() {
            return Err(Error::Protocol("KOReader has no files yet".into()));
        }
        Ok(files)
    }
}
