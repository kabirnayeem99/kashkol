//! What the Kindle says of itself, for the About page: firmware, serial number
//! and Wi-Fi address. They are read from files the system keeps and are shown
//! on the Kindle only, never logged or sent.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// No such file is longer
const MOST_BYTES: u64 = 256;
/// Letters stand together in fours in a serial number, as the Kindle's own
/// settings show it
const SERIAL_GROUP: usize = 4;
/// The hexadecimal digits of a hardware address, and of each part of it
const ADDRESS_DIGITS: usize = 12;
const ADDRESS_GROUP: usize = 2;

/// Each is empty if it cannot be told.
#[derive(Clone, Default)]
pub struct Identity {
    pub firmware: String,
    pub serial_number: String,
    pub wifi_address: String,
}

/// Says nothing of what it holds, so that it cannot end up in a log.
impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Identity")
    }
}

impl Identity {
    /// Reads under `root`, which is `/` on a Kindle. The files are short and
    /// in memory, so no thread is needed.
    pub fn read(root: &Path) -> Identity {
        let line = |file: &str| first_line(&root.join(file));
        let firmware = line("etc/prettyversion.txt").unwrap_or_default();
        Identity {
            firmware: firmware.trim_start_matches("Kindle ").to_owned(),
            serial_number: line("proc/usid").map_or_else(String::new, |s| in_groups(&s)),
            // The second is there without the Wi-Fi's own part of the system.
            wifi_address: ["sys/class/net/wlan0/address", "proc/mac_addr"]
                .iter()
                .find_map(|file| address(&line(file)?))
                .unwrap_or_default(),
        }
    }
}

/// The first line of a short file, if it is plain text.
fn first_line(file: &Path) -> Option<String> {
    let mut text = String::new();
    let opened = File::open(file).ok()?;
    opened.take(MOST_BYTES).read_to_string(&mut text).ok()?;
    let line = text.lines().next()?.trim();
    let plain = line.chars().all(|c| c.is_ascii_graphic() || c == ' ');
    (plain && !line.is_empty()).then(|| line.to_owned())
}

fn in_groups(serial: &str) -> String {
    let letters: Vec<char> = serial.chars().filter(|c| *c != ' ').collect();
    let groups = letters.chunks(SERIAL_GROUP).map(String::from_iter);
    groups.collect::<Vec<_>>().join(" ")
}

/// A hardware address as "AA:BB:CC:DD:EE:FF", however it was written; none if
/// it is no address or was never set.
fn address(text: &str) -> Option<String> {
    let digits: Vec<char> = text.chars().filter(|c| !matches!(c, ':' | '-')).collect();
    let sound = digits.len() == ADDRESS_DIGITS
        && digits.iter().all(char::is_ascii_hexdigit)
        && digits.iter().any(|c| *c != '0');
    sound.then(|| {
        let parts = digits.chunks(ADDRESS_GROUP).map(String::from_iter);
        parts.collect::<Vec<_>>().join(":").to_uppercase()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, file: &str, text: &str) {
        let file = root.join(file);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("made");
        std::fs::write(file, text).expect("written");
    }

    #[test]
    fn what_the_kindle_says_is_shown_as_its_own_settings_do() {
        let root = tempfile::tempdir().expect("a folder");
        write(
            root.path(),
            "etc/prettyversion.txt",
            "Kindle 5.18.1 (made up)\n",
        );
        write(root.path(), "proc/usid", "G000AB12CD34EF56\n");
        write(
            root.path(),
            "sys/class/net/wlan0/address",
            "02:00:5e:10:00:0a\n",
        );
        let found = Identity::read(root.path());
        assert_eq!(found.firmware, "5.18.1 (made up)");
        assert_eq!(found.serial_number, "G000 AB12 CD34 EF56");
        assert_eq!(found.wifi_address, "02:00:5E:10:00:0A");
        assert_eq!(format!("{found:?}"), "Identity");
    }

    #[test]
    fn what_is_missing_or_not_text_stays_empty() {
        let root = tempfile::tempdir().expect("a folder");
        write(root.path(), "proc/usid", "\u{1}\u{2}\n");
        write(
            root.path(),
            "sys/class/net/wlan0/address",
            "00:00:00:00:00:00\n",
        );
        let found = Identity::read(root.path());
        assert!(found.firmware.is_empty() && found.serial_number.is_empty());
        assert!(found.wifi_address.is_empty());
        // While Wi-Fi is off the address may only be here, without colons.
        write(root.path(), "proc/mac_addr", "02005E10000A\n");
        let found = Identity::read(root.path());
        assert_eq!(found.wifi_address, "02:00:5E:10:00:0A");
    }
}
