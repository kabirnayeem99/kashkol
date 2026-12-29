//! Books and places: the book list at the start, opening a book, and the time
//! it is read.

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use super::run::Run;
use super::{App, memory};
use crate::ahead;
use crate::clock::now;
use crate::device::Device;
use crate::device::refresh::Refresh;
use crate::loading::Loading;
use crate::reader::reading_time;
use crate::screens::busy::Busy;
use crate::screens::opening;
use crate::screens::reading::{NOT_OPENABLE, openable};
use crate::screens::registry;
use crate::screens::{Context, ScreenName};

impl App {
    pub(super) fn open_screen(
        &mut self,
        name: ScreenName,
        device: &mut dyn Device,
    ) -> io::Result<bool> {
        let screen = self.above(|_, context| registry::open(name, context));
        if let Some(screen) = screen {
            self.push(screen, device, Refresh::Partial)?;
        }
        Ok(false)
    }

    /// Tells the open book whether its page is in view, and ends the count of
    /// one that was closed.
    pub(super) fn watch_reading(&mut self, asleep: bool) {
        match self
            .stack
            .iter_mut()
            .rposition(|l| l.screen.book().is_some())
        {
            Some(at) => {
                let visible = !asleep && at + 1 == self.stack.len();
                self.with_layer(Some(at), |s, _, context| s.set_visible(visible, context));
                self.timing = true;
            }
            None => {
                if std::mem::take(&mut self.timing)
                    && let Some(workers) = &self.shared.workers
                {
                    // Written in its turn; nobody waits for it.
                    drop(reading_time::close(&workers.statistics, now()));
                }
            }
        }
    }

    /// Shows the waiting text, or brings its count up to date.
    pub(super) fn announce(&mut self, device: &mut dyn Device) -> io::Result<()> {
        let Some(loading) = &mut self.loading else {
            return Ok(());
        };
        if !loading.update() {
            return Ok(());
        }
        if !std::mem::replace(&mut loading.shown, true) {
            self.redraw(device, Refresh::Partial)?;
            return Ok(());
        }
        let mut context = Context {
            fonts: &mut self.fonts,
            covers: &mut self.covers,
            facts: &self.facts,
            metrics: self.metrics,
            shared: &mut self.shared,
            book: None,
        };
        let lines = loading.screen.draw_lines(&mut self.canvas, &mut context);
        device.show_area(&self.canvas, lines, Refresh::Partial)
    }

    /// Opens a book. The tap is answered at once, and an opening screen is
    /// shown only if it takes long.
    pub(super) fn read(
        &mut self,
        path: &Path,
        whole: bool,
        device: &mut dyn Device,
    ) -> io::Result<()> {
        // Said at once, without trying.
        if !openable(path) {
            self.log.line("not opened: kind");
            let screen = Box::new(Busy::failure(NOT_OPENABLE));
            return self.push(screen, device, Refresh::Partial);
        }
        self.shared.ahead.stop();
        self.shared.ahead.look_again();
        let index = self.covers.books.iter().position(|b| b == path);
        // Only what the library has: nothing is unpacked here.
        let info = index.map(|i| self.covers.name_only(i));
        let authors = info
            .as_ref()
            .map_or_else(String::new, |i| i.authors.clone());
        let title = match info {
            Some(info) => info.title,
            None => path
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        let started = Instant::now();
        let mut sources = self.shared.sources.clone();
        if whole {
            sources.preparer = None;
        }
        let mut opening = opening::start(
            path.to_owned(),
            title.clone(),
            sources,
            self.shared.settings.clone(),
            self.metrics,
            self.shared.post.clone(),
        );
        self.fonts.start_screen();
        let mut context = Context {
            fonts: &mut self.fonts,
            covers: &mut self.covers,
            facts: &self.facts,
            metrics: self.metrics,
            shared: &mut self.shared,
            book: None,
        };
        let lines = opening.draw_lines(&mut self.canvas, &mut context);
        self.fonts.end_screen();
        self.show_part(device, lines, Refresh::Partial)?;
        // With nobody to tell it later, it is waited for.
        let patience = if self.shared.post.is_set() {
            opening::UNNOTICED
        } else {
            Duration::MAX
        };
        match opening.wait(patience) {
            Some(Ok(book)) => self.push(book, device, Refresh::Full)?,
            Some(Err(why)) => {
                self.log.line(&format!("not opened: {why}"));
                self.push(Box::new(Busy::failure(why)), device, Refresh::Partial)?;
            }
            None => {
                // Only now is a cover worth looking for.
                let mut context = Context {
                    fonts: &mut self.fonts,
                    covers: &mut self.covers,
                    facts: &self.facts,
                    metrics: self.metrics,
                    shared: &mut self.shared,
                    book: None,
                };
                opening.find_cover(path, authors, &mut context);
                opening.count(self.shared.post.clone());
                self.push(Box::new(opening), device, Refresh::Partial)?;
            }
        }
        self.log.line(&format!(
            "opening {} ms, {}",
            started.elapsed().as_millis(),
            memory()
        ));
        Ok(())
    }

    /// Once in a run, asks for the statistics' entries of one book to be made
    /// one; they are looked at only if that was never done.
    pub(super) fn tidy_statistics(&mut self) {
        if std::mem::replace(&mut self.tidied, true) {
            return;
        }
        let sources = &self.shared.sources;
        if let (Some(workers), Some(data)) = (&self.shared.workers, &sources.data)
            && reading_data::import::is_done(data)
        {
            drop(reading_time::merge_duplicates(
                &workers.statistics,
                data.clone(),
            ));
        }
    }

    /// Starts on the next books once nothing has been touched for a while.
    pub(super) fn layout_ahead_due(&mut self) {
        if (self.shared.ahead.due()).is_none_or(|due| Instant::now() < due) {
            return;
        }
        // The open book is still being laid out itself.
        let preparing = (self.stack.iter_mut())
            .filter_map(|l| l.screen.book())
            .any(|book| book.preparing().is_some());
        if self.loading.is_some() || preparing {
            self.shared.ahead.look_again();
            return;
        }
        let library = &self.covers.library;
        let books = ahead::likely_books(&library.catalogue.books)
            .into_iter()
            .map(|book| library.folder().join(book))
            .collect();
        self.shared.ahead.start(ahead::Round {
            books,
            sources: self.shared.sources.clone(),
            settings: self.shared.settings.clone(),
            metrics: self.metrics,
        });
    }

    /// Takes the book list, once it has been read.
    pub(super) fn listed(&mut self, device: &mut dyn Device, run: &Run) -> io::Result<()> {
        let listed = self.loading.as_ref().and_then(|l| l.take(Duration::ZERO));
        if let Some(library) = listed {
            if let Some(warning) = self.loading.as_ref().and_then(Loading::warning) {
                self.start_with(Box::new(Busy {
                    message: warning.into(),
                    detail: String::new(),
                    close: true,
                }));
            }
            self.covers = library;
            self.loading = None;
            // Asleep, the screen is drawn and the Kindle asked on waking.
            if !run.asleep {
                self.first_screen(device, run.started, run.launch_ms)?;
                self.ask_kindle();
            }
        }
        Ok(())
    }
}
