mod device;
mod error;
pub mod mcp;
mod proposals;
mod sync;
mod tools;

pub use device::{
    DeviceListener, DevicePhase, DeviceService, DeviceSettings, DeviceState, OnDevice,
};
pub use error::{Error, Result};
pub use proposals::{Proposal, Proposals};
pub use sync::SyncReport;
pub use tools::Tools;

pub use {kashkol_epub as epub, kashkol_library as library, kashkol_tools as book_tools};
