//! How KOReader's SSH server is reached, and the checks that keep that safe.

use crate::{Error, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SshConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    /// The private key
    pub key: PathBuf,
    /// Remembers which e-reader this is
    pub known_hosts: PathBuf,
    /// Where books are on the e-reader. Found out if None.
    pub folder: Option<String>,
}

pub(super) fn check_ssh_settings(config: &SshConfig) -> Result<()> {
    let is_plain = |text: &str, also: &str| {
        !text.is_empty()
            && !text.starts_with('-')
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || also.contains(c))
    };
    if !is_plain(&config.host, ".-:_%") {
        return Err(Error::Setup("the address is not a valid one".into()));
    }
    if !is_plain(&config.user, "._-") {
        return Err(Error::Setup("the user name is not a valid one".into()));
    }
    if !config.key.is_file() {
        return Err(Error::Setup("the key file is not there".into()));
    }
    match &config.folder {
        Some(folder) if !folder.starts_with('/') || folder.contains(['\n', '\0']) => Err(
            Error::Setup("the folder for books has to start with a /".into()),
        ),
        _ => Ok(()),
    }
}

pub(super) fn target(config: &SshConfig) -> String {
    format!("{}@{}", config.user, config.host)
}

/// With no settings but these, so that nothing of the user's own SSH setup is
/// used or changed
pub(super) fn ssh(config: &SshConfig, socket: &Path) -> Command {
    let mut ssh = Command::new("/usr/bin/ssh");
    ssh.args(["-F", "none", "-T", "-x", "-a"]);
    ssh.arg("-S").arg(socket.join("s"));
    ssh.arg("-p").arg(config.port.to_string());
    ssh.arg("-i").arg(&config.key);
    let known = config.known_hosts.to_string_lossy().replace('"', "");
    ssh.arg("-o").arg(format!("UserKnownHostsFile=\"{known}\""));
    for option in [
        "GlobalKnownHostsFile=/dev/null",
        "StrictHostKeyChecking=accept-new",
        // By a name of its own, as routers hand out new addresses
        "HostKeyAlias=kashkol-ereader",
        "CheckHostIP=no",
        "UpdateHostKeys=no",
        "BatchMode=yes",
        "IdentitiesOnly=yes",
        "PreferredAuthentications=publickey",
        "ConnectTimeout=10",
        "ServerAliveInterval=8",
        "ServerAliveCountMax=3",
        "LogLevel=ERROR",
    ] {
        ssh.args(["-o", option]);
    }
    ssh
}

/// What ssh says when it cannot connect
pub(super) fn connect_error(message: &str) -> Error {
    let has = |words: &[&str]| words.iter().any(|w| message.contains(w));
    if has(&["HOST IDENTIFICATION HAS CHANGED", "Host key verification"]) {
        Error::IdentityChanged
    } else if has(&["UNPROTECTED PRIVATE KEY", "bad permissions"]) {
        Error::Setup(
            "macOS refuses the key file, as others could read it. Run chmod 600 on it".into(),
        )
    } else if has(&["Permission denied", "Too many authentication"]) {
        Error::KeyRefused
    } else {
        let last = message.lines().map(str::trim).rfind(|l| !l.is_empty());
        Error::NotReachable(last.unwrap_or("no answer").to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_ssh_says() {
        let is = |text: &str| connect_error(text);
        assert!(matches!(
            is("root@1.2.3.4: Permission denied (publickey)."),
            Error::KeyRefused
        ));
        assert!(matches!(
            is("@@@\n@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed."),
            Error::IdentityChanged
        ));
        assert!(matches!(
            is("ssh: connect to host 1.2.3.4 port 2222: Host is down\r\n"),
            Error::NotReachable(m) if m.ends_with("Host is down")
        ));
    }

    #[test]
    fn settings_that_cannot_be() {
        let good = SshConfig {
            host: "192.168.1.50".into(),
            port: 2222,
            user: "root".into(),
            key: "/bin/sh".into(),
            ..SshConfig::default()
        };
        assert!(check_ssh_settings(&good).is_ok());
        for bad in ["", "-oProxyCommand=x", "a b", "a;b"] {
            let host = SshConfig {
                host: bad.into(),
                ..good.clone()
            };
            let user = SshConfig {
                user: bad.into(),
                ..good.clone()
            };
            assert!(
                check_ssh_settings(&host).is_err() && check_ssh_settings(&user).is_err(),
                "{bad}"
            );
        }
        let folder = Some("books".into());
        assert!(check_ssh_settings(&SshConfig { folder, ..good }).is_err());
    }
}
