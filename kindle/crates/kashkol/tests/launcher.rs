//! Runs the launcher in a pretend Kindle. Every command it uses is a stub that
//! keeps a small system state, which must be back as it was however a run ends.
//!
//! `KASHKOL_SHELL` picks the shell, `sh` by default.

#[path = "common/kindle.rs"]
mod kindle;

use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::time::{Duration, Instant};

use kindle::*;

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

/// Amazon's other services go once the first screen is up, and come back.
#[test]
fn late_services_stop_after_the_first_screen_and_start_again() {
    let kindle = Kindle::new("late");
    let status = run(&kindle, "", "idle");
    assert!(status.success(), "{status}\n{}", kindle.log());
    in_order(
        &kindle.calls(),
        &["app-started", "stop phd", "stop stackdumpd", "start phd"],
    );
    let calls = kindle.calls();
    assert!(!calls.contains(&"stop perfd".to_owned()), "was not running");
    kindle.assert_as_before("late services");
}

/// An app that ends at once leaves nothing to be stopped behind its back.
#[test]
fn late_services_are_left_alone_once_the_app_has_ended() {
    let kindle = Kindle::new("late-ended");
    assert!(run(&kindle, "", "").success());
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!kindle.calls().contains(&"stop phd".to_owned()));
    kindle.assert_as_before("an app that ended at once");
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
