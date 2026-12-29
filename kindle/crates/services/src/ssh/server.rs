//! Starting and stopping KOReader's dropbear from a folder of Kashkol's own.
//! Everything here may take a moment and runs off the screen's thread.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::net::{IpAddr, TcpListener, UdpSocket};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::keys::{self, Keys};
use super::processes::{PROGRAM, Processes};
use crate::firewall::{IPTABLES, Rule};

/// The file that says the firewall is open, and for which port. The launcher
/// reads it to take the rules out.
pub const RULE_NOTE: &str = "rule";
/// The server's pid file, which also tells its processes from others.
pub const PID_FILE: &str = "dropbear.pid";
/// The only network the port is opened on.
const WIFI: &str = "wlan0";
/// How often something waited for is looked at.
const POLL: Duration = Duration::from_millis(20);
/// How long the server is given to listen, and to end.
const PATIENCE: Duration = Duration::from_secs(2);
/// The mode of the copied program.
const EXECUTABLE: u32 = 0o700;

/// Where the files are.
#[derive(Clone, Debug)]
pub struct Places {
    /// KOReader's folder, which is only read.
    pub koreader: Option<PathBuf>,
    /// Kashkol's `ssh` folder: its keys and the host's.
    pub own: PathBuf,
    /// A folder in memory, so that nothing on the storage is held open.
    pub run: PathBuf,
}

/// The programs asked, as the tests replace them.
#[derive(Clone, Debug)]
pub struct Programs {
    pub iptables: PathBuf,
    pub kill: PathBuf,
    pub processes: Processes,
    pub patience: Duration,
    /// Finds the address others reach this device at.
    pub address: fn() -> Option<IpAddr>,
}

impl Default for Programs {
    fn default() -> Self {
        Self {
            iptables: IPTABLES.into(),
            kill: "kill".into(),
            processes: if cfg!(target_os = "linux") {
                Processes::Proc("/proc".into())
            } else {
                Processes::Ps("/bin/ps".into())
            },
            patience: PATIENCE,
            address,
        }
    }
}

/// Why SSH is not on, or not off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    NoKoReader,
    NoProgram,
    NoKeys,
    BadPort,
    /// Another program listens, such as KOReader's own server.
    PortTaken,
    /// The arguments would not keep passwords out.
    Unsafe,
    DidNotStart,
    NoFirewall,
    DidNotStop,
}

/// How things stand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub running: bool,
    pub keys: Keys,
    /// Why it could not be started now.
    pub missing: Option<Problem>,
    /// Where to connect to, while it runs.
    pub address: Option<IpAddr>,
}

/// Whether dropbear, given these arguments, can accept no password: `-s` is
/// there, and nothing but what is known to be harmless. So `-n` (KOReader's
/// "no password"), `-B` (blank passwords) and `-t` cannot slip in.
pub(crate) fn passwords_refused(arguments: &[String]) -> bool {
    let mut words = arguments.iter();
    let mut refused = false;
    while let Some(word) = words.next() {
        match word.as_str() {
            "-s" => refused = true,
            "-F" | "-E" | "-R" | "-j" | "-k" => {}
            "-p" | "-P" | "-D" => {
                if words.next().is_none_or(|value| value.starts_with('-')) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    refused
}

/// The two rules that let the port through, and nothing else.
pub(crate) fn rules(port: u16) -> [Rule; 2] {
    let port = port.to_string();
    let rule = |chain, side, end, states| {
        let words = [chain, side, WIFI, "-p", "tcp", end];
        let rest = [
            &port,
            "-m",
            "conntrack",
            "--ctstate",
            states,
            "-j",
            "ACCEPT",
        ];
        Rule(words.into_iter().chain(rest).map(str::to_owned).collect())
    };
    [
        rule("INPUT", "-i", "--dport", "NEW,ESTABLISHED"),
        rule("OUTPUT", "-o", "--sport", "ESTABLISHED"),
    ]
}

/// The address others reach this device at. Nothing is sent.
fn address() -> Option<IpAddr> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    // An address kept for documents; only the route to it is looked up.
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// The one server Kashkol runs.
pub struct Server {
    places: Places,
    programs: Programs,
    /// The server, if this run of the app started it.
    child: Option<Child>,
}

impl Server {
    pub fn new(places: Places, programs: Programs) -> Self {
        Self {
            places,
            programs,
            child: None,
        }
    }

    fn pid_file(&self) -> String {
        self.places.run.join(PID_FILE).display().to_string()
    }

    fn source(&self) -> Result<PathBuf, Problem> {
        let koreader = self.places.koreader.as_deref();
        let folder = koreader.filter(|f| f.is_dir()).ok_or(Problem::NoKoReader)?;
        let program = folder.join(PROGRAM);
        program
            .is_file()
            .then_some(program)
            .ok_or(Problem::NoProgram)
    }

    fn keys(&self) -> Keys {
        let theirs = self.places.koreader.as_ref();
        let theirs = theirs.map(|f| f.join("settings/SSH"));
        keys::find(&self.places.own, theirs.as_deref())
    }

    /// Collects the server if it has ended.
    fn reap(&mut self) {
        if let Some(child) = &mut self.child
            && !matches!(child.try_wait(), Ok(None))
        {
            self.child = None;
        }
    }

    fn running(&mut self) -> BTreeSet<u32> {
        self.reap();
        let found = self.programs.processes.server(&self.pid_file());
        found.unwrap_or_default()
    }

    pub fn status(&mut self) -> Status {
        // For the reader to put keys into.
        let _ = fs::create_dir_all(&self.places.own);
        let running = !self.running().is_empty();
        if !running {
            self.close_port();
        }
        let keys = self.keys();
        let missing = self
            .source()
            .err()
            .or_else(|| (keys.count == 0).then_some(Problem::NoKeys));
        Status {
            running,
            missing,
            address: running.then(self.programs.address).flatten(),
            keys,
        }
    }

    /// The program is copied into memory: the storage stays free for USB.
    fn prepare(&self, program: &Path) -> io::Result<PathBuf> {
        let run = &self.places.run;
        fs::create_dir_all(run.join("settings"))?;
        fs::create_dir_all(&self.places.own)?;
        // dropbear makes the host's keys in "settings/SSH" below the folder it
        // is started in: they are kept in Kashkol's own.
        let link = run.join("settings/SSH");
        let _ = fs::remove_file(&link);
        symlink(&self.places.own, &link)?;
        let _ = fs::remove_file(run.join(PID_FILE));
        let copy = run.join(PROGRAM);
        let new = run.join(format!("{PROGRAM}.new"));
        fs::copy(program, &new)?;
        fs::set_permissions(&new, fs::Permissions::from_mode(EXECUTABLE))?;
        fs::rename(&new, &copy)?;
        Ok(copy)
    }

    fn arguments(&self, port: u16, keys: &Path) -> Vec<String> {
        let port = port.to_string();
        let keys = keys.display().to_string();
        let pid = self.pid_file();
        // In front, so that it stays this process's; no passwords; host keys
        // made when first needed; no forwarding.
        ["-F", "-E", "-s", "-R", "-j", "-k"]
            .into_iter()
            .chain(["-p", &port, "-D", &keys, "-P", &pid])
            .map(str::to_owned)
            .collect()
    }

    /// Waits until it listens, which is when it writes its pid file.
    fn listening(&self, child: &mut Child) -> bool {
        let started = Instant::now();
        let pid = child.id().to_string();
        while started.elapsed() < self.programs.patience {
            let written = fs::read_to_string(self.places.run.join(PID_FILE));
            if written.is_ok_and(|w| w.trim() == pid) {
                return true;
            }
            if !matches!(child.try_wait(), Ok(None)) {
                return false;
            }
            thread::sleep(POLL);
        }
        false
    }

    pub fn start(&mut self, port: u32) -> Result<(), Problem> {
        let port = u16::try_from(port)
            .ok()
            .filter(|&p| p != 0)
            .ok_or(Problem::BadPort)?;
        if !self.running().is_empty() {
            return Ok(());
        }
        self.close_port();
        let program = self.source()?;
        let keys = self.keys();
        if keys.count == 0 {
            return Err(Problem::NoKeys);
        }
        // Somebody else's server is left alone.
        if TcpListener::bind(("0.0.0.0", port)).is_err() {
            return Err(Problem::PortTaken);
        }
        let copy = self.prepare(&program).map_err(|_| Problem::DidNotStart)?;
        let arguments = self.arguments(port, &keys.folder);
        if !passwords_refused(&arguments) {
            return Err(Problem::Unsafe);
        }
        // Nothing it says is kept: it names keys.
        let mut child = Command::new(copy)
            .args(&arguments)
            .current_dir(&self.places.run)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(|_| Problem::DidNotStart)?;
        if !self.listening(&mut child) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = self.stop();
            return Err(Problem::DidNotStart);
        }
        self.child = Some(child);
        if !self.open_port(port) {
            let _ = self.stop();
            return Err(Problem::NoFirewall);
        }
        Ok(())
    }

    fn open_port(&self, port: u16) -> bool {
        // Noted first: after a crash in between, the rules are still found.
        if fs::write(self.places.run.join(RULE_NOTE), format!("{port}\n")).is_err() {
            return false;
        }
        rules(port)
            .iter()
            .all(|rule| rule.insert(&self.programs.iptables))
    }

    /// Takes out the rules the note names, if there are any.
    fn close_port(&self) {
        let note = self.places.run.join(RULE_NOTE);
        let Ok(text) = fs::read_to_string(&note) else {
            return;
        };
        if let Ok(port) = text.trim().parse() {
            for rule in rules(port) {
                rule.remove(&self.programs.iptables);
            }
        }
        let _ = fs::remove_file(note);
    }

    fn signal(&self, name: &str, pids: &BTreeSet<u32>) {
        let _ = Command::new(&self.programs.kill)
            .arg(name)
            .args(pids.iter().map(u32::to_string))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    /// The processes that are left after waiting for them to end.
    fn waited(&mut self, pids: BTreeSet<u32>) -> BTreeSet<u32> {
        let started = Instant::now();
        let mut left = pids;
        while !left.is_empty() && started.elapsed() < self.programs.patience {
            thread::sleep(POLL);
            self.reap();
            left = self.programs.processes.still(&left).unwrap_or(left);
        }
        left
    }

    /// Ends the server and every session, and closes the port.
    pub fn stop(&mut self) -> Result<(), Problem> {
        self.reap();
        let Some(mut pids) = self.programs.processes.server(&self.pid_file()) else {
            // Nobody can say that it has ended.
            self.close_port();
            return Err(Problem::DidNotStop);
        };
        if !pids.is_empty() {
            self.signal("-TERM", &pids);
            pids = self.waited(pids);
        }
        if !pids.is_empty() {
            self.signal("-KILL", &pids);
            pids = self.waited(pids);
        }
        // Closed also if a process would not end.
        self.close_port();
        if !pids.is_empty() {
            return Err(Problem::DidNotStop);
        }
        let _ = fs::remove_file(self.places.run.join(PID_FILE));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn arguments_that_could_let_a_password_in_are_refused() {
        assert!(passwords_refused(&words("-F -E -s -R -p 2222 -P x -D y")));
        for bad in [
            "-F -p 2222",
            "-s -n",
            "-s -B",
            "-s -t",
            "-sn",
            "-s -p -n",
            "-s -c sh",
            "-s 2222",
            "-s -p",
        ] {
            assert!(!passwords_refused(&words(bad)), "{bad}");
        }
    }
}
