//! An e-reader reached through KOReader's SSH server, with the `ssh` that macOS has.
//!
//! One connection is kept open, and every command goes through it. The e-reader
//! only needs `sh`, `find`, `ls`, `cat`, `wc`, `mv`, `rm` and `df`, as `scp`
//! is missing on some e-readers. KOReader's own files are only read.

use crate::device::{DeviceInfo, EReaderBook};
use crate::ereader_folder::PLACES;
use crate::kashkol::KashkolRecord;
use crate::link::{EReaderConnection, KoreaderFile};
use crate::lua;
use crate::records::FORMATS;
use crate::sidecar::Sidecar;
use crate::{BookToSend, Error, Result};
use books::PART;
use connection::{open, quote, SocketFolder};
use settings::check_ssh_settings;

mod backup;
mod books;
mod connection;
mod key;
mod reading;
mod settings;

pub use connection::SshStopper;
pub use key::make_key;
pub use settings::SshConfig;

pub struct SshDevice {
    config: SshConfig,
    stopper: SshStopper,
    socket: SocketFolder,
    info: DeviceInfo,
    koreader: String,
    folder: String,
}

impl SshDevice {
    pub fn connect(config: SshConfig, stopper: SshStopper) -> Result<Self> {
        check_ssh_settings(&config)?;
        let socket = open(&config, &stopper)?;
        let mut device = Self {
            info: DeviceInfo {
                name: "KOReader".into(),
                model: String::new(),
                app_version: String::new(),
                uuid: None,
                address: config.host.clone(),
                accepted_extensions: FORMATS.map(str::to_owned).to_vec(),
            },
            config,
            stopper,
            socket,
            koreader: String::new(),
            folder: String::new(),
        };
        device.look_around()?;
        Ok(device)
    }

    fn look_around(&mut self) -> Result<()> {
        let mut candidates: Vec<String> = self.config.folder.iter().cloned().collect();
        for (name, koreader, folders) in PLACES {
            let Some(settings) = self.koreader_settings(koreader)? else {
                continue;
            };
            self.info.name = name.into();
            self.info.model = name.into();
            self.koreader = koreader.into();
            if candidates.is_empty() {
                let settings = lua::parse(&settings).ok();
                let known = ["inbox_dir", "home_dir"]
                    .into_iter()
                    .filter_map(|key| settings.as_ref()?.str(key).map(str::to_owned));
                candidates.extend(known);
                candidates.extend(folders.iter().map(|f| (*f).to_owned()));
            }
            break;
        }
        if candidates.is_empty() {
            return Err(Error::Setup(
                "KOReader was not found there. Enter the folder for books in Settings".into(),
            ));
        }
        let list: Vec<String> = candidates.iter().map(|c| quote(c)).collect();
        let found = self.run(
            &format!(
                "for d in {}; do if [ -d \"$d\" ]; then echo \"$d\"; break; fi; done",
                list.join(" ")
            ),
            &[],
        )?;
        let found = String::from_utf8_lossy(&found);
        let folder = found.trim_end_matches('\n').trim_end_matches('/');
        if folder.is_empty() {
            return Err(Error::Setup(format!(
                "there is no folder {} on the e-reader",
                candidates[0]
            )));
        }
        self.folder = folder.to_owned();
        // What an earlier connection left behind when it was lost
        self.run(
            &format!(
                "find {} -type f -name '{PART}*.part' -exec rm -f {{}} \\; ; true",
                quote(&self.folder)
            ),
            &[],
        )?;
        Ok(())
    }

    /// None if KOReader is not there
    fn koreader_settings(&self, folder: &str) -> Result<Option<String>> {
        let folder = quote(folder);
        let ans = self.run(
            &format!("cd {folder} 2>/dev/null && echo there && cat settings.reader.lua 2>/dev/null; true"),
            &[],
        )?;
        let ans = String::from_utf8_lossy(&ans);
        Ok(ans.strip_prefix("there\n").map(str::to_owned))
    }
}

impl Drop for SshDevice {
    fn drop(&mut self) {
        self.stopper.close();
    }
}

impl EReaderConnection for SshDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn free_space(&mut self) -> Result<u64> {
        self.free_bytes()
    }

    fn books(&mut self) -> Result<Vec<EReaderBook>> {
        self.book_list()
    }

    fn send_book(&mut self, book: &BookToSend, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
        self.send(book, progress)
    }

    fn finish_sending(&mut self) -> Result<()> {
        self.flush()
    }

    fn delete_books(&mut self, paths: &[String]) -> Result<()> {
        self.remove_books(paths)
    }

    fn sidecars(&mut self, paths: &[&str]) -> Result<Vec<Result<Option<Sidecar>>>> {
        let records = self.records(paths)?;
        Ok(records
            .into_iter()
            .map(|record| record.map(|r| r.map(|r| r.sidecar)))
            .collect())
    }

    fn file_md5s(&mut self, paths: &[&str]) -> Result<Vec<Option<String>>> {
        let books: Vec<String> = paths
            .iter()
            .map(|path| format!("{}/{path}", self.folder))
            .collect();
        self.hashes(&books)
    }

    fn kashkol_records(&mut self, paths: &[&str]) -> Result<Vec<Option<KashkolRecord>>> {
        self.kashkol_records_of(paths)
    }

    fn files_to_back_up(&mut self) -> Result<Vec<KoreaderFile>> {
        self.backup_list()
    }

    fn read_files(&mut self, paths: &[&str]) -> Result<Vec<Option<Vec<u8>>>> {
        self.cat(paths)
    }

    fn keep_alive(&mut self) -> Result<()> {
        // ssh itself asks every few seconds
        if self.stopper.is_open() {
            Ok(())
        } else {
            Err(Error::Disconnected)
        }
    }

    fn eject(&mut self) -> Result<()> {
        self.stopper.close();
        Ok(())
    }

    fn can_return(&self) -> bool {
        true
    }

    fn reconnect(&mut self) -> Result<()> {
        self.stopper.close();
        self.socket = open(&self.config, &self.stopper)?;
        self.look_around()
    }
}
