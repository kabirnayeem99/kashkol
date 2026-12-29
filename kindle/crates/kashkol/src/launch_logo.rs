//! The drawing put straight on the display for the launcher, before the app
//! runs.

use std::fs::OpenOptions;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::canvas::Canvas;
use crate::device::screen_info::{Geometry, parse};
use crate::screens::logo::{draw, rows_drawn};
use crate::text::Fonts;

/// Writes the rows of the drawing into the framebuffer, for the launcher,
/// which has cleared the screen and refreshes it. Nothing else is shown.
pub fn write(fbink: &Path, framebuffer: &Path, fonts: &Path, night: bool) -> io::Result<()> {
    let asked = Command::new(fbink)
        .arg("-e")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    let geometry: Geometry =
        parse(&String::from_utf8_lossy(&asked.stdout)).map_err(io::Error::other)?;
    let key = geometry.screen;
    let cannot = || io::Error::other("the drawing cannot be made");
    let mut fonts = Fonts::open(fonts).map_err(|_| cannot())?;
    let mut canvas = Canvas::new(key.width, key.height);
    if !draw(&mut canvas, &mut fonts, key) {
        return Err(cannot());
    }
    let framebuffer = OpenOptions::new().write(true).open(framebuffer)?;
    let (top, bottom) = rows_drawn(key);
    let width = key.width as usize;
    let mut buffer = Vec::new();
    for y in top..bottom.min(key.height) {
        let greys = &canvas.pixels[y as usize * width..][..width];
        let row = geometry.row(greys, night, &mut buffer);
        framebuffer.write_all_at(row, y as u64 * u64::from(geometry.stride))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    const SCREEN: &str = "viewWidth=1072;viewHeight=1448;screenWidth=1072;screenHeight=1448;\
DPI=300;BPP=8;lineLength=1088;invertedGrayscale=0;deviceName=PaperWhite 4;\
deviceCodename=Moonshine;currentRota=3;canRotate=1;";

    #[test]
    fn only_the_rows_of_the_drawing_are_written_each_a_line_apart() {
        let folder = tempfile::tempdir().expect("a folder");
        let fbink = folder.path().join("fbink");
        std::fs::write(&fbink, format!("#!/bin/sh\necho '{SCREEN}'\n")).expect("a program");
        std::fs::set_permissions(&fbink, std::fs::Permissions::from_mode(0o755)).expect("to run");
        let framebuffer = folder.path().join("fb");
        std::fs::write(&framebuffer, "").expect("a framebuffer");
        let fonts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");

        write(&fbink, &framebuffer, &fonts, false).expect("written");

        let geometry = parse(SCREEN).expect("a screen");
        let (top, bottom) = rows_drawn(geometry.screen);
        let written = std::fs::read(framebuffer).expect("the rows");
        let line = geometry.stride as usize;
        let width = geometry.screen.width as usize;
        assert_eq!(written.len(), (bottom as usize - 1) * line + width);
        assert!(written[..top as usize * line].iter().all(|&v| v == 0));
        assert!(written[top as usize * line..].iter().any(|&v| v != 0));
    }
}
