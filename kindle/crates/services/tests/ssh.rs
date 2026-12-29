//! SSH with programs that stand for dropbear, iptables and ps. No real server
//! is started and no real rule is made.

use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kashkol_services::ssh::{
    KeySource, PID_FILE, Places, Problem, Processes, Programs, RULE_NOTE, Server, Ssh,
};

/// Notes its arguments, writes the pid file, holds a session and waits.
const DROPBEAR: &str = r#"
here="$(dirname "$0")"
printf '%s\n' "$*" >>FOLDER/dropbear-calls
while [ $# -gt 0 ]; do [ "$1" != -P ] || pid="$2"; shift; done
sleep 30 &
echo $! >FOLDER/session
echo $$ >"$pid"
while :; do sleep 0.05; done
"#;
/// A rule that is not there cannot be removed.
const IPTABLES: &str = r#"
echo "$*" >>FOLDER/rules
all="$*"
rest="${all#-? }"
case "$1" in
    -I) echo "$rest" >>FOLDER/open ;;
    -D) grep -qxF -- "$rest" FOLDER/open 2>/dev/null || exit 1
        grep -vxF -- "$rest" FOLDER/open >FOLDER/open.new; mv FOLDER/open.new FOLDER/open ;;
esac
exit 0
"#;

struct Kindle {
    folder: tempfile::TempDir,
    port: u16,
}

impl Kindle {
    fn new() -> Kindle {
        let folder = tempfile::tempdir().unwrap();
        let free = TcpListener::bind("0.0.0.0:0").unwrap();
        let port = free.local_addr().unwrap().port();
        let kindle = Kindle { folder, port };
        fs::create_dir_all(kindle.path("koreader/settings/SSH")).unwrap();
        fs::create_dir_all(kindle.path("own")).unwrap();
        kindle.script("koreader/dropbear", DROPBEAR);
        kindle.script("iptables", IPTABLES);
        kindle.key("own");
        kindle
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn script(&self, name: &str, body: &str) -> PathBuf {
        let path = self.path(name);
        let body = body.replace("FOLDER", &self.folder.path().display().to_string());
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn key(&self, folder: &str) {
        let file = self.path(folder).join("authorized_keys");
        fs::write(file, "ssh-ed25519 AAAA ada@laptop\n").unwrap();
    }

    fn places(&self) -> Places {
        Places {
            koreader: Some(self.path("koreader")),
            own: self.path("own"),
            run: self.path("run"),
        }
    }

    fn programs(&self) -> Programs {
        Programs {
            iptables: self.path("iptables"),
            patience: Duration::from_secs(5),
            ..Programs::default()
        }
    }

    fn server(&self) -> Server {
        Server::new(self.places(), self.programs())
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap_or_default()
    }

    fn open_rules(&self) -> usize {
        self.read("open").lines().count()
    }

    fn pid(&self, name: &str) -> String {
        self.read(name).trim().to_owned()
    }

    /// Nothing was left running, open or noted.
    fn assert_clean(&self) {
        assert_eq!(self.open_rules(), 0, "{}", self.read("rules"));
        assert!(!self.path("run").join(RULE_NOTE).exists());
    }
}

impl Drop for Kindle {
    fn drop(&mut self) {
        // What a failed test leaves.
        for name in [format!("run/{PID_FILE}"), "session".to_owned()] {
            let pid = self.pid(&name);
            if !pid.is_empty() {
                let _ = Command::new("kill").args(["-KILL", &pid]).output();
            }
        }
    }
}

fn alive(pid: &str) -> bool {
    let state = Command::new("ps")
        .args(["-o", "state=", "-p", pid])
        .output()
        .unwrap();
    let state = String::from_utf8_lossy(&state.stdout);
    !state.trim().is_empty() && !state.trim().starts_with('Z')
}

fn ended(pid: &str) {
    let started = Instant::now();
    while alive(pid) {
        assert!(started.elapsed() < Duration::from_secs(5), "{pid} runs");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn it_starts_with_keys_only_and_stops_with_its_sessions() {
    let kindle = Kindle::new();
    let mut server = kindle.server();
    assert!(!server.status().running);
    assert!(!kindle.path("run").exists(), "asking made something");
    server.start(kindle.port.into()).unwrap();
    let status = server.status();
    assert!(status.running);
    assert_eq!(
        (status.keys.count, status.keys.source),
        (1, Some(KeySource::Kashkol))
    );
    let said = kindle.read("dropbear-calls");
    let words: Vec<&str> = said.split_whitespace().collect();
    assert!(words.contains(&"-s"), "{said}");
    for never in ["-n", "-B", "-t"] {
        assert!(!words.contains(&never), "{said}");
    }
    assert!(said.contains(&format!("-p {}", kindle.port)), "{said}");
    assert!(
        said.contains(&format!("-D {}", kindle.path("own").display())),
        "{said}"
    );
    // The program runs from memory, and the host's keys land in our folder.
    assert!(kindle.path("run/dropbear").is_file());
    assert_eq!(
        fs::read_link(kindle.path("run/settings/SSH")).unwrap(),
        kindle.path("own")
    );
    assert_eq!(kindle.open_rules(), 2);
    assert!(
        kindle
            .read("open")
            .contains(&format!("--dport {}", kindle.port))
    );
    let (first, session) = (
        kindle.pid(&format!("run/{PID_FILE}")),
        kindle.pid("session"),
    );
    // Asked again, nothing more is started.
    server.start(kindle.port.into()).unwrap();
    assert_eq!(kindle.read("dropbear-calls"), said);

    server.stop().unwrap();
    ended(&first);
    ended(&session);
    assert!(!server.status().running);
    kindle.assert_clean();
}

#[test]
fn another_run_of_the_app_finds_and_stops_it() {
    let kindle = Kindle::new();
    kindle.server().start(kindle.port.into()).unwrap();
    let mut later = kindle.server();
    assert!(later.status().running);
    let session = kindle.pid("session");
    later.stop().unwrap();
    ended(&session);
    kindle.assert_clean();
}

#[test]
fn after_a_crash_the_port_is_closed() {
    let kindle = Kindle::new();
    let mut server = kindle.server();
    server.start(kindle.port.into()).unwrap();
    let pid = kindle.pid(&format!("run/{PID_FILE}"));
    Command::new("kill").args(["-KILL", &pid]).status().unwrap();
    ended(&pid);
    assert!(!server.status().running);
    kindle.assert_clean();
}

#[test]
fn an_old_rule_is_taken_out_before_another_is_put_in() {
    let kindle = Kindle::new();
    fs::create_dir_all(kindle.path("run")).unwrap();
    fs::write(kindle.path("run").join(RULE_NOTE), "1234\n").unwrap();
    fs::write(
        kindle.path("open"),
        "INPUT -i wlan0 -p tcp --dport 1234 -m conntrack --ctstate NEW,ESTABLISHED -j ACCEPT\n\
         INPUT -p tcp --dport 2222 -m conntrack --ctstate NEW,ESTABLISHED -j ACCEPT\n",
    )
    .unwrap();
    kindle.server().status();
    // KOReader's own rule stays.
    assert_eq!(kindle.open_rules(), 1);
    assert!(kindle.read("open").contains("INPUT -p tcp --dport 2222"));
}

#[test]
fn without_keys_a_program_or_koreader_nothing_is_started() {
    let kindle = Kindle::new();
    let port = u32::from(kindle.port);
    fs::write(kindle.path("own/authorized_keys"), "# none\n").unwrap();
    // Kashkol's file decides, also over KOReader's keys.
    kindle.key("koreader/settings/SSH");
    let mut server = kindle.server();
    assert_eq!(server.status().missing, Some(Problem::NoKeys));
    assert_eq!(server.start(port), Err(Problem::NoKeys));
    fs::remove_file(kindle.path("own/authorized_keys")).unwrap();
    let status = server.status();
    assert_eq!(
        (status.keys.source, status.missing),
        (Some(KeySource::KoReader), None)
    );

    fs::remove_file(kindle.path("koreader/dropbear")).unwrap();
    assert_eq!(server.start(port), Err(Problem::NoProgram));
    fs::remove_dir_all(kindle.path("koreader")).unwrap();
    assert_eq!(server.start(port), Err(Problem::NoKoReader));
    assert_eq!(server.start(0), Err(Problem::BadPort));
    assert_eq!(server.start(70_000), Err(Problem::BadPort));
    assert_eq!(kindle.read("dropbear-calls"), "");
    assert_eq!(kindle.read("rules"), "");
}

#[test]
fn koreaders_keys_are_read_and_nothing_of_its_folder_changes() {
    let kindle = Kindle::new();
    fs::remove_file(kindle.path("own/authorized_keys")).unwrap();
    kindle.key("koreader/settings/SSH");
    let listing = || {
        let out = Command::new("ls")
            .arg("-lAR")
            .arg(kindle.path("koreader"))
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let before = listing();
    let mut server = kindle.server();
    server.start(kindle.port.into()).unwrap();
    let keys = kindle.path("koreader/settings/SSH");
    assert!(
        kindle
            .read("dropbear-calls")
            .contains(&format!("-D {}", keys.display()))
    );
    server.stop().unwrap();
    assert_eq!(listing(), before);
}

#[test]
fn a_port_somebody_else_holds_is_left_alone() {
    let kindle = Kindle::new();
    let theirs = TcpListener::bind("0.0.0.0:0").unwrap();
    let port = theirs.local_addr().unwrap().port();
    let mut server = kindle.server();
    assert_eq!(server.start(port.into()), Err(Problem::PortTaken));
    server.stop().unwrap();
    assert_eq!(kindle.read("dropbear-calls"), "");
    assert_eq!(kindle.read("rules"), "");
}

#[test]
fn a_server_that_ends_at_once_or_a_firewall_that_fails_leaves_nothing() {
    let kindle = Kindle::new();
    kindle.script("koreader/dropbear", "exit 1");
    let mut server = kindle.server();
    assert_eq!(server.start(kindle.port.into()), Err(Problem::DidNotStart));
    kindle.assert_clean();

    kindle.script("koreader/dropbear", DROPBEAR);
    kindle.script("iptables", "exit 1");
    assert_eq!(server.start(kindle.port.into()), Err(Problem::NoFirewall));
    ended(&kindle.pid("session"));
    assert!(!server.status().running);
    kindle.assert_clean();
}

#[test]
fn a_server_that_will_not_end_is_said_and_the_port_is_closed_anyway() {
    let kindle = Kindle::new();
    let run = kindle.path("run");
    fs::create_dir_all(&run).unwrap();
    fs::write(run.join(RULE_NOTE), "2222\n").unwrap();
    // A process that is always listed, and a kill that does nothing.
    let line = format!(
        "999999999 1 S /x/dropbear -P {}",
        run.join(PID_FILE).display()
    );
    let ps = kindle.script("ps", &format!("echo '{line}'"));
    let kill = kindle.script("kill", "echo \"$*\" >>FOLDER/kills");
    let programs = Programs {
        kill,
        processes: Processes::Ps(ps),
        patience: Duration::from_millis(100),
        ..kindle.programs()
    };
    let mut server = Server::new(kindle.places(), programs);
    assert_eq!(server.stop(), Err(Problem::DidNotStop));
    assert_eq!(kindle.read("kills"), "-TERM 999999999\n-KILL 999999999\n");
    assert!(kindle.read("rules").contains("-D INPUT"));
    assert!(!run.join(RULE_NOTE).exists());
}

#[test]
fn processes_that_cannot_be_listed_are_not_said_to_have_ended() {
    let kindle = Kindle::new();
    let programs = Programs {
        processes: Processes::Ps(kindle.path("none")),
        ..kindle.programs()
    };
    let mut server = Server::new(kindle.places(), programs);
    assert_eq!(server.stop(), Err(Problem::DidNotStop));
}

#[test]
fn orders_do_not_hold_up_the_caller() {
    let kindle = Kindle::new();
    kindle.script("iptables", &format!("sleep 0.3\n{IPTABLES}"));
    let ssh = Ssh::new(kindle.places(), kindle.programs(), Arc::new(|| {}));
    let started = Instant::now();
    assert!(!ssh.may_run());
    ssh.stop_now();
    ssh.start(kindle.port.into());
    assert!(started.elapsed() < Duration::from_millis(200));
    assert!(ssh.view().busy && ssh.may_run());
    ssh.stop_now();
    let view = ssh.view();
    assert!(!view.busy);
    assert!(!view.status.unwrap().running);
    kindle.assert_clean();
}

#[test]
fn the_launcher_takes_out_the_very_rules_the_app_puts_in() {
    let kindle = Kindle::new();
    let mut server = kindle.server();
    server.start(kindle.port.into()).unwrap();
    let script = include_str!("../../../launcher/kashkol.sh");
    let script = script.replace("\\\n", " ");
    let script = script.split_whitespace().collect::<Vec<_>>().join(" ");
    for rule in kindle.read("open").lines() {
        let rule = rule.replace(&kindle.port.to_string(), "\"${port}\"");
        assert!(script.contains(&format!("iptables -D {rule} ")), "{rule}");
    }
    server.stop().unwrap();
}
