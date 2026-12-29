//! Starting from the Kindle's own library, with the start script and a made-up
//! Kindle.

#[path = "common/kindle.rs"]
mod kindle;

use std::fs;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use kindle::*;

/// The library entry, started as the Kindle might: from the documents folder,
/// with little in the environment and with files left open.
fn library_entry(kindle: &Kindle, fake: &str) -> Command {
    fs::create_dir_all(kindle.path("documents")).unwrap();
    kindle.program("documents/kashkol.sh", LIBRARY_ENTRY);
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
    let status = end(library_entry(&kindle, "").spawn().unwrap());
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
    let first = library_entry(&kindle, "hang").spawn().unwrap();
    // At once, while the first is still starting, and again once it runs.
    wait_for("lock", || kindle.path("run/lock").exists());
    assert_eq!(
        end(library_entry(&kindle, "hang").spawn().unwrap()).code(),
        Some(1)
    );
    wait_for("app start", || kindle.pid("app").is_some());
    let app = kindle.pid("app").unwrap();
    assert_eq!(
        end(library_entry(&kindle, "hang").spawn().unwrap()).code(),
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
    let status = end(library_entry(&kindle, "").spawn().unwrap());
    assert!(status.success(), "{status}");
    let calls = kindle.calls();
    assert!(
        calls.contains(&"fbink -q -m -y -6 Kashkol is not installed.".to_owned()),
        "{calls:#?}"
    );
    // Without fbink too.
    fs::remove_file(kindle.path("koreader/fbink")).unwrap();
    assert!(end(library_entry(&kindle, "").spawn().unwrap()).success());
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
    kindle.program("shortcut.sh", STOPPED_LIBRARY_ENTRY);
    let mut command = kindle.command("", fake);
    command.env("KASHKOL_DIR", kindle.path("home"));
    let mut entry = Command::new("sh");
    entry.arg(kindle.path("shortcut.sh"));
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => entry.env(name, value),
            None => entry.env_remove(name),
        };
    }
    entry.process_group(0);
    // Pipes, as the starter may give: nothing may keep them open.
    entry
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = entry.spawn().unwrap();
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
    assert_eq!(message(LIBRARY_ENTRY), message(STOPPED_LIBRARY_ENTRY));
}
