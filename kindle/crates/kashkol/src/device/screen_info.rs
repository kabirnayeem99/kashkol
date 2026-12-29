//! What `fbink -e` says about the screen, whether it is safe to draw on, and
//! how a line of greys is laid into its framebuffer.

use crate::device::model::{self, Model};
use crate::layout::ScreenShape;

// A screen past these is not one the app can draw on
const SHORTEST_SIDE: i32 = 400;
const LONGEST_SIDE: i32 = 4000;
const LEAST_DPI: i32 = 100;
const MOST_DPI: i32 = 600;
/// Rotations are numbered from 0, a quarter turn each
const LAST_ROTATION: i32 = 3;
/// Half a turn, in the rotations' quarter turns
const HALF_TURN: i32 = 2;
const QUARTER_TURNS: i32 = 4;
/// One grey byte a pixel
const GREY_BITS: i32 = 8;
/// Colour panels: red, green, blue and one byte more
const COLOUR_BITS: i32 = 32;
const BITS_A_BYTE: i32 = 8;
/// The fourth byte of a colour pixel: solid
const SOLID: u8 = 0xFF;
/// No line of the framebuffer is longer: the widest Scribe in colour takes
/// 7920 bytes, and the driver may pad that.
const MOST_STRIDE: i32 = 16_384;

#[derive(Debug, PartialEq, Eq)]
pub struct Geometry {
    pub screen: ScreenShape,
    pub stride: u32,
    /// One, or four on a colour panel.
    pub pixel_bytes: u32,
    pub model: Option<&'static Model>,
    /// The model and its screen are ones Kashkol was tried on.
    pub tested: bool,
}

impl Geometry {
    /// The screen is upside down against the way the Kindle is made to be held.
    pub fn turned(&self) -> bool {
        self.model
            .and_then(|m| m.upright)
            .is_some_and(|up| (self.screen.rotation - up).rem_euclid(QUARTER_TURNS) == HALF_TURN)
    }

    /// A line of greys as the framebuffer takes it, inverted at `night`.
    /// `buffer` is used only where the bytes differ from the greys.
    pub fn row<'a>(&self, greys: &'a [u8], night: bool, buffer: &'a mut Vec<u8>) -> &'a [u8] {
        let flip = if night { u8::MAX } else { 0 };
        if self.pixel_bytes == 1 {
            if !night {
                return greys;
            }
            buffer.clear();
            buffer.extend(greys.iter().map(|&v| v ^ flip));
        } else {
            buffer.clear();
            buffer.extend(greys.iter().flat_map(|&v| {
                let v = v ^ flip;
                [v, v, v, SOLID]
            }));
        }
        buffer
    }
}

/// Accepts a portrait screen with one grey byte or four colour bytes to a
/// pixel.
pub fn parse(text: &str) -> Result<Geometry, String> {
    let field = |name: &str| {
        text.split([';', '\n'])
            .find_map(|part| part.trim().strip_prefix(name)?.strip_prefix('='))
            .map(|v| v.trim_matches('\''))
    };
    let value = |name: &str| -> Result<i32, String> {
        field(name)
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| format!("fbink did not report {name}"))
    };
    let shape = ScreenShape {
        width: value("screenWidth")?,
        height: value("screenHeight")?,
        dpi: value("DPI")?,
        rotation: value("currentRota")?,
    };
    let (bits, stride) = (value("BPP")?, value("lineLength")?);
    if shape.width > shape.height {
        return Err("the screen lies on its side: hold the Kindle upright and start again".into());
    }
    let pixel_bytes = bits / BITS_A_BYTE;
    let understood = (SHORTEST_SIDE..=LONGEST_SIDE).contains(&shape.width)
        && (shape.width..=LONGEST_SIDE).contains(&shape.height)
        && (LEAST_DPI..=MOST_DPI).contains(&shape.dpi)
        && (0..=LAST_ROTATION).contains(&shape.rotation)
        && (bits == GREY_BITS || bits == COLOUR_BITS)
        && (shape.width * pixel_bytes..=MOST_STRIDE).contains(&stride)
        && value("invertedGrayscale")? == 0;
    if !understood {
        return Err(format!(
            "screen not understood: {}x{} at {} ppi, {bits} bits, line {stride}, rotation {}",
            shape.width, shape.height, shape.dpi, shape.rotation
        ));
    }
    // An old `fbink` gives no number; the names then have to do.
    let model = model::find(
        field("deviceId").and_then(|v| v.parse().ok()),
        field("deviceName").unwrap_or(""),
        field("deviceCodename").unwrap_or(""),
    );
    Ok(Geometry {
        tested: model.is_some_and(|m| m.tested)
            && (shape.width, shape.height) == (model::SCREEN_WIDTH, model::SCREEN_HEIGHT),
        model,
        screen: shape,
        stride: stride as u32,
        pixel_bytes: pixel_bytes as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PW4: &str = "viewWidth=1072;viewHeight=1448;screenWidth=1072;screenHeight=1448;DPI=300;BPP=8;lineLength=1088;invertedGrayscale=0;deviceName='PaperWhite 4';deviceCodename='Moonshine';currentRota=3;canRotate=1;\n";

    fn paperwhite_5() -> String {
        PW4.replace("1072", "1236")
            .replace("1448", "1648")
            .replace("1088", "1248")
            .replace("PaperWhite 4", "PaperWhite 5")
            .replace("Moonshine", "Rex")
    }

    #[test]
    fn only_an_understood_screen_is_drawn_on() {
        assert_eq!(
            parse(PW4),
            Ok(Geometry {
                screen: ScreenShape::PW4,
                stride: 1088,
                pixel_bytes: 1,
                model: model::of(0x2F7),
                tested: true
            })
        );
        for (from, to) in [
            ("screenWidth=1072", "screenWidth=1448"),
            ("BPP=8", "BPP=16"),
            // Too short a line for four bytes a pixel.
            ("BPP=8", "BPP=32"),
            ("BPP=8", "bpp=8"),
            ("lineLength=1088", "lineLength=1000"),
            ("lineLength=1088", "lineLength=20000"),
            ("currentRota=3", "currentRota=7"),
            ("invertedGrayscale=0", "invertedGrayscale=1"),
            ("DPI=300", "DPI=0"),
        ] {
            assert!(parse(&PW4.replace(from, to)).is_err(), "{to}");
        }
        assert!(parse("").is_err());
    }

    #[test]
    fn a_screen_on_its_side_says_what_to_do() {
        let side = PW4
            .replace("screenWidth=1072", "screenWidth=1448")
            .replace("screenHeight=1448", "screenHeight=1072");
        assert!(parse(&side).unwrap_err().contains("upright"));
    }

    #[test]
    fn a_model_is_told_by_its_number_and_only_the_tried_one_is_tested() {
        let numbered = paperwhite_5() + "deviceId=1680;";
        let geometry = parse(&numbered).unwrap();
        assert_eq!(geometry.model, model::of(0x690));
        assert!(!geometry.tested);
        let unknown = parse(&paperwhite_5()).unwrap();
        assert_eq!((unknown.model, unknown.tested), (None, false));
        assert_eq!(unknown.screen.width, 1236);
        // The tried model with a screen it does not have.
        let odd = PW4.replace("screenHeight=1448", "screenHeight=1400");
        assert!(!parse(&odd).unwrap().tested);
    }

    #[test]
    fn a_colour_screen_of_the_widest_kind_is_understood() {
        let scribe = PW4
            .replace("1072", "1980")
            .replace("1448", "2640")
            .replace("BPP=8", "BPP=32")
            .replace("lineLength=1088", "lineLength=8192");
        assert_eq!(parse(&scribe).unwrap().pixel_bytes, 4);
    }

    #[test]
    fn half_a_turn_from_upright_is_turned() {
        let turned = |rotation: &str| {
            let text = PW4.replace("currentRota=3", rotation);
            parse(&text).unwrap().turned()
        };
        assert!(!turned("currentRota=3"));
        assert!(turned("currentRota=1"));
        assert!(!turned("currentRota=0"));
        // Nothing is known of which way up this one is.
        assert!(!parse(&paperwhite_5()).unwrap().turned());
    }

    #[test]
    fn greys_are_laid_out_as_the_panel_takes_them() {
        let mut geometry = parse(PW4).unwrap();
        let (greys, mut buffer) = ([0, 100, 255], Vec::new());
        assert_eq!(
            geometry.row(&greys, false, &mut buffer).as_ptr(),
            greys.as_ptr()
        );
        assert_eq!(geometry.row(&greys, true, &mut buffer), [255, 155, 0]);
        geometry.pixel_bytes = 4;
        assert_eq!(
            geometry.row(&[100, 0], false, &mut buffer),
            [100, 100, 100, 255, 0, 0, 0, 255]
        );
        assert_eq!(
            geometry.row(&[100], true, &mut buffer),
            [155, 155, 155, 255]
        );
    }
}
