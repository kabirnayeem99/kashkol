//! One entry to each of the e-reader's services.
//!
//! - Creating [`Workers`] touches no file and starts no thread.
//! - Each service is opened by its first job, which runs off the caller's
//!   thread; [`Task`] gives the answer and cancels.
//! - [`Workers::release`] on low memory, [`Workers::close`] (or dropping)
//!   at exit: what was read or marked is written first.
//! - [`Config::wake`] is called whenever there is an answer to take.
//!
//! The network is used only by a Wikipedia job and by
//! [`Calibre::connect`], both asked for by the user.

mod connection;
pub mod firewall;
mod lane;
pub mod ssh;
mod states;

pub use connection::{Calibre, Connection, CoverSink, DeleteRequest, TransferEvent};
pub use lane::{Lane, State, Task, Token, Wake};
pub use ssh::Ssh;
pub use states::{DictionaryState, RecordStore, Recording, SubjectIndex, SubjectState, Web};

pub use kashkol_calibre as calibre;
pub use kashkol_lookup as lookup;
pub use kashkol_reading_data as reading_data;
pub use kashkol_stats as stats;
pub use kashkol_subjects as subjects;
pub use kashkol_wiki as wiki;

use std::path::PathBuf;

pub struct Config {
    /// The folder of the StarDict dictionaries.
    pub dictionaries: PathBuf,
    /// The statistics database, in KOReader's format.
    pub statistics: PathBuf,
    pub statistics_settings: kashkol_stats::Settings,
    /// Kashkol's data folder, for its reading data.
    pub data: PathBuf,
    pub app_version: String,
    /// What the user wants certain tags to be.
    pub subject_overrides: Vec<(String, kashkol_subjects::Override)>,
    pub covers: CoverSink,
    pub wake: Wake,
}

pub struct Workers {
    pub dictionary: Lane<DictionaryState>,
    pub statistics: Lane<Recording>,
    pub records: Lane<states::RecordStore>,
    pub wikipedia: Lane<Web>,
    pub subjects: Lane<SubjectState>,
    pub calibre: Calibre,
    closed: bool,
}

impl Workers {
    pub fn new(config: Config) -> Self {
        let wake = config.wake;
        let lane = || wake.clone();
        Self {
            dictionary: Lane::new(DictionaryState::new(config.dictionaries), lane()),
            statistics: Lane::new(
                Recording::new(&config.statistics, config.statistics_settings),
                lane(),
            ),
            records: Lane::new(states::RecordStore::new(config.data), lane()),
            wikipedia: Lane::new(Web::new(config.app_version), lane()),
            subjects: Lane::new(SubjectState::new(config.subject_overrides), lane()),
            calibre: Calibre::new(config.covers, lane()),
            closed: false,
        }
    }

    /// Whether a dictionary or Wikipedia is being asked.
    pub fn network_busy(&self) -> bool {
        self.dictionary.busy() || self.wikipedia.busy()
    }

    /// For low memory. Lookups under way are cancelled, writes are not, and a
    /// calibre connection goes on. Returns what could not be written; it is
    /// kept and tried again.
    pub fn release(&self) -> Vec<String> {
        self.end(false)
    }

    /// For exit: disconnects, writes and closes all. Returns what was lost.
    pub fn close(mut self) -> Vec<String> {
        self.shut()
    }

    fn shut(&mut self) -> Vec<String> {
        if self.closed {
            return Vec::new();
        }
        self.closed = true;
        self.calibre.close();
        self.end(true)
    }

    fn end(&self, close: bool) -> Vec<String> {
        self.dictionary.cancel_all();
        self.wikipedia.cancel_all();
        [
            self.statistics.end(close),
            self.records.end(close),
            self.dictionary.end(close),
            self.wikipedia.end(close),
            self.subjects.end(close),
        ]
        .into_iter()
        .filter_map(Result::err)
        .collect()
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.shut();
    }
}
