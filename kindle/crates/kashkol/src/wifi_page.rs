//! The Wi-Fi page without its drawing: what it shows, what the answers of a
//! job change, and what a tap on a network or a switch does to the app.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ui::data::{Data, Key, Shows, Value};
use ui::quick::Wifi;
use zeroize::{Zeroize, Zeroizing};

use crate::clock::{clock_and_date, now};
use crate::device::events::Post;
use crate::device::hardware::Report;
use crate::device::hardware::battery;
use crate::device::wifi::{self, Joined, Network, Radio, Security};
use crate::screens::Shared;
use crate::settings_data::{self, KeyboardLanguages};
use crate::wifi_networks::{self, Answer, Job, Row, Said, Seen, Tapped, rows};

/// The longest text the password field takes.
const LONGEST: usize = 128;
/// The signal shown of a network the Kindle says nothing about.
const USUAL_BARS: i64 = 3;

const STOPPED: &str = "Turned off: no known network nearby";
pub(crate) const UNFIT: &str = "8 to 63 characters";
const HINT: &str = "Tap the connected network, or hold another, to forget one added here.";

/// What the page shows.
#[derive(Default)]
pub(crate) struct View {
    pub(crate) seen: Seen,
    pub(crate) rows: Vec<Row>,
    /// The networks Kashkol added: only these are forgotten here.
    pub(crate) added: Vec<String>,
    pub(crate) note: String,
    pub(crate) scanning: bool,
    pub(crate) joining: bool,
    /// The setting on the page.
    pub(crate) off_after_use: bool,
    pub(crate) stop_searching: bool,
    /// What was entered cannot be a password.
    pub(crate) unfit: bool,
    pub(crate) password: Zeroizing<String>,
    /// The heading of the password's keyboard, and of the question.
    pub(crate) name: String,
    pub(crate) language: i64,
    pub(crate) languages: KeyboardLanguages,
    pub(crate) clock: String,
    pub(crate) date: String,
    pub(crate) battery: Option<(u32, bool)>,
}

impl View {
    /// What was seen last shows at once; the Kindle is asked behind it.
    pub(crate) fn of(shared: &Shared) -> View {
        let mut seen = shared.wifi_seen.clone().unwrap_or_default();
        seen.state.on = match shared.wifi_state {
            Some(state) => state != Wifi::Off,
            None => shared.wifi || seen.state.on,
        };
        let data = shared.sources.data.as_deref();
        let note = if shared.wifi_paused { STOPPED } else { "" };
        let mut view = View {
            seen,
            off_after_use: shared.settings.wifi_off_after_use,
            stop_searching: shared.settings.wifi_stop_searching,
            note: note.to_owned(),
            added: data.map_or_else(Vec::new, wifi::added),
            battery: shared.fixed.map_or_else(battery, |f| f.battery),
            ..View::default()
        };
        view.lay();
        view
    }

    /// The time and the keyboard's languages, anew for each drawing.
    pub(crate) fn refresh(&mut self, shared: &Shared) {
        (self.clock, self.date) = clock_and_date(now(), &shared.settings);
        self.languages = KeyboardLanguages::of(&shared.settings);
    }

    /// What a tap on the `i`th network does.
    pub(crate) fn tapped(&mut self, i: usize) -> Option<(Network, Tapped)> {
        let row = self.rows.get(i)?;
        let (network, tapped) = (row.network.clone(), row.tapped());
        if let Tapped::InSettings = tapped {
            self.note = Joined::InSettings.words().into();
        }
        Some((network, tapped))
    }

    /// An empty password for `network`, never grown beyond its place.
    pub(crate) fn ask_password(&mut self, network: &Network) {
        self.name = wifi::shown(&network.name);
        self.password = Zeroizing::new(String::with_capacity(LONGEST));
        self.unfit = false;
    }

    /// The network of the `i`th row if it may be forgotten here: only one
    /// Kashkol added.
    pub(crate) fn may_forget(&mut self, i: usize) -> Option<Network> {
        let row = self.rows.get(i).filter(|r| r.ours(&self.added))?;
        self.name.clone_from(&row.title);
        Some(row.network.clone())
    }

    /// The typed password, taken, if it can be one.
    pub(crate) fn take_password(&mut self) -> Option<Zeroizing<String>> {
        self.unfit = !wifi::fits(&self.password);
        (!self.unfit).then(|| std::mem::take(&mut self.password))
    }

    /// The page's switch was tapped.
    pub(crate) fn switched(&mut self, shared: &mut Shared) -> Job {
        let on = self.seen.state.on;
        // Only a Wi-Fi the Kindle said was off is Kashkol's to switch off
        // again.
        let was = shared.wifi_state.unwrap_or(Wifi::Unknown);
        shared.wifi_chosen(on, was);
        // What was asked before this is out of date.
        shared.changes += 1;
        shared.wifi = false;
        shared.wifi_state = Some(if on { Wifi::TurningOn } else { Wifi::Off });
        self.note.clear();
        self.seen.found = None;
        self.seen.state.connected = None;
        self.lay();
        Job::Switch(on)
    }

    /// Keeps the page's own settings.
    pub(crate) fn keep_settings(&self, shared: &mut Shared) {
        shared.settings.wifi_off_after_use = self.off_after_use;
        shared.settings.wifi_stop_searching = self.stop_searching;
        shared.save_settings();
    }

    /// Takes in that the app switched an unused Wi-Fi off while the page was
    /// open. False if the report says nothing of the kind.
    pub(crate) fn switched_off(&mut self, report: &Report, shared: &Shared) -> bool {
        let off = report.wifi == Some(Wifi::Off) && shared.accepts(report);
        if !off || !self.seen.state.on {
            return false;
        }
        self.seen.state.on = false;
        self.seen.state.connected = None;
        if shared.wifi_paused {
            self.scanning = false;
            self.seen.found = None;
            self.note = STOPPED.into();
        }
        self.lay();
        true
    }

    /// Forgets the password and what was under way, before sleep and at the
    /// end.
    pub(crate) fn rest(&mut self) {
        self.password.zeroize();
        self.joining = false;
        if std::mem::take(&mut self.scanning) {
            self.lay();
        }
    }

    /// Keeps what the rest of the app shows of the Wi-Fi.
    fn tell_the_app(&self, shared: &mut Shared) {
        let known = &self.seen.state;
        shared.wifi = known.connected.is_some();
        shared.wifi_state = Some(match &known.connected {
            _ if !known.on => Wifi::Off,
            Some((_, bars)) => Wifi::Connected {
                bars: *bars,
                no_internet: false,
            },
            None => Wifi::NoKnownNetwork,
        });
        if let Some((_, bars)) = &known.connected {
            shared.wifi_bars = *bars;
        }
        shared.wifi_seen = Some(self.seen.clone());
    }

    pub(crate) fn answer(&mut self, answer: &Answer, data: Option<&Path>, shared: &mut Shared) {
        shared.network_in_use();
        match &answer.said {
            Said::State(Some(known)) => {
                self.seen.know(known);
                if let Some(data) = data {
                    self.added = wifi::added(data);
                }
                if !known.on {
                    self.scanning = false;
                }
                self.tell_the_app(shared);
            }
            Said::State(None) => {
                self.scanning = false;
                self.note = Joined::Failed.words().into();
            }
            Said::Found(found) => {
                self.scanning = false;
                match found {
                    Some(found) => {
                        self.seen.found = Some(found.clone());
                        shared.wifi_seen = Some(self.seen.clone());
                    }
                    None => self.note = Joined::Failed.words().into(),
                }
            }
            Said::Joined(result) => {
                self.joining = false;
                self.note = result.words().into();
            }
        }
        self.lay();
    }

    pub(crate) fn lay(&mut self) {
        self.rows = rows(&self.seen);
    }
}

impl Data for View {
    fn shows(&self, what: Shows) -> bool {
        settings_data::shows(what)
    }

    fn get(&self, key: Key) -> Value<'_> {
        let known = &self.seen.state;
        let row = |i: usize| self.rows.get(i);
        match key {
            Key::WifiOn => Value::Bool(known.on),
            Key::WifiOffAfterUse => Value::Bool(self.off_after_use),
            Key::WifiStopSearching => Value::Bool(self.stop_searching),
            Key::WifiBars => {
                Value::Int(known.connected.as_ref().map_or(USUAL_BARS, |c| c.1.into()))
            }
            Key::NetworkCount => Value::Int(self.rows.len() as i64),
            Key::NetworkName(i) => row(i).map_or(Value::None, |r| Value::Text(&r.title)),
            Key::NetworkBars(i) => {
                row(i).map_or(Value::None, |r| Value::Int(r.network.bars.into()))
            }
            Key::NetworkState(i) => row(i).map_or(Value::None, |r| Value::Text(r.state)),
            Key::NetworkConnected(i) => Value::Bool(row(i).is_some_and(|r| r.connected)),
            Key::NetworkLocked(i) => Value::Bool(
                row(i).is_some_and(|r| !r.saved && r.network.security != Security::Open),
            ),
            Key::NetworkNote => Value::Text(&self.note),
            Key::EntryNote => Value::Text(if self.unfit { UNFIT } else { "" }),
            Key::NetworkScanning => Value::Bool(self.scanning),
            Key::NetworkHint => {
                let any = self.rows.iter().any(|r| r.ours(&self.added));
                Value::Text(if any { HINT } else { "" })
            }
            Key::Entry => Value::Text(&self.password),
            Key::PasswordFor => Value::Text(&self.name),
            Key::KeyboardLanguage => Value::Int(self.language),
            Key::KeyboardLanguageOn(i) => self.languages.on(i),
            Key::Clock => Value::Text(&self.clock),
            Key::Date => Value::Text(&self.date),
            Key::Battery => self.battery.map_or(Value::None, |b| Value::Int(b.0.into())),
            Key::Charging => Value::Bool(self.battery.is_some_and(|b| b.1)),
            _ => Value::None,
        }
    }

    fn set(&mut self, key: Key, value: Value<'_>) {
        match key {
            // Never grown, so that no copy is left behind.
            Key::Entry if value.text().len() <= LONGEST => {
                self.password.zeroize();
                self.password.push_str(value.text());
                self.unfit = false;
            }
            Key::KeyboardLanguage => self.language = value.int(),
            Key::WifiOn => self.seen.state.on = value.on(),
            Key::WifiOffAfterUse => self.off_after_use = value.on(),
            Key::WifiStopSearching => self.stop_searching = value.on(),
            _ => {}
        }
    }
}

/// The one job whose answers are wanted, on a thread of its own. A newer one,
/// sleep or leaving the page ends it.
pub(crate) struct Jobs {
    radio: Radio,
    pub(crate) data: Option<PathBuf>,
    post: Post,
    /// The number of the job whose answers are wanted, and what stops it.
    pub(crate) job: u64,
    pub(crate) cancel: Arc<AtomicBool>,
}

impl Jobs {
    pub(crate) fn new(shared: &Shared) -> Jobs {
        Jobs {
            radio: shared.radio.clone(),
            data: shared.sources.data.clone(),
            post: shared.post.clone(),
            job: 0,
            cancel: Arc::default(),
        }
    }

    pub(crate) fn start(&mut self, job: Job, view: &mut View) {
        self.stop();
        self.cancel = Arc::default();
        self.job += 1;
        view.scanning = matches!(job, Job::Look | Job::Scan | Job::Switch(true));
        view.joining = matches!(job, Job::Join(..));
        let (radio, data) = (self.radio.clone(), self.data.clone());
        let (post, cancel) = (self.post.clone(), self.cancel.clone());
        if !wifi_networks::start(job, self.job, radio, data, post, cancel) {
            view.scanning = false;
            view.note = Joined::Failed.words().into();
        }
    }

    pub(crate) fn join(
        &mut self,
        network: Network,
        password: Option<Zeroizing<String>>,
        view: &mut View,
    ) {
        view.note = format!("Joining {}…", wifi::shown(&network.name));
        self.start(Job::Join(network, password), view);
    }

    pub(crate) fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        self.stop();
    }
}
