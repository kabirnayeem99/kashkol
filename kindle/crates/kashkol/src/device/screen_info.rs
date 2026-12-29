//! What `fbink -e` says about the screen, and whether it is safe to draw on.

use crate::device::model;
use crate::layout::ScreenShape;

// A screen past these is not one the app can draw on
const SHORTEST_SIDE: i32 = 400;
const LONGEST_SIDE: i32 = 4000;
const LEAST_DPI: i32 = 100;
const MOST_DPI: i32 = 600;
/// Rotations are numbered from 0, a quarter turn each
const LAST_ROTATION: i32 = 3;
/// One grey byte a pixel
const GREY_BITS: i32 = 8;
/// No line of the framebuffer is longer
const MOST_STRIDE: i32 = 8192;

#[derive(Debug, PartialEq, Eq)]
pub struct Geometry {
    pub screen: ScreenShape,
    pub stride: u32,
    pub tested: bool,
}

/// Accepts a portrait screen with one grey byte to a pixel.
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
    let understood = (SHORTEST_SIDE..=LONGEST_SIDE).contains(&shape.width)
        && (shape.width..=LONGEST_SIDE).contains(&shape.height)
        && (LEAST_DPI..=MOST_DPI).contains(&shape.dpi)
        && (0..=LAST_ROTATION).contains(&shape.rotation)
        && bits == GREY_BITS
        && (shape.width..=MOST_STRIDE).contains(&stride)
        && value("invertedGrayscale")? == 0;
    if !understood {
        return Err(format!(
            "screen not understood: {}x{} at {} ppi, {bits} bits, line {stride}, rotation {}",
            shape.width, shape.height, shape.dpi, shape.rotation
        ));
    }
    Ok(Geometry {
        tested: model::tested(
            field("deviceName").unwrap_or(""),
            field("deviceCodename").unwrap_or(""),
            shape.width,
            shape.height,
        ),
        screen: shape,
        stride: stride as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PW4: &str = "viewWidth=1072;viewHeight=1448;screenWidth=1072;screenHeight=1448;DPI=300;BPP=8;lineLength=1088;invertedGrayscale=0;deviceName='PaperWhite 4';deviceCodename='Moonshine';currentRota=3;canRotate=1;\n";

    #[test]
    fn only_an_understood_screen_is_drawn_on() {
        assert_eq!(
            parse(PW4),
            Ok(Geometry {
                screen: ScreenShape::PW4,
                stride: 1088,
                tested: true
            })
        );
        for (from, to) in [
            ("screenWidth=1072", "screenWidth=1448"),
            ("BPP=8", "BPP=32"),
            ("BPP=8", "bpp=8"),
            ("lineLength=1088", "lineLength=1000"),
            ("currentRota=3", "currentRota=7"),
            ("invertedGrayscale=0", "invertedGrayscale=1"),
            ("DPI=300", "DPI=0"),
        ] {
            assert!(parse(&PW4.replace(from, to)).is_err(), "{to}");
        }
        assert!(parse("").is_err());
    }

    #[test]
    fn another_model_is_understood_but_not_tested() {
        let other = PW4
            .replace("1072", "1236")
            .replace("1448", "1648")
            .replace("1088", "1248")
            .replace("PaperWhite 4", "PaperWhite 5")
            .replace("Moonshine", "Rex");
        let geometry = parse(&other).unwrap();
        assert!(!geometry.tested);
        assert_eq!(geometry.screen.width, 1236);
    }
}
