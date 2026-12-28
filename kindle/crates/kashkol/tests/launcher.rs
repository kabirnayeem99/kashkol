//! Runs the launcher in a pretend Kindle. Every command it uses is a stub that
//! keeps a small system state, which must be back as it was however a run ends.
//!
//! `KASHKOL_SHELL` picks the shell, `sh` by default.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const SCRIPT: &str = include_str!("../../../launcher/kashkol.sh");
const SHORTCUT: &str = include_str!("../../../scriptlet/kashkol.sh");
const SHORTCUT_STOPPED: &str = include_str!("../../../scriptlet/kashkol-no-framework.sh");
const MODES: [&str; 2] = ["", "--no-framework"];
/// Running before the start; the other services are already stopped.
const RUNNING: [&str; 4] = ["stored", "tmd", "scanner", "lab126_gui"];

const STUBS: &[(&str, &str)] = &[
    (
        "lipc-set-prop",
        r#"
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
const FBINK: &str = r#"#!/bin/sh
echo "fbink $*" >>"$SYS/calls"
case "${FBINK:-}" in
hang) exec sleep 30 ;;
fail) exit 1 ;;
no-truetype) case "$*" in *regular=*) exit 1 ;; esac ;;
esac
if [ "$1" = -e ]; then echo "screenWidth=1072;screenHeight=1448;"; fi
"#;

/// KOReader's luajit, running the script that holds the framework's name.
const LUAJIT: &str = r#"#!/bin/sh
echo "luajit $*" >>"$SYS/calls"
cp "$1" "$SYS/kaf.lua"
echo $$ >"$SYS/kaf"
[ -e "$SYS/kaf-fails" ] && exit 1
: >"$3"
while kill -0 "$2" 2>/dev/null; do sleep 0.2; done
"#;

const APP: &str = r#"#!/bin/sh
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

struct Kindle {
    root: PathBuf,
}

impl Kindle {
    fn new(name: &str) -> Kindle {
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

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn program(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::write(&path, text).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn command(&self, mode: &str, fake: &str) -> Command {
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

    fn calls(&self) -> Vec<String> {
        let calls = fs::read_to_string(self.path("sys/calls")).unwrap_or_default();
        calls.lines().map(str::to_owned).collect()
    }

    fn log(&self) -> String {
        fs::read_to_string(self.path("home/kashkol.log")).unwrap_or_default()
    }

    fn pid(&self, name: &str) -> Option<String> {
        let text = fs::read_to_string(self.path(&format!("sys/{name}"))).ok()?;
        Some(text.trim().to_owned()).filter(|t| !t.is_empty())
    }

    /// The pretend system is as it was, and nothing was left behind or running.
    fn assert_as_before(&self, what: &str) {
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

fn alive(pid: &str) -> bool {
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
fn interrupt_ignored() -> bool {
    let probe = "trap 'exit 7' INT; kill -INT $$; exit 0";
    let status = Command::new("sh").args(["-c", probe]).status().unwrap();
    status.code() != Some(7)
}

fn signal(name: &str, pid: u32) {
    let done = Command::new("kill")
        .args([format!("-{name}"), pid.to_string()])
        .status()
        .unwrap();
    assert!(done.success());
}

fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let started = Instant::now();
    while !ready() {
        assert!(started.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn end(mut child: Child) -> ExitStatus {
    let mut status = None;
    wait_for("the launcher did not end", || {
        status = child.try_wait().unwrap();
        status.is_some()
    });
    status.unwrap()
}

fn run(kindle: &Kindle, mode: &str, fake: &str) -> ExitStatus {
    end(kindle.command(mode, fake).spawn().unwrap())
}

fn position(calls: &[String], wanted: &str) -> usize {
    calls
        .iter()
        .position(|c| c == wanted)
        .unwrap_or_else(|| panic!("no `{wanted}` in {calls:#?}"))
}

fn in_order(calls: &[String], wanted: &[&str]) {
    let at: Vec<usize> = wanted.iter().map(|w| position(calls, w)).collect();
    assert!(at.is_sorted(), "{wanted:?} out of order: {calls:#?}");
}

#[test]
fn a_normal_run_pauses_and_restores_in_reverse_order() {
    let kindle = Kindle::new("normal");
    assert!(run(&kindle, "", "").success(), "{}", kindle.log());
    kindle.assert_as_before("normal");
    let calls = kindle.calls();
    in_order(
        &calls,
        &[
            "lipc-set-prop com.lab126.pillow disableEnablePillow disable",
            "killall -STOP awesome",
            "stop stored",
            "stop tmd",
            "stop scanner",
            "killall -STOP volumd",
            "killall -CONT volumd",
            "start scanner",
            "start tmd",
            "start stored",
            "killall -CONT awesome",
            "lipc-set-prop com.lab126.pillow disableEnablePillow enable",
            "lipc-set-prop com.lab126.appmgrd start app://com.lab126.booklet.home",
        ],
    );
    // Only what was running is touched.
    let stops: Vec<_> = calls.iter().filter(|c| c.starts_with("stop ")).collect();
    assert_eq!(stops.len(), 3, "{calls:#?}");
    let arguments = fs::read_to_string(kindle.path("sys/app-arguments")).unwrap();
    assert!(
        arguments.contains("--mode normal --awesome-stopped"),
        "{arguments}"
    );
    let log = kindle.log();
    for wanted in ["memory before: MemFree: 100 kB", "memory after stopping:"] {
        assert!(log.contains(wanted), "{log}");
    }
    assert_eq!(
        fs::read_to_string(kindle.path("fb")).unwrap(),
        "home screen"
    );
}

#[test]
fn a_run_without_the_framework_stops_and_starts_it() {
    let kindle = Kindle::new("noframework");
    let status = run(&kindle, "--no-framework", "");
    assert!(status.success(), "{status}\n{}", kindle.log());
    kindle.assert_as_before("no framework");
    let calls = kindle.calls();
    in_order(
        &calls,
        &[
            "stop lab126_gui",
            "lipc-set-prop com.lab126.blanket unload splash",
            "lipc-set-prop com.lab126.blanket unload screensaver",
            "killall -STOP volumd",
            "killall -CONT volumd",
            "lipc-set-prop com.lab126.blanket load screensaver",
            "start lab126_gui",
        ],
    );
    assert!(
        !calls
            .iter()
            .any(|c| c.contains("pillow") || c.contains("awesome"))
    );
    let arguments = fs::read_to_string(kindle.path("sys/app-arguments")).unwrap();
    assert!(!arguments.contains("--awesome-stopped"), "{arguments}");
}

#[test]
fn without_the_framework_its_name_is_held_until_it_is_started_again() {
    let kindle = Kindle::new("kaf");
    assert!(run(&kindle, "--no-framework", "").success());
    kindle.assert_as_before("kaf");
    let calls = kindle.calls();
    let held = calls.iter().position(|c| c.starts_with("luajit ")).unwrap();
    assert!(held > position(&calls, "stop lab126_gui"), "{calls:?}");
    // Held before the app, which listens for the power events.
    assert!(held < position(&calls, "app-started"), "{calls:?}");
    let script = fs::read_to_string(kindle.path("sys/kaf.lua")).unwrap();
    for wanted in ["com.lab126.kaf", "frameworkStarted", "liblipclua"] {
        assert!(script.contains(wanted), "{script}");
    }
    assert!(kindle.log().contains("holding com.lab126.kaf"));
}

#[test]
fn a_name_that_cannot_be_held_is_said_and_the_app_still_runs() {
    let kindle = Kindle::new("kaf-fails");
    fs::write(kindle.path("sys/kaf-fails"), "").unwrap();
    assert!(run(&kindle, "--no-framework", "").success());
    kindle.assert_as_before("kaf fails");
    assert!(kindle.log().contains("could not be held"));
    assert!(
        kindle
            .calls()
            .iter()
            .any(|c| c.contains("Sleep does not work in this mode."))
    );
    assert!(kindle.path("sys/app-arguments").exists());
}

#[test]
fn a_kindle_with_ads_is_told_apart_and_the_app_is_told() {
    for (name, modules, ads) in [
        ("plain", "screensaver splash", false),
        ("ads", "splash ad_screensaver", true),
    ] {
        for (m, mode) in MODES.iter().enumerate() {
            let kindle = Kindle::new(&format!("{name}{m}"));
            fs::write(kindle.path("sys/blanket"), modules).unwrap();
            assert!(run(&kindle, mode, "").success(), "{}", kindle.log());
            let arguments = fs::read_to_string(kindle.path("sys/app-arguments")).unwrap();
            assert_eq!(arguments.contains("--ads"), ads, "{arguments}");
            assert!(kindle.log().contains(modules), "{}", kindle.log());
        }
    }
}

#[test]
fn a_framework_already_stopped_is_left_stopped() {
    let kindle = Kindle::new("stopped");
    fs::remove_file(kindle.path("sys/job-lab126_gui")).unwrap();
    assert!(run(&kindle, "--no-framework", "").success());
    assert!(!kindle.path("sys/job-lab126_gui").exists());
    assert!(
        !kindle
            .calls()
            .iter()
            .any(|c| c.contains("lab126_gui ") || c == "start lab126_gui")
    );
}

#[test]
fn a_crashed_failed_or_killed_app_is_followed_by_a_restore() {
    for (m, mode) in MODES.iter().enumerate() {
        for fake in ["crash", "killed", "fail"] {
            let kindle = Kindle::new(&format!("{fake}{m}"));
            let status = run(&kindle, mode, fake);
            assert!(!status.success(), "{fake}");
            kindle.assert_as_before(fake);
            assert!(
                kindle
                    .calls()
                    .iter()
                    .any(|c| c.ends_with("stopped with an error.")),
                "{fake}: {:#?}",
                kindle.calls()
            );
        }
    }
}

#[test]
fn signals_to_the_launcher_restore() {
    for (m, mode) in MODES.iter().enumerate() {
        for (name, code) in [("TERM", 143), ("INT", 130)] {
            if name == "INT" && interrupt_ignored() {
                eprintln!("SKIPPED INT: it is ignored here, and a shell cannot trap it");
                continue;
            }
            // An app that ignores SIGTERM is killed all the same.
            for fake in ["hang", "deaf"] {
                let kindle = Kindle::new(&format!("{name}{m}{fake}"));
                let child = kindle.command(mode, fake).spawn().unwrap();
                wait_for("app start", || kindle.pid("app").is_some());
                signal(name, child.id());
                assert_eq!(end(child).code(), Some(code), "{name}\n{}", kindle.log());
                kindle.assert_as_before(name);
            }
        }
    }
}

#[test]
fn a_hangup_does_not_end_the_run() {
    let kindle = Kindle::new("hup");
    let mut child = kindle.command("", "hang").spawn().unwrap();
    wait_for("app start", || kindle.pid("app").is_some());
    signal("HUP", child.id());
    std::thread::sleep(Duration::from_millis(500));
    assert!(child.try_wait().unwrap().is_none());
    signal("TERM", child.id());
    end(child);
    kindle.assert_as_before("hup");
}

#[test]
fn a_killed_launcher_is_restored_by_the_guard() {
    for (m, mode) in MODES.iter().enumerate() {
        let kindle = Kindle::new(&format!("guard{m}"));
        let child = kindle.command(mode, "hang").spawn().unwrap();
        wait_for("app start", || kindle.pid("app").is_some());
        wait_for("guard start", || kindle.path("run/lock/guard").exists());
        signal("KILL", child.id());
        assert_eq!(end(child).signal(), Some(9));
        wait_for("guard restore", || !kindle.path("run/lock").exists());
        kindle.assert_as_before("guard");
        assert!(kindle.log().contains("guard: the launcher was killed"));
    }
}

#[test]
fn the_watchdog_kills_a_hung_app() {
    for (m, mode) in MODES.iter().enumerate() {
        let kindle = Kindle::new(&format!("watchdog{m}"));
        let child = kindle
            .command(mode, "deaf")
            .env("KASHKOL_WATCHDOG", "2")
            .spawn()
            .unwrap();
        assert_eq!(end(child).code(), Some(137), "{}", kindle.log());
        kindle.assert_as_before("watchdog");
        assert!(kindle.log().contains("watchdog: the app has hung"));
    }
}

#[test]
fn the_watchdog_leaves_a_reading_or_working_app_alone() {
    for fake in ["idle", "working"] {
        let kindle = Kindle::new(&format!("alone-{fake}"));
        let child = kindle
            .command("", fake)
            .env("KASHKOL_WATCHDOG", "2")
            .spawn()
            .unwrap();
        assert!(end(child).success(), "{fake}\n{}", kindle.log());
        assert!(!kindle.log().contains("watchdog"), "{}", kindle.log());
    }
}

#[test]
fn a_stuck_launcher_is_killed_and_the_guard_restores() {
    let kindle = Kindle::new("stuck");
    // The first step of the normal mode never returns.
    kindle.program(
        "stubs/lipc-set-prop",
        "#!/bin/sh\ncase \"$3\" in disable) exec sleep 20 ;; enable) : >\"$SYS/pillow\" ;; esac\n",
    );
    let child = kindle
        .command("", "")
        .env("KASHKOL_LAUNCHER_WATCHDOG", "2")
        .spawn()
        .unwrap();
    assert_eq!(end(child).signal(), Some(9), "{}", kindle.log());
    wait_for("guard restore", || !kindle.path("run/lock").exists());
    kindle.assert_as_before("stuck");
    assert!(kindle.log().contains("watchdog: the launcher is stuck"));
}

#[test]
fn a_framework_that_does_not_start_is_tried_again_and_remembered() {
    // Once: the second try does it.
    let kindle = Kindle::new("start-once");
    fs::write(kindle.path("sys/start-fails"), "1\n").unwrap();
    assert!(run(&kindle, "--no-framework", "").success());
    kindle.assert_as_before("one failure");

    // Every time, also for the guard: the mark stays.
    let kindle = Kindle::new("start-never");
    fs::write(kindle.path("sys/start-fails"), "99\n").unwrap();
    assert!(run(&kindle, "--no-framework", "").success());
    wait_for("the guard", || {
        kindle.log().matches("the framework did not start").count() >= 2
    });
    assert!(kindle.path("run/state/framework").exists());
    assert!(!kindle.path("sys/job-lab126_gui").exists());

    // The next run restores first.
    fs::remove_file(kindle.path("sys/start-fails")).unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    assert!(run(&kindle, "", "").success(), "{}", kindle.log());
    assert!(kindle.log().contains("the last run did not finish"));
    kindle.assert_as_before("a later run");
}

#[test]
fn the_app_is_told_where_koreader_and_the_settings_are() {
    let kindle = Kindle::new("places");
    assert!(run(&kindle, "", "").success(), "{}", kindle.log());
    let arguments = fs::read_to_string(kindle.path("sys/app-arguments")).unwrap();
    let home = fs::canonicalize(kindle.path("home")).unwrap();
    for wanted in [
        format!("--koreader {}", kindle.path("koreader").display()),
        format!("--settings {}/settings", home.display()),
        format!("--data {}/data", home.display()),
        format!("--pages {}/pages", home.display()),
        format!("--busy {}/busy", kindle.path("run").display()),
    ] {
        assert!(arguments.contains(&wanted), "{wanted}: {arguments}");
    }
}

#[test]
fn a_run_left_unfinished_is_restored_at_the_next_start() {
    for (m, mode) in MODES.iter().enumerate() {
        let kindle = Kindle::new(&format!("stale{m}"));
        // As after the launcher and its guard both died.
        fs::create_dir_all(kindle.path("run/lock")).unwrap();
        fs::create_dir_all(kindle.path("run/state")).unwrap();
        fs::write(kindle.path("run/lock/pid"), "999999").unwrap();
        fs::remove_file(kindle.path("sys/screensaver")).unwrap();
        for mark in ["pillow", "awesome", "volumd", "blanket", "job-tmd"] {
            fs::write(kindle.path(&format!("run/state/{mark}")), "").unwrap();
        }
        fs::remove_file(kindle.path("sys/pillow")).unwrap();
        fs::remove_file(kindle.path("sys/job-tmd")).unwrap();
        fs::write(kindle.path("sys/paused-awesome"), "").unwrap();
        assert!(run(&kindle, mode, "").success(), "{}", kindle.log());
        kindle.assert_as_before("stale");
    }
}

fn assert_refused(kindle: &Kindle, mode: &str, fake: &str, message: &str) {
    assert_eq!(run(kindle, mode, fake).code(), Some(1), "{}", kindle.log());
    let calls = kindle.calls();
    assert!(calls.iter().any(|c| c.ends_with(message)), "{calls:#?}");
    for change in ["lipc-set-prop", "killall", "stop ", "start "] {
        assert!(!calls.iter().any(|c| c.starts_with(change)), "{calls:#?}");
    }
}

#[test]
fn it_refuses_to_start_and_changes_nothing() {
    for (m, mode) in MODES.iter().enumerate() {
        let kindle = Kindle::new(&format!("passcode{m}"));
        fs::write(kindle.path("passcode"), "").unwrap();
        assert_refused(&kindle, mode, "", "Turn off the passcode to use Kashkol.");
        assert!(kindle.path("passcode").exists());
        kindle.assert_as_before("passcode");

        let kindle = Kindle::new(&format!("koreader{m}"));
        fs::write(kindle.path("sys/process-reader.lua"), "").unwrap();
        assert_refused(&kindle, mode, "", "KOReader is running. Close it first.");

        let kindle = Kindle::new(&format!("binary{m}"));
        assert_refused(&kindle, mode, "unrunnable", "Kashkol's program cannot run.");
        kindle.assert_as_before("unrunnable");

        // A screen that is not understood: nothing is drawn or paused.
        let kindle = Kindle::new(&format!("screen{m}"));
        assert_eq!(run(&kindle, mode, "strange-screen").code(), Some(1));
        let drew_or_changed = ["fbink", "eips", "lipc", "killall", "stop ", "start "];
        assert!(
            !kindle
                .calls()
                .iter()
                .any(|c| drew_or_changed.iter().any(|d| c.starts_with(d))),
            "{:#?}",
            kindle.calls()
        );
        kindle.assert_as_before("strange screen");

        let kindle = Kindle::new(&format!("fbink{m}"));
        fs::remove_file(kindle.path("koreader/fbink")).unwrap();
        assert_eq!(run(&kindle, mode, "").code(), Some(1));
        assert!(kindle.calls().iter().any(|c| c.starts_with("eips")));
        kindle.assert_as_before("no fbink");
    }
}

#[test]
fn a_second_copy_is_refused_and_the_first_is_not_disturbed() {
    let kindle = Kindle::new("twice");
    let first = kindle.command("", "hang").spawn().unwrap();
    wait_for("app start", || kindle.pid("app").is_some());
    for mode in MODES {
        assert_eq!(run(&kindle, mode, "").code(), Some(1));
    }
    assert!(kindle.path("run/state/awesome").exists());
    assert!(kindle.path("sys/paused-awesome").exists());
    assert!(alive(&kindle.pid("app").unwrap()));
    signal("TERM", first.id());
    end(first);
    kindle.assert_as_before("twice");
}

/// The second line of each message, in order.
fn steps(kindle: &Kindle) -> Vec<String> {
    let calls = kindle.calls();
    let small = calls.iter().filter_map(|c| c.split_once("top=1332 "));
    small.map(|(_, line)| line.to_owned()).collect()
}

#[test]
fn in_night_mode_the_messages_are_white_on_black() {
    for on in [false, true] {
        let kindle = Kindle::new(&format!("night{on}"));
        let text = format!("display.night_mode = {on}\n");
        fs::write(kindle.path("home/settings"), text).unwrap();
        assert!(run(&kindle, "", "").success());
        let calls = kindle.calls();
        let drawn: Vec<_> = calls.iter().filter(|c| c.starts_with("fbink -q")).collect();
        assert!(!drawn.is_empty());
        assert!(drawn.iter().all(|c| c.contains(" -h ") == on), "{drawn:?}");
    }
}

#[test]
fn each_slow_step_is_named_on_the_screen() {
    let kindle = Kindle::new("words");
    assert!(run(&kindle, "", "").success());
    assert_eq!(
        steps(&kindle),
        [
            "Pausing Kindle services",
            "Loading fonts",
            "Starting the Kindle interface"
        ]
    );
    let calls = kindle.calls();
    // Never waiting for the panel.
    assert!(
        !calls
            .iter()
            .any(|c| c.starts_with("fbink") && c.contains(" -w "))
    );
    // The services are back before the closing message.
    let closing = calls
        .iter()
        .rposition(|c| c.ends_with("Starting the Kindle interface"));
    assert!(position(&calls, "start stored") < closing.unwrap());

    let kindle = Kindle::new("words-stopped");
    assert!(run(&kindle, "--no-framework", "").success());
    assert_eq!(
        steps(&kindle),
        [
            "Closing the Kindle interface",
            "Loading fonts",
            "Starting the Kindle interface"
        ]
    );
}

#[test]
fn the_drawing_is_on_the_first_screen_of_starting_and_of_closing() {
    for (m, mode) in MODES.iter().enumerate() {
        let kindle = Kindle::new(&format!("logo{m}"));
        assert!(run(&kindle, mode, "").success());
        let calls = kindle.calls();
        let logos: Vec<usize> = (0..calls.len())
            .filter(|&i| calls[i].starts_with("logo "))
            .collect();
        // Without the framework also once it has stopped.
        assert_eq!(
            logos.len(),
            if mode.is_empty() { 2 } else { 3 },
            "{calls:#?}"
        );
        let (starting, closing) = (logos[0], logos[logos.len() - 1]);
        assert!(!calls[starting].contains("--night"));
        // Once the screen is cleared, before the app; and once after it.
        let app = position(&calls, "app-started");
        assert!(starting < app && app < closing, "{calls:#?}");
        assert!(!calls.iter().any(|c| c.ends_with(" Kashkol")), "{calls:#?}");
    }
    let kindle = Kindle::new("logo-night");
    fs::write(kindle.path("home/settings"), "display.night_mode = true\n").unwrap();
    assert!(run(&kindle, "", "").success());
    let calls = kindle.calls();
    let logo = calls.iter().find(|c| c.starts_with("logo ")).unwrap();
    assert!(logo.ends_with(" --night"), "{logo}");
    // Without the drawing, the name.
    let kindle = Kindle::new("logo-none");
    assert!(run(&kindle, "", "no-logo").success());
    kindle.assert_as_before("no logo");
    let calls = kindle.calls();
    let named = calls.iter().filter(|c| c.ends_with(" Kashkol")).count();
    assert_eq!(named, 2, "{calls:#?}");
}

#[test]
fn the_whole_screen_is_drawn_again_after_the_framework_has_stopped() {
    let kindle = Kindle::new("redrawn");
    assert!(run(&kindle, "--no-framework", "").success());
    let calls = kindle.calls();
    let stopped = position(&calls, "stop lab126_gui");
    let app = position(&calls, "app-started");
    let between = &calls[stopped..app];
    in_order(between, &["fbink -q -b -k", "fbink -q -s"]);
    assert!(
        between.iter().any(|c| c.starts_with("logo ")),
        "{between:#?}"
    );
    // One refresh, of the whole screen.
    let shown = between.iter().filter(|c| c.starts_with("fbink -q -s"));
    assert_eq!(shown.collect::<Vec<_>>(), ["fbink -q -s"], "{between:#?}");
}

#[test]
fn wifi_stopped_by_the_app_is_on_again_after_it_however_it_ends() {
    for (m, fake) in ["", "crash", "killed"].into_iter().enumerate() {
        let kindle = Kindle::new(&format!("wifi-back{m}"));
        fs::create_dir_all(kindle.path("home/data")).unwrap();
        // As a run that a restart of the Kindle ended leaves it, or as this
        // one does.
        fs::write(kindle.path("home/data/wifi-off"), "").unwrap();
        run(&kindle, "", fake);
        let calls = kindle.calls();
        in_order(
            &calls,
            &[
                "lipc-set-prop com.lab126.cmd wirelessEnable 1",
                "lipc-set-prop com.lab126.wifid enable 1",
                "app-started",
            ],
        );
        assert!(!kindle.path("home/data/wifi-off").exists());
    }
    let kindle = Kindle::new("wifi-untouched");
    run(&kindle, "", "");
    assert!(!kindle.calls().iter().any(|c| c.contains("wirelessEnable")));
}

#[test]
fn a_light_left_out_is_on_again_after_a_crash() {
    for (m, fake) in ["crash", "killed"].into_iter().enumerate() {
        let kindle = Kindle::new(&format!("light-back{m}"));
        fs::create_dir_all(kindle.path("home/data")).unwrap();
        fs::write(kindle.path("brightness"), "0\n").unwrap();
        // As the app leaves it when it dies asleep.
        let mut command = kindle.command("", fake);
        command.env("LEAVE_LIGHT", "900");
        end(command.spawn().unwrap());
        let level = fs::read_to_string(kindle.path("brightness")).unwrap();
        assert_eq!(level.trim(), "900", "{fake}");
        assert!(!kindle.path("home/data/light-out").exists());
    }
}

#[test]
fn a_message_that_cannot_be_drawn_holds_nothing_up() {
    for (m, mode) in MODES.iter().enumerate() {
        for fbink in ["hang", "fail"] {
            let kindle = Kindle::new(&format!("{fbink}-words{m}"));
            let started = Instant::now();
            let child = kindle
                .command(mode, "")
                .env("FBINK", fbink)
                .spawn()
                .unwrap();
            assert!(end(child).success(), "{}", kindle.log());
            kindle.assert_as_before(fbink);
            // One hang for the screen's height, one for the first message.
            assert!(started.elapsed() < Duration::from_secs(12), "{fbink}");
            assert!(kindle.log().contains("messages cannot be shown"));
        }
    }
    // Without TrueType, or without the font, fbink's own letters are used.
    for (name, fbink, font) in [("no-truetype", "no-truetype", true), ("no-font", "", false)] {
        let kindle = Kindle::new(name);
        if !font {
            fs::remove_file(kindle.path("home/fonts/Mutala-Regular.ttf")).unwrap();
        }
        let child = kindle.command("", "").env("FBINK", fbink).spawn().unwrap();
        assert!(end(child).success());
        kindle.assert_as_before(name);
        let plain = "fbink -q -m -M -y 3 Loading fonts".to_owned();
        assert!(kindle.calls().contains(&plain), "{:#?}", kindle.calls());
    }
}

/// The library entry, started as the Kindle might: from the documents folder,
/// with little in the environment and with files left open.
fn shortcut(kindle: &Kindle, fake: &str) -> Command {
    fs::create_dir_all(kindle.path("documents")).unwrap();
    kindle.program("documents/kashkol.sh", SHORTCUT);
    let shell = std::env::var("KASHKOL_SHELL").unwrap_or_else(|_| "sh".into());
    // The parent waits, and holds descriptor 3 open to the folder it started in.
    let parent = r#"exec 3<.; "$0" "$1"; exit $?"#;
    let set = kindle.command("", fake);
    let mut command = Command::new("sh");
    command
        .args(["-c", parent, &shell])
        .arg(kindle.path("documents/kashkol.sh"))
        .current_dir(kindle.path("documents"))
        .env_clear()
        .envs(set.get_envs().filter_map(|(k, v)| Some((k, v?))))
        .env("KASHKOL_DIR", kindle.path("home"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[test]
fn the_library_entry_runs_and_restores_like_kual() {
    let kindle = Kindle::new("shortcut");
    let status = end(shortcut(&kindle, "").spawn().unwrap());
    assert!(status.success(), "{status}\n{}", kindle.log());
    kindle.assert_as_before("shortcut");
    let arguments = fs::read_to_string(kindle.path("sys/app-arguments")).unwrap();
    assert!(
        arguments.contains("--mode normal --awesome-stopped"),
        "{arguments}"
    );
    // The home folder is the program's, not the one the entry is in.
    let fonts = format!(
        "--fonts {}",
        fs::canonicalize(kindle.path("home")).unwrap().display()
    );
    assert!(arguments.contains(&fonts), "{arguments}");
    assert!(kindle.log().contains("normal mode, parent"));
}

#[test]
fn a_second_tap_on_the_library_entry_does_nothing() {
    let kindle = Kindle::new("shortcut-twice");
    let first = shortcut(&kindle, "hang").spawn().unwrap();
    // At once, while the first is still starting, and again once it runs.
    wait_for("lock", || kindle.path("run/lock").exists());
    assert_eq!(
        end(shortcut(&kindle, "hang").spawn().unwrap()).code(),
        Some(1)
    );
    wait_for("app start", || kindle.pid("app").is_some());
    let app = kindle.pid("app").unwrap();
    assert_eq!(
        end(shortcut(&kindle, "hang").spawn().unwrap()).code(),
        Some(1)
    );
    assert_eq!(kindle.pid("app"), Some(app.clone()));
    assert!(alive(&app));
    let stops = kindle
        .calls()
        .iter()
        .filter(|c| *c == "killall -STOP awesome")
        .count();
    assert_eq!(stops, 1);
    signal("KILL", app.parse().unwrap());
    assert!(!end(first).success());
    kindle.assert_as_before("shortcut twice");
}

#[test]
fn the_library_entry_without_the_program_says_so() {
    let kindle = Kindle::new("shortcut-missing");
    fs::remove_file(kindle.path("home/kashkol.sh")).unwrap();
    let status = end(shortcut(&kindle, "").spawn().unwrap());
    assert!(status.success(), "{status}");
    let calls = kindle.calls();
    assert!(
        calls.contains(&"fbink -q -m -y -6 Kashkol is not installed.".to_owned()),
        "{calls:#?}"
    );
    // Without fbink too.
    fs::remove_file(kindle.path("koreader/fbink")).unwrap();
    assert!(end(shortcut(&kindle, "").spawn().unwrap()).success());
    let calls = kindle.calls();
    assert!(
        calls.contains(&"eips 2 36 Kashkol is not installed.".to_owned()),
        "{calls:#?}"
    );
    assert!(
        !calls
            .iter()
            .any(|c| c.starts_with("killall") || c.starts_with("lipc"))
    );
}

/// The second library entry, started as the library starts it: in a process
/// group that is ended as soon as the script returns.
fn from_library(kindle: &Kindle, fake: &str) {
    kindle.program("shortcut.sh", SHORTCUT_STOPPED);
    let mut command = kindle.command("", fake);
    command.env("KASHKOL_DIR", kindle.path("home"));
    let mut shortcut = Command::new("sh");
    shortcut.arg(kindle.path("shortcut.sh"));
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => shortcut.env(name, value),
            None => shortcut.env_remove(name),
        };
    }
    shortcut.process_group(0);
    // Pipes, as the starter may give: nothing may keep them open.
    shortcut
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = shortcut.spawn().unwrap();
    let group = format!("-{}", child.id());
    let started = Instant::now();
    let done = child.wait_with_output().unwrap();
    assert!(done.status.success(), "{done:?}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the pipes stayed open"
    );
    // What the framework does to the group of what it started.
    for signal in ["-HUP", "-TERM", "-KILL"] {
        let _ = Command::new("kill")
            .args([signal, "--", &group])
            .stderr(Stdio::null())
            .status();
    }
}

fn ended(kindle: &Kindle) {
    wait_for("the launcher did not end", || {
        kindle.log().contains("done, status") && !kindle.path("run/lock").exists()
    });
}

#[test]
fn from_the_library_it_outlives_its_starter_and_brings_the_framework_back() {
    for fake in ["", "crash", "killed", "fail"] {
        let kindle = Kindle::new(&format!("library{fake}"));
        from_library(&kindle, fake);
        ended(&kindle);
        kindle.assert_as_before(fake);
        let calls = kindle.calls();
        in_order(&calls, &["stop lab126_gui", "start lab126_gui"]);
        assert!(kindle.log().contains("starting, no framework mode"));
    }
}

#[test]
fn from_the_library_a_hung_app_and_a_failed_start_are_undone() {
    let kindle = Kindle::new("library-hang");
    kindle.program(
        "home/kashkol.sh",
        &SCRIPT.replace("KASHKOL_WATCHDOG:-180", "KASHKOL_WATCHDOG:-2"),
    );
    from_library(&kindle, "idle");
    ended(&kindle);
    kindle.assert_as_before("idle");

    let kindle = Kindle::new("library-unrunnable");
    from_library(&kindle, "unrunnable");
    wait_for("refusal", || {
        !kindle.path("run/lock").exists() && !kindle.log().is_empty()
    });
    assert!(!kindle.calls().iter().any(|c| c.starts_with("stop ")));
    kindle.assert_as_before("unrunnable");

    let kindle = Kindle::new("library-start");
    fs::write(kindle.path("sys/start-fails"), "1").unwrap();
    from_library(&kindle, "");
    ended(&kindle);
    kindle.assert_as_before("start failed once");
}

#[test]
fn both_entries_at_once_leave_the_framework_running() {
    let kindle = Kindle::new("library-twice");
    let other = kindle.command("", "working").spawn().unwrap();
    from_library(&kindle, "working");
    from_library(&kindle, "working");
    end(other);
    wait_for("both ends", || {
        !kindle.path("run/lock").exists() && kindle.log().matches("starting, ").count() >= 1
    });
    // The later ones have had their wait and been refused.
    std::thread::sleep(Duration::from_secs(1));
    wait_for("the lock", || !kindle.path("run/lock").exists());
    kindle.assert_as_before("twice");
}

#[test]
fn without_the_app_the_second_entry_says_so_as_the_first_does() {
    let message = |text: &str| text[text.find("# The library redraws").unwrap()..].to_owned();
    assert_eq!(message(SHORTCUT), message(SHORTCUT_STOPPED));
}
