//! The SSH switch's side of the screens: what the page and the quick panel
//! show of the server, and when it is told to start and stop. The server
//! itself is `kashkol_services::ssh`.

use kashkol_services::ssh::{KeySource, Problem, View};
use ui::data::{Key, Value};
use ui::quick::Toggle;

use crate::screens::Shared;

fn problem_words(problem: Problem, port: u32) -> String {
    match problem {
        Problem::NoKoReader => {
            "KOReader is not on this Kindle. SSH needs its server program.".into()
        }
        Problem::NoProgram => "This KOReader has no SSH server program (dropbear).".into(),
        Problem::NoKeys => {
            "No key may log in. Put your public key into kashkol/ssh/authorized_keys.".into()
        }
        Problem::BadPort => "The port in the settings file is not a port number.".into(),
        Problem::PortTaken => format!(
            "Port {port} is taken, perhaps by KOReader's own SSH server. Turn that off first."
        ),
        Problem::Unsafe => "Not started: passwords could not be kept out.".into(),
        Problem::DidNotStart => "The SSH server did not start.".into(),
        Problem::NoFirewall => "The firewall could not be opened, so SSH was not started.".into(),
        Problem::DidNotStop => {
            "The SSH server would not end. Its port is closed. Restart the Kindle.".into()
        }
    }
}

/// What the rows of the SSH page say.
#[derive(Debug, Default)]
pub(crate) struct SshShown {
    on: bool,
    busy: bool,
    failed: bool,
    /// It cannot be turned on as things are.
    blocked: bool,
    keys: usize,
    keys_note: &'static str,
    address: String,
    note: String,
}

impl SshShown {
    pub(crate) fn new(view: &View, port: u32, wifi: bool) -> SshShown {
        let status = view.status.clone().unwrap_or_default();
        let on = status.running;
        let missing = status.missing.filter(|_| !on);
        let address = status
            .address
            .map_or_else(String::new, |ip| format!("ssh -p {port} root@{ip}"));
        let note = if view.busy {
            "Starting or stopping…".into()
        } else if let Some(problem) = view.failed {
            problem_words(problem, port)
        } else if !on && !wifi {
            "Wi-Fi is off. Turn it on first.".into()
        } else {
            missing.map_or_else(String::new, |p| problem_words(p, port))
        };
        SshShown {
            on,
            busy: view.busy,
            failed: view.failed.is_some(),
            blocked: !on && (view.busy || !wifi || view.status.is_none() || missing.is_some()),
            keys: status.keys.count,
            keys_note: match status.keys.source {
                Some(KeySource::Kashkol) => "From kashkol/ssh/authorized_keys",
                Some(KeySource::KoReader) => "From KOReader's authorized_keys",
                None => "Put them in kashkol/ssh/authorized_keys",
            },
            address,
            note,
        }
    }

    pub(crate) fn get(&self, key: Key) -> Option<Value<'_>> {
        Some(match key {
            Key::Ssh => Value::Bool(self.on),
            Key::SshBusy => Value::Bool(self.busy),
            Key::SshFailed => Value::Bool(self.failed),
            Key::SshBlocked => Value::Bool(self.blocked),
            Key::SshKeys => Value::Int(self.keys as i64),
            Key::SshKeysNote => Value::Text(self.keys_note),
            Key::SshAddress => Value::Text(&self.address),
            Key::SshNote => Value::Text(&self.note),
            _ => return None,
        })
    }
}

/// What a tap on the panel's button does.
pub(crate) enum PanelTap {
    Done,
    /// The page says why it cannot.
    ShowPage,
}

impl Shared {
    fn ssh_view(&self) -> View {
        self.ssh.as_ref().map(|ssh| ssh.view()).unwrap_or_default()
    }

    /// What the SSH page shows now.
    pub(crate) fn ssh_shown(&self) -> SshShown {
        SshShown::new(&self.ssh_view(), self.settings.ssh_port, self.wifi)
    }

    /// The server is asked once, when its page is opened or where one may be
    /// running.
    pub(crate) fn ssh_ask_once(&self, asked: &mut bool, on_page: bool) {
        if !*asked && (on_page || self.ssh_may_run()) {
            *asked = true;
            self.ssh_refresh();
        }
    }

    /// Looks how the server stands, off the event loop.
    pub(crate) fn ssh_refresh(&self) {
        if let Some(ssh) = &self.ssh {
            ssh.refresh();
        }
    }

    /// Whether a server may be running.
    pub(crate) fn ssh_may_run(&self) -> bool {
        self.ssh.as_ref().is_some_and(|ssh| ssh.may_run())
    }

    /// The switch was tapped: off if it runs, on if it may be.
    pub(crate) fn ssh_switch(&mut self) {
        let view = self.ssh_view();
        let Some(ssh) = &self.ssh else { return };
        if view.busy {
        } else if view.status.is_some_and(|s| s.running) {
            ssh.stop();
        } else if self.wifi {
            ssh.start(self.settings.ssh_port);
        }
    }

    pub(crate) fn ssh_panel(&self) -> Toggle {
        let view = self.ssh_view();
        if view.busy {
            Toggle::Busy
        } else if view.failed.is_some() {
            Toggle::Failed
        } else if view.status.is_some_and(|s| s.running) {
            Toggle::On
        } else {
            Toggle::Off
        }
    }

    pub(crate) fn ssh_tapped(&mut self) -> PanelTap {
        let view = self.ssh_view();
        let running = view.status.as_ref().is_some_and(|s| s.running);
        let missing = view.status.as_ref().is_some_and(|s| s.missing.is_some());
        if self.ssh.is_none() || !running && (view.failed.is_some() || missing || !self.wifi) {
            return PanelTap::ShowPage;
        }
        // Where it is not yet known whether one runs, a start finds it.
        self.ssh_switch();
        PanelTap::Done
    }

    /// Ends the server without waiting, as when Wi-Fi goes off.
    pub(crate) fn ssh_stop(&self) {
        if let Some(ssh) = &self.ssh
            && ssh.may_run()
        {
            ssh.stop();
        }
    }

    /// Ends the server and waits, before sleep and USB.
    pub(crate) fn ssh_stop_now(&self) {
        if let Some(ssh) = &self.ssh {
            ssh.stop_now();
        }
    }

    /// The app ends: the server too unless the setting keeps it, and what was
    /// ordered is waited for.
    pub fn ssh_close(&self) {
        if let Some(ssh) = &self.ssh {
            if self.settings.ssh_off_on_close {
                ssh.stop_now();
            } else {
                ssh.wait();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use kashkol_services::ssh::Status;

    use super::*;

    fn view(status: Status) -> View {
        View {
            status: Some(status),
            ..View::default()
        }
    }

    #[test]
    fn what_cannot_start_is_said_and_offers_nothing() {
        let off = view(Status::default());
        let shown = SshShown::new(&off, 2222, false);
        assert!(shown.blocked && shown.note.starts_with("Wi-Fi is off"));
        let shown = SshShown::new(&off, 2222, true);
        assert!(!shown.blocked && shown.note.is_empty());
        let none = view(Status {
            missing: Some(Problem::NoKeys),
            ..Status::default()
        });
        let shown = SshShown::new(&none, 2222, true);
        assert!(shown.blocked && shown.note.starts_with("No key"));
        // A running server can always be turned off.
        let on = view(Status {
            running: true,
            address: Some([192, 168, 1, 20].into()),
            ..Status::default()
        });
        let shown = SshShown::new(&on, 2222, false);
        assert!(!shown.blocked && shown.on);
        assert_eq!(shown.address, "ssh -p 2222 root@192.168.1.20");
    }
}
