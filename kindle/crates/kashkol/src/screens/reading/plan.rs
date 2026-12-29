//! What a book's layout is made with, for laying it out before it is opened.

use std::path::{Path, PathBuf};

use kashkol_engine::{PageStyle, Setup};
use reading_data::{AppSettings, RecordFolders};

use super::open::{set_up, style_for};
use crate::device::events::Post;
use crate::layout::ScreenMetrics;
use crate::reader::layout_job::{Job, Order};
use crate::reader::section_log::SectionLog;
use crate::screens::Sources;

pub(crate) struct LayoutPlan {
    book: PathBuf,
    program: PathBuf,
    cache: PathBuf,
    language: String,
    dom: Option<u32>,
    setup: Setup,
    style: PageStyle,
    log: SectionLog,
}

impl LayoutPlan {
    /// None where a layout is there already, or cannot be made.
    pub(crate) fn new(
        book: &Path,
        sources: &Sources,
        settings: &AppSettings,
        metrics: &ScreenMetrics,
    ) -> Option<LayoutPlan> {
        let program = sources.preparer.clone()?;
        let cache = sources.cache.clone()?;
        let data = sources
            .data
            .as_deref()
            .filter(|d| reading_data::import::is_done(d));
        let log = SectionLog::load(data, book);
        if log.given_up() {
            return None;
        }
        let record = data
            .zip(book.to_str())
            .and_then(|(data, path)| RecordFolders::own(data).open(path).ok());
        let dom = record
            .as_ref()
            .and_then(|r| r.table().number("cre_dom_version"))
            .map(|v| v as u32);
        let language = crate::file_details::language(book);
        let style = style_for(settings, &language, record.as_ref(), metrics);
        let setup = set_up(book, sources).ok()?;
        (!kashkol_engine::has_layout(book, &style)).then(|| LayoutPlan {
            book: book.to_owned(),
            program,
            cache,
            language,
            dom,
            setup,
            style,
            log,
        })
    }

    pub(crate) fn start(&self, post: Post) -> Option<Job> {
        let order = Order {
            program: &self.program,
            cache: &self.cache,
            book: &self.book,
            language: &self.language,
            dom_version: self.dom,
            setup: &self.setup,
            style: &self.style,
        };
        Job::start(&order, post)
    }

    /// Takes the finished layout over, for the book's opening.
    pub(crate) fn adopt(&self, job: &Job) -> bool {
        kashkol_engine::adopt(&job.folder, &self.book)
    }

    /// A book that fails time after time is left alone.
    pub(crate) fn failed(&mut self) {
        self.log.strike(1);
        self.log.save();
    }
}
