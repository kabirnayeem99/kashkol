mod backup;
mod earlier;
mod ereader;
mod error;
mod fulltext;
mod identify;
pub mod mcp;
mod progress;
mod suggestions;
mod tools;
mod write_details;

pub use backup::Backup;
pub use ereader::{
    ConnectionPhase, ConnectionState, EReaderListener, EReaderListing, EReaderService, Sending,
    WirelessSettings,
};
pub use error::{Error, Result};
pub use fulltext::index_epub;
pub use progress::{library_book_for, list_usb_books, read_progress_from_usb, ProgressReport};
pub use suggestions::{HardcoverChoice, Suggestion, Suggestions};
pub use tools::BookTools;
pub use write_details::{write_problem, WriteProblem, WrittenDetails};

pub use kashkol_koreader::SshConfig;

pub fn make_ssh_key(path: &std::path::Path) -> Result<String> {
    Ok(kashkol_koreader::make_key(path)?)
}

pub use {
    kashkol_epub as epub, kashkol_hardcover as hardcover, kashkol_library as library,
    kashkol_tools as book_tools,
};
