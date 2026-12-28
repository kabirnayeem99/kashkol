//! Wi-Fi: the search for a network, switching it off, and what else is asked of
//! the Kindle off the event loop.

use std::io;
use std::time::Instant;

use ui::quick::Wifi;

use super::{App, Device};
use crate::canvas::Rect;
use crate::log::clock;
use crate::screens::Refresh;
use crate::screens::hardware::Report;
use crate::screens::settings::StorageFree;
use crate::screens::settings_data::storage_free;

/// Minutes Wi-Fi may search for a network before it is switched off.
const SEARCHES: u32 = 2;

/// How Wi-Fi stands, asked while it may be searching.
pub(super) struct Searched {
    state: Wifi,
    /// The count of choices when asked.
    asked: u32,
}

impl App {
    /// Draws the status line again where one is in view.
    pub(super) fn show_wifi(&mut self, device: &mut dyn Device) -> io::Result<()> {
        if let Some(top) = self.stack.last_mut()
            && top.screen.is_quick_panel()
        {
            // What lies under the panel is drawn again when it closes.
            top.under.clear();
            return Ok(());
        }
        if self.pending.is_some() || self.loading.is_some() {
            return Ok(());
        }
        let height = self.metrics.scale(crate::screens::STATUS);
        let line = Rect::new(0, 0, self.metrics.screen.width, height);
        let length = (self.metrics.screen.width * height) as usize;
        let before = self.canvas.pixels[..length].to_vec();
        self.compose();
        if self.canvas.pixels[..length] != before {
            self.show_part(device, line, Refresh::Partial)?;
        }
        Ok(())
    }

    /// When to see next whether Wi-Fi has found a network: once a minute
    /// while it is on.
    pub(super) fn search_due(&self) -> Option<Instant> {
        let shared = &self.shared;
        let wanted = shared.settings.wifi_stop_searching && shared.tools.is_some();
        let from = shared.searching_since.max(Some(self.looked));
        (wanted && shared.wifi_may_search())
            .then(|| from.map(|at| at + self.minute))
            .flatten()
    }

    /// Whether something is under way that needs Wi-Fi to stay as it is.
    fn wifi_needed(&self) -> bool {
        self.wants_awake(Instant::now()).is_some()
            || self.stack.iter().any(|l| l.screen.needs_wifi())
    }

    /// Asks how the search for a network goes, off the event loop.
    pub(super) fn search_look(&mut self) {
        let now = Instant::now();
        if self.search_due().is_none_or(|due| now < due) {
            return;
        }
        self.looked = now;
        let Some(tools) = self.shared.tools.clone() else {
            return;
        };
        if self.wifi_needed() {
            self.shared.search_anew();
        } else if tools.linked() {
            self.shared.searching_since = None;
        } else {
            let (post, asked) = (self.shared.post.clone(), self.shared.changes);
            // Without a thread it is left as it is.
            let _ = std::thread::Builder::new()
                .name("wifi".into())
                .spawn(move || {
                    if let Some(state) = tools.wifi() {
                        post.send(Searched { state, asked });
                    }
                });
        }
    }

    /// Takes what was asked: after 2 minutes without a network Wi-Fi is
    /// switched off.
    pub(super) fn searched(&mut self, found: &Searched) {
        // Chosen since, or no longer the question.
        if found.asked != self.shared.changes || self.search_due().is_none() {
            return;
        }
        match found.state {
            Wifi::Off => self.shared.note(&Report::done(Wifi::Off)),
            Wifi::Connected { .. } => self.shared.searching_since = None,
            _ if self.wifi_needed() => self.shared.search_anew(),
            _ => match self.shared.searching_since {
                // Lost, or never there: the 2 minutes start.
                None => self.shared.search_anew(),
                Some(since) if since.elapsed() >= self.minute * SEARCHES => {
                    self.log
                        .line(&format!("no network, Wi-Fi off at {}", clock()));
                    self.shared.stop_searching();
                }
                Some(_) => {}
            },
        }
    }

    /// Switches off the Wi-Fi that was switched on here and is not used.
    pub(super) fn wifi_due(&mut self) {
        let now = Instant::now();
        let due = self.shared.wifi_off_at(self.minute);
        if due.is_some_and(|due| now >= due) {
            if self.wants_awake(now).is_some() {
                self.shared.network_in_use();
            } else {
                self.log.line(&format!("Wi-Fi unused, off at {}", clock()));
                self.shared.switch_wifi_off();
            }
        }
    }

    /// Reads the link, which costs one small file.
    pub(super) fn read_link(&mut self) {
        if let Some(tools) = &self.shared.tools {
            self.shared.wifi = tools.linked();
        }
    }

    /// Asks the Kindle for what screens show of it, off the event loop: after
    /// the first screen and after waking.
    pub(super) fn ask_kindle(&self) {
        let shape = self.metrics.screen;
        self.shared.prepare_sleep(shape.width, shape.height);
        let Some(tools) = self.shared.tools.clone() else {
            return;
        };
        let post = self.shared.post.clone();
        let changes = self.shared.changes;
        let data = self.shared.sources.data.clone();
        tools.check_wifi(&post, changes);
        // Without a thread the screens ask when they open.
        let _ = std::thread::Builder::new().spawn(move || {
            tools.report_light(&post, changes);
            let place = data.as_deref().unwrap_or(std::path::Path::new("."));
            if let Some(free) = storage_free(place) {
                post.send(StorageFree(free));
            }
        });
    }
}
