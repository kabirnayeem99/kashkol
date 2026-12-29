//! Touches: taps, swipes and a finger that is held.

use std::io;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use super::run::Run;
use super::{App, Device, Ended, Event};
use crate::gesture_actions::{self, Action, InFront};
use crate::screens::{Refresh, ScreenName, ScreenRequest};
use crate::touch::Gesture;

pub(super) struct Press {
    /// When the finger counts as held.
    pub(super) due: Instant,
    pub(super) held: bool,
    at: (i32, i32),
}

/// How long a finger stays still to be a hold.
const HOLD: Duration = Duration::from_millis(600);

impl App {
    pub(super) fn gesture(
        &mut self,
        gesture: Gesture,
        device: &mut dyn Device,
    ) -> io::Result<bool> {
        match gesture {
            Gesture::Press { x, y } => {
                self.down = Some((x, y));
                self.press = Some(Press {
                    due: Instant::now() + HOLD,
                    held: false,
                    at: (x, y),
                });
                return Ok(false);
            }
            Gesture::Move { x, y } => {
                return match &mut self.press {
                    Some(press) if press.held => {
                        press.at = (x, y);
                        let request = self.with_screen(|s, _, context| s.drag(x, y, context));
                        self.apply(request, device)
                    }
                    // It moved before it was held: a swipe, perhaps.
                    _ => {
                        self.press = None;
                        Ok(false)
                    }
                };
            }
            _ => {}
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

    fn meaning(&mut self, gesture: Gesture) -> Option<Action> {
        let front = self.stack.last().map_or(InFront::Other, |top| {
            if top.screen.is_quick_panel() {
                InFront::QuickPanel
            } else {
                top.screen.in_front()
            }
        });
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
                Ok(Event::Touch(_)) => {}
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
        run.touched = Instant::now();
        self.idle.touched(run.touched);
        self.shared.ahead.touched();
        self.used = true;
        // Touched while waiting for sleep: lit again at once.
        self.light.back();
        self.closing = false;
        if self.gesture(gesture, device)? {
            return Ok(Some(Ended::Exit));
        }
        if std::mem::take(&mut self.shared.sleep_asked) {
            self.light_out(run.touched);
            self.closing = true;
            // Within some seconds it sleeps, or is taken not to.
            self.light.due = Some(Instant::now() + self.minute / 12);
        }
        self.drop_queued_touches(events, &mut run.deferred);
        Ok(None)
    }
}
