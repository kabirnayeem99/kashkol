//! Raw input records to presses, taps, holds and swipes (multitouch slot
//! protocol, and the panels without slots that some Kindles have).

use crate::device::model::DeadSpot;

/// One `struct input_event` of a 32-bit kernel: two 32-bit times, type, code, value.
pub const RECORD: usize = 16;

/// A touch is a `Press`, perhaps some `Move`s, and then one of the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// A finger came down.
    Press {
        x: i32,
        y: i32,
    },
    /// It has left the place where it came down, and moved again.
    Move {
        x: i32,
        y: i32,
    },
    Tap {
        x: i32,
        y: i32,
    },
    /// From `x`, `y`; `dy` is the finger's travel, negative upwards.
    Swipe {
        x: i32,
        y: i32,
        dy: i32,
    },
    /// Travel to the side; negative is leftwards.
    Side {
        x: i32,
        y: i32,
        dx: i32,
    },
    /// Two fingers that came down together, both travelled down and are up.
    TwoDown,
    /// A short swipe at a slant, from `x`, `y`. Where a slant means nothing
    /// it is what [`Gesture::otherwise`] says.
    Slant {
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
    },
    /// A finger that stayed still, and was lifted.
    Hold {
        x: i32,
        y: i32,
    },
    /// Lifted after a movement that is none of these, or given up.
    Lift {
        x: i32,
        y: i32,
    },
}

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const SYN_DROPPED: u16 = 3;
const SLOT: u16 = 0x2f;
const POSITION_X: u16 = 0x35;
const POSITION_Y: u16 = 0x36;
const TRACKING_ID: u16 = 0x39;
/// On a panel without slots, its release says that the last finger is up.
const BTN_TOUCH: u16 = 0x14a;
/// The tracking id of no finger.
const NOBODY: i32 = -1;

/// The density the lengths here are given for.
const FINE: i32 = 300;
const THOUSAND: i64 = 1000;
/// Where in an event of the kernel its time's microseconds are
const MICROSECONDS_AT: usize = 4;
// At 300 ppi: a finger that stays this close to where it came down is a tap.
const TAP_RADIUS: i32 = 40;
const SWIPE_LENGTH: i32 = 100;
/// A slant travels at most this far either way: longer is a plain swipe.
const SLANT_LONGEST: i32 = 350;
/// And its shorter way is at least this many thousandths of its longer one:
/// between 35 and 55 degrees. A thumb's page swipe is an arc and stays
/// under that.
const SLANT_LEAST: i64 = 700;
/// Milliseconds.
const HOLD: i64 = 600;
/// A second finger that comes down this soon after the first belongs to it,
/// in milliseconds; a later one is a palm or a mistake.
const TOGETHER: i64 = 250;

/// One axis of the touch sensor: the range it reports and the pixels it covers.
#[derive(Clone, Copy, Debug)]
pub struct Axis {
    pub min: i32,
    pub max: i32,
    pub pixels: i32,
}

impl Axis {
    fn apply(&self, raw: i32) -> i32 {
        let range = i64::from(self.max) - i64::from(self.min);
        if range <= 0 {
            return raw;
        }
        let at = (i64::from(raw) - i64::from(self.min)) * i64::from(self.pixels - 1) / range;
        at.clamp(0, i64::from(self.pixels - 1)) as i32
    }
}

/// How the touch sensor's figures relate to the screen.
#[derive(Clone, Copy, Debug)]
pub struct TouchSensor {
    pub x: Axis,
    pub y: Axis,
    pub dpi: i32,
    /// The panel numbers its fingers' slots. Without, each report names its
    /// fingers by their tracking ids alone.
    pub slotted: bool,
    /// The Kindle is held upside down.
    pub turned: bool,
    /// Where a finger that comes down is not one.
    pub dead_spots: &'static [DeadSpot],
}

impl Default for TouchSensor {
    /// Figures that are already screen pixels, at 300 ppi.
    fn default() -> Self {
        let same = Axis {
            min: 0,
            max: 0,
            pixels: 0,
        };
        TouchSensor {
            x: same,
            y: same,
            dpi: FINE,
            slotted: true,
            turned: false,
            dead_spots: &[],
        }
    }
}
const SLOTS: usize = 10;

/// The kernel sends a place only when it changes, also from one finger to the
/// next, so it is kept after the finger is up. `None` until it is first sent.
#[derive(Clone, Copy)]
struct Slot {
    x: Option<i32>,
    y: Option<i32>,
    down: bool,
    /// The tracking id of the finger on it, also of one that is ignored.
    id: i32,
    /// Came down, and is not yet known to be outside the dead spots.
    fresh: bool,
}

impl Default for Slot {
    fn default() -> Self {
        Slot {
            x: None,
            y: None,
            down: false,
            id: NOBODY,
            fresh: false,
        }
    }
}

impl Slot {
    /// The place as the panel has it.
    fn raw_place(&self) -> Option<(i32, i32)> {
        self.x.zip(self.y)
    }
}

struct Track {
    slot: usize,
    start: Option<(i32, i32)>,
    moved: bool,
    /// When the finger came down, in milliseconds.
    since: i64,
    /// Where it was last reported.
    at: (i32, i32),
}

/// One of two fingers that came down together.
#[derive(Clone, Copy)]
struct Finger {
    slot: usize,
    start: Option<(i32, i32)>,
}

#[derive(Default)]
pub struct Recogniser {
    /// The time of the event at hand, in milliseconds.
    now: i64,
    sensor: TouchSensor,
    slots: [Slot; SLOTS],
    current: usize,
    track: Option<Track>,
    /// A second finger came down: ignore everything until all are up.
    spoiled: bool,
    /// The two that spoiled it, while they may still be a gesture.
    pair: Option<[Finger; 2]>,
    lifted: bool,
    /// A press was reported and must be ended.
    cancelled: bool,
    /// Events were lost: the rest up to the next report belongs to them.
    lost: bool,
}

impl Recogniser {
    pub fn new(sensor: TouchSensor) -> Self {
        Recogniser {
            sensor,
            ..Recogniser::default()
        }
    }

    /// Forgets a half-seen touch. The places stay: the kernel does not send
    /// them again for a finger that comes down where the last one was.
    pub fn reset(&mut self) {
        let slots = self.slots.map(|slot| Slot {
            down: false,
            id: NOBODY,
            fresh: false,
            ..slot
        });
        *self = Recogniser {
            slots,
            current: self.current,
            ..Recogniser::new(self.sensor)
        };
    }

    pub fn record(&mut self, record: &[u8; RECORD]) -> Option<Gesture> {
        let kind = u16::from_le_bytes([record[8], record[9]]);
        let code = u16::from_le_bytes([record[10], record[11]]);
        let value = i32::from_le_bytes([record[12], record[13], record[14], record[15]]);
        let part = |at: usize| i32::from_le_bytes(std::array::from_fn(|i| record[at + i]));
        self.at(i64::from(part(0)) * THOUSAND + i64::from(part(MICROSECONDS_AT)) / THOUSAND);
        self.event(kind, code, value)
    }

    /// Sets the time of the events that follow.
    pub fn at(&mut self, milliseconds: i64) {
        self.now = milliseconds;
    }

    pub fn event(&mut self, kind: u16, code: u16, value: i32) -> Option<Gesture> {
        if self.lost {
            self.lost = (kind, code) != (EV_SYN, SYN_REPORT);
            return None;
        }
        match (kind, code) {
            (EV_ABS, SLOT) => self.current = usize::try_from(value).unwrap_or(0),
            (EV_ABS, TRACKING_ID) if !self.sensor.slotted && value >= 0 => {
                self.current = self.slot_of(value);
                if self.current < SLOTS {
                    self.tracking_id(value);
                }
            }
            (EV_ABS, _) if self.current >= SLOTS => {}
            (EV_ABS, POSITION_X) => {
                self.slots[self.current].x = Some(self.sensor.x.apply(value));
            }
            (EV_ABS, POSITION_Y) => {
                self.slots[self.current].y = Some(self.sensor.y.apply(value));
            }
            (EV_ABS, TRACKING_ID) => self.tracking_id(value),
            (EV_KEY, BTN_TOUCH) if !self.sensor.slotted && value == 0 => {
                for slot in 0..SLOTS {
                    self.lift_off(slot);
                }
            }
            (EV_SYN, SYN_REPORT) => return self.report(),
            (EV_SYN, SYN_DROPPED) => {
                *self = Recogniser::new(self.sensor);
                self.lost = true;
            }
            _ => {}
        }
        None
    }

    /// Without slots: the finger's own, or a free one for a new finger.
    fn slot_of(&self, id: i32) -> usize {
        let find = |id| self.slots.iter().position(|slot| slot.id == id);
        find(id).or_else(|| find(NOBODY)).unwrap_or(SLOTS)
    }

    fn tracking_id(&mut self, id: i32) {
        if id < 0 {
            // Only a panel with slots says this: newer ones of a model
            // without them are of that kind.
            self.sensor.slotted = true;
            self.lift_off(self.current);
            return;
        }
        // Without slots every report names the finger again.
        if !self.sensor.slotted && self.slots[self.current].id == id {
            return;
        }
        let slot = &mut self.slots[self.current];
        slot.id = id;
        if self.sensor.dead_spots.is_empty() {
            self.come_down(self.current);
        } else {
            // Its place comes after its id.
            slot.fresh = true;
        }
    }

    fn come_down(&mut self, at: usize) {
        self.slots[at].down = true;
        match &self.track {
            None if !self.spoiled => {
                self.track = Some(Track {
                    slot: at,
                    start: None,
                    moved: false,
                    since: self.now,
                    at: (0, 0),
                });
            }
            Some(t) if t.slot != at => {
                let finger = |slot, start| Finger { slot, start };
                self.pair = (self.now - t.since <= TOGETHER)
                    .then(|| [finger(t.slot, t.start), finger(at, None)]);
                self.spoiled = true;
                self.cancelled = t.start.is_some();
                self.track = None;
            }
            // A third finger, or one set down again.
            _ => self.pair = None,
        }
    }

    fn lift_off(&mut self, at: usize) {
        if at >= SLOTS {
            return;
        }
        // One that came and went within a report.
        self.judge(at);
        let slot = &mut self.slots[at];
        (slot.down, slot.id) = (false, NOBODY);
        if self.track.as_ref().is_some_and(|t| t.slot == at) {
            self.lifted = true;
        }
    }

    /// Lets a new finger count, unless it came down in a dead spot: then it is
    /// as if it were not there.
    fn judge(&mut self, at: usize) {
        if !std::mem::take(&mut self.slots[at].fresh) {
            return;
        }
        let dead = self.slots[at]
            .raw_place()
            .is_some_and(|place| self.sensor.dead_spots.iter().any(|s| s.covers(place)));
        if !dead {
            self.come_down(at);
        }
    }

    /// Where the finger in a slot is, on the screen as it is held.
    fn place(&self, slot: usize) -> Option<(i32, i32)> {
        let (x, y) = self.slots[slot].raw_place()?;
        Some(if self.sensor.turned {
            (self.sensor.x.pixels - 1 - x, self.sensor.y.pixels - 1 - y)
        } else {
            (x, y)
        })
    }

    /// Whether both fingers travelled far enough, and downwards.
    fn both_down(&self, pair: [Finger; 2]) -> bool {
        let length = SWIPE_LENGTH * self.sensor.dpi / FINE;
        pair.iter().all(|finger| {
            finger
                .start
                .zip(self.place(finger.slot))
                .is_some_and(|(from, to)| {
                    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                    dy >= length && dy > dx.abs()
                })
        })
    }

    fn report(&mut self) -> Option<Gesture> {
        for slot in 0..SLOTS {
            self.judge(slot);
        }
        if let Some(mut pair) = self.pair {
            for finger in &mut pair {
                finger.start = finger.start.or(self.place(finger.slot));
            }
            self.pair = Some(pair);
        }
        let all_up = self.spoiled && self.slots.iter().all(|s| !s.down);
        if all_up {
            self.spoiled = false;
        }
        if std::mem::take(&mut self.cancelled) {
            return Some(Gesture::Lift { x: 0, y: 0 });
        }
        if all_up && let Some(pair) = self.pair.take() {
            return self.both_down(pair).then_some(Gesture::TwoDown);
        }
        let place = self.place(self.track.as_ref()?.slot);
        let track = self.track.as_mut()?;
        let Some(at) = place else {
            // Nobody knows where it is, so it does nothing.
            if std::mem::take(&mut self.lifted) {
                self.track = None;
            }
            return None;
        };
        let first = track.start.is_none();
        // Positions of a new contact arrive before the first report.
        let (x0, y0) = *track.start.get_or_insert(at);
        let (dx, dy) = (at.0 - x0, at.1 - y0);
        let radius = TAP_RADIUS * self.sensor.dpi / FINE;
        track.moved |= dx.abs() > radius || dy.abs() > radius;
        let changed = std::mem::replace(&mut track.at, at) != at;
        if !std::mem::take(&mut self.lifted) {
            return if first {
                Some(Gesture::Press { x: x0, y: y0 })
            } else if track.moved && changed {
                Some(Gesture::Move { x: at.0, y: at.1 })
            } else {
                None
            };
        }
        let (moved, held) = (track.moved, self.now - track.since >= HOLD);
        self.track = None;
        let length = SWIPE_LENGTH * self.sensor.dpi / FINE;
        Some(if !moved && held {
            Gesture::Hold { x: x0, y: y0 }
        } else if !moved {
            Gesture::Tap { x: x0, y: y0 }
        } else if slanted(dx, dy, self.sensor.dpi) {
            Gesture::Slant {
                x: x0,
                y: y0,
                dx,
                dy,
            }
        } else {
            straight((x0, y0), (dx, dy), length)
        })
    }
}

fn slanted(dx: i32, dy: i32, dpi: i32) -> bool {
    let (short, long) = (dx.abs().min(dy.abs()), dx.abs().max(dy.abs()));
    (SWIPE_LENGTH * dpi / FINE..=SLANT_LONGEST * dpi / FINE).contains(&long)
        && i64::from(short) * THOUSAND >= i64::from(long) * SLANT_LEAST
}

/// A movement that is a swipe up or down, to the side, or neither.
fn straight((x, y): (i32, i32), (dx, dy): (i32, i32), length: i32) -> Gesture {
    if dy.abs() >= length && dy.abs() > dx.abs() {
        Gesture::Swipe { x, y, dy }
    } else if dx.abs() >= length && dx.abs() > dy.abs() {
        Gesture::Side { x, y, dx }
    } else {
        Gesture::Lift {
            x: x + dx,
            y: y + dy,
        }
    }
}

impl Gesture {
    /// A slant as the swipe it is where slants mean nothing; anything else as
    /// it is.
    pub fn otherwise(self) -> Gesture {
        match self {
            // It was long enough either way, or it would be no slant.
            Gesture::Slant { x, y, dx, dy } => straight((x, y), (dx, dy), 0),
            other => other,
        }
    }
}

#[cfg(test)]
mod tests;
