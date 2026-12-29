//! The Wi-Fi networks: what is seen of them, the order they are listed in,
//! and the jobs that ask the Kindle about them.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use zeroize::Zeroizing;

use crate::device::events::Post;
use crate::device::wifi::{self, Joined, Network, Radio, Security, WifiState};

/// The stack of the thread of a job: the Kindle has little memory.
const THREAD_STACK: usize = 128 << 10;
/// How a network that was not seen is listed: the weakest, and locked.
const UNSEEN_BARS: u8 = 1;

const CONNECTED: &str = "Connected";
const SAVED: &str = "Saved";
const OUT_OF_RANGE: &str = "Out of range";

/// What the last page saw, to draw the next one with at once.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub(crate) state: WifiState,
    pub(crate) found: Option<Vec<Network>>,
}

impl Seen {
    /// Takes over what the Kindle says it knows. A list of saved networks
    /// that could not be read leaves the one seen before; with the Wi-Fi off
    /// nothing is in range.
    pub(crate) fn know(&mut self, known: &WifiState) {
        let before = self.state.saved.take();
        self.state = known.clone();
        if known.saved.is_none() {
            self.state.saved = before;
        }
        if !known.on {
            self.found = None;
        }
    }
}

pub(crate) enum Job {
    Look,
    Scan,
    Switch(bool),
    Join(Network, Option<Zeroizing<String>>),
    Forget(String),
}

pub(crate) enum Said {
    /// None: the Kindle did not answer.
    State(Option<WifiState>),
    Found(Option<Vec<Network>>),
    Joined(Joined),
}

pub(crate) struct Answer {
    pub(crate) job: u64,
    pub(crate) said: Said,
}

pub(crate) fn work(
    job: Job,
    radio: &Radio,
    data: Option<&PathBuf>,
    cancel: &AtomicBool,
    tell: &dyn Fn(Said),
) {
    let note = |name: &str, added: bool| {
        if let Some(data) = data {
            wifi::set_added(data, name, added);
        }
    };
    let look = |scan: bool| {
        let known = radio.state(cancel);
        let saved = known.as_ref().and_then(|k| k.saved.as_ref());
        if let (Some(data), Some(saved)) = (data, saved) {
            wifi::keep_added(data, saved);
        }
        let on = known.as_ref().is_some_and(|k| k.on);
        tell(Said::State(known));
        if on && scan {
            tell(Said::Found(radio.scan(cancel)));
        }
    };
    match job {
        Job::Look => look(true),
        Job::Scan => tell(Said::Found(radio.scan(cancel))),
        Job::Switch(on) => {
            radio.switch(on, cancel);
            look(on);
        }
        Job::Join(network, password) => {
            let name = network.name.clone();
            // Told as soon as the profile is there, so that a join cut short
            // can still be forgotten.
            let created = std::cell::Cell::new(false);
            let password_text = password.as_ref().map(|p| p.as_str());
            let result = radio.join(&network, password_text, cancel, &|| {
                created.set(true);
                note(&name, true);
            });
            drop(password);
            let joined = matches!(result, Joined::Connected | Joined::LoginPage);
            // What this join made and did not work is not left behind, unless
            // it was cut short: the Kindle may still be joining. Nothing that
            // was there before is ever removed here.
            if created.get() && !joined && !cancel.load(Ordering::Relaxed) {
                radio.forget(&name, cancel);
                note(&name, false);
            }
            tell(Said::Joined(result));
            look(false);
        }
        Job::Forget(name) => {
            if radio.forget(&name, cancel) {
                note(&name, false);
            }
            look(false);
        }
    }
}

/// Starts a job on a thread of its own; its answers carry `number`. False if
/// no thread could be had.
pub(crate) fn start(
    job: Job,
    number: u64,
    radio: Radio,
    data: Option<PathBuf>,
    post: Post,
    cancel: Arc<AtomicBool>,
) -> bool {
    std::thread::Builder::new()
        .name("wifi".into())
        .stack_size(THREAD_STACK)
        .spawn(move || {
            let tell = |said| post.send(Answer { job: number, said });
            work(job, &radio, data.as_ref(), &cancel, &tell);
        })
        .is_ok()
}

/// What a tap on a listed network does.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Tapped {
    /// The one in use: forget it, if Kashkol added it.
    AskToForget,
    /// One that only the Kindle's own settings can join.
    InSettings,
    Join,
    AskForPassword,
}

impl Row {
    pub(crate) fn tapped(&self) -> Tapped {
        if self.connected {
            Tapped::AskToForget
        } else if self.network.security == Security::Other {
            Tapped::InSettings
        } else if self.saved || self.network.security == Security::Open {
            Tapped::Join
        } else {
            Tapped::AskForPassword
        }
    }

    /// Only a network Kashkol added is forgotten here.
    pub(crate) fn ours(&self, added: &[String]) -> bool {
        self.saved && added.contains(&self.network.name)
    }
}

pub(crate) struct Row {
    pub(crate) network: Network,
    pub(crate) title: String,
    pub(crate) state: &'static str,
    pub(crate) connected: bool,
    pub(crate) saved: bool,
}

/// The connected network, then the saved ones, then the others.
pub(crate) fn rows(seen: &Seen) -> Vec<Row> {
    let known = &seen.state;
    let found = seen.found.as_deref();
    let mut rows = Vec::new();
    let row = |network: Network, state, connected, saved| Row {
        title: wifi::shown(&network.name),
        network,
        state,
        connected,
        saved,
    };
    let in_range = |name: &str| found.and_then(|f| f.iter().find(|n| n.name == name));
    let connected = known.connected.as_ref().filter(|_| known.on);
    let saved_names = known.saved.as_deref().unwrap_or_default();
    let as_saved = |name: &str| saved_names.iter().any(|s| s == name);
    if let Some((name, bars)) = connected {
        let mut network = in_range(name).cloned().unwrap_or(Network {
            name: name.clone(),
            bars: *bars,
            security: Security::Key,
        });
        network.bars = *bars;
        rows.push(row(network, CONNECTED, true, as_saved(name)));
    }
    let other = |name: &str| connected.is_none_or(|c| c.0 != name);
    if known.on {
        let mut saved: Vec<Row> = (saved_names.iter())
            .filter(|name| other(name))
            .map(|name| match in_range(name) {
                Some(network) => row(network.clone(), SAVED, false, true),
                None => {
                    let network = Network {
                        name: name.clone(),
                        bars: UNSEEN_BARS,
                        security: Security::Key,
                    };
                    let state = if found.is_some() { OUT_OF_RANGE } else { SAVED };
                    row(network, state, false, true)
                }
            })
            .collect();
        // Those in range first, the strongest on top.
        saved.sort_by_key(|r| (r.state != SAVED, u8::MAX - r.network.bars));
        rows.extend(saved);
        let new = found
            .unwrap_or_default()
            .iter()
            .filter(|n| other(&n.name) && !as_saved(&n.name));
        rows.extend(new.map(|n| row(n.clone(), "", false, false)));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(name: &str, bars: u8, security: Security) -> Network {
        Network {
            name: name.into(),
            bars,
            security,
        }
    }

    fn known(on: bool, connected: Option<&str>, saved: Option<&[&str]>) -> WifiState {
        WifiState {
            on,
            connected: connected.map(|n| (n.into(), 2)),
            saved: saved.map(|s| s.iter().map(|&n| n.into()).collect()),
        }
    }

    fn listed(seen: &Seen) -> Vec<(String, &'static str)> {
        let each = |r: Row| (r.network.name, r.state);
        rows(seen).into_iter().map(each).collect()
    }

    #[test]
    fn connected_first_then_saved_in_range_by_strength_then_the_rest() {
        let seen = Seen {
            state: known(true, Some("home"), Some(&["away", "home", "weak", "near"])),
            found: Some(vec![
                network("new", 3, Security::Open),
                network("weak", 1, Security::Key),
                network("near", 3, Security::Key),
                network("home", 3, Security::Key),
            ]),
        };
        let expected = [
            ("home", CONNECTED),
            ("near", SAVED),
            ("weak", SAVED),
            ("away", OUT_OF_RANGE),
            ("new", ""),
        ];
        let expected = expected.map(|(n, s)| (n.to_owned(), s));
        assert_eq!(listed(&seen), expected);
    }

    #[test]
    fn nothing_is_listed_with_the_wifi_off() {
        let seen = Seen {
            state: known(false, Some("home"), Some(&["home"])),
            found: None,
        };
        assert!(rows(&seen).is_empty());
    }

    #[test]
    fn a_list_that_cannot_be_read_keeps_the_one_seen() {
        let mut seen = Seen {
            state: known(true, None, Some(&["home"])),
            found: Some(Vec::new()),
        };
        seen.know(&known(true, None, None));
        assert_eq!(seen.state.saved.as_deref(), Some(&["home".to_owned()][..]));
        assert!(seen.found.is_some());
        seen.know(&known(false, None, Some(&[])));
        assert_eq!(seen.state.saved.as_deref(), Some(&[][..]));
        assert!(seen.found.is_none());
    }

    #[test]
    fn what_a_tap_does_and_what_may_be_forgotten() {
        let row = |security, connected, saved| Row {
            network: network("home", 2, security),
            title: "home".into(),
            state: "",
            connected,
            saved,
        };
        assert_eq!(
            row(Security::Other, true, false).tapped(),
            Tapped::AskToForget
        );
        assert_eq!(
            row(Security::Other, false, true).tapped(),
            Tapped::InSettings
        );
        assert_eq!(row(Security::Key, false, true).tapped(), Tapped::Join);
        assert_eq!(row(Security::Open, false, false).tapped(), Tapped::Join);
        assert_eq!(
            row(Security::Key, false, false).tapped(),
            Tapped::AskForPassword
        );
        let added = ["home".to_owned()];
        assert!(row(Security::Key, false, true).ours(&added));
        assert!(!row(Security::Key, false, false).ours(&added));
        assert!(!row(Security::Key, false, true).ours(&[]));
    }
}
