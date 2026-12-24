use crate::sidecar::ReadingState;
use crate::{BookToSend, Device, DeviceBook, DeviceInfo, Error, Result};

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
