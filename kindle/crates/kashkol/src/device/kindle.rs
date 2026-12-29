//! The Kindle: positioned writes to the framebuffer, refreshes through `fbink`,
//! touches read from the input device, power events from `lipc-wait-event`.

use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant, SystemTime};

use crate::canvas::{Canvas, Rect};
use crate::device::Device;
use crate::device::events::Event;
use crate::device::hardware::Tools;
use crate::device::hardware::battery;
use crate::device::model;
use crate::device::refresh;
use crate::device::refresh::Refresh;
use crate::device::screen_info::{Geometry, parse};
use crate::device::touch::{Axis, RECORD, Recogniser, TouchSensor};
use crate::log::{Log, clock};

const REFRESH_TIMEOUT: Duration = Duration::from_secs(8);
/// How often a program that runs is looked at
const PROGRAM_POLL: Duration = Duration::from_millis(5);
/// No more is read of a program's answer
const MOST_ANSWER: u64 = 1 << 16;
// Stacks of the threads that only read, and of the one that runs a program
const READER_STACK: usize = 64 << 10;
const SLEEP_STACK: usize = 128 << 10;
/// The input event files looked at for the touchscreen
const EVENT_FILES: u32 = 16;
/// After this long without a touch a half-seen one is forgotten
const TOUCH_FORGOTTEN: Duration = Duration::from_secs(10);

/// Runs a command, killing it if it takes too long.
fn finish(mut child: Child, timeout: Duration) -> io::Result<()> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!("command failed: {status}")))
            };
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, "command hung"));
        }
        std::thread::sleep(PROGRAM_POLL);
    }
}

fn capture(program: &Path, arguments: &[&str]) -> io::Result<String> {
    let mut child = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // The output is a few lines, which fit in the pipe while it runs.
    let output = child.stdout.take();
    finish(child, REFRESH_TIMEOUT)?;
    let mut text = String::new();
    if let Some(output) = output {
        output.take(MOST_ANSWER).read_to_string(&mut text)?;
    }
    Ok(text)
}

pub struct Kindle {
    framebuffer: File,
    fbink: PathBuf,
    /// When the sleep timer was last reset.
    woken: Option<Instant>,
    log: Log,
    /// The command resetting it, while it runs.
    waking: Option<Child>,
    /// Everything is written inverted.
    night: bool,
    faster: bool,
    /// The refresh in progress: `fbink` ends when the display is done.
    refreshing: Option<Child>,
    pub geometry: Geometry,
    touch: evdev::Device,
    /// Set when the launcher paused the window manager.
    awesome: bool,
    /// A Kindle with ads, which draws its own sleep screen. Only there is the
    /// window manager let run during sleep, as KOReader does it.
    ads: bool,
}

/// Asks `fbink` about the screen.
pub fn screen(fbink: &Path) -> io::Result<Geometry> {
    parse(&capture(fbink, &["-e"])?).map_err(io::Error::other)
}

impl Kindle {
    /// Opens the screen and the touchscreen, refusing anything unexpected before
    /// a single pixel is written. Touches go to `events` from a new thread.
    pub fn open(
        framebuffer: &Path,
        fbink: PathBuf,
        awesome: bool,
        ads: bool,
        events: Sender<Event>,
        log: &Log,
    ) -> io::Result<Kindle> {
        let geometry = screen(&fbink)?;
        let framebuffer = OpenOptions::new().write(true).open(framebuffer)?;
        let (path, input) = find_touch()?;
        let touch = evdev::Device::from_fd(input.try_clone()?.into())?;
        let sensor = touch_sensor(&touch, &geometry);
        // The log has always called this `Panel`.
        let found = format!("{sensor:?}").replacen("TouchSensor", "Panel", 1);
        eprintln!("touch: {}, {found}", path.display());
        std::thread::Builder::new()
            .name("touch".into())
            .stack_size(READER_STACK)
            .spawn(move || read_touches(input, sensor, &events))?;
        Ok(Kindle {
            framebuffer,
            fbink,
            woken: None,
            log: log.clone(),
            waking: None,
            refreshing: None,
            night: false,
            faster: false,
            geometry,
            touch,
            awesome,
            ads,
        })
    }

    fn signal_awesome(&self, signal: &str) {
        if !self.awesome || !self.ads {
            return;
        }
        let child = Command::new("killall").args([signal, "awesome"]).spawn();
        let _ = child.and_then(|c| finish(c, REFRESH_TIMEOUT));
    }
}

/// Whether a device reports multitouch positions.
fn is_touchscreen(device: &evdev::Device) -> bool {
    device.supported_absolute_axes().is_some_and(|axes| {
        axes.contains(evdev::AbsoluteAxisCode::ABS_MT_POSITION_X)
            && axes.contains(evdev::AbsoluteAxisCode::ABS_MT_POSITION_Y)
    })
}

/// A touchscreen by what it reports, preferring the known name.
fn find_touch() -> io::Result<(PathBuf, File)> {
    let mut found = None;
    for number in 0..EVENT_FILES {
        let path = PathBuf::from(format!("/dev/input/event{number}"));
        let Ok(file) = File::open(&path) else {
            continue;
        };
        let Ok(device) = file
            .try_clone()
            .and_then(|f| evdev::Device::from_fd(f.into()))
        else {
            continue;
        };
        if is_touchscreen(&device) {
            let preferred = device.name() == Some(model::TOUCH_NAME);
            if preferred || found.is_none() {
                found = Some((path, file));
            }
            if preferred {
                break;
            }
        }
    }
    match found {
        Some(found) => Ok(found),
        None => Ok((
            model::TOUCH_FALLBACK.into(),
            File::open(model::TOUCH_FALLBACK)?,
        )),
    }
}

/// How the touchscreen's figures map to the screen. Without a range they are
/// taken to be pixels already.
fn touch_sensor(device: &evdev::Device, geometry: &Geometry) -> TouchSensor {
    let mut sensor = TouchSensor {
        dpi: geometry.screen.dpi,
        ..TouchSensor::default()
    };
    if let Ok(axes) = device.get_absinfo() {
        for (code, info) in axes {
            let axis = |pixels| Axis {
                min: info.minimum(),
                max: info.maximum(),
                pixels,
            };
            if code == evdev::AbsoluteAxisCode::ABS_MT_POSITION_X {
                sensor.x = axis(geometry.screen.width);
            } else if code == evdev::AbsoluteAxisCode::ABS_MT_POSITION_Y {
                sensor.y = axis(geometry.screen.height);
            }
        }
    }
    sensor
}

fn read_touches(mut input: File, sensor: TouchSensor, events: &Sender<Event>) {
    let mut recogniser = Recogniser::new(sensor);
    let mut record = [0; RECORD];
    let mut last = SystemTime::now();
    while input.read_exact(&mut record).is_ok() {
        // After a long silence (such as sleep) a half-seen touch is forgotten.
        // By the wall clock: the other one stands still while suspended.
        if last.elapsed().is_ok_and(|t| t > TOUCH_FORGOTTEN) {
            recogniser.reset();
        }
        last = SystemTime::now();
        if let Some(gesture) = recogniser.record(&record)
            && events.send(Event::Touch(gesture)).is_err()
        {
            return;
        }
    }
    let _ = events.send(Event::InputLost);
}

impl Kindle {
    fn write_rows(&self, canvas: &Canvas, rows: std::ops::Range<i32>) -> io::Result<()> {
        let stride = self.geometry.stride as u64;
        let width = canvas.width as usize;
        let mut inverted = Vec::new();
        for y in rows.start.max(0)..rows.end.min(canvas.height) {
            let mut row = &canvas.pixels[y as usize * width..][..width];
            if self.night {
                inverted.clear();
                inverted.extend(row.iter().map(|&v| !v));
                row = &inverted;
            }
            self.framebuffer.write_all_at(row, y as u64 * stride)?;
        }
        Ok(())
    }

    /// Collects the command that reset the sleep timer, if it has ended or
    /// taken too long.
    fn collect_waking(&mut self) {
        let Some(child) = &mut self.waking else {
            return;
        };
        let late = self.woken.is_none_or(|at| at.elapsed() > REFRESH_TIMEOUT);
        match child.try_wait() {
            Ok(None) if !late => return,
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                eprintln!("sleep timer: command hung");
            }
            _ => {}
        }
        self.waking = None;
    }

    /// Starts a refresh and does not wait for it. The one before must be over.
    fn refresh(&mut self, kind: Refresh, region: Option<&str>) -> io::Result<()> {
        // The tried Kindle is the one with REAGL.
        let (waveform, full) = refresh::mode(kind, self.geometry.tested, self.night, self.faster);
        let mut arguments = vec!["-q", "-W", waveform, "-w", "-s"];
        arguments.extend(region);
        if full {
            arguments.push("-f");
        }
        self.refreshing = Some(
            Command::new(&self.fbink)
                .args(&arguments)
                .stdin(Stdio::null())
                .spawn()?,
        );
        Ok(())
    }
}

impl Device for Kindle {
    fn set_night(&mut self, on: bool) {
        self.night = on;
    }

    fn set_faster(&mut self, on: bool) {
        self.faster = on;
    }

    fn wait(&mut self) -> io::Result<()> {
        // A failed refresh leaves the app usable: the next one may work.
        if let Some(child) = self.refreshing.take()
            && let Err(error) = finish(child, REFRESH_TIMEOUT)
        {
            eprintln!("refresh: {error}");
        }
        Ok(())
    }

    fn show(&mut self, canvas: &Canvas, refresh: Refresh) -> io::Result<()> {
        self.wait()?;
        self.write_rows(canvas, 0..canvas.height)?;
        self.refresh(refresh, None)
    }

    fn show_area(&mut self, canvas: &Canvas, area: Rect, refresh: Refresh) -> io::Result<()> {
        self.wait()?;
        self.write_rows(canvas, area.y..area.y + area.h)?;
        let region = format!(
            "top={},left={},width={},height={}",
            area.y, area.x, area.w, area.h
        );
        self.refresh(refresh, Some(&region))
    }

    /// Resets the Kindle's sleep timer. The app says when.
    fn user_active(&mut self) {
        self.collect_waking();
        if self.waking.is_some() {
            return;
        }
        self.woken = Some(Instant::now());
        self.waking = Command::new("lipc-set-prop")
            .args(["-i", "com.lab126.powerd", "touchScreenSaverTimeout", "1"])
            .stdin(Stdio::null())
            .spawn()
            .ok();
    }

    fn idle(&mut self) {
        self.collect_waking();
    }

    fn charging(&self) -> bool {
        battery().is_some_and(|(_, charging)| charging)
    }

    fn go_to_sleep(&mut self) {
        let log = self.log.clone();
        // Without a thread the Kindle's own timer puts it to sleep.
        let _ = std::thread::Builder::new()
            .name("sleep".into())
            .stack_size(SLEEP_STACK)
            .spawn(move || {
                log.line(&format!("sleep: {}", Tools::default().press_sleep()));
            });
    }

    fn grab(&mut self, on: bool) -> io::Result<()> {
        if on {
            self.touch.grab()
        } else {
            self.touch.ungrab()
        }
    }

    fn system_sleeps(&self) -> bool {
        self.ads
    }

    fn sleeping(&mut self, on: bool) {
        let _ = self.wait();
        if on {
            self.signal_awesome("-CONT");
        } else {
            self.signal_awesome("-STOP");
        }
    }
}

impl Drop for Kindle {
    fn drop(&mut self) {
        let _ = self.wait();
        if let Some(mut child) = self.waking.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // The kernel does the same when the process dies.
        let _ = self.touch.ungrab();
    }
}

/// Follows powerd until dropped.
pub struct PowerEvents(Child);

impl PowerEvents {
    pub fn start(events: Sender<Event>, pid_file: Option<&Path>, log: &Log) -> Option<PowerEvents> {
        let child = Command::new("lipc-wait-event")
            .args(["-m", "-s", "0", "com.lab126.powerd"])
            // The last four are only noted in the log.
            .arg(
                "goingToScreenSaver,outOfScreenSaver,exitingScreenSaver,\
                 readyToSuspend,wakeupFromSuspend,resuming",
            )
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(_) => {
                log.line("power events are not available");
                return None;
            }
        };
        if let Some(path) = pid_file {
            // So the launcher can end it if this program is killed.
            let _ = std::fs::write(path, child.id().to_string());
        }
        let output = child.stdout.take()?;
        let log = log.clone();
        std::thread::Builder::new()
            .name("power".into())
            .stack_size(READER_STACK)
            .spawn(move || {
                for line in BufReader::new(output).lines().map_while(Result::ok) {
                    // Names and figures only.
                    log.line(&format!("powerd {line} at {}", clock()));
                    let event = match line.split_whitespace().next() {
                        Some("goingToScreenSaver") => Event::Sleep,
                        Some("outOfScreenSaver") => Event::Wake,
                        _ => continue,
                    };
                    if events.send(event).is_err() {
                        return;
                    }
                }
            })
            .ok()?;
        Some(PowerEvents(child))
    }
}

impl Drop for PowerEvents {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
