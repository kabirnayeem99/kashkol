//! The light, the Wi-Fi and the free space, as the Kindle says: asked on
//! threads that end with their answer, and remembered in [`Shared`] so that a
//! screen shows the last answer at once.

use file_size::file_size;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ui::quick::Wifi;

use crate::device::events::Post;

const PATIENCE: Duration = Duration::from_secs(5);
/// How often a program that has not ended is looked at.
const LOOK: Duration = Duration::from_millis(10);
/// The stack of a thread that only asks: the Kindle has little memory.
const THREAD_STACK: usize = 128 << 10;
/// How many steps the Wi-Fi sign shows when fully connected.
const FULL_BARS: u8 = 3;
/// What `df -Pk` counts in.
const BYTES_A_KIB: u64 = 1024;
/// How long powerd is given to act on the power button.
const PRESSED: Duration = Duration::from_secs(3);
pub(crate) const POWERD: &str = "com.lab126.powerd";
pub(crate) const LIGHT_PROPERTY: &str = "flIntensity";
/// The warm light, as bright as the white one goes.
pub(crate) const WARM_PROPERTY: &str = "currentAmberLevel";
pub(crate) const WIFID: &str = "com.lab126.wifid";
pub(crate) const CONNECTED: Wifi = Wifi::Connected {
    bars: FULL_BARS,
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
    /// Whether the warm light is asked for too: only some Kindles have one.
    pub warm: bool,
}

impl Default for Tools {
    fn default() -> Self {
        Tools {
            get: "lipc-get-prop".into(),
            set: "lipc-set-prop".into(),
            link: "/sys/class/net/wlan0/operstate".into(),
            backlight: "/sys/class/backlight/bl/brightness".into(),
            warm: false,
        }
    }
}

/// Free space where `folder` is, as "5.58 GB". It runs `df`, so call it off the
/// event loop.
pub fn storage_free(folder: &Path) -> Option<String> {
    let out = Command::new("df").arg("-Pk").arg(folder).output().ok()?;
    free_of(std::str::from_utf8(&out.stdout).ok()?)
}

/// The "Available" column of `df -Pk`.
fn free_of(df: &str) -> Option<String> {
    let line = df.lines().nth(1)?;
    // The first column may hold spaces, the numbers do not.
    let fields: Vec<&str> = line.split_whitespace().collect();
    let percent = fields.iter().position(|f| f.ends_with('%'))?;
    let kib: u64 = fields.get(percent.checked_sub(1)?)?.parse().ok()?;
    Some(file_size(kib * BYTES_A_KIB))
}

/// The free space, found off the event loop.
pub(crate) struct StorageFree(pub String);

/// Asks for the free space of the data folder, on a thread of its own.
pub(crate) fn ask_space(data: Option<PathBuf>, post: Post) {
    // Without a thread it stays unknown.
    let _ = std::thread::Builder::new().spawn(move || {
        let place = data.as_deref().unwrap_or(Path::new("."));
        if let Some(free) = storage_free(place) {
            post.send(StorageFree(free));
        }
    });
}

/// What the Kindle said.
#[derive(Clone, Copy, Debug)]
pub struct Report {
    pub(crate) wifi: Option<Wifi>,
    pub(crate) light: Option<u8>,
    pub(crate) warm: Option<u8>,
    /// For a question, the number of choices made when it was asked; none for
    /// what came of a choice.
    pub(crate) asked: Option<u32>,
}

impl Report {
    pub(crate) fn done(wifi: Wifi) -> Report {
        Report {
            wifi: Some(wifi),
            light: None,
            warm: None,
            asked: None,
        }
    }
}

/// The charge in percent, and whether it is charging.
pub(crate) fn battery() -> Option<(u32, bool)> {
    let supplies = std::fs::read_dir("/sys/class/power_supply").ok()?;
    supplies.flatten().find_map(|supply| {
        let read = |name| std::fs::read_to_string(supply.path().join(name)).ok();
        let percent = read("capacity")?.trim().parse().ok()?;
        let charging = read("status").is_some_and(|s| s.trim() == "Charging");
        Some((percent, charging))
    })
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
                    std::thread::sleep(LOOK);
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
                match strength.and_then(|s| crate::device::wifi::bars_of(&s)) {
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

    fn level(&self, property: &str) -> Option<u8> {
        self.get(POWERD, property)?.parse().ok()
    }

    /// Whether the link is up, from one small file: for the first picture.
    pub(crate) fn linked(&self) -> bool {
        std::fs::read_to_string(&self.link).is_ok_and(|s| s.trim() == "up")
    }

    /// Asks for the light, and the warmth where there is one, and tells what
    /// can be told.
    pub(crate) fn report_light(&self, post: &Post, asked: u32) {
        let light = self.level(LIGHT_PROPERTY);
        let warm = self.warm.then(|| self.level(WARM_PROPERTY)).flatten();
        if light.is_some() || warm.is_some() {
            post.send(Report {
                wifi: None,
                light,
                warm,
                asked: Some(asked),
            });
        }
    }

    fn report_wifi(&self, post: &Post, asked: u32) {
        if let Some(wifi) = self.wifi() {
            post.send(Report {
                wifi: Some(wifi),
                light: None,
                warm: None,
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
            .stack_size(THREAD_STACK)
            .spawn(move || tools.report_wifi(&post, asked));
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use super::*;
    use crate::device::events::Event;

    /// A stand-in for the program that reads properties: says what the file
    /// named after the property holds, and fails where there is none.
    fn tools(folder: &Path, properties: &[(&str, &str)]) -> Tools {
        for (name, value) in properties {
            std::fs::write(folder.join(name), value).expect("a property");
        }
        let get = folder.join("get");
        let script = format!("#!/bin/sh\nexec cat '{}'/\"$2\"\n", folder.display());
        std::fs::write(&get, script).expect("a program");
        std::fs::set_permissions(&get, std::fs::Permissions::from_mode(0o755)).expect("to run");
        Tools {
            get,
            set: "/usr/bin/true".into(),
            link: folder.join("link"),
            backlight: folder.join("backlight"),
            warm: false,
        }
    }

    #[test]
    fn the_wifi_is_told_from_its_properties() {
        type Case = (&'static [(&'static str, &'static str)], Option<Wifi>);
        let cases: [Case; 5] = [
            (&[], None),
            (&[("enable", "0")], Some(Wifi::Off)),
            (
                &[("enable", "1"), ("cmState", "PENDING")],
                Some(Wifi::Connecting),
            ),
            (
                &[("enable", "1"), ("cmState", "NA")],
                Some(Wifi::NoKnownNetwork),
            ),
            (
                &[("enable", "1"), ("cmState", "CONNECTED")],
                Some(CONNECTED),
            ),
        ];
        for (properties, wifi) in cases {
            let folder = tempfile::tempdir().expect("a folder");
            assert_eq!(tools(folder.path(), properties).wifi(), wifi);
        }
    }

    #[test]
    fn the_power_button_is_left_alone_unless_the_kindle_is_awake() {
        let folder = tempfile::tempdir().expect("a folder");
        let silent = tools(folder.path(), &[]);
        assert_eq!(
            silent.press_sleep(),
            "powerd does not answer, left to the Kindle"
        );
        let asleep = tools(folder.path(), &[("state", "screenSaver")]);
        assert_eq!(
            asleep.press_sleep(),
            "the Kindle is not awake, left as it is"
        );
    }

    #[test]
    fn the_link_is_up_only_when_the_kernel_says_so() {
        let folder = tempfile::tempdir().expect("a folder");
        let tools = tools(folder.path(), &[]);
        assert!(!tools.linked());
        std::fs::write(&tools.link, "up\n").expect("the link");
        assert!(tools.linked());
    }

    #[test]
    fn the_light_and_the_free_space_are_reported() {
        let folder = tempfile::tempdir().expect("a folder");
        let tools = tools(folder.path(), &[("flIntensity", "7")]);
        let (events, received) = std::sync::mpsc::channel();
        let data = Some(folder.path().to_owned());
        let post = Post::new(events);
        tools.report_light(&post, 3);
        ask_space(data, post);
        let next = || match received.recv_timeout(PATIENCE).expect("an answer") {
            Event::Message(message) => message,
            _ => panic!("not an answer"),
        };
        let report = next();
        let report = report.0.downcast_ref::<Report>().expect("a report");
        assert_eq!((report.light, report.asked), (Some(7), Some(3)));
        assert!(next().0.downcast_ref::<StorageFree>().is_some());
    }

    #[test]
    fn the_warmth_is_asked_for_only_where_there_is_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let properties = [("flIntensity", "7"), ("currentAmberLevel", "11")];
        let mut tools = tools(folder.path(), &properties);
        for (warm, told) in [(false, None), (true, Some(11))] {
            tools.warm = warm;
            let (events, received) = std::sync::mpsc::channel();
            tools.report_light(&Post::new(events), 0);
            let Ok(Event::Message(message)) = received.try_recv() else {
                panic!("no answer");
            };
            let report = message.0.downcast_ref::<Report>().expect("a report");
            assert_eq!((report.light, report.warm), (Some(7), told));
        }
    }

    #[test]
    fn free_space_is_read_from_df() {
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n\
                  /dev/loop0 3000000 100 5452595 3% /mnt/us\n";
        assert_eq!(free_of(df).as_deref(), Some("5.58 GB"));
        assert_eq!(free_of("nonsense"), None);
        assert!(storage_free(&std::env::temp_dir()).is_some());
    }
}
