//! The one open connection that every command goes through, and how it ends.

use super::settings::{connect_error, ssh, target, SshConfig};
use super::SshDevice;
use crate::{Error, Result};
use std::fs::DirBuilder;
use std::io::{Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);

/// How often it is looked whether the connection is there
const SOCKET_WAIT: Duration = Duration::from_millis(40);
/// Enough of a random id to tell the folders apart
const SOCKET_ID_LENGTH: usize = 8;
const OWNER_ONLY: u32 = 0o700;
/// The status of `ssh` when not the command but the connection failed
const SSH_ITSELF_FAILED: i32 = 255;

/// Ends the connection from another thread, whatever it is doing
#[derive(Clone, Default)]
pub struct SshStopper {
    stopped: Arc<AtomicBool>,
    master: Arc<Mutex<Option<Child>>>,
}

impl SshStopper {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.close();
    }

    pub(super) fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    pub(super) fn close(&self) {
        if let Some(mut master) = self.lock().take() {
            let _ = master.kill();
            let _ = master.wait();
        }
    }

    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, Option<Child>> {
        self.master.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn is_open(&self) -> bool {
        matches!(self.lock().as_mut().map(Child::try_wait), Some(Ok(None)))
    }
}

/// A folder only for the socket of the connection
pub(super) struct SocketFolder(PathBuf);

impl SocketFolder {
    fn new() -> Result<Self> {
        // The path of a socket can only have about 100 bytes, and ssh adds some
        let id = crate::device::random_id()?;
        let folder = std::env::temp_dir().join(format!("kashkol-{}", &id[..SOCKET_ID_LENGTH]));
        DirBuilder::new().mode(OWNER_ONLY).create(&folder)?;
        Ok(Self(folder))
    }
}

impl Drop for SocketFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// For the shell of the e-reader
pub(super) fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

pub(super) fn open(config: &SshConfig, stopper: &SshStopper) -> Result<SocketFolder> {
    let socket = SocketFolder::new()?;
    if let Some(folder) = config.known_hosts.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut command = ssh(config, &socket.0);
    command.args(["-o", "ControlMaster=yes", "-o", "ControlPersist=no"]);
    // It ends when its input does, so also when this program is killed
    command
        .arg("--")
        .arg(target(config))
        .arg("cat > /dev/null")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let start = Instant::now();
    loop {
        if stopper.is_stopped() || start.elapsed() > CONNECT_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if stopper.is_stopped() {
                Error::Stopped
            } else {
                Error::NotReachable("no answer".into())
            });
        }
        if child.try_wait()?.is_some() {
            let mut message = String::new();
            if let Some(err) = &mut child.stderr {
                let _ = err.read_to_string(&mut message);
            }
            return Err(connect_error(&message));
        }
        if socket.0.join("s").exists() {
            break;
        }
        std::thread::sleep(SOCKET_WAIT);
    }
    *stopper.lock() = Some(child);
    if stopper.is_stopped() {
        stopper.close();
        return Err(Error::Stopped);
    }
    Ok(socket)
}

impl SshDevice {
    pub(super) fn command(&self, command: &str) -> Command {
        let mut ssh = ssh(&self.config, &self.socket.0);
        // Never a second connection of its own, should the first be gone
        ssh.args([
            "-o",
            "ControlMaster=no",
            "-o",
            "ProxyCommand=/usr/bin/false",
        ]);
        ssh.arg("--").arg(target(&self.config)).arg(command);
        ssh.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        ssh
    }

    pub(super) fn failed(&self, status: ExitStatus, message: &[u8]) -> Error {
        if self.stopper.is_stopped() {
            return Error::Stopped;
        }
        if status.code() == Some(SSH_ITSELF_FAILED)
            || status.code().is_none()
            || !self.stopper.is_open()
        {
            return Error::Disconnected;
        }
        Error::Protocol(String::from_utf8_lossy(message).trim().to_owned())
    }

    pub(super) fn run(&self, command: &str, input: &[u8]) -> Result<Vec<u8>> {
        let mut child = self.command(command).spawn()?;
        let mut stdin = child.stdin.take();
        let output = std::thread::scope(|scope| {
            // At the same time, as the answer may begin before all is read
            scope.spawn(move || {
                if let Some(stdin) = &mut stdin {
                    let _ = stdin.write_all(input);
                }
            });
            child.wait_with_output()
        })?;
        if !output.status.success() {
            return Err(self.failed(output.status, &output.stderr));
        }
        Ok(output.stdout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(quote("It's $HOME"), r"'It'\''s $HOME'");
    }
}
