//! Raw input records to presses, taps, holds and swipes (multitouch slot
//! protocol).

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
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const SYN_DROPPED: u16 = 3;
const SLOT: u16 = 0x2f;
const POSITION_X: u16 = 0x35;
const POSITION_Y: u16 = 0x36;
const TRACKING_ID: u16 = 0x39;

// At 300 ppi: a finger that stays this close to where it came down is a tap.
const TAP_RADIUS: i32 = 40;
const SWIPE_LENGTH: i32 = 100;
/// Milliseconds.
const HOLD: i64 = 600;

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
            dpi: 300,
        }
    }
}
const SLOTS: usize = 10;

#[derive(Clone, Copy, Default)]
struct Slot {
    x: i32,
    y: i32,
    down: bool,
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
    lifted: bool,
    /// A press was reported and must be ended.
    cancelled: bool,
}

impl Recogniser {
    pub fn new(sensor: TouchSensor) -> Self {
        Recogniser {
            sensor,
            ..Recogniser::default()
        }
    }

    pub fn reset(&mut self) {
        *self = Recogniser::new(self.sensor);
    }

    pub fn record(&mut self, record: &[u8; RECORD]) -> Option<Gesture> {
        let kind = u16::from_le_bytes([record[8], record[9]]);
        let code = u16::from_le_bytes([record[10], record[11]]);
        let value = i32::from_le_bytes([record[12], record[13], record[14], record[15]]);
        let part = |at: usize| {
            i32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]])
        };
        self.at(i64::from(part(0)) * 1000 + i64::from(part(4)) / 1000);
        self.event(kind, code, value)
    }

    /// Sets the time of the events that follow.
    pub fn at(&mut self, milliseconds: i64) {
        self.now = milliseconds;
    }

    pub fn event(&mut self, kind: u16, code: u16, value: i32) -> Option<Gesture> {
        match (kind, code) {
            (EV_ABS, SLOT) => self.current = usize::try_from(value).unwrap_or(0),
            (EV_ABS, _) if self.current >= SLOTS => {}
            (EV_ABS, POSITION_X) => self.slots[self.current].x = self.sensor.x.apply(value),
            (EV_ABS, POSITION_Y) => self.slots[self.current].y = self.sensor.y.apply(value),
            (EV_ABS, TRACKING_ID) => {
                let down = value >= 0;
                self.slots[self.current].down = down;
                match &self.track {
                    None if down && !self.spoiled => {
                        self.track = Some(Track {
                            slot: self.current,
                            start: None,
                            moved: false,
                            since: self.now,
                            at: (0, 0),
                        });
                    }
                    Some(t) if down && t.slot != self.current => {
                        self.spoiled = true;
                        self.cancelled = t.start.is_some();
                        self.track = None;
                    }
                    Some(t) if !down && t.slot == self.current => self.lifted = true,
                    _ => {}
                }
            }
            (EV_SYN, SYN_REPORT) => return self.report(),
            (EV_SYN, SYN_DROPPED) => self.reset(),
            _ => {}
        }
        None
    }

    fn report(&mut self) -> Option<Gesture> {
        if self.spoiled && self.slots.iter().all(|s| !s.down) {
            self.spoiled = false;
        }
        if std::mem::take(&mut self.cancelled) {
            return Some(Gesture::Lift { x: 0, y: 0 });
        }
        let track = self.track.as_mut()?;
        let slot = self.slots[track.slot];
        let first = track.start.is_none();
        // Positions of a new contact arrive before the first report.
        let (x0, y0) = *track.start.get_or_insert((slot.x, slot.y));
        let (dx, dy) = (slot.x - x0, slot.y - y0);
        let radius = TAP_RADIUS * self.sensor.dpi / 300;
        track.moved |= dx.abs() > radius || dy.abs() > radius;
        let changed = std::mem::replace(&mut track.at, (slot.x, slot.y)) != (slot.x, slot.y);
        if !std::mem::take(&mut self.lifted) {
            return if first {
                Some(Gesture::Press { x: x0, y: y0 })
            } else if track.moved && changed {
                Some(Gesture::Move {
                    x: slot.x,
                    y: slot.y,
                })
            } else {
                None
            };
        }
        let (moved, held) = (track.moved, self.now - track.since >= HOLD);
        self.track = None;
        let length = SWIPE_LENGTH * self.sensor.dpi / 300;
        Some(if !moved && held {
            Gesture::Hold { x: x0, y: y0 }
        } else if !moved {
            Gesture::Tap { x: x0, y: y0 }
        } else if dy.abs() >= length && dy.abs() > dx.abs() {
            Gesture::Swipe { x: x0, y: y0, dy }
        } else if dx.abs() >= length && dx.abs() > dy.abs() {
            Gesture::Side { x: x0, y: y0, dx }
        } else {
            Gesture::Lift {
                x: slot.x,
                y: slot.y,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(r: &mut Recogniser, events: &[(u16, u16, i32)]) -> Vec<Gesture> {
        events
            .iter()
            .filter_map(|&(k, c, v)| r.event(k, c, v))
            .collect()
    }

    /// What a touch ended as.
    fn feed(r: &mut Recogniser, events: &[(u16, u16, i32)]) -> Vec<Gesture> {
        all(r, events)
            .into_iter()
            .filter(|g| !matches!(g, Gesture::Press { .. } | Gesture::Move { .. }))
            .collect()
    }

    const UP: [(u16, u16, i32); 2] = [(3, TRACKING_ID, -1), (0, 0, 0)];

    fn down(x: i32, y: i32) -> [(u16, u16, i32); 4] {
        [
            (3, TRACKING_ID, 7),
            (3, POSITION_X, x),
            (3, POSITION_Y, y),
            (0, 0, 0),
        ]
    }

    #[test]
    fn taps_and_swipes() {
        let mut r = Recogniser::default();
        assert_eq!(feed(&mut r, &down(10, 20)), []);
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 10, y: 20 }]);
        feed(&mut r, &down(500, 900));
        feed(&mut r, &[(3, POSITION_Y, 400), (0, 0, 0)]);
        assert_eq!(
            feed(&mut r, &UP),
            [Gesture::Swipe {
                x: 500,
                y: 900,
                dy: -500
            }]
        );
        // An unchanged X is not sent again.
        feed(
            &mut r,
            &[(3, TRACKING_ID, 8), (3, POSITION_Y, 50), (0, 0, 0)],
        );
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 500, y: 50 }]);
    }

    #[test]
    fn holds_and_sideways_swipes() {
        let mut r = Recogniser::default();
        r.at(1000);
        feed(&mut r, &down(10, 20));
        r.at(1700);
        assert_eq!(feed(&mut r, &UP), [Gesture::Hold { x: 10, y: 20 }]);
        feed(&mut r, &down(700, 900));
        feed(&mut r, &[(3, POSITION_X, 200), (0, 0, 0)]);
        assert_eq!(
            feed(&mut r, &UP),
            [Gesture::Side {
                x: 700,
                y: 900,
                dx: -500
            }]
        );
    }

    #[test]
    fn a_press_and_its_movements_are_reported_at_once() {
        let mut r = Recogniser::default();
        assert_eq!(
            all(&mut r, &down(300, 300)),
            [Gesture::Press { x: 300, y: 300 }]
        );
        assert_eq!(all(&mut r, &[(3, POSITION_X, 310), (0, 0, 0)]), []);
        assert_eq!(
            all(&mut r, &[(3, POSITION_X, 360), (0, 0, 0)]),
            [Gesture::Move { x: 360, y: 300 }]
        );
        assert_eq!(all(&mut r, &UP), [Gesture::Lift { x: 360, y: 300 }]);
    }

    #[test]
    fn two_fingers_and_strays_give_nothing() {
        let mut r = Recogniser::default();
        // A lift whose touch began before the grab.
        assert_eq!(feed(&mut r, &UP), []);
        feed(&mut r, &down(1, 1));
        assert_eq!(
            feed(&mut r, &[(3, SLOT, 1), (3, TRACKING_ID, 9), (0, 0, 0)]),
            [Gesture::Lift { x: 0, y: 0 }]
        );
        assert_eq!(feed(&mut r, &UP), []);
        assert_eq!(feed(&mut r, &[(3, SLOT, 0)]), []);
        assert_eq!(feed(&mut r, &UP), []);
        feed(&mut r, &down(2, 2));
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 2, y: 2 }]);
        // A nonsense slot number is ignored, not a panic.
        feed(&mut r, &[(3, SLOT, 99), (3, POSITION_X, 5), (3, SLOT, -1)]);
    }

    #[test]
    fn the_panel_range_is_scaled_to_the_screen() {
        let x = Axis {
            min: 0,
            max: 4095,
            pixels: 1236,
        };
        let y = Axis {
            min: 100,
            max: 1747,
            pixels: 1648,
        };
        let mut r = Recogniser::new(TouchSensor { x, y, dpi: 300 });
        feed(&mut r, &down(4095, 100));
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 1235, y: 0 }]);
    }

    #[test]
    fn records_are_sixteen_bytes() {
        let mut bytes = [0; RECORD];
        bytes[8] = 3;
        bytes[10] = 0x2f;
        bytes[12] = 1;
        let mut r = Recogniser::default();
        r.record(&bytes);
        assert_eq!(r.current, 1);
    }
}
