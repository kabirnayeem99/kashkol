//! A screen that writes PNG files and takes touches from a script.
//!
//! Script commands, separated by `;`: `tap X Y`, `swipe DY`, `sleep`, `wake`,
//! `panic`. A picture is written for every refresh.

use std::fs::File;
use std::io::{self, BufWriter};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use crate::canvas::Canvas;
use crate::device::Device;
use crate::device::events::Event;
use crate::device::refresh::Refresh;
use crate::device::touch::Gesture;

/// Between a script's events, for a screen to finish
const SCRIPT_PAUSE_MS: u64 = 400;
/// The third number of a command
const THIRD: usize = 3;

pub struct Pictures {
    pub folder: PathBuf,
    pub shown: u32,
    pub grabbed: bool,
    pub night: bool,
    /// Where the Kindle's going to sleep is told, standing for powerd.
    pub events: Sender<Event>,
}

pub fn write_png(path: &std::path::Path, canvas: &Canvas) -> io::Result<()> {
    let size = (canvas.width as u32, canvas.height as u32);
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), size.0, size.1);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&canvas.pixels)?;
    Ok(writer.finish()?)
}

impl Device for Pictures {
    fn go_to_sleep(&mut self) {
        let _ = self.events.send(Event::Sleep);
    }

    fn show(&mut self, canvas: &Canvas, refresh: Refresh) -> io::Result<()> {
        self.shown += 1;
        let kind = match refresh {
            Refresh::Partial => "partial",
            Refresh::Page => "page",
            Refresh::Full => "full",
            Refresh::Fast => "fast",
        };
        let mut inverted;
        let canvas = if self.night {
            inverted = Canvas::new(canvas.width, canvas.height);
            inverted.pixels = canvas.pixels.iter().map(|&v| !v).collect();
            &inverted
        } else {
            canvas
        };
        write_png(
            &self.folder.join(format!("{:02}-{kind}.png", self.shown)),
            canvas,
        )
    }

    fn set_night(&mut self, on: bool) {
        self.night = on;
    }

    fn grab(&mut self, on: bool) -> io::Result<()> {
        self.grabbed = on;
        Ok(())
    }
}

/// Ends the app when the script ends, also by a panic. Closing the channel
/// would not: the app holds senders of its own.
struct End(Sender<Event>);

impl Drop for End {
    fn drop(&mut self) {
        let _ = self.0.send(Event::Quit);
    }
}

/// Sends the script's events, pausing so each screen can finish.
pub fn play(script: String, events: Sender<Event>) {
    let pause = std::time::Duration::from_millis(SCRIPT_PAUSE_MS);
    let end = End(events.clone());
    for command in script.split(';') {
        std::thread::sleep(pause);
        let words: Vec<&str> = command.split_whitespace().collect();
        let number = |i: usize| words.get(i).and_then(|w| w.parse().ok()).unwrap_or(0);
        let event = match words.first().copied() {
            Some("tap") => Event::Touch(Gesture::Tap {
                x: number(1),
                y: number(2),
            }),
            // Travel, and where from if it matters.
            Some("swipe") => Event::Touch(Gesture::Swipe {
                x: number(2),
                y: number(THIRD),
                dy: number(1),
            }),
            Some("side") => Event::Touch(Gesture::Side {
                x: number(2),
                y: number(THIRD),
                dx: number(1),
            }),
            // A finger down, which holds after a moment; then moved and lifted.
            Some("press") => Event::Touch(Gesture::Press {
                x: number(1),
                y: number(2),
            }),
            Some("drag") => Event::Touch(Gesture::Move {
                x: number(1),
                y: number(2),
            }),
            Some("lift") => Event::Touch(Gesture::Lift {
                x: number(1),
                y: number(2),
            }),
            Some("hold") => Event::Touch(Gesture::Hold {
                x: number(1),
                y: number(2),
            }),
            Some("sleep") => Event::Sleep,
            Some("wake") => Event::Wake,
            Some("panic") => panic!("asked by the script"),
            _ => continue,
        };
        if events.send(event).is_err() {
            return;
        }
    }
    std::thread::sleep(pause);
    drop(end);
}
