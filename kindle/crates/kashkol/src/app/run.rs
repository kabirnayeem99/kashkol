//! The main loop.

use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

use super::{App, Ended, Limits, memory, union};
use crate::canvas::Rect;
use crate::device::Device;
use crate::device::events::Event;
use crate::device::events::Message;
use crate::device::idle::Idle;
use crate::device::refresh::Refresh;
use crate::device::touch::Gesture;
use crate::loading::Loading;

/// What the main loop keeps from one turn to the next.
pub(super) struct Run {
    /// When the program began.
    pub(super) started: Instant,
    /// How long the launcher had taken before that.
    pub(super) launch_ms: Option<u64>,
    limits: Limits,
    /// When the screen was last touched, or the Kindle woke.
    pub(super) touched: Instant,
    pub(super) asleep: bool,
    /// When to draw once more after waking.
    pub(super) again: Option<Instant>,
    /// When the Kindle went to sleep, and when to show the bottom of the
    /// page once more after a long one.
    pub(super) slept: Option<SystemTime>,
    pub(super) banner: Option<Instant>,
    /// Results that came while asleep, for after waking.
    pub(super) kept: Vec<Message>,
    /// An event met while throwing touches away.
    pub(super) deferred: Option<Event>,
}

/// The banner over the foot of a page is within its lowest tenth
const BOTTOM_PARTS: i32 = 10;

impl Run {
    /// How the run ends, if its time is up.
    fn over(&self) -> Option<Ended> {
        if self.started.elapsed() >= self.limits.total {
            return Some(Ended::TimeLimit);
        }
        if !self.asleep && self.touched.elapsed() >= self.limits.idle {
            return Some(Ended::Idle);
        }
        None
    }
}

/// What the loop has to do next.
enum Next {
    Event(Event),
    /// The screen in front is busy and no event is waiting.
    Work,
    /// Something is due.
    TimedOut,
    /// No event can come any more.
    Closed,
}

impl App {
    /// Tells the launcher's guard that work is under way, or that it is over.
    /// It restores the Kindle if the same work never ends.
    fn beat(&mut self, working: bool) {
        if let Some(file) = &self.beat {
            self.beats += 1;
            let mark = if working {
                format!("{}\n", self.beats)
            } else {
                String::new()
            };
            // Without it only the guard's check for a hang is lost.
            let _ = std::fs::write(file, mark);
        }
    }

    /// Runs until something ends the program. `started` is when it began, and
    /// `launch_ms` how long the launcher had taken before that.
    pub fn run(
        &mut self,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        limits: Limits,
        started: Instant,
        launch_ms: Option<u64>,
    ) -> io::Result<Ended> {
        let result = self.serve(device, events, limits, started, launch_ms);
        self.light.back();
        self.pause_screen();
        self.beat(false);
        let _ = device.wait();
        // Whatever happened, the touchscreen goes back.
        let _ = device.grab(false);
        result
    }

    fn serve(
        &mut self,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        limits: Limits,
        started: Instant,
        launch_ms: Option<u64>,
    ) -> io::Result<Ended> {
        self.start_up(device, started, launch_ms)?;
        let touched = Instant::now();
        self.idle = Idle::new(self.minute, touched);
        self.looked = touched;
        self.shared.search_anew();
        self.shared.ahead.look_again();
        let mut run = Run {
            started,
            launch_ms,
            limits,
            touched,
            asleep: false,
            again: None,
            slept: None,
            banner: None,
            kept: Vec::new(),
            deferred: None,
        };
        loop {
            if let Some(ended) = self.turn(device, events, &mut run)? {
                return Ok(ended);
            }
        }
    }

    /// Takes the touchscreen and draws the first screen.
    fn start_up(
        &mut self,
        device: &mut dyn Device,
        started: Instant,
        launch_ms: Option<u64>,
    ) -> io::Result<()> {
        device.grab(true)?;
        self.shared.system_sleeps = device.system_sleeps();
        self.use_zone();
        self.read_link();
        // While the list is being read, the launcher's words stay up for a moment.
        if self.loading.is_none() {
            self.first_screen(device, started, launch_ms)?;
            self.ask_kindle();
        }
        Ok(())
    }

    /// One turn of the loop: what is due, then one event or one piece of work.
    /// Says how the run ends, once it does.
    fn turn(
        &mut self,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        run: &mut Run,
    ) -> io::Result<Option<Ended>> {
        if self.hold_due(device)? {
            return Ok(Some(Ended::Exit));
        }
        if let Some(ended) = run.over() {
            return Ok(Some(ended));
        }
        if self.flush_before_next(device, events, &mut run.deferred)? {
            return Ok(None);
        }
        self.again_due(device, run)?;
        self.light_due(device)?;
        self.banner_due(device, run)?;
        if !run.asleep {
            self.idle_due(device);
            self.wifi_due();
            self.search_look();
            self.layout_ahead_due();
        }
        self.watch_reading(run.asleep);
        let busy = !run.asleep && self.with_screen(|s, _, _| s.has_idle_work());
        self.beat(busy);
        match self.next_step(device, events, run, busy) {
            Next::Event(event) => {
                self.beat(true);
                return self.handle(event, device, events, run);
            }
            Next::Work => self.work(device)?,
            Next::TimedOut => self.timed_out(device, run.asleep)?,
            Next::Closed => return Ok(Some(Ended::Quit)),
        }
        Ok(None)
    }

    /// Draws what is pending, unless a touch is waiting to be taken first. True
    /// if it did.
    fn flush_before_next(
        &mut self,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        deferred: &mut Option<Event>,
    ) -> io::Result<bool> {
        if self.pending.is_none() && self.unshown.is_none() {
            return Ok(false);
        }
        let mut next = deferred.take().or_else(|| events.try_recv().ok());
        if next.is_none() {
            // Taps made while the display is busy are taken first.
            device.wait()?;
            next = events.try_recv().ok();
        }
        // A moving finger never stops sending: what goes along with it is shown
        // all the same, at the latest place.
        let moves = |next: &Option<Event>| matches!(next, Some(Event::Touch(Gesture::Move { .. })));
        let following = self.is_following();
        while following && moves(&next) {
            let Ok(later) = events.try_recv() else {
                break;
            };
            next = Some(later);
        }
        let another = next.as_ref().is_some_and(Event::is_input) && !(following && moves(&next));
        *deferred = next;
        if another {
            return Ok(false);
        }
        self.flush(device)?;
        Ok(true)
    }

    /// Draws the page once more after waking.
    fn again_due(&mut self, device: &mut dyn Device, run: &mut Run) -> io::Result<()> {
        if run.again.is_some_and(|due| Instant::now() >= due) {
            run.again = None;
            self.redraw(device, Refresh::Full)?;
        }
        Ok(())
    }

    /// Lights the screen again, after waking or when sleep did not come.
    fn light_due(&mut self, device: &mut dyn Device) -> io::Result<()> {
        if self.light.due.is_some_and(|due| Instant::now() >= due) {
            self.light.back();
            // The Kindle did not go to sleep.
            if std::mem::take(&mut self.closing) {
                self.pop(device)?;
            }
        }
        Ok(())
    }

    /// Shows the bottom of the page once more, after a long sleep.
    fn banner_due(&mut self, device: &mut dyn Device, run: &mut Run) -> io::Result<()> {
        if run.banner.is_some_and(|due| Instant::now() >= due) {
            run.banner = None;
            let (width, height) = (self.canvas.width, self.canvas.height);
            let tenth = (height + BOTTOM_PARTS - 1) / BOTTOM_PARTS;
            let bottom = Rect::new(0, height - tenth, width, tenth);
            self.show_part(device, bottom, Refresh::Partial)?;
        }
        Ok(())
    }

    /// Takes the next event, and waits for one if there is nothing else to do.
    fn next_step(
        &mut self,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        run: &mut Run,
        busy: bool,
    ) -> Next {
        if let Some(event) = run.deferred.take() {
            return Next::Event(event);
        }
        if busy {
            return match events.try_recv() {
                Ok(event) => Next::Event(event),
                Err(TryRecvError::Empty) => Next::Work,
                Err(TryRecvError::Disconnected) => Next::Closed,
            };
        }
        let rest = (!run.asleep)
            .then(|| self.with_screen(|s, _, _| s.resting()))
            .flatten();
        self.rest = rest.map(|wait| self.rest.unwrap_or_else(|| Instant::now() + wait));
        if !run.asleep {
            self.before_waiting(device);
        }
        match events.recv_timeout(self.wait_time(run)) {
            Ok(event) => Next::Event(event),
            Err(RecvTimeoutError::Timeout) => Next::TimedOut,
            Err(RecvTimeoutError::Disconnected) => Next::Closed,
        }
    }

    /// What is done once the screen is shown, before waiting while awake.
    fn before_waiting(&mut self, device: &mut dyn Device) {
        // After the screen is shown, so that it delays nothing.
        // Not while charging, when it causes trouble: the timer
        // is then reset only if it would end too soon.
        if std::mem::take(&mut self.used)
            && !device.charging()
            && self.idle.touch_reset(Instant::now())
        {
            device.user_active();
        }
        // Not complete while something waits for the finger.
        if self.rest.is_none() {
            device.idle();
        }
        // Off the way to the first screen, and once KOReader's
        // data has been taken over.
        if self.loading.is_none() {
            self.tidy_statistics();
        }
    }

    /// How long to wait for an event: until the first thing that is due.
    fn wait_time(&self, run: &Run) -> Duration {
        let asleep = run.asleep;
        let total = run.limits.total.saturating_sub(run.started.elapsed());
        let mut wait = if asleep {
            total
        } else {
            total.min(run.limits.idle.saturating_sub(run.touched.elapsed()))
        };
        if let Some(loading) = self.loading.as_ref().filter(|_| !asleep) {
            wait = wait.min(loading.due.saturating_duration_since(Instant::now()));
        }
        if let Some(press) = self.press.as_ref().filter(|p| !p.held && !asleep) {
            wait = wait.min(press.due.saturating_duration_since(Instant::now()));
        }
        for due in [run.again, run.banner].into_iter().flatten() {
            wait = wait.min(due.saturating_duration_since(Instant::now()));
        }
        if let Some(due) = self.light.due {
            wait = wait.min(due.saturating_duration_since(Instant::now()));
        }
        if let Some(due) = self.rest {
            wait = wait.min(due.saturating_duration_since(Instant::now()));
        }
        if !asleep {
            let after = self.shared.settings.sleep_after_minutes;
            let due = [
                self.idle.sleep_at(after),
                self.idle.keep_at(after),
                self.shared.wifi_off_at(self.minute),
                self.search_due(),
                self.shared.ahead.due(),
            ];
            for due in due.into_iter().flatten() {
                wait = wait.min(due.saturating_duration_since(Instant::now()));
            }
        }
        wait
    }

    /// The wait is over without an event.
    fn timed_out(&mut self, device: &mut dyn Device, asleep: bool) -> io::Result<()> {
        let due = |l: &Loading| Instant::now() >= l.due;
        if !asleep && self.loading.as_ref().is_some_and(due) {
            self.announce(device)?;
        }
        if self.rest.is_some_and(|due| Instant::now() >= due) {
            self.rest = None;
            self.fonts.start_screen();
            let areas = self.with_screen(|s, canvas, context| s.rested(canvas, context));
            self.fonts.end_screen();
            self.drawn(areas, Refresh::Partial);
        }
        Ok(())
    }

    /// Nothing to answer: one more cover or page. What was drawn is shown once
    /// all of it is there.
    fn work(&mut self, device: &mut dyn Device) -> io::Result<()> {
        let (areas, done) = self.with_screen(|s, canvas, context| {
            let areas = s.do_idle_work(canvas, context);
            (areas, s.has_partial_picture() || !s.has_idle_work())
        });
        for area in areas {
            self.dirty = Some(union(self.dirty, area));
        }
        if done && let Some(area) = self.dirty.take() {
            self.show_part(device, area, Refresh::Partial)?;
            self.facts.memory = memory();
            self.log
                .line(&format!("covers shown, {}", self.facts.memory));
        }
        Ok(())
    }

    /// Answers one event. Says how the run ends, if it does.
    fn handle(
        &mut self,
        event: Event,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        run: &mut Run,
    ) -> io::Result<Option<Ended>> {
        match event {
            Event::Quit => return Ok(Some(Ended::Quit)),
            Event::InputLost => return Ok(Some(Ended::InputLost)),
            Event::Listed => self.listed(device, run)?,
            Event::Sleep if !run.asleep => self.fall_asleep(device, run)?,
            Event::Wake if run.asleep => return self.wake(device, events, run),
            // Woken before it slept at all.
            Event::Wake => self.stay_awake(device)?,
            Event::Message(message) if run.asleep => run.kept.push(message),
            Event::Message(message) => {
                return self.deliver(&message, device, events, &mut run.deferred);
            }
            // Nothing on screen yet to have touched.
            Event::Touch(_) | Event::PageButton { .. }
                if self.loading.as_ref().is_some_and(|l| !l.shown) => {}
            Event::Touch(gesture) if !run.asleep => {
                return self.touch(gesture, device, events, run);
            }
            Event::PageButton { forward } if !run.asleep => {
                return self.page_button(forward, device, events, run);
            }
            _ => {}
        }
        Ok(None)
    }

    /// A result from another thread, while awake.
    fn deliver(
        &mut self,
        message: &Message,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        deferred: &mut Option<Event>,
    ) -> io::Result<Option<Ended>> {
        if self.message(message, device)? {
            return Ok(Some(Ended::Exit));
        }
        self.drop_queued_touches(events, deferred);
        Ok(None)
    }
}
