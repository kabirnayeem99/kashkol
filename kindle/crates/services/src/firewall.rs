//! Rules in the Kindle's firewall: put in for one service while it runs, and
//! taken out exactly as they were put in.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

/// How long leaving waits for the rules to be taken out.
pub const LEAVING: Duration = Duration::from_millis(500);
/// The most copies of one rule that are taken out before adding it.
const MOST_COPIES: usize = 8;

/// Only the Kindle has this firewall.
pub const IPTABLES: &str = if cfg!(target_os = "linux") {
    "iptables"
} else {
    "true"
};

/// One rule: what comes after `-I` or `-D`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule(pub Vec<String>);

impl Rule {
    fn run(&self, program: &Path, change: &str) -> bool {
        Command::new(program)
            .arg(change)
            .args(&self.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    /// Takes out every copy of the rule, as one left by a crash.
    pub fn remove(&self, program: &Path) {
        for _ in 0..MOST_COPIES {
            if !self.run(program, "-D") {
                return;
            }
        }
    }

    /// Puts the rule in once.
    pub fn insert(&self, program: &Path) -> bool {
        self.remove(program);
        self.run(program, "-I")
    }
}

/// Holds rules open for as long as this lives. `iptables` may have to wait for
/// another program, so it runs on a thread of its own.
pub struct Firewall {
    close: Option<Sender<()>>,
    closed: Receiver<()>,
}

impl Firewall {
    pub fn open(program: impl Into<PathBuf>, rules: Vec<Rule>) -> Firewall {
        let program = program.into();
        let (close, wait) = channel::<()>();
        let (done, closed) = channel();
        // Without a thread there are no rules, and the service is not found.
        let _ = thread::Builder::new().spawn(move || {
            for rule in &rules {
                rule.insert(&program);
            }
            // Until the other end is gone.
            let _ = wait.recv();
            for rule in &rules {
                rule.remove(&program);
            }
            let _ = done.send(());
        });
        Firewall {
            close: Some(close),
            closed,
        }
    }
}

impl Drop for Firewall {
    fn drop(&mut self) {
        self.close = None;
        let _ = self.closed.recv_timeout(LEAVING);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    use super::*;

    fn program(folder: &Path, body: &str) -> PathBuf {
        let path = folder.join("iptables");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn a_slow_firewall_holds_up_neither_opening_nor_leaving() {
        let folder = tempfile::tempdir().unwrap();
        let slow = program(folder.path(), "exec sleep 3");
        let start = Instant::now();
        let firewall = Firewall::open(slow, vec![Rule(vec!["INPUT".into()])]);
        assert!(start.elapsed() < LEAVING);
        drop(firewall);
        assert!(start.elapsed() < LEAVING * 3);
    }

    #[test]
    fn a_rule_left_behind_is_taken_out_before_it_is_put_in_once() {
        let folder = tempfile::tempdir().unwrap();
        let calls = folder.path().join("calls");
        let left = folder.path().join("left");
        fs::write(&left, "xx").unwrap();
        // Two copies are there; the third removal finds none.
        let body = format!(
            "echo \"$*\" >>{calls}\n\
             [ \"$1\" != -D ] || {{ [ -s {left} ] || exit 1; printf x >{left}.new; \
             [ \"$(cat {left})\" = x ] && : >{left} || mv {left}.new {left}; }}",
            calls = calls.display(),
            left = left.display(),
        );
        let firewall = program(folder.path(), &body);
        let rule = Rule(vec!["INPUT".into(), "-p".into(), "tcp".into()]);
        assert!(rule.insert(&firewall));
        let said = fs::read_to_string(&calls).unwrap();
        assert_eq!(
            said.lines().collect::<Vec<_>>(),
            [
                "-D INPUT -p tcp",
                "-D INPUT -p tcp",
                "-D INPUT -p tcp",
                "-I INPUT -p tcp"
            ]
        );
    }
}
