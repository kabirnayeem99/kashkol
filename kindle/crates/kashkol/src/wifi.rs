//! Looking for, joining and forgetting Wi-Fi networks through the Kindle's own
//! Wi-Fi service, with the calls KOReader makes (`device/kindle/device.lua`):
//! `scan`, `scanList`, `profileData`, `currentEssid`, `createProfile` and
//! `ensureConnection`. The hash arrays among them go through `lipc-hash-prop`.
//!
//! A password never leaves this process: what the service is given is the key
//! made of it and the network's name, on the tool's standard input, as
//! `wpa_passphrase` would make it. Nothing here is logged.
//!
//! Everything waits, so call it off the event loop. A set `cancel` ends it and
//! the tool it runs.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use zeroize::{Zeroize, Zeroizing};

const WIFID: &str = "com.lab126.wifid";
const CMD: &str = "com.lab126.cmd";
/// The page the Kindle itself asks for to find a login page.
const LOGIN_CHECK: (&str, &str) = ("spectrum.s3.amazonaws.com:80", "/kindle-wifi/wifistub.html");
/// More of a tool's answer than this is not read.
const MOST_BYTES: u64 = 1 << 18;
/// And no more networks than this are listed.
const MOST_NETWORKS: usize = 100;
// How long each step may take before it is given up
const PATIENCE: Duration = Duration::from_secs(5);
const SCANNING: Duration = Duration::from_secs(20);
const JOINING: Duration = Duration::from_secs(30);
/// How often a program that runs is looked at, and the Kindle's service
const POLL: Duration = Duration::from_millis(10);
const SERVICE_POLL: Duration = Duration::from_millis(250);
// What WPA takes as a password: its passphrase, or the key itself in hex
const PASSPHRASE: std::ops::RangeInclusive<usize> = 8..=63;
const PRINTABLE: std::ops::Range<u8> = 0x20..0x7f;
const KEY_BYTES: usize = 32;
const KEY_HEX_DIGITS: usize = 2 * KEY_BYTES;
/// The rounds of WPA's key, as IEEE 802.11 says
const WPA_ROUNDS: u32 = 4096;
const HEX: u32 = 16;
const NIBBLE: u32 = 4;
const LOW_NIBBLE: u8 = 0x0f;
/// The bars of the status line
const MOST_BARS: u8 = 3;
/// The most `signalStrength` says, if a network does not say
const MOST_SIGNAL: u32 = 5;
/// A thread that only reads a pipe needs little stack
const READER_STACK: usize = 64 << 10;
/// Room for the answer before it grows
const ANSWER_ROOM: usize = 1 << 14;
/// A byte that is not UTF-8 becomes this many
const LOSSY_GROWTH: usize = 3;
/// What a profile holds besides its name and key
const PROFILE_WORDS: usize = 200;
// The parts of the time to join: how soon a give-up counts, and how long an
// address is waited for after joining
const GIVE_UP_PART: u32 = 6;
const ADDRESS_PART: u32 = 3;
/// As much of an answer as holds the first digit of its status
const STATUS_START: usize = "HTTP/1.1 302".len();

/// The programs and files asked, and how long for.
#[derive(Clone, Debug)]
pub struct Radio {
    pub get: PathBuf,
    pub set: PathBuf,
    pub hash: PathBuf,
    /// The kernel's routes: one of `wlan0` shows that an address was given.
    pub routes: PathBuf,
    /// Where the login page check goes; none skips it.
    pub check: Option<(String, String)>,
    /// One tool.
    pub patience: Duration,
    /// A scan, and joining.
    pub scanning: Duration,
    pub joining: Duration,
}

impl Default for Radio {
    fn default() -> Self {
        Radio {
            get: "lipc-get-prop".into(),
            set: "lipc-set-prop".into(),
            hash: "lipc-hash-prop".into(),
            routes: "/proc/net/route".into(),
            check: Some((LOGIN_CHECK.0.into(), LOGIN_CHECK.1.into())),
            patience: PATIENCE,
            scanning: SCANNING,
            joining: JOINING,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    Open,
    /// WPA with one password.
    Key,
    /// WEP, 802.1X and the like: the Kindle's own settings join these.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    /// As the service gave it; show it through [`shown`].
    pub name: String,
    /// 1 to 3.
    pub bars: u8,
    pub security: Security,
}

/// What the Kindle knows without looking round.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WifiState {
    pub on: bool,
    /// The network in use and its bars.
    pub connected: Option<(String, u8)>,
    /// The names of the saved networks; none if the list could not be read,
    /// which is not the same as there being none.
    pub saved: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joined {
    Connected,
    /// Connected, and a page wants a login first.
    LoginPage,
    WrongPassword,
    OutOfRange,
    NoAddress,
    TimedOut,
    /// Only the Kindle's own settings can.
    InSettings,
    /// The network was saved already and that did not work.
    SavedFailed,
    /// Taken for saved, but it is not.
    NeedsPassword,
    Failed,
}

impl Joined {
    /// The one line that says it.
    pub fn words(self) -> &'static str {
        match self {
            Joined::Connected => "Connected.",
            Joined::LoginPage => "This network wants a login in the Kindle's browser.",
            Joined::WrongPassword => "Wrong password.",
            Joined::OutOfRange => "The network is out of range.",
            Joined::NoAddress => "The network gave no address.",
            Joined::TimedOut => "Joining took too long.",
            Joined::InSettings => "Join this one in the Kindle's own settings.",
            Joined::SavedFailed => "The saved password did not work.",
            Joined::NeedsPassword => "This network needs its password.",
            Joined::Failed => "The Kindle did not answer.",
        }
    }
}

/// A name as it can safely be drawn: a line of its own, with nothing in it
/// that turns the writing round.
pub fn shown(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                '\u{fffd}'
            } else {
                c
            }
        })
        .collect()
}

/// Whether a name can be handed to the service and compared with what it says.
fn plain(name: &str) -> bool {
    !name.is_empty() && !name.chars().any(|c| c.is_control() || c == '\u{fffd}')
}

/// Whether `password` can be one of a WPA network: 8 to 63 characters of
/// printable ASCII, or the 64 hex digits of the key itself.
pub fn fits(password: &str) -> bool {
    match password.len() {
        n if PASSPHRASE.contains(&n) => password.bytes().all(|b| PRINTABLE.contains(&b)),
        KEY_HEX_DIGITS => password.bytes().all(|b| b.is_ascii_hexdigit()),
        _ => false,
    }
}

/// The 64 hex digits of the network's key.
fn key_of(name: &str, password: &str) -> Zeroizing<String> {
    if password.len() == KEY_HEX_DIGITS {
        return Zeroizing::new(password.to_owned());
    }
    let mut key = Zeroizing::new([0u8; KEY_BYTES]);
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA1,
        NonZeroU32::new(WPA_ROUNDS).unwrap_or(NonZeroU32::MIN),
        name.as_bytes(),
        password.as_bytes(),
        &mut key[..],
    );
    // Sized beforehand, so that no copy of it is left behind by growing.
    let mut hex = Zeroizing::new(String::with_capacity(KEY_HEX_DIGITS));
    for byte in key.iter() {
        for half in [byte >> NIBBLE, byte & LOW_NIBBLE] {
            hex.push(char::from_digit(half.into(), HEX).unwrap_or('0'));
        }
    }
    hex
}

/// A string inside a hash array.
fn quoted(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        if matches!(c, '"' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
}

type Entry = HashMap<String, String>;

/// The entries of a hash array as `lipc-hash-prop` prints it: `name = "text"`
/// or `name = (number)` between braces. Read loosely, as the exact layout is
/// the tool's own: an entry ends at a brace or where a name comes again.
fn entries(text: &str) -> Vec<Entry> {
    let mut found = Vec::new();
    let mut entry = Entry::new();
    let mut rest = text;
    fn end(entry: &mut Entry, found: &mut Vec<Entry>) {
        if !entry.is_empty() {
            found.push(std::mem::take(entry));
        }
    }
    while let Some(at) = rest.find(|c: char| c.is_ascii_alphanumeric() || "{}_".contains(c)) {
        rest = &rest[at..];
        if let Some(after) = rest.strip_prefix(['{', '}']) {
            end(&mut entry, &mut found);
            rest = after;
            continue;
        }
        let length = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        let (name, after) = rest.split_at(length);
        rest = after;
        let Some(value) = after.trim_start().strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start_matches([' ', '\t']);
        let (value, after) = if let Some(string) = value.strip_prefix('"') {
            string_end(string)
        } else {
            let length = value.find([',', '\n', '}']).unwrap_or(value.len());
            let (number, after) = value.split_at(length);
            (number.trim().trim_matches(['(', ')']).to_owned(), after)
        };
        rest = after;
        if entry.contains_key(name) {
            end(&mut entry, &mut found);
        }
        entry.insert(name.to_owned(), value);
    }
    end(&mut entry, &mut found);
    found
}

/// A string up to the quote that is followed by what may follow one.
fn string_end(text: &str) -> (String, &str) {
    let mut value = String::new();
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        if c == '\\' && text[at + 1..].starts_with(['"', '\\']) {
            value.extend(chars.next().map(|c| c.1));
            continue;
        }
        if c == '"' {
            let after = &text[at + 1..];
            let next = after.trim_start_matches([' ', '\t', '\r']);
            if next.is_empty() || next.starts_with([',', '\n', '}']) {
                return (value, after);
            }
        }
        value.push(c);
    }
    (value, "")
}

/// Of the 1 to 3 bars the status line has, for `signal` of `most`.
pub fn bars(signal: u32, most: u32) -> u8 {
    let most = most.max(1);
    (signal.min(most) * u32::from(MOST_BARS))
        .div_ceil(most)
        .clamp(1, MOST_BARS.into()) as u8
}

/// The bars of a "3/5", as `signalStrength` says it.
pub fn bars_of(strength: &str) -> Option<u8> {
    let (signal, most) = strength.trim().split_once('/')?;
    Some(bars(signal.parse().ok()?, most.parse().ok()?))
}

fn number(entry: &Entry, name: &str) -> u32 {
    entry.get(name).and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn network(entry: &Entry) -> Option<Network> {
    let name = entry.get("essid").filter(|n| !n.is_empty())?.clone();
    let managed = entry.get("key_mgmt").map_or("", String::as_str);
    let secured = entry.get("secured").is_some_and(|v| v == "yes");
    let security = if !secured && !managed.contains("WPA") {
        Security::Open
    } else if managed.contains("PSK") || managed.contains("WPA") && !managed.contains("EAP") {
        Security::Key
    } else {
        Security::Other
    };
    let most = entry
        .get("signal_max")
        .map_or(MOST_SIGNAL, |_| number(entry, "signal_max"));
    Some(Network {
        name,
        bars: bars(number(entry, "signal"), most),
        security,
    })
}

/// The networks of a scan, the strongest first, each name once.
fn networks(text: &str) -> Vec<Network> {
    let mut found: Vec<Network> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for one in entries(text).iter().filter_map(network) {
        match at.get(&one.name) {
            // Several access points of one network.
            Some(&i) => found[i].bars = found[i].bars.max(one.bars),
            None if found.len() < MOST_NETWORKS => {
                at.insert(one.name.clone(), found.len());
                found.push(one);
            }
            None => {}
        }
    }
    found.sort_by(|a, b| b.bars.cmp(&a.bars).then_with(|| a.name.cmp(&b.name)));
    found
}

impl Radio {
    /// A tool's output, if it ends well and in time.
    fn run(
        &self,
        program: &Path,
        arguments: &[&str],
        input: Option<&[u8]>,
        cancel: &AtomicBool,
    ) -> Option<Zeroizing<Vec<u8>>> {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let mut child = Command::new(program)
            .args(arguments)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        if let (Some(mut pipe), Some(input)) = (child.stdin.take(), input) {
            // A few lines, which fit in the pipe whether it reads or not.
            let _ = pipe.write_all(input);
        }
        // Read beside the wait: a long list does not fit in the pipe.
        let output = child.stdout.take()?;
        let reader = std::thread::Builder::new()
            .stack_size(READER_STACK)
            .spawn(move || {
                let mut read = Zeroizing::new(Vec::with_capacity(ANSWER_ROOM));
                let _ = output.take(MOST_BYTES).read_to_end(&mut read);
                read
            })
            .ok();
        let started = Instant::now();
        let well = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None)
                    if started.elapsed() < self.patience && !cancel.load(Ordering::Relaxed) =>
                {
                    std::thread::sleep(POLL);
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
        };
        // Of a killed tool a child of its own may still hold the pipe.
        if !well {
            return None;
        }
        let read = reader?.join().ok()?;
        ((read.len() as u64) < MOST_BYTES).then_some(read)
    }

    fn get(&self, property: &str, cancel: &AtomicBool) -> Option<String> {
        let out = self.run(&self.get, &[WIFID, property], None, cancel)?;
        Some(String::from_utf8_lossy(&out).trim().to_owned())
    }

    fn set(&self, service: &str, property: &str, value: &str, cancel: &AtomicBool) -> bool {
        let arguments: &[&str] = match value {
            "0" | "1" => &["-i", service, property, value],
            _ => &[service, property, value],
        };
        self.run(&self.set, arguments, None, cancel).is_some()
    }

    /// Reads a hash array, with nothing given in.
    fn list(&self, property: &str, cancel: &AtomicBool) -> Option<Zeroizing<String>> {
        let out = self.run(&self.hash, &["-n", WIFID, property], None, cancel)?;
        let mut text = Zeroizing::new(String::with_capacity(out.len() * LOSSY_GROWTH));
        text.push_str(&String::from_utf8_lossy(&out));
        Some(text)
    }

    /// The names of the saved networks. Their keys, which come with them, are
    /// wiped.
    fn saved(&self, cancel: &AtomicBool) -> Option<Vec<String>> {
        let text = self.list("profileData", cancel)?;
        // Words with no network in them are not an empty list.
        let empty = text
            .chars()
            .all(|c| c.is_whitespace() || "{}[],".contains(c));
        let mut names = Vec::new();
        for mut entry in entries(&text) {
            if let Some(name) = entry.remove("essid").filter(|n| !n.is_empty()) {
                names.push(name);
            }
            entry.values_mut().for_each(Zeroize::zeroize);
        }
        (empty || !names.is_empty()).then_some(names)
    }

    fn current(&self, cancel: &AtomicBool) -> Option<String> {
        if self.get("cmState", cancel)? != "CONNECTED" {
            return None;
        }
        let text = self.list("currentEssid", cancel)?;
        let entry = entries(&text).into_iter().next()?;
        entry.get("essid").filter(|n| !n.is_empty()).cloned()
    }

    /// What is known without a scan.
    pub fn state(&self, cancel: &AtomicBool) -> Option<WifiState> {
        let on = self.get("enable", cancel)? == "1";
        let connected = on.then(|| self.current(cancel)).flatten().map(|name| {
            let strength = self.get("signalStrength", cancel);
            (
                name,
                strength.and_then(|s| bars_of(&s)).unwrap_or(MOST_BARS),
            )
        });
        Some(WifiState {
            on,
            connected,
            saved: self.saved(cancel),
        })
    }

    /// Turns Wi-Fi on or off, airplane mode with it, as KOReader does.
    pub fn switch(&self, on: bool, cancel: &AtomicBool) {
        if on {
            self.set(CMD, "wirelessEnable", "1", cancel);
            self.set(WIFID, "enable", "1", cancel);
        } else {
            self.set(WIFID, "enable", "0", cancel);
            self.set(CMD, "wirelessEnable", "0", cancel);
        }
    }

    /// Sleeps a short while; false if cancelled.
    fn pause(&self, cancel: &AtomicBool) -> bool {
        std::thread::sleep(SERVICE_POLL);
        !cancel.load(Ordering::Relaxed)
    }

    /// Looks round; none if the service does not answer or takes too long.
    pub fn scan(&self, cancel: &AtomicBool) -> Option<Vec<Network>> {
        let started = Instant::now();
        // A radio just switched on takes a moment to take the order.
        while !self.set(WIFID, "scan", "", cancel) {
            if started.elapsed() >= self.scanning || !self.pause(cancel) {
                return None;
            }
        }
        while self.get("scanState", cancel)? != "idle" {
            if started.elapsed() >= self.scanning || !self.pause(cancel) {
                return None;
            }
        }
        Some(networks(&self.list("scanList", cancel)?))
    }

    /// Connects to `network`. One the Kindle has saved already is connected
    /// to as it is: a password typed here never takes the place of its own.
    /// Else it is saved first, and `created` is told: only then is there a
    /// profile that is this program's to remove.
    pub fn join(
        &self,
        network: &Network,
        password: Option<&str>,
        cancel: &AtomicBool,
        created: &dyn Fn(),
    ) -> Joined {
        let name = network.name.as_str();
        if network.security == Security::Other || !plain(name) {
            return Joined::InSettings;
        }
        // Without the list nothing is made: it could be there already.
        let Some(before) = self.saved(cancel) else {
            return Joined::Failed;
        };
        if before.iter().any(|s| s == name) {
            return match self.connect(network, cancel) {
                Joined::WrongPassword => Joined::SavedFailed,
                other => other,
            };
        }
        let key = match password {
            Some(password) if fits(password) => Some(key_of(name, password)),
            Some(_) => return Joined::WrongPassword,
            None if network.security == Security::Open => None,
            None => return Joined::NeedsPassword,
        };
        if !self.save(name, key.as_ref().map(|k| k.as_str()), &before, cancel) {
            return Joined::InSettings;
        }
        created();
        self.connect(network, cancel)
    }

    /// Makes the profile, and sees that the service has the name as it is: a
    /// name it took otherwise is removed again. `before` was surely read, and
    /// at most the one entry that is new since then is ever removed.
    fn save(&self, name: &str, key: Option<&str>, before: &[String], cancel: &AtomicBool) -> bool {
        // Sized beforehand, so that no copy of the key is left behind.
        let mut input = Zeroizing::new(String::with_capacity(2 * name.len() + PROFILE_WORDS));
        input.push_str("{index = (0), essid = ");
        quoted(&mut input, name);
        match key {
            Some(key) => {
                input.push_str(", secured = \"yes\", psk = ");
                quoted(&mut input, key);
                // Tells Amazon not to keep the password, as KOReader does.
                input.push_str(", store_nw_user_pref = (0)}\n");
            }
            None => input.push_str(", secured = \"no\"}\n"),
        }
        let arguments = [WIFID, "createProfile"];
        if self
            .run(&self.hash, &arguments, Some(input.as_bytes()), cancel)
            .is_none()
        {
            return false;
        }
        let Some(after) = self.saved(cancel) else {
            return false;
        };
        if after.iter().any(|s| s == name) {
            return true;
        }
        let new: Vec<&String> = after.iter().filter(|a| !before.contains(a)).collect();
        if let [wrong] = new.as_slice() {
            self.set(WIFID, "deleteProfile", wrong, cancel);
        }
        false
    }

    fn connect(&self, network: &Network, cancel: &AtomicBool) -> Joined {
        let name = network.name.as_str();
        if !self.set(CMD, "ensureConnection", &format!("wifi:{name}"), cancel) {
            return Joined::Failed;
        }
        let started = Instant::now();
        // Whether the service was seen trying, and then giving up.
        let (mut tried, mut state) = (false, String::new());
        while started.elapsed() < self.joining {
            if !self.pause(cancel) {
                return Joined::Failed;
            }
            state = self.get("cmState", cancel).unwrap_or_default();
            match state.as_str() {
                "CONNECTED" if self.current(cancel).as_deref() == Some(name) => {
                    return self.after_joining(cancel);
                }
                "PENDING" | "CONNECTING" => tried = true,
                "READY" | "NA" if tried && started.elapsed() > self.joining / GIVE_UP_PART => break,
                _ => {}
            }
        }
        let gave_up = matches!(state.as_str(), "READY" | "NA");
        let there = || {
            self.scan(cancel)
                .is_none_or(|found| found.iter().any(|n| n.name == name))
        };
        if !there() {
            Joined::OutOfRange
        } else if tried && gave_up && network.security == Security::Key {
            Joined::WrongPassword
        } else if tried && !gave_up && !self.routed() {
            Joined::NoAddress
        } else {
            Joined::TimedOut
        }
    }

    fn routed(&self) -> bool {
        std::fs::read_to_string(&self.routes)
            .is_ok_and(|routes| routes.lines().any(|l| l.starts_with("wlan0\t")))
    }

    fn after_joining(&self, cancel: &AtomicBool) -> Joined {
        let started = Instant::now();
        while !self.routed() {
            if started.elapsed() >= self.joining / ADDRESS_PART {
                return Joined::NoAddress;
            }
            if !self.pause(cancel) {
                return Joined::Failed;
            }
        }
        match &self.check {
            Some((host, page)) if sent_elsewhere(host, page, self.patience) => Joined::LoginPage,
            _ => Joined::Connected,
        }
    }

    /// Removes a saved network.
    pub fn forget(&self, name: &str, cancel: &AtomicBool) -> bool {
        plain(name) && self.set(WIFID, "deleteProfile", name, cancel)
    }
}

/// Whether a plain request is sent somewhere else, as a login page does. No
/// answer says nothing.
fn sent_elsewhere(host: &str, page: &str, patience: Duration) -> bool {
    let answer = || -> Option<bool> {
        let address = host.to_socket_addrs().ok()?.next()?;
        let mut stream = TcpStream::connect_timeout(&address, patience).ok()?;
        stream.set_read_timeout(Some(patience)).ok()?;
        stream.set_write_timeout(Some(patience)).ok()?;
        let name = host.split(':').next().unwrap_or(host);
        let request = format!("GET {page} HTTP/1.0\r\nHost: {name}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).ok()?;
        let mut status = [0; STATUS_START];
        stream.read_exact(&mut status).ok()?;
        Some(status.starts_with(b"HTTP/") && status[9] == b'3')
    };
    answer().unwrap_or(false)
}

/// Where the names of the networks Kashkol added are kept, one to a line. Only
/// these are offered to be forgotten.
const ADDED: &str = "wifi.added";

pub fn added(data: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(data.join(ADDED)).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
}

pub fn set_added(data: &Path, name: &str, added_now: bool) {
    let mut names = added(data);
    names.retain(|n| n != name);
    if added_now && plain(name) {
        names.push(name.to_owned());
    }
    write_added(data, &names);
}

/// Drops the names that are no longer saved, so that one saved again by other
/// hands does not count as added here.
pub fn keep_added(data: &Path, saved: &[String]) {
    let mut names = added(data);
    let before = names.len();
    names.retain(|n| saved.contains(n));
    if names.len() != before {
        write_added(data, &names);
    }
}

fn write_added(data: &Path, names: &[String]) {
    let new = data.join("wifi.new");
    let text = names.iter().map(|n| format!("{n}\n")).collect::<String>();
    // Not kept only means that it is not offered to be forgotten here.
    let _ = replace_file::replace(
        &data.join(ADDED),
        &new,
        replace_file::Safety::Cache,
        replace_file::Leftover::Left,
        text.as_bytes(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_arrays_are_read_in_whatever_layout() {
        let text = "{\n\tindex = (0), \n\tessid = \"Made \"up\" one\", \n\tsignal = (4), \n\
            \tsignal_max = (5), \n\tsecured = \"yes\", key_mgmt = \"WPA2-PSK\"\n}\n,\n{\n\
            index = (1)\nessid = \"নদী, } دریا\"\nsignal = (1)\nsignal_max = (5)\nsecured = \"no\"\n}\
            {index=(2), essid=\"Office\", signal=(3), signal_max=(5), secured=\"yes\", key_mgmt=\"WPA2-EAP\"}\
            {essid = \"Old\", secured = \"yes\", key_mgmt = \"WEP\", signal = (9)}\
            {essid = \"\", signal = (5)}{essid = \"Office\", signal = (5), signal_max = (5)}";
        let found = networks(text);
        let got: Vec<_> = found
            .iter()
            .map(|n| (n.name.as_str(), n.bars, n.security))
            .collect();
        assert_eq!(
            got,
            [
                ("Made \"up\" one", 3, Security::Key),
                ("Office", 3, Security::Other),
                ("Old", 3, Security::Other),
                ("নদী, } دریا", 1, Security::Open),
            ]
        );
        assert!(entries("").is_empty());
        assert!(entries("essid = \"cut").len() == 1);
    }

    #[test]
    fn sixty_networks_are_all_listed() {
        let text: String = (0..60)
            .map(|i| {
                format!(
                    "{{essid = \"net {i:02}\", signal = ({}), signal_max = (5)}}\n",
                    i % 6
                )
            })
            .collect();
        assert_eq!(networks(&text).len(), 60);
    }

    #[test]
    fn the_key_is_the_one_wpa_passphrase_makes() {
        // The first test vector of IEEE 802.11i, annex H.
        assert_eq!(
            key_of("IEEE", "password").as_str(),
            "f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e"
        );
        let hex = "a".repeat(64);
        assert_eq!(key_of("x", &hex).as_str(), hex);
    }

    #[test]
    fn passwords_and_names_are_checked() {
        assert!(!fits("seven77"));
        assert!(fits("eight888"));
        assert!(fits(&" \"\\$".repeat(8)));
        assert!(!fits(&"a".repeat(64 + 1)));
        assert!(!fits(&"g".repeat(64)));
        assert!(!fits("নদী নদী নদী"));
        assert_eq!(shown("a\nb\u{202e}c"), "a\u{fffd}b\u{fffd}c");
        assert!(!plain("a\nb") && !plain("") && plain("দরজা \"১\""));
        assert_eq!(bars_of("1/5"), Some(1));
        assert_eq!(bars_of("5/5"), Some(3));
        assert_eq!(bars_of("nonsense"), None);
    }
}
