//! Talks to KOReader over Wi-Fi, using the calibre "smart device" protocol that
//! KOReader's built-in calibre plugin speaks, so nothing changes on the device.
//!
//! The protocol follows calibre's `devices/smart_device_app/driver.py` (GPLv3,
//! Kovid Goyal) and KOReader's `calibre.koplugin/wireless.lua`.

mod device;
mod disk;
mod error;
mod kashkol;
mod link;
mod lua;
mod protocol;
mod records;
mod server;
mod sidecar;
mod ssh;

pub use device::{BookToSend, Device, DeviceBook, DeviceInfo};
pub use disk::{partial_md5_of, read_disk, DiskBook};
pub use error::{Error, Result};
pub use kashkol::KashkolBook;
pub use link::{DeviceFile, Link};
pub use server::{Server, ServerConfig, Stopper};
pub use sidecar::{parse_sidecar, sidecar_path, Highlight, PageBox, ReadingState, ReadingStatus};
pub use ssh::{make_key, SshConfig, SshDevice, SshStopper};
