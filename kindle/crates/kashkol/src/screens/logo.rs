//! Kashkol's line drawing with the star under it, in the middle of the screen
//! as the design has it: on the sleep screen, while the app starts and on the
//! launcher's screens.

use std::fs::OpenOptions;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::{Command, Stdio};

use ui::canvas::PALE;
use ui::draw::Retained;
use ui::icons::{self, Icon};
use ui::widgets::{Kind, Node, ScreenSize};

use crate::canvas::Canvas;
use crate::layout::ScreenShape;
use crate::screen_info::{Geometry, parse};
use crate::screens::nodes::{self, Build};
use crate::text::Fonts;

/// The drawing's side, and its height with the star under it, at 300 ppi.
const SIDE: i32 = 400;
const TALL: i32 = 460;

/// Two short lines with a star between, its middle at `middle`, `y`.
pub(super) fn ornament_line(b: &mut Build<()>, middle: i32, y: i32) {
    b.fill(middle - 158, y - 2, 110, 4, PALE);
    b.fill(middle + 48, y - 2, 110, 4, PALE);
    let area = b.area(middle - 28, y - 28, 56, 56);
    let star = Kind::Icon(Icon(&icons::STAR8), b.screen.s(56));
    b.nodes.push(Node::new(area, star));
}

fn build(shape: ScreenShape) -> Build<()> {
    let screen = ScreenSize::new(shape.width, shape.height, shape.dpi);
    let mut b = Build::new(screen, 0);
    let x = (shape.width * 300 / shape.dpi - SIDE) / 2;
    let y = (shape.height * 300 / shape.dpi - TALL) / 2;
    let area = b.area(x, y, SIDE, SIDE);
    b.nodes.push(Node::new(area, Kind::Art));
    ornament_line(&mut b, x + SIDE / 2, y + SIDE + 48);
    b
}

/// Draws it on a clear canvas. False if nothing was drawn.
pub fn draw(canvas: &mut Canvas, fonts: &mut Fonts, shape: ScreenShape) -> bool {
    canvas.clear();
    let b = build(shape);
    !nodes::render(&mut Retained::default(), canvas, fonts, b.screen, b.nodes).is_empty()
}

/// Writes the rows of the drawing into the framebuffer, for the launcher,
/// which has cleared the screen and refreshes it. Nothing else is shown.
pub fn write(fbink: &Path, framebuffer: &Path, fonts: &Path, night: bool) -> io::Result<()> {
    let asked = Command::new(fbink)
        .arg("-e")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    let Geometry {
        screen: key,
        stride,
        ..
    } = parse(&String::from_utf8_lossy(&asked.stdout)).map_err(io::Error::other)?;
    let cannot = || io::Error::other("the drawing cannot be made");
    let mut fonts = Fonts::open(fonts).map_err(|_| cannot())?;
    let mut canvas = Canvas::new(key.width, key.height);
    if !draw(&mut canvas, &mut fonts, key) {
        return Err(cannot());
    }
    let framebuffer = OpenOptions::new().write(true).open(framebuffer)?;
    let b = build(key);
    let top = b.nodes.iter().map(|n| n.area.y).min().unwrap_or(0).max(0);
    let bottom = b
        .nodes
        .iter()
        .map(|n| n.area.y + n.area.h)
        .max()
        .unwrap_or(0);
    let width = key.width as usize;
    for y in top..bottom.min(key.height) {
        let mut row = canvas.pixels[y as usize * width..][..width].to_vec();
        if night {
            row.iter_mut().for_each(|v| *v = !*v);
        }
        framebuffer.write_all_at(&row, y as u64 * u64::from(stride))?;
    }
    Ok(())
}
