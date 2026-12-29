//! What each Kindle has: lights, page buttons, which way is up, and which
//! refreshes its display knows. docs/acknowledgements.md says where the facts
//! about models other than the Paperwhite 4 come from. Only a model that was
//! tried with Kashkol is `tested`.

/// The Paperwhite 4's screen, in pixels
pub const SCREEN_WIDTH: i32 = 1072;
pub const SCREEN_HEIGHT: i32 = 1448;

/// The touchscreen of the Paperwhite 4, preferred when several devices report
/// touches, and where it usually is when none does.
pub const TOUCH_NAME: &str = "goodix-ts";
pub const TOUCH_FALLBACK: &str = "/dev/input/event2";
/// The Kindle's own name for the touchscreen, on those with a pen as well.
pub const TOUCH_LINK: &str = "/dev/input/touch";

/// Said in place of the name of a Kindle that is not in the table.
pub const NOT_KNOWN: &str = "model not known";

/// The lights in front of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lights {
    None,
    #[default]
    White,
    /// Also warm ones, set apart from the white.
    Warm,
}

/// The display and what drives it, which decide the refreshes it knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    /// REAGL by day; at night the ordinary ones, on inverted pixels.
    Imx,
    /// Also the refreshes made for white on black.
    ImxNight,
    /// REAGL as a partial update, by day and night. The ones for white on
    /// black turn the whole screen white unless the driver inverts it.
    Mediatek,
    /// The same with a colour filter over it, and refreshes of its own.
    MediatekColour,
}

/// Which way the two page buttons turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageButtons {
    None,
    /// The key called "page up" goes back, as its name says.
    AsNamed,
    /// The upper button, which sends "page up", goes on.
    UpperGoesOn,
}

/// A circle at the edge where a thumb on the page sensor brushes the screen.
/// A finger that comes down in it is no touch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeadSpot {
    pub x: i32,
    pub y: i32,
    pub radius: i32,
}

impl DeadSpot {
    pub fn covers(&self, (x, y): (i32, i32)) -> bool {
        let (dx, dy) = (i64::from(self.x - x), i64::from(self.y - y));
        let radius = i64::from(self.radius);
        dx * dx + dy * dy < radius * radius
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Model {
    /// The numbers `fbink` calls it by, from the serial number.
    ids: &'static [u16],
    pub name: &'static str,
    pub tested: bool,
    pub lights: Lights,
    pub buttons: PageButtons,
    pub dead_spots: &'static [DeadSpot],
    /// The framebuffer's rotation when the Kindle is upright, where known.
    pub upright: Option<i32>,
    pub panel: Panel,
}

/// What most of them are.
const PLAIN: Model = Model {
    ids: &[],
    name: "",
    tested: false,
    lights: Lights::White,
    buttons: PageButtons::None,
    dead_spots: &[],
    upright: None,
    panel: Panel::Mediatek,
};

/// Beside the page sensors on both long edges.
const VOYAGE_SENSORS: &[DeadSpot] = &[
    DeadSpot {
        x: 1130,
        y: 485,
        radius: 80,
    },
    DeadSpot {
        x: 1150,
        y: 910,
        radius: 120,
    },
    DeadSpot {
        x: -50,
        y: 485,
        radius: 80,
    },
    DeadSpot {
        x: -70,
        y: 910,
        radius: 120,
    },
];

const MODELS: &[Model] = &[
    Model {
        ids: &[
            0x1720, 0x1721, 0x1722, 0x1723, 0x1724, 0x1725, 0x18B6, 0x18B7, 0x18B8,
        ],
        name: "Paperwhite 7 (2026)",
        lights: Lights::Warm,
        ..PLAIN
    },
    Model {
        ids: &[
            0x1726, 0x1727, 0x1728, 0x1729, 0x172A, 0x172B, 0x18B9, 0x18BA, 0x18BB,
        ],
        name: "Colorsoft 2 (2026)",
        lights: Lights::Warm,
        panel: Panel::MediatekColour,
        ..PLAIN
    },
    Model {
        ids: &[
            0xC89, 0xC86, 0xC7F, 0xC7E, 0xE2A, 0xE25, 0xE23, 0xE28, 0xE45, 0xE5A,
        ],
        name: "Paperwhite 6 (2024)",
        lights: Lights::Warm,
        upright: Some(0),
        ..PLAIN
    },
    Model {
        ids: &[
            0x690, 0x700, 0x6FF, 0x7AD, 0x829, 0x82A, 0x971, 0x972, 0x9B3,
        ],
        name: "Paperwhite 5 (2021)",
        lights: Lights::Warm,
        upright: Some(3),
        ..PLAIN
    },
    Model {
        ids: &[
            0xE29, 0xE24, 0xE2B, 0xE26, 0xE22, 0xC9F, 0xE27, 0xE5B, 0xE46, 0x10A6, 0x10A5, 0x11D7,
        ],
        name: "Colorsoft (2024)",
        lights: Lights::Warm,
        upright: Some(0),
        panel: Panel::MediatekColour,
        ..PLAIN
    },
    Model {
        ids: &[0x84D, 0x8BB, 0x86A, 0x958, 0x957, 0x7F1, 0x84C],
        name: "Basic 4 (2022)",
        ..PLAIN
    },
    Model {
        ids: &[0xE85, 0xE86, 0xE84, 0xE83, 0x2909, 0xE82, 0xE75],
        name: "Basic 5 (2024)",
        upright: Some(3),
        ..PLAIN
    },
    Model {
        ids: &[0x8F2, 0x974, 0x8C3, 0x847, 0x975, 0x874, 0x875, 0x8E0],
        name: "Scribe (2022)",
        lights: Lights::Warm,
        ..PLAIN
    },
    Model {
        ids: &[0xFA0, 0xFA1, 0xFE5, 0xF9D, 0xFE4, 0xFE3, 0x102E, 0x102D],
        name: "Scribe 2 (2024)",
        lights: Lights::Warm,
        upright: Some(3),
        ..PLAIN
    },
    Model {
        ids: &[0x12F0, 0x12EE, 0x12F4, 0x11E8, 0x11EA, 0x10A4],
        name: "Scribe 3 (2025)",
        lights: Lights::Warm,
        ..PLAIN
    },
    Model {
        ids: &[0x13BF, 0x12EF, 0x12F1, 0x11E9, 0x11EB, 0x10D7],
        name: "Scribe Colorsoft (2025)",
        lights: Lights::Warm,
        panel: Panel::MediatekColour,
        ..PLAIN
    },
    Model {
        ids: &[
            0x2F7, 0x361, 0x362, 0x363, 0x364, 0x365, 0x366, 0x367, 0x372, 0x373, 0x374, 0x375,
            0x376, 0x402, 0x403, 0x4D8, 0x4D9, 0x4DA, 0x4DB, 0x4DC, 0x4DD,
        ],
        name: "Paperwhite 4 (2018)",
        tested: true,
        upright: Some(3),
        panel: Panel::ImxNight,
        ..PLAIN
    },
    Model {
        ids: &[0x414, 0x3CF, 0x3D0, 0x3D1, 0x3D2, 0x3AB],
        name: "Basic 3 (2019)",
        upright: Some(3),
        panel: Panel::Imx,
        ..PLAIN
    },
    Model {
        ids: &[0x434, 0x3D8, 0x3D7, 0x3D6, 0x3D5, 0x3D4],
        name: "Oasis 3 (2019)",
        lights: Lights::Warm,
        buttons: PageButtons::UpperGoesOn,
        upright: Some(0),
        panel: Panel::ImxNight,
        ..PLAIN
    },
    Model {
        ids: &[
            0x295, 0x296, 0x297, 0x298, 0x2E1, 0x2E2, 0x2E6, 0x2E7, 0x2E8, 0x341, 0x342, 0x343,
            0x344, 0x347, 0x34A,
        ],
        name: "Oasis 2 (2017)",
        buttons: PageButtons::UpperGoesOn,
        panel: Panel::ImxNight,
        ..PLAIN
    },
    Model {
        ids: &[0x20C, 0x20D, 0x219, 0x21A, 0x21B, 0x21C],
        name: "Oasis (2016)",
        buttons: PageButtons::UpperGoesOn,
        panel: Panel::Imx,
        ..PLAIN
    },
    Model {
        ids: &[
            0x201, 0x202, 0x204, 0x205, 0x206, 0x207, 0x26B, 0x26C, 0x26D, 0x26E, 0x26F, 0x270,
            0x293, 0x294,
        ],
        name: "Paperwhite 3 (2015)",
        upright: Some(3),
        panel: Panel::Imx,
        ..PLAIN
    },
    Model {
        ids: &[0x1BC, 0x269, 0x26A],
        name: "Basic 2 (2016)",
        lights: Lights::None,
        panel: Panel::Imx,
        ..PLAIN
    },
    Model {
        ids: &[0x13, 0x54, 0x2A, 0x4F, 0x52, 0x53],
        name: "Voyage (2014)",
        buttons: PageButtons::AsNamed,
        dead_spots: VOYAGE_SENSORS,
        upright: Some(3),
        panel: Panel::Imx,
        ..PLAIN
    },
    Model {
        ids: &[
            0xD4, 0x5A, 0xD5, 0xD6, 0xD7, 0xD8, 0xF2, 0x17, 0x60, 0xF4, 0xF9, 0x62, 0x61, 0x5F,
        ],
        name: "Paperwhite 2 (2013)",
        panel: Panel::Imx,
        ..PLAIN
    },
    Model {
        ids: &[0xC6, 0xDD],
        name: "Basic (2014)",
        lights: Lights::None,
        panel: Panel::Imx,
        ..PLAIN
    },
];

/// The names `fbink` has for the Paperwhite 4, for one that says no number.
const TESTED_CODENAME: &str = "Moonshine";
const TESTED_NAME: &str = "PaperWhite 4";

/// The model with this number.
pub fn of(id: u16) -> Option<&'static Model> {
    MODELS.iter().find(|model| model.ids.contains(&id))
}

/// The model `fbink` speaks of, by its number or its names.
pub fn find(id: Option<u16>, name: &str, codename: &str) -> Option<&'static Model> {
    let named = codename == TESTED_CODENAME || name == TESTED_NAME;
    id.and_then(of)
        .or_else(|| MODELS.iter().find(|model| model.tested && named))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn each_number_is_one_model_and_only_the_tried_one_is_tested() {
        let mut seen = HashSet::new();
        for model in MODELS {
            assert!(!model.ids.is_empty() && !model.name.is_empty());
            for id in model.ids {
                assert!(seen.insert(*id), "{id:#x} is there twice");
            }
        }
        let tested: Vec<_> = MODELS.iter().filter(|m| m.tested).map(|m| m.name).collect();
        assert_eq!(tested, ["Paperwhite 4 (2018)"]);
    }

    #[test]
    fn a_model_is_found_by_its_number_or_the_tried_one_by_name() {
        let name = |id, name, codename| find(id, name, codename).map(|m| m.name);
        assert_eq!(name(Some(0x434), "", ""), Some("Oasis 3 (2019)"));
        assert_eq!(name(None, "", "Moonshine"), Some("Paperwhite 4 (2018)"));
        assert_eq!(name(Some(1), "Kindle Touch", "Whitney"), None);
    }
}
