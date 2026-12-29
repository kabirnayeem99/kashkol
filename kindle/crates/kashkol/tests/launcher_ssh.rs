//! The launcher ends Kashkol's SSH server and closes its port.

#[path = "common/kindle.rs"]
mod kindle;

use std::fs;
use std::process::Command;

use kindle::*;

fn with_proc(kindle: &Kindle, fake: &str) -> Command {
    let mut command = kindle.command("", fake);
    command.env("KASHKOL_PROC", kindle.path("proc"));
    command
}

/// A process that really runs, listed in the pretend `/proc` as told. It is
/// collected when it ends, so that it is then gone.
fn listed(kindle: &Kindle, parent: u32, words: &str) -> u32 {
    let mut child = Command::new("sleep").arg("30").spawn().unwrap();
    let pid = child.id();
    std::thread::spawn(move || child.wait());
    let folder = kindle.path(&format!("proc/{pid}"));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("stat"), format!("{pid} (a) b) S {parent} 0\n")).unwrap();
    let words = words.replace("RUN", &kindle.path("run").display().to_string());
    let line = words.split(' ').collect::<Vec<_>>().join("\0") + "\0";
    fs::write(folder.join("cmdline"), line).unwrap();
    pid
}

/// An SSH server with a session and its shell, KOReader's beside it, and the
/// port open.
fn iptables_stub(kindle: &Kindle) {
    // A rule that is not there cannot be removed.
    let iptables = "#!/bin/sh\necho \"iptables $*\" >>\"$SYS/calls\"\n\
                    [ \"$1\" = -D ] && [ -e \"$SYS/rule-$2\" ] && rm \"$SYS/rule-$2\"\n";
    kindle.program("stubs/iptables", iptables);
}

fn ssh_on(kindle: &Kindle) -> (Vec<u32>, u32) {
    iptables_stub(kindle);
    fs::create_dir_all(kindle.path("run/ssh")).unwrap();
    fs::write(kindle.path("run/ssh/rule"), "2222\n").unwrap();
    for chain in ["INPUT", "OUTPUT"] {
        fs::write(kindle.path(&format!("sys/rule-{chain}")), "").unwrap();
    }
    let ours = "RUN/ssh/dropbear -F -s -P RUN/ssh/dropbear.pid";
    let server = listed(kindle, 1, ours);
    let session = listed(kindle, server, ours);
    let shell = listed(kindle, session, "-sh");
    let theirs = listed(kindle, 1, "./dropbear -s -P /tmp/dropbear_koreader.pid");
    (vec![server, session, shell], theirs)
}

fn rules_left(kindle: &Kindle) -> usize {
    ["INPUT", "OUTPUT"]
        .iter()
        .filter(|chain| kindle.path(&format!("sys/rule-{chain}")).exists())
        .count()
}

#[test]
fn the_ssh_server_ends_with_the_app_however_it_ends() {
    for (name, fake) in [("normal", ""), ("crash", "crash")] {
        let kindle = Kindle::new(&format!("ssh-{name}"));
        // Started after the launcher has, as the app does it.
        let child = with_proc(&kindle, "idle").spawn().unwrap();
        wait_for("the app did not start", || kindle.pid("app").is_some());
        let (ours, theirs) = ssh_on(&kindle);
        if fake == "crash" {
            signal("KILL", kindle.pid("app").unwrap().parse().unwrap());
        }
        end(child);
        for pid in ours {
            wait_for(&format!("{name}: {pid} runs"), || !alive(&pid.to_string()));
        }
        assert!(alive(&theirs.to_string()), "{name}: KOReader's was ended");
        signal("KILL", theirs);
        assert_eq!(rules_left(&kindle), 0, "{name}\n{}", kindle.log());
        assert!(!kindle.path("run/ssh/rule").exists());
    }
}

#[test]
fn a_server_the_setting_keeps_is_left_with_its_port() {
    let kindle = Kindle::new("ssh-kept");
    fs::write(kindle.path("home/settings"), "ssh.off_on_close = false\n").unwrap();
    let (ours, theirs) = ssh_on(&kindle);
    let child = with_proc(&kindle, "").spawn().unwrap();
    assert!(end(child).success(), "{}", kindle.log());
    assert_eq!(rules_left(&kindle), 2);
    for pid in ours.into_iter().chain([theirs]) {
        assert!(alive(&pid.to_string()), "{pid} was ended");
        signal("KILL", pid);
    }
}

#[test]
fn a_port_left_open_is_closed_at_the_start() {
    let kindle = Kindle::new("ssh-left");
    iptables_stub(&kindle);
    fs::create_dir_all(kindle.path("run/ssh")).unwrap();
    fs::write(kindle.path("run/ssh/rule"), "2222\n").unwrap();
    fs::write(kindle.path("sys/rule-INPUT"), "").unwrap();
    let child = with_proc(&kindle, "").spawn().unwrap();
    assert!(end(child).success(), "{}", kindle.log());
    assert_eq!(rules_left(&kindle), 0);
    let calls = kindle.calls();
    let closed = calls
        .iter()
        .position(|c| c.starts_with("iptables -D INPUT -i wlan0 -p tcp --dport 2222 "));
    assert!(
        closed.unwrap() < position(&calls, "app-started"),
        "{calls:#?}"
    );
}
