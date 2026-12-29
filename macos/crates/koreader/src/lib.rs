//! Talks to KOReader over Wi-Fi, using the calibre "smart device" protocol that
//! KOReader's built-in calibre plugin speaks, so nothing changes on the e-reader.
//!
//! The protocol follows calibre's `devices/smart_device_app/driver.py` (GPLv3,
//! Kovid Goyal) and KOReader's `calibre.koplugin/wireless.lua`.

mod device;
mod disk;
mod ereader_folder;
mod error;
mod kashkol;
mod link;
mod lua;
mod old_highlights;
mod protocol;
mod records;
mod server;
mod sidecar;
mod ssh;

pub use device::{BookToSend, DeviceInfo, EReaderBook, WirelessDevice};
pub use disk::{books_on_disk, partial_md5_of, read_kindle_disk, UsbBook};
pub use error::{Error, Result};
pub use kashkol::KashkolRecord;
pub use link::{EReaderConnection, KoreaderFile};
pub use server::{ServerConfig, WirelessServer, WirelessStopper};
pub use sidecar::{parse_sidecar, sidecar_path, KoreaderStatus, PdfBox, Sidecar, SidecarHighlight};
pub use ssh::{make_key, SshConfig, SshDevice, SshStopper};
