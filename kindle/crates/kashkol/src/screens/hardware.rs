//! The light, the Wi-Fi and the free space, as the Kindle says: asked on
//! threads that end with their answer, and remembered in [`Shared`] so that a
//! screen shows the last answer at once.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ui::quick::Wifi;

use crate::screens::Post;

const PATIENCE: Duration = Duration::from_secs(5);
/// How long powerd is given to act on the power button.
const PRESSED: Duration = Duration::from_secs(3);
pub(crate) const POWERD: &str = "com.lab126.powerd";
pub(crate) const WIFID: &str = "com.lab126.wifid";
pub(crate) const CONNECTED: Wifi = Wifi::Connected {
    bars: 3,
    no_internet: false,
};

/// The programs that read and set the Kindle's properties.
#[derive(Clone, Debug)]
pub struct Tools {
    pub get: PathBuf,
    pub set: PathBuf,
    /// The kernel's file saying whether the Wi-Fi link is up.
    pub link: PathBuf,
    /// The kernel's file holding the frontlight's brightness.
    pub backlight: PathBuf,
}

impl Default for Tools {
    fn default() -> Self {
        Tools {
            get: "lipc-get-prop".into(),
            set: "lipc-set-prop".into(),
            link: "/sys/class/net/wlan0/operstate".into(),
            backlight: "/sys/class/backlight/bl/brightness".into(),
        }
    }
}

/// What the Kindle said.
#[derive(Clone, Copy, Debug)]
pub struct Report {
    pub(crate) wifi: Option<Wifi>,
    pub(crate) light: Option<u8>,
    /// For a question, the number of choices made when it was asked; none for
    /// what came of a choice.
    pub(crate) asked: Option<u32>,
}

impl Report {
    pub(crate) fn done(wifi: Wifi) -> Report {
        Report {
            wifi: Some(wifi),
            light: None,
            asked: None,
        }
    }
}

impl Tools {
    /// A command's output, if it ends well and in time.
    fn run(&self, program: &PathBuf, arguments: &[&str]) -> Option<String> {
        let mut child = Command::new(program)
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => return None,
                Ok(None) if started.elapsed() < PATIENCE => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        let output = child.wait_with_output().ok()?;
        Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    fn get(&self, service: &str, property: &str) -> Option<String> {
        self.run(&self.get, &[service, property])
    }

    pub(crate) fn set(&self, service: &str, property: &str, value: u8) {
        // One that fails shows in what is read back.
        let value = value.to_string();
        self.run(&self.set, &["-i", service, property, &value]);
    }

    /// Switches Wi-Fi off and reports how it stands.
    pub(crate) fn wifi_off(&self, post: &Post) {
        self.set(WIFID, "enable", 0);
        self.set("com.lab126.cmd", "wirelessEnable", 0);
        post.send(Report::done(self.wifi().unwrap_or(Wifi::Failed)));
    }

    /// Puts the Kindle to sleep as its power button does, and says what came
    /// of it. The button toggles: it is pressed only when powerd says that the
    /// Kindle is awake, and once.
    pub fn press_sleep(&self) -> &'static str {
        match self.get(POWERD, "state").as_deref() {
            Some("active") => {}
            Some(_) => return "the Kindle is not awake, left as it is",
            None => return "powerd does not answer, left to the Kindle",
        }
        self.set(POWERD, "powerButton", 1);
        std::thread::sleep(PRESSED);
        match self.get(POWERD, "state").as_deref() {
            Some("active") => "still awake, left to the Kindle",
            _ => "asleep",
        }
    }

    pub(crate) fn wifi(&self) -> Option<Wifi> {
        if self.get(WIFID, "enable")? != "1" {
            return Some(Wifi::Off);
        }
        Some(match self.get(WIFID, "cmState")?.as_str() {
            "CONNECTED" => {
                let strength = self.get(WIFID, "signalStrength");
                match strength.and_then(|s| crate::wifi::bars_of(&s)) {
                    Some(bars) => Wifi::Connected {
                        bars,
                        no_internet: false,
                    },
                    None => CONNECTED,
                }
            }
            "PENDING" | "CONNECTING" => Wifi::Connecting,
            _ => Wifi::NoKnownNetwork,
        })
    }

    fn light(&self) -> Option<u8> {
        self.get(POWERD, "flIntensity")?.parse().ok()
    }

    /// Whether the link is up, from one small file: for the first picture.
    pub(crate) fn linked(&self) -> bool {
        std::fs::read_to_string(&self.link).is_ok_and(|s| s.trim() == "up")
    }

    /// Asks for the light and tells what it is, if it can be told.
    pub(crate) fn report_light(&self, post: &Post, asked: u32) {
        if let Some(light) = self.light() {
            post.send(Report {
                wifi: None,
                light: Some(light),
                asked: Some(asked),
            });
        }
    }

    fn report_wifi(&self, post: &Post, asked: u32) {
        if let Some(wifi) = self.wifi() {
            post.send(Report {
                wifi: Some(wifi),
                light: None,
                asked: Some(asked),
            });
        }
    }

    /// Asks for the Wi-Fi's state on a thread of its own.
    pub(crate) fn check_wifi(&self, post: &Post, asked: u32) {
        let (tools, post) = (self.clone(), post.clone());
        // Without a thread the last answer stays.
        let _ = std::thread::Builder::new()
            .name("wifi".into())
            .stack_size(128 << 10)
            .spawn(move || tools.report_wifi(&post, asked));
    }
}
