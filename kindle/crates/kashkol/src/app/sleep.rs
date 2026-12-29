//! Sleep and waking: the light, the time zone and what keeps the Kindle awake.

use super::PAGE_FIRST_PART;
use std::io;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kashkol_services::Workers;

use super::run::Run;
use super::{App, Ended};
use crate::clock::now;
use crate::device::Device;
use crate::device::events::Event;
use crate::device::idle;
use crate::device::refresh::Refresh;
use crate::log::clock;
use crate::reader::reading_time;

/// After waking on a Kindle with ads, when its screen may still be drawn over
/// the app's: the page is drawn once more, as KOReader does.
const DRAWN_AGAIN: Duration = Duration::from_secs(3);

/// A Kindle asleep longer than this has hibernated, and its "waking up"
/// banner may be left at the bottom of the page: that part is shown once more,
/// this long after waking, as KOReader does.
const HIBERNATED: Duration = Duration::from_secs(3600);
const BANNER_GONE: Duration = Duration::from_millis(1500);

impl App {
    /// Until when what is under way wants the Kindle awake: something that
    /// sleep would break.
    pub(super) fn wants_awake(&self, now: Instant) -> Option<Instant> {
        let touched = self.idle.last_touch();
        let busy = self.loading.is_some()
            || self.covers.library.control().is_some()
            || (self.shared.workers.as_ref()).is_some_and(Workers::network_busy);
        let busy = busy.then(|| touched + self.minute * idle::LIMIT);
        (self.stack.iter())
            .filter_map(|l| l.screen.stays_awake(touched, self.minute))
            .chain(busy)
            .filter(|&until| now < until)
            .max()
    }

    /// Puts the light out, the first thing on the way to sleep.
    pub(super) fn light_out(&mut self, since: Instant) {
        let data = self.shared.sources.data.clone();
        if let Some(tools) = &self.shared.tools
            && self.light.out(&tools.backlight, data.as_deref())
        {
            let ms = since.elapsed().as_millis();
            self.log.line(&format!("light out after {ms} ms"));
        }
    }

    /// Takes the panel off the stack without showing anything: the sleep
    /// picture or the next page goes over it.
    pub(super) fn close_unseen(&mut self) {
        if std::mem::take(&mut self.closing)
            && let Some(mut layer) = self.stack.pop()
        {
            layer.screen.save_now();
            if layer.under.len() == self.canvas.pixels.len() {
                self.canvas.pixels = layer.under;
            }
        }
    }

    /// Reads the zone to tell the time and the days by.
    pub(super) fn use_zone(&mut self) {
        let place = self.shared.settings.use_zone();
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        let minutes = self.shared.settings.offset_minutes(now);
        self.log
            .line(&format!("time zone: {place}, {minutes} minutes east"));
    }

    /// Puts the screen away for sleep.
    pub(super) fn fall_asleep(&mut self, device: &mut dyn Device, run: &mut Run) -> io::Result<()> {
        let began = Instant::now();
        self.light_out(began);
        self.log.line(&format!("sleep at {}", clock()));
        run.asleep = true;
        run.again = None;
        run.banner = None;
        run.slept = Some((self.wall)());
        self.press = None;
        self.pause_screen();
        // Before the sleep picture, which may show the figures.
        self.watch_reading(true);
        if let Some(workers) = self.shared.workers.as_ref().filter(|_| self.timing) {
            drop(reading_time::sleep(&workers.statistics, now()));
        }
        self.close_unseen();
        let system = device.system_sleeps();
        let drawn = !system && self.above(crate::screens::sleep::picture);
        if drawn {
            device.set_night(self.shared.settings.night_mode);
            device.set_faster(self.shared.settings.faster_refresh);
            device.show(&self.canvas, Refresh::Full)?;
            device.wait()?;
        }
        self.shared.ahead.stop();
        for layer in &mut self.stack {
            layer.screen.free_memory();
        }
        // Nothing listens while the Kindle sleeps.
        self.shared.ssh_stop_now();
        self.shared.release();
        self.fonts.release();
        // With the app's own picture up, the touchscreen stays the
        // app's: touches must not reach what is paused behind it.
        if system {
            device.grab(false)?;
        }
        device.sleeping(true);
        let whose = if system { "the Kindle's" } else { "own" };
        self.log.line(&format!(
            "asleep after {} ms, {whose} screen",
            began.elapsed().as_millis()
        ));
        Ok(())
    }

    /// Wakes, unless the next thing is to sleep again. Says how the run ends,
    /// if it does.
    pub(super) fn wake(
        &mut self,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        run: &mut Run,
    ) -> io::Result<Option<Ended>> {
        let began = Instant::now();
        self.log.line(&format!("wake at {}", clock()));
        run.asleep = false;
        device.sleeping(false);
        // Touches made on the sleep screen are not for the app.
        let mut next = events.try_recv();
        while matches!(next, Ok(Event::Touch(_))) {
            next = events.try_recv();
        }
        match next {
            // Asleep again before anything was drawn.
            Ok(Event::Sleep) => {
                self.light_out(began);
                run.asleep = true;
                device.sleeping(true);
                return Ok(None);
            }
            Ok(Event::InputLost) => return Ok(Some(Ended::InputLost)),
            // Its turn comes once the screen is back.
            other => run.deferred = other.ok(),
        }
        self.page_back(device, run, began)?;
        for message in run.kept.drain(..) {
            if self.message(&message, device)? {
                return Ok(Some(Ended::Exit));
            }
        }
        // A book may have finished opening during sleep.
        self.drop_queued_touches(events, &mut run.deferred);
        Ok(None)
    }

    /// Draws the page again after sleep and sets what is due after it.
    fn page_back(
        &mut self,
        device: &mut dyn Device,
        run: &mut Run,
        began: Instant,
    ) -> io::Result<()> {
        device.grab(true)?;
        run.touched = Instant::now();
        self.idle.woke(run.touched);
        // Travel, or the change of the clocks.
        self.use_zone();
        self.shared.search_anew();
        self.shared.ahead.look_again();
        self.read_link();
        self.redraw(device, Refresh::Full)?;
        // The page first, then the light.
        self.light.due = Some(Instant::now() + self.minute / PAGE_FIRST_PART);
        self.ask_kindle();
        run.again = device.system_sleeps().then(|| Instant::now() + DRAWN_AGAIN);
        // A clock set back meanwhile gives no time asleep, and
        // no second look.
        let asleep_for = run
            .slept
            .take()
            .and_then(|at| (self.wall)().duration_since(at).ok());
        let hibernated = asleep_for.is_some_and(|time| time > HIBERNATED);
        run.banner = (hibernated && !device.system_sleeps()).then(|| Instant::now() + BANNER_GONE);
        self.log.line(&format!(
            "page back after {} ms",
            began.elapsed().as_millis()
        ));
        Ok(())
    }

    /// The Kindle did not go to sleep after all.
    pub(super) fn stay_awake(&mut self, device: &mut dyn Device) -> io::Result<()> {
        self.light.back();
        if std::mem::take(&mut self.closing) {
            self.pop(device)?;
        }
        Ok(())
    }
}
