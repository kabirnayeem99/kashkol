mod backup;
mod device;
mod earlier;
mod embed;
mod error;
mod fulltext;
mod identify;
pub mod mcp;
mod proposals;
mod sync;
mod tools;

pub use backup::Backup;
pub use device::{
    DeviceListener, DevicePhase, DeviceService, DeviceSettings, DeviceState, OnDevice, Sending,
};
pub use embed::{write_problem, Embedded, WriteProblem};
pub use error::{Error, Result};
pub use fulltext::index_epub;
pub use proposals::{HardcoverChoice, Proposal, Proposals};
pub use sync::{find_book, sync_disk, SyncReport};
pub use tools::Tools;

pub use kashkol_koreader::SshConfig;

pub fn make_ssh_key(path: &std::path::Path) -> Result<String> {
    Ok(kashkol_koreader::make_key(path)?)
}

pub use {
    kashkol_epub as epub, kashkol_hardcover as hardcover, kashkol_library as library,
    kashkol_tools as book_tools,
};
