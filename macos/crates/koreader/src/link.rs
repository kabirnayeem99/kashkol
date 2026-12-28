use crate::sidecar::ReadingState;
use crate::{BookToSend, Device, DeviceBook, DeviceInfo, Error, KashkolBook, Result};

/// A file of KOReader's own
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceFile {
    /// The full path on the device
    pub path: String,
    /// The path from where the disk of the device begins
    pub place: String,
}

/// A way to a device, whichever it is
pub trait Link: Send {
    fn info(&self) -> &DeviceInfo;
    fn free_space(&mut self) -> Result<u64>;
    fn books(&mut self) -> Result<Vec<DeviceBook>>;
    fn send_book(&mut self, book: &BookToSend, progress: &mut dyn FnMut(u64, u64)) -> Result<()>;
    fn delete_books(&mut self, paths: &[String]) -> Result<()>;
    fn reading_states(&mut self, paths: &[&str]) -> Result<Vec<Result<Option<ReadingState>>>>;
    fn keep_alive(&mut self) -> Result<()>;
    fn eject(&mut self) -> Result<()>;

    /// KOReader's partial MD5 of each of these books, where it can be had:
    /// here from what KOReader noted when it opened the book
    fn partial_md5s(&mut self, paths: &[&str]) -> Result<Vec<Option<String>>> {
        Ok(self
            .reading_states(paths)?
            .into_iter()
            .map(|state| state.ok().flatten()?.partial_md5)
            .collect())
    }

    /// The partial MD5 of each of these files as it is now, None where the
    /// file cannot be read this way
    fn file_md5s(&mut self, paths: &[&str]) -> Result<Vec<Option<String>>> {
        Ok(vec![None; paths.len()])
    }

    /// What Kashkol on the e-reader noted of these books, if it is there
    fn kashkol_books(&mut self, paths: &[&str]) -> Result<Vec<Option<KashkolBook>>> {
        Ok(vec![None; paths.len()])
    }

    /// Settings, reading progress, highlights and statistics
    fn files_to_back_up(&mut self) -> Result<Vec<DeviceFile>> {
        Err(Error::Protocol("a backup needs SSH".into()))
    }

    /// None for those that could not be read
    fn read_files(&mut self, _paths: &[&str]) -> Result<Vec<Option<Vec<u8>>>> {
        Err(Error::Protocol("a backup needs SSH".into()))
    }

    /// Called after the last of several books
    fn finish_sending(&mut self) -> Result<()> {
        Ok(())
    }

    /// Whether a lost connection can be made again from this side
    fn can_return(&self) -> bool {
        false
    }

    fn reconnect(&mut self) -> Result<()> {
        Err(Error::Disconnected)
    }
}

impl Link for Device {
    fn info(&self) -> &DeviceInfo {
        Device::info(self)
    }

    fn free_space(&mut self) -> Result<u64> {
        Device::free_space(self)
    }

    fn books(&mut self) -> Result<Vec<DeviceBook>> {
        Device::books(self)
    }

    fn send_book(&mut self, book: &BookToSend, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
        Device::send_book(self, book, progress)
    }

    fn delete_books(&mut self, paths: &[String]) -> Result<()> {
        Device::delete_books(self, paths)
    }

    fn reading_states(&mut self, paths: &[&str]) -> Result<Vec<Result<Option<ReadingState>>>> {
        Device::reading_states(self, paths)
    }

    fn keep_alive(&mut self) -> Result<()> {
        Device::keep_alive(self)
    }

    fn eject(&mut self) -> Result<()> {
        Device::eject(self)
    }
}
