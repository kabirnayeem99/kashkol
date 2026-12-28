//! Touches: taps, swipes and a finger that is held.

use std::io;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use super::run::Run;
use super::{App, Device, Ended, Event};
use crate::screens::{Outcome, Place, Refresh};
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
                        let outcome = self.with_screen(|s, _, context| s.drag(x, y, context));
                        self.apply(outcome, device)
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
            let outcome = self.with_screen(|s, _, context| s.lift(x, y, context));
            return self.apply(outcome, device);
        }
        let started = Instant::now();
        // From the top edge downwards, anywhere: the quick panel.
        if let Gesture::Swipe { y, dy, .. } = gesture
            && dy > 0
            && y < self.layout.key.height * 8 / 100
            && self.loading.is_none()
            && !self.stack.last().is_some_and(|l| l.screen.is_quick_panel())
        {
            let ended = self.open_place(Place::QuickPanel, device)?;
            let light = self.shared.light.map_or("not known", |_| "known");
            self.log.line(&format!(
                "quick panel shown {} ms after the swipe, light {light}",
                started.elapsed().as_millis()
            ));
            return Ok(ended);
        }
        let travel = match gesture {
            Gesture::Swipe { x, y, dy } => Some(((x, y), (x, y + dy))),
            Gesture::Side { x, y, dx } => Some(((x, y), (x + dx, y))),
            Gesture::Lift { x, y } if (x, y) != (0, 0) => self.down.map(|from| (from, (x, y))),
            _ => None,
        };
        if let Some((from, to)) = travel
            && let Some(outcome) = self.with_screen(|s, _, context| s.slide(from, to, context))
        {
            return self.apply(outcome, device);
        }
        let outcome = match gesture {
            Gesture::Tap { x, y } => {
                self.stats.touch = Some((x, y));
                let layout = self.layout;
                let outside = self
                    .stack
                    .last()
                    .and_then(|top| top.screen.area(&layout))
                    .is_some_and(|area| !area.contains(x, y));
                match self.with_screen(|s, _, context| s.tap(x, y, context)) {
                    // Every screen over another can be left this way.
                    Outcome::Nothing if outside => Outcome::Back,
                    outcome => outcome,
                }
            }
            Gesture::Swipe { dy, .. } => self.with_screen(|s, _, context| s.swipe(dy, context)),
            Gesture::Side { dx, .. } => self.with_screen(|s, _, context| s.side(dx, context)),
            // Lifted before the app saw that it was held.
            Gesture::Hold { x, y } => {
                let held = self.with_screen(|s, _, context| s.hold(x, y, context));
                if self.apply(held, device)? {
                    return Ok(true);
                }
                self.with_screen(|s, _, context| s.lift(x, y, context))
            }
            Gesture::Press { .. } | Gesture::Move { .. } | Gesture::Lift { .. } => Outcome::Nothing,
        };
        let scrolled = matches!(gesture, Gesture::Swipe { .. })
            && matches!(outcome, Outcome::Redraw(Refresh::Partial));
        let ended = self.apply(outcome, device)?;
        if scrolled {
            let took = started.elapsed().as_millis() as u64;
            self.stats.scroll_ms = Some(took);
            self.log.line(&format!("scroll {took} ms"));
        }
        Ok(ended)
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
        let outcome = self.with_screen(|s, _, context| s.hold(x, y, context));
        self.apply(outcome, device)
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
