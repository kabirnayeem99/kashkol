//! Which processes are Kashkol's SSH server, and ending them.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The name of KOReader's server program, and of the copy that is run.
pub const PROGRAM: &str = "dropbear";

/// Where the running processes are listed.
#[derive(Clone, Debug)]
pub enum Processes {
    /// The kernel's folder, as on the Kindle.
    Proc(PathBuf),
    /// A `ps` program, where there is no such folder.
    Ps(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Process {
    pid: u32,
    parent: u32,
    words: Vec<String>,
}

fn from_proc(folder: &Path) -> Option<Process> {
    let pid = folder.file_name()?.to_str()?.parse().ok()?;
    let stat = fs::read_to_string(folder.join("stat")).ok()?;
    // The name in brackets may hold anything; what follows is the state and
    // the parent. One that has ended and waits to be collected is gone.
    let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
    if fields.next()? == "Z" {
        return None;
    }
    let parent = fields.next()?.parse().ok()?;
    let line = fs::read(folder.join("cmdline")).ok()?;
    let words = line
        .split(|&b| b == 0)
        .filter(|word| !word.is_empty())
        .map(|word| String::from_utf8_lossy(word).into_owned())
        .collect();
    Some(Process { pid, parent, words })
}

fn from_ps(line: &str) -> Option<Process> {
    let mut fields = line.split_whitespace();
    let pid = fields.next()?.parse().ok()?;
    let parent = fields.next()?.parse().ok()?;
    if fields.next()?.starts_with('Z') {
        return None;
    }
    let words = fields.map(str::to_owned).collect();
    Some(Process { pid, parent, words })
}

impl Process {
    /// Whether this is a dropbear that writes `pid_file`: ours and no other,
    /// so that one KOReader started is never touched. The first two words are
    /// looked at, as a script has its interpreter first.
    fn is_ours(&self, pid_file: &str) -> bool {
        let dropbear = self
            .words
            .iter()
            .take(2)
            .any(|w| Path::new(w).file_name().is_some_and(|n| n == PROGRAM));
        dropbear && self.words.windows(2).any(|w| w == ["-P", pid_file])
    }
}

impl Processes {
    fn list(&self) -> Option<Vec<Process>> {
        match self {
            Processes::Proc(folder) => {
                let entries = fs::read_dir(folder).ok()?;
                Some(
                    entries
                        .flatten()
                        .filter_map(|e| from_proc(&e.path()))
                        .collect(),
                )
            }
            Processes::Ps(program) => {
                let output = Command::new(program)
                    .args(["-A", "-o", "pid=,ppid=,state=,args="])
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .output()
                    .ok()
                    .filter(|o| o.status.success())?;
                let text = String::from_utf8_lossy(&output.stdout);
                Some(text.lines().filter_map(from_ps).collect())
            }
        }
    }

    /// The server with its sessions and all that they have started. `None` if
    /// the processes cannot be listed.
    pub(crate) fn server(&self, pid_file: &str) -> Option<BTreeSet<u32>> {
        Some(tree(&self.list()?, pid_file))
    }

    /// Which of `pids` still run.
    pub(crate) fn still(&self, pids: &BTreeSet<u32>) -> Option<BTreeSet<u32>> {
        let running = self.list()?;
        Some(
            running
                .iter()
                .map(|p| p.pid)
                .filter(|pid| pids.contains(pid))
                .collect(),
        )
    }
}

fn tree(all: &[Process], pid_file: &str) -> BTreeSet<u32> {
    let own = std::process::id();
    let mut found: BTreeSet<u32> = all
        .iter()
        .filter(|p| p.is_ours(pid_file))
        .map(|p| p.pid)
        .collect();
    loop {
        let children: Vec<u32> = all
            .iter()
            .filter(|p| found.contains(&p.parent) && !found.contains(&p.pid))
            .map(|p| p.pid)
            .collect();
        if children.is_empty() {
            break;
        }
        found.extend(children);
    }
    // Never the system's first process, nor this one.
    found.retain(|&pid| pid > 1 && pid != own);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(folder: &Path, pid: u32, stat: &str, words: &[&str]) {
        let own = folder.join(pid.to_string());
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("stat"), format!("{pid} (x) y) {stat}")).unwrap();
        fs::write(own.join("cmdline"), words.join("\0") + "\0").unwrap();
    }

    #[test]
    fn only_our_server_and_what_it_started_are_found() {
        let folder = tempfile::tempdir().unwrap();
        let ours = ["/run/ssh/dropbear", "-F", "-P", "/run/ssh/dropbear.pid"];
        process(folder.path(), 100, "S 1", &ours);
        process(folder.path(), 101, "S 100", &ours);
        process(folder.path(), 102, "S 101", &["-sh"]);
        // KOReader's, a finished one of ours and someone's grep.
        let theirs = ["./dropbear", "-P", "/tmp/dropbear_koreader.pid"];
        process(folder.path(), 200, "S 1", &theirs);
        process(folder.path(), 201, "Z 100", &ours);
        let grep = ["grep", "-P", "/run/ssh/dropbear.pid"];
        process(folder.path(), 300, "S 1", &grep);
        let table = Processes::Proc(folder.path().to_owned());
        let found = table.server("/run/ssh/dropbear.pid").unwrap();
        assert_eq!(found.into_iter().collect::<Vec<_>>(), [100, 101, 102]);
        let gone = Processes::Proc(folder.path().join("none"));
        assert!(gone.server("x").is_none());
    }
}
