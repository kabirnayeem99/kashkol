//! A made-up Kindle for the start script. Not every test file uses all of it.
#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

pub const SCRIPT: &str = include_str!("../../../../launcher/kashkol.sh");
pub const LIBRARY_ENTRY: &str = include_str!("../../../../scriptlet/kashkol.sh");
pub const STOPPED_LIBRARY_ENTRY: &str =
    include_str!("../../../../scriptlet/kashkol-no-framework.sh");
pub const MODES: [&str; 2] = ["", "--no-framework"];
/// Running before the start; the other services are already stopped.
pub const RUNNING: [&str; 6] = [
    "stored",
    "tmd",
    "scanner",
    "phd",
    "stackdumpd",
    "lab126_gui",
];

pub const STUBS: &[(&str, &str)] = &[
    (
        "lipc-set-prop",
        r#"
# A setting that a test has made up.
if [ "$1" = -i ] && [ -e "$SYS/prop-$3" ]; then echo "$4" >"$SYS/prop-$3"; fi
case "$1 $3" in
"com.lab126.pillow disable") rm -f "$SYS/pillow" ;;
"com.lab126.pillow enable") : >"$SYS/pillow" ;;
esac
case "$1 $2 $3" in
"com.lab126.blanket unload screensaver") rm -f "$SYS/screensaver" ;;
"com.lab126.blanket load screensaver") : >"$SYS/screensaver" ;;
esac
"#,
    ),
    (
        "lipc-get-prop",
        r#"
if [ -e "$SYS/prop-$2" ]; then cat "$SYS/prop-$2"; exit 0; fi
if [ -e "$SYS/blanket" ]; then cat "$SYS/blanket"; else echo "screensaver splash"; fi
"#,
    ),
    (
        "killall",
        r#"
case "$1" in
-STOP) : >"$SYS/paused-$2" ;;
-CONT) rm -f "$SYS/paused-$2" ;;
*) exit 1 ;;
esac
"#,
    ),
    (
        "status",
        r#"
if [ -e "$SYS/job-$1" ]; then echo "$1 start/running, process 1"; else echo "$1 stop/waiting"; fi
"#,
    ),
    (
        "stop",
        r#"
rm -f "$SYS/job-$1"
# The real framework sends SIGTERM to the launcher as it goes down.
if [ "$1" = lab126_gui ]; then kill -TERM "$PPID"; fi
"#,
    ),
    (
        "start",
        r#"
# The framework takes the name the helper holds: it has to be free.
if [ "$1" = lab126_gui ] && [ -s "$SYS/kaf" ] && kill -0 "$(cat "$SYS/kaf")" 2>/dev/null; then
    echo "name taken" >>"$SYS/calls"
fi
# Fails as many times as the file says.
if [ "$1" = lab126_gui ] && [ -s "$SYS/start-fails" ]; then
    read -r left <"$SYS/start-fails"
    if [ "$left" -gt 0 ]; then
        echo $((left - 1)) >"$SYS/start-fails"
        exit 1
    fi
fi
: >"$SYS/job-$1"
"#,
    ),
    ("pidof", r#"[ -e "$SYS/process-$1" ]"#),
    ("usleep", "sleep 0.01"),
    // Not on every machine that runs these tests.
    (
        "setsid",
        r#"exec perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV or die' -- "$@""#,
    ),
    ("eips", ":"),
    ("nice", "echo 0"),
    ("lipc-wait-event", "while :; do sleep 0.2; done"),
];

/// `FBINK` makes it hang, fail or lack TrueType.
pub const FBINK: &str = r#"#!/bin/sh
echo "fbink $*" >>"$SYS/calls"
case "${FBINK:-}" in
hang) exec sleep 30 ;;
fail) exit 1 ;;
no-truetype) case "$*" in *regular=*) exit 1 ;; esac ;;
esac
if [ "$1" = -e ]; then
    echo "screenWidth=1072;screenHeight=1448;deviceCodename='${CODENAME:-}';"
fi
"#;

/// KOReader's luajit, running the script that holds the framework's name.
pub const LUAJIT: &str = r#"#!/bin/sh
echo "luajit $*" >>"$SYS/calls"
cp "$1" "$SYS/kaf.lua"
echo $$ >"$SYS/kaf"
[ -e "$SYS/kaf-fails" ] && exit 1
: >"$3"
while kill -0 "$2" 2>/dev/null; do sleep 0.2; done
"#;

pub const APP: &str = r#"#!/bin/sh
if [ "$1" = --version ]; then [ "${FAKE:-}" != unrunnable ]; exit; fi
if [ "$1" = --check-screen ]; then [ "${FAKE:-}" != strange-screen ] || exit 3; exit 0; fi
if [ "$1" = --logo ]; then echo "logo $*" >>"$SYS/calls"; [ "${FAKE:-}" != no-logo ]; exit; fi
echo app-started >>"$SYS/calls"
# As it is left if the app dies with the light put out.
[ -z "${LEAVE_LIGHT:-}" ] || echo "$LEAVE_LIGHT" >"$SYS/../home/data/light-out"
echo "$*" >"$SYS/app-arguments"
while [ $# -gt 0 ]; do
    [ "$1" = --power-pid ] && power=$2
    [ "$1" = --busy ] && busy=$2
    shift
done
lipc-wait-event >/dev/null 2>&1 &
echo $! >"$power"
echo $! >"$SYS/listener"
echo $$ >"$SYS/app"
case "${FAKE:-}" in
crash) kill -ABRT $$ ;;
killed) kill -9 $$ ;;
fail) exit 1 ;;
hang | deaf)
    [ "$FAKE" = deaf ] && trap '' TERM
    while :; do sleep 0.2; done ;;
idle)
    : >"$busy"
    sleep 5 ;;
working)
    n=0
    while [ "$n" -lt 10 ]; do
        n=$((n + 1))
        echo "$n" >"$busy"
        sleep 0.5
    done ;;
esac
exit 0
"#;

pub struct Kindle {
    pub root: PathBuf,
}

impl Kindle {
    pub fn new(name: &str) -> Kindle {
        let root = std::env::temp_dir().join(format!("kashkol-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let kindle = Kindle { root };
        for folder in ["stubs", "sys", "home/bin", "upstart", "koreader"] {
            fs::create_dir_all(kindle.path(folder)).unwrap();
        }
        for (name, body) in STUBS {
            // Each call is noted, then acted out.
            let text = format!("#!/bin/sh\necho \"{name} $*\" >>\"$SYS/calls\"\n{body}\n");
            kindle.program(&format!("stubs/{name}"), &text);
        }
        kindle.program("home/bin/kashkol", APP);
        kindle.program("koreader/fbink", FBINK);
        kindle.program("koreader/luajit", LUAJIT);
        kindle.program("home/kashkol.sh", SCRIPT);
        fs::write(kindle.path("upstart/volumd.conf"), "").unwrap();
        fs::write(kindle.path("fb"), "home screen").unwrap();
        fs::write(
            kindle.path("meminfo"),
            "MemFree: 100 kB\nMemAvailable: 200 kB\n",
        )
        .unwrap();
        fs::write(kindle.path("uptime"), "1234.56 999.00\n").unwrap();
        fs::write(kindle.path("sys/pillow"), "").unwrap();
        fs::write(kindle.path("sys/screensaver"), "").unwrap();
        fs::create_dir_all(kindle.path("home/fonts")).unwrap();
        fs::write(kindle.path("home/fonts/Mutala-Regular.ttf"), "").unwrap();
        for job in RUNNING {
            fs::write(kindle.path(&format!("sys/job-{job}")), "").unwrap();
        }
        kindle
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn program(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::write(&path, text).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    pub fn command(&self, mode: &str, fake: &str) -> Command {
        let shell = std::env::var("KASHKOL_SHELL").unwrap_or_else(|_| "sh".into());
        let mut command = Command::new(shell);
        command.arg(self.path("home/kashkol.sh"));
        if !mode.is_empty() {
            command.arg(mode);
        }
        let path = std::env::var("PATH").unwrap();
        command
            .env("PATH", format!("{}:{path}", self.path("stubs").display()))
            .env("SYS", self.path("sys"))
            .env("FAKE", fake)
            .env("KASHKOL_RUN", self.path("run"))
            .env("KASHKOL_FB", self.path("fb"))
            .env("KASHKOL_FBINK", self.path("koreader/fbink"))
            .env("KASHKOL_PASSCODE", self.path("passcode"))
            .env("KASHKOL_UPSTART", self.path("upstart"))
            .env("KASHKOL_MEMINFO", self.path("meminfo"))
            .env("KASHKOL_UPTIME", self.path("uptime"))
            .env("KASHKOL_BACKLIGHT", self.path("brightness"))
            .env("KASHKOL_BOOKS", self.path("books"))
            .env("KASHKOL_KOREADER", self.path("koreader"))
            .env_remove("KASHKOL_HOME")
            .env_remove("KASHKOL_WATCHDOG")
            .env_remove("KASHKOL_LAUNCHER_WATCHDOG")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    pub fn calls(&self) -> Vec<String> {
        let calls = fs::read_to_string(self.path("sys/calls")).unwrap_or_default();
        calls.lines().map(str::to_owned).collect()
    }

    pub fn log(&self) -> String {
        fs::read_to_string(self.path("home/kashkol.log")).unwrap_or_default()
    }

    pub fn pid(&self, name: &str) -> Option<String> {
        let text = fs::read_to_string(self.path(&format!("sys/{name}"))).ok()?;
        Some(text.trim().to_owned()).filter(|t| !t.is_empty())
    }

    /// The pretend system is as it was, and nothing was left behind or running.
    pub fn assert_as_before(&self, what: &str) {
        let log = self.log();
        assert!(self.path("sys/pillow").exists(), "{what}: pillow\n{log}");
        let screensaver = self.path("sys/screensaver").exists();
        assert!(screensaver, "{what}: screensaver\n{log}");
        let mut left: Vec<String> = fs::read_dir(self.path("sys"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with("paused-") || n.starts_with("job-"))
            .collect();
        left.sort();
        let mut before: Vec<String> = RUNNING.iter().map(|j| format!("job-{j}")).collect();
        before.sort();
        assert_eq!(left, before, "{what}: services\n{log}");
        for folder in ["run/state", "run/lock", "run/app.pid", "run/kashkol"] {
            assert!(!self.path(folder).exists(), "{what}: {folder} left\n{log}");
        }
        assert!(
            !self.calls().contains(&"name taken".into()),
            "{what}\n{log}"
        );
        for process in ["app", "listener", "kaf"] {
            if let Some(pid) = self.pid(process) {
                wait_for(&format!("{what}: {process} still runs"), || !alive(&pid));
            }
        }
        assert!(
            !self.calls().iter().any(|c| c.starts_with("iptables")),
            "{what}"
        );
    }
}

impl Drop for Kindle {
    fn drop(&mut self) {
        // Let the guard notice the end before its files go.
        std::thread::sleep(Duration::from_millis(1200));
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

pub fn alive(pid: &str) -> bool {
    // A finished process nobody has collected yet still answers to kill.
    let zombie = fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| s.contains(") Z "));
    !zombie
        && Command::new("kill")
            .args(["-0", pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
}

/// Whether SIGINT was ignored when this test run started, as it is for a
/// background job of a script. A shell then cannot trap it.
pub fn interrupt_ignored() -> bool {
    let probe = "trap 'exit 7' INT; kill -INT $$; exit 0";
    let status = Command::new("sh").args(["-c", probe]).status().unwrap();
    status.code() != Some(7)
}

pub fn signal(name: &str, pid: u32) {
    let done = Command::new("kill")
        .args([format!("-{name}"), pid.to_string()])
        .status()
        .unwrap();
    assert!(done.success());
}

pub fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let started = Instant::now();
    while !ready() {
        assert!(started.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn end(mut child: Child) -> ExitStatus {
    let mut status = None;
    wait_for("the launcher did not end", || {
        status = child.try_wait().unwrap();
        status.is_some()
    });
    status.unwrap()
}

pub fn run(kindle: &Kindle, mode: &str, fake: &str) -> ExitStatus {
    end(kindle.command(mode, fake).spawn().unwrap())
}

pub fn position(calls: &[String], wanted: &str) -> usize {
    calls
        .iter()
        .position(|c| c == wanted)
        .unwrap_or_else(|| panic!("no `{wanted}` in {calls:#?}"))
}

pub fn in_order(calls: &[String], wanted: &[&str]) {
    let at: Vec<usize> = wanted.iter().map(|w| position(calls, w)).collect();
    assert!(at.is_sorted(), "{wanted:?} out of order: {calls:#?}");
}
