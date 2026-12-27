//! A screen that writes PNG files and takes touches from a script.
//!
//! Script commands, separated by `;`: `tap X Y`, `swipe DY`, `sleep`, `wake`,
//! `panic`. A picture is written for every refresh.

use std::fs::File;
use std::io::{self, BufWriter};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use crate::app::{Device, Event};
use crate::canvas::Canvas;
use crate::screens::Refresh;
use crate::touch::Gesture;

pub struct Pictures {
    pub folder: PathBuf,
    pub shown: u32,
    pub grabbed: bool,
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
    fn show(&mut self, canvas: &Canvas, refresh: Refresh) -> io::Result<()> {
        self.shown += 1;
        let kind = match refresh {
            Refresh::Partial => "partial",
            Refresh::Full => "full",
        };
        write_png(
            &self.folder.join(format!("{:02}-{kind}.png", self.shown)),
            canvas,
        )
    }

    fn grab(&mut self, on: bool) -> io::Result<()> {
        self.grabbed = on;
        Ok(())
    }
}

/// Sends the script's events, pausing so each screen can finish.
pub fn play(script: String, events: Sender<Event>) {
    let pause = std::time::Duration::from_millis(400);
    for command in script.split(';') {
        std::thread::sleep(pause);
        let words: Vec<&str> = command.split_whitespace().collect();
        let number = |i: usize| words.get(i).and_then(|w| w.parse().ok()).unwrap_or(0);
        let event = match words.first().copied() {
            Some("tap") => Event::Touch(Gesture::Tap {
                x: number(1),
                y: number(2),
            }),
            Some("swipe") => Event::Touch(Gesture::Swipe { dy: number(1) }),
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
    let _ = events.send(Event::Quit);
}
