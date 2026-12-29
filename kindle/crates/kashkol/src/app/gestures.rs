//! Touches: taps, swipes and a finger that is held. And the page buttons,
//! which count as the reader's doing in the same way.

use super::SLEEP_WAIT_PART;
use std::io;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use super::run::Run;
use super::{App, Ended};
use crate::device::Device;
use crate::device::events::Event;
use crate::device::refresh::Refresh;
use crate::device::touch::Gesture;
use crate::gesture_actions::{self, Action, InFront};
use crate::screens::{ScreenName, ScreenRequest};

pub(super) struct Press {
    /// When the finger counts as held.
    pub(super) due: Instant,
    pub(super) held: bool,
    at: (i32, i32),
}

/// A finger on the left edge that the light follows.
pub(super) struct LightFinger {
    /// The steps already taken since it came down.
    steps: i32,
    at: Instant,
}

/// A finger that something on the screen goes along with.
pub(super) struct Followed {
    /// Where it was last.
    to: (i32, i32),
    at: Instant,
}

/// Between two changes of the light under a moving finger: the Kindle takes a
/// moment for each.
const LIGHT_PAUSE: Duration = Duration::from_millis(80);
/// How long a finger stays still to be a hold.
const HOLD: Duration = Duration::from_millis(600);

/// Where a movement ended, if it says so in both directions.
fn lifted_at(gesture: Gesture) -> Option<(i32, i32)> {
    match gesture {
        Gesture::Slant { x, y, dx, dy } => Some((x + dx, y + dy)),
        Gesture::Side { x, y, dx } => Some((x + dx, y)),
        Gesture::Lift { x, y } if (x, y) != (0, 0) => Some((x, y)),
        _ => None,
    }
}

impl App {
    pub(super) fn gesture(
        &mut self,
        gesture: Gesture,
        device: &mut dyn Device,
    ) -> io::Result<bool> {
        match gesture {
            Gesture::Press { x, y } => {
                self.down = Some((x, y));
                self.light_finger = None;
                self.followed = None;
                self.press = Some(Press {
                    due: Instant::now() + HOLD,
                    held: false,
                    at: (x, y),
                });
                return Ok(false);
            }
            Gesture::Move { x, y } => return self.moves((x, y), device),
            _ => {}
        }
        if let Some(ended) = self.ends_along(gesture, device)? {
            return Ok(ended);
        }
        // The end of a held finger is its lifting, whatever it looks like.
        if let Some(press) = self.press.take().filter(|p| p.held) {
            let (x, y) = match gesture {
                Gesture::Lift { x, y } if (x, y) != (0, 0) => (x, y),
                _ => press.at,
            };
            let request = self.with_screen(|s, _, context| s.lift(x, y, context));
            return self.apply(request, device);
        }
        let started = Instant::now();
        let loading = self.loading.is_some();
        let action = self.meaning(gesture).filter(|_| !loading);
        // For all that takes no notice of slants.
        let gesture = gesture.otherwise();
        if let Some(action) = action
            && let Some(ended) = self.act(action, started, device)?
        {
            return Ok(ended);
        }
        let travel = match gesture {
            Gesture::Swipe { x, y, dy } => Some(((x, y), (x, y + dy))),
            Gesture::Side { x, y, dx } => Some(((x, y), (x + dx, y))),
            Gesture::Lift { x, y } if (x, y) != (0, 0) => self.down.map(|from| (from, (x, y))),
            _ => None,
        };
        if let Some((from, to)) = travel
            && let Some(request) = self.with_screen(|s, _, context| s.slide(from, to, context))
        {
            return self.apply(request, device);
        }
        let request = match gesture {
            Gesture::Tap { x, y } => {
                self.facts.touch = Some((x, y));
                let metrics = self.metrics;
                let outside = self
                    .stack
                    .last()
                    .and_then(|top| top.screen.area(&metrics))
                    .is_some_and(|area| !area.contains(x, y));
                match self.with_screen(|s, _, context| s.tap(x, y, context)) {
                    // Every screen over another can be left this way.
                    ScreenRequest::Nothing if outside => ScreenRequest::Back,
                    request => request,
                }
            }
            Gesture::Swipe { dy, .. } => self.with_screen(|s, _, context| s.swipe(dy, context)),
            Gesture::Side { dx, .. } => {
                self.with_screen(|s, _, context| s.swipe_sideways(dx, context))
            }
            // Lifted before the app saw that it was held.
            Gesture::Hold { x, y } => {
                let held = self.with_screen(|s, _, context| s.hold(x, y, context));
                if self.apply(held, device)? {
                    return Ok(true);
                }
                self.with_screen(|s, _, context| s.lift(x, y, context))
            }
            Gesture::Press { .. }
            | Gesture::Move { .. }
            | Gesture::Lift { .. }
            | Gesture::TwoDown
            | Gesture::Slant { .. } => ScreenRequest::Nothing,
        };
        let scrolled = matches!(gesture, Gesture::Swipe { .. })
            && matches!(request, ScreenRequest::Redraw(Refresh::Partial));
        let ended = self.apply(request, device)?;
        if scrolled {
            let took = started.elapsed().as_millis() as u64;
            self.facts.scroll_ms = Some(took);
            self.log.line(&format!("scroll {took} ms"));
        }
        Ok(ended)
    }

    /// A finger that moves while it is down.
    fn moves(&mut self, to: (i32, i32), device: &mut dyn Device) -> io::Result<bool> {
        if let Some(ended) = self.goes_along(to, device)? {
            return Ok(ended);
        }
        match &mut self.press {
            Some(press) if press.held => {
                press.at = to;
                let request = self.with_screen(|s, _, context| s.drag(to.0, to.1, context));
                self.apply(request, device)
            }
            // It moved before it was held: a swipe, perhaps.
            _ => {
                self.press = None;
                self.light_follows(to, LIGHT_PAUSE, device)
            }
        }
    }

    /// Lets the screen in front go along with a moving finger, not sooner than
    /// [`LIGHT_PAUSE`] after the last time. `None` if it does not.
    fn goes_along(&mut self, to: (i32, i32), device: &mut dyn Device) -> io::Result<Option<bool>> {
        if let Some(followed) = &mut self.followed {
            followed.to = to;
            if followed.at.elapsed() < LIGHT_PAUSE {
                return Ok(Some(false));
            }
        }
        let Some(from) = self.down else {
            return Ok(None);
        };
        let Some(request) = self.with_screen(|s, _, context| s.follow(from, to, context)) else {
            return Ok(None);
        };
        let at = Instant::now();
        self.followed = Some(Followed { to, at });
        // It is not to count as held from here on.
        self.press = None;
        self.apply(request, device).map(Some)
    }

    /// The end of a finger that something went along with. `None` if nothing
    /// did.
    fn ends_along(
        &mut self,
        gesture: Gesture,
        device: &mut dyn Device,
    ) -> io::Result<Option<bool>> {
        if let Some(followed) = self.followed.take() {
            self.press = None;
            let to = lifted_at(gesture).unwrap_or(followed.to);
            let request = self
                .down
                .and_then(|from| self.with_screen(|s, _, context| s.follow(from, to, context)));
            let ended = request.map_or(Ok(false), |request| self.apply(request, device));
            return ended.map(Some);
        }
        if self.light_finger.is_some() {
            // Whatever it ends as, it was for the light and turns no page.
            let to = match gesture.otherwise() {
                Gesture::Swipe { x, y, dy } => Some((x, y + dy)),
                Gesture::Lift { x, y } if (x, y) != (0, 0) => Some((x, y)),
                _ => None,
            };
            let ended = to.map_or(Ok(false), |to| {
                self.light_follows(to, Duration::ZERO, device)
            });
            self.light_finger = None;
            return ended.map(Some);
        }
        Ok(None)
    }

    /// Whether something on the screen moves with the finger.
    pub(super) fn is_following(&self) -> bool {
        self.followed.is_some() || self.light_finger.is_some()
    }

    /// Sets the light by how far the finger has gone, not sooner than `pause`
    /// after the last time.
    fn light_follows(
        &mut self,
        to: (i32, i32),
        pause: Duration,
        device: &mut dyn Device,
    ) -> io::Result<bool> {
        let Some(from) = self.down.filter(|_| self.loading.is_none()) else {
            return Ok(false);
        };
        let (settings, metrics) = (&self.shared.settings, &self.metrics);
        let (taken, steps) = match &self.light_finger {
            Some(finger) if finger.at.elapsed() < pause => return Ok(false),
            // Once it follows, it also goes all the way back.
            Some(finger) => {
                let steps = gesture_actions::light_steps(metrics, to.1 - from.1);
                (finger.steps, Some(steps))
            }
            None => {
                let front = self.front();
                let steps = gesture_actions::light_while_moving(settings, metrics, from, to, front);
                (0, steps)
            }
        };
        let Some(steps) = steps.filter(|steps| *steps != taken) else {
            return Ok(false);
        };
        self.light_finger = Some(LightFinger {
            steps,
            at: Instant::now(),
        });
        let action = Action::Light(steps - taken);
        match self.with_screen(|s, _, context| s.carry_out(action, context)) {
            Some(request) => self.apply(request, device),
            None => Ok(false),
        }
    }

    /// Does what a movement means, if it is for the app or the screen.
    fn act(
        &mut self,
        action: Action,
        started: Instant,
        device: &mut dyn Device,
    ) -> io::Result<Option<bool>> {
        if action == Action::QuickPanel {
            let ended = self.open_screen(ScreenName::QuickPanel, device)?;
            let light = self.shared.light.map_or("not known", |_| "known");
            self.log.line(&format!(
                "quick panel shown {} ms after the swipe, light {light}",
                started.elapsed().as_millis()
            ));
            return Ok(Some(ended));
        }
        let request = self.with_screen(|s, _, context| s.carry_out(action, context));
        request
            .map(|request| self.apply(request, device))
            .transpose()
    }

    fn front(&self) -> InFront {
        self.stack.last().map_or(InFront::Other, |top| {
            if top.screen.is_quick_panel() {
                InFront::QuickPanel
            } else {
                top.screen.in_front()
            }
        })
    }

    fn meaning(&mut self, gesture: Gesture) -> Option<Action> {
        let front = self.front();
        gesture_actions::movement(&self.shared.settings, &self.metrics, gesture, front)
    }

    /// The finger has been still long enough.
    pub(super) fn hold_due(&mut self, device: &mut dyn Device) -> io::Result<bool> {
        let Some(press) = &mut self.press else {
            return Ok(false);
        };
        if press.held || Instant::now() < press.due {
            return Ok(false);
        }
        press.held = true;
        let (x, y) = press.at;
        let request = self.with_screen(|s, _, context| s.hold(x, y, context));
        self.apply(request, device)
    }

    /// After a book has appeared: a second tap made while it was opening is
    /// not for its first page.
    pub(super) fn drop_queued_touches(
        &mut self,
        events: &Receiver<Event>,
        deferred: &mut Option<Event>,
    ) {
        if !std::mem::take(&mut self.drop_touches) {
            return;
        }
        while deferred.is_none() {
            match events.try_recv() {
                Ok(event) if event.is_input() => {}
                Ok(other) => *deferred = Some(other),
                Err(_) => break,
            }
        }
    }

    /// A touch while awake: it counts against sleep, and the screens get it.
    /// Says how the run ends, if it does.
    pub(super) fn touch(
        &mut self,
        gesture: Gesture,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        run: &mut Run,
    ) -> io::Result<Option<Ended>> {
        self.input(device, events, run, |app, device| {
            app.gesture(gesture, device)
        })
    }

    /// A page button, while awake.
    pub(super) fn page_button(
        &mut self,
        forward: bool,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        run: &mut Run,
    ) -> io::Result<Option<Ended>> {
        self.input(device, events, run, |app, device| {
            let request = app.with_screen(|s, _, context| s.page_button(forward, context));
            app.apply(request, device)
        })
    }

    /// Something the reader did, and what is done with it: `act` says whether
    /// the app is to end.
    fn input(
        &mut self,
        device: &mut dyn Device,
        events: &Receiver<Event>,
        run: &mut Run,
        act: impl FnOnce(&mut App, &mut dyn Device) -> io::Result<bool>,
    ) -> io::Result<Option<Ended>> {
        run.touched = Instant::now();
        self.idle.touched(run.touched);
        self.shared.ahead.touched();
        self.used = true;
        // Touched while waiting for sleep: lit again at once.
        self.light.back();
        self.closing = false;
        if act(self, device)? {
            return Ok(Some(Ended::Exit));
        }
        if std::mem::take(&mut self.shared.sleep_asked) {
            self.light_out(run.touched);
            self.closing = true;
            // Within some seconds it sleeps, or is taken not to.
            self.light.due = Some(Instant::now() + self.minute / SLEEP_WAIT_PART);
        }
        self.drop_queued_touches(events, &mut run.deferred);
        Ok(None)
    }
}
