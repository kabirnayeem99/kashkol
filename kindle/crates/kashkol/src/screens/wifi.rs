//! The Wi-Fi page: what is known at once, what a look round finds, joining and
//! forgetting. All that asks the Kindle runs on a thread of its own, which a
//! newer one, sleep or leaving the page ends.

use std::any::Any;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ui::data::{Action, Data, Key, Purpose, Shows, Value};
use ui::quick::Wifi;
use ui::screens::ScreenId;
use ui::ui::{Reply, Ui};
use ui::widgets::{Act, ScreenSize};
use zeroize::{Zeroize, Zeroizing};

use crate::canvas::{Canvas, Rect};
use crate::idle;
use crate::screens::hardware::Report;
use crate::screens::settings::{battery, clock_and_date, now};
use crate::screens::settings_data::KeyboardLanguages;
use crate::screens::{
    Context, Post, Refresh, Screen, ScreenName, ScreenRequest, Shared, draw_with_ui, settings_data,
};
use crate::wifi::{self, Joined, Network, Radio, Security, WifiState};

/// The longest text the password field takes.
const LONGEST: usize = 128;

const STOPPED: &str = "Turned off: no known network nearby";
const UNFIT: &str = "8 to 63 characters";
const HINT: &str = "Tap the connected network, or hold another, to forget one added here.";

/// What the last page saw, to draw the next one with at once.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    state: WifiState,
    found: Option<Vec<Network>>,
}

enum Job {
    Look,
    Scan,
    Switch(bool),
    Join(Network, Option<Zeroizing<String>>),
    Forget(String),
}

enum Said {
    /// None: the Kindle did not answer.
    State(Option<WifiState>),
    Found(Option<Vec<Network>>),
    Joined(Joined),
}

struct Answer {
    job: u64,
    said: Said,
}

fn work(job: Job, radio: &Radio, data: Option<&PathBuf>, cancel: &AtomicBool, tell: &dyn Fn(Said)) {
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

struct Row {
    network: Network,
    title: String,
    state: &'static str,
    connected: bool,
    saved: bool,
}

/// What the page shows.
#[derive(Default)]
struct View {
    seen: Seen,
    rows: Vec<Row>,
    /// The networks Kashkol added: only these are forgotten here.
    added: Vec<String>,
    note: String,
    scanning: bool,
    joining: bool,
    /// The setting on the page.
    off_after_use: bool,
    stop_searching: bool,
    /// What was entered cannot be a password.
    unfit: bool,
    password: Zeroizing<String>,
    /// The heading of the password's keyboard, and of the question.
    name: String,
    language: i64,
    languages: KeyboardLanguages,
    clock: String,
    date: String,
    battery: Option<(u32, bool)>,
}

impl View {
    /// The connected network, then the saved ones, then the others.
    fn lay(&mut self) {
        let known = &self.seen.state;
        let found = self.seen.found.as_deref();
        let mut rows = Vec::new();
        let row = |network: Network, state, connected, saved| Row {
            title: wifi::shown(&network.name),
            network,
            state,
            connected,
            saved,
        };
        let seen = |name: &str| found.and_then(|f| f.iter().find(|n| n.name == name));
        let connected = known.connected.as_ref().filter(|_| known.on);
        let saved_names = known.saved.as_deref().unwrap_or_default();
        let as_saved = |name: &str| saved_names.iter().any(|s| s == name);
        if let Some((name, bars)) = connected {
            let mut network = seen(name).cloned().unwrap_or(Network {
                name: name.clone(),
                bars: *bars,
                security: Security::Key,
            });
            network.bars = *bars;
            rows.push(row(network, "Connected", true, as_saved(name)));
        }
        let other = |name: &str| connected.is_none_or(|c| c.0 != name);
        if known.on {
            let mut saved: Vec<Row> = (saved_names.iter())
                .filter(|name| other(name))
                .map(|name| match seen(name) {
                    Some(network) => row(network.clone(), "Saved", false, true),
                    None => {
                        let network = Network {
                            name: name.clone(),
                            bars: 1,
                            security: Security::Key,
                        };
                        let state = if found.is_some() {
                            "Out of range"
                        } else {
                            "Saved"
                        };
                        row(network, state, false, true)
                    }
                })
                .collect();
            // Those in range first, the strongest on top.
            saved.sort_by_key(|r| (r.state != "Saved", u8::MAX - r.network.bars));
            rows.extend(saved);
            let new = found
                .unwrap_or_default()
                .iter()
                .filter(|n| other(&n.name) && !as_saved(&n.name));
            rows.extend(new.map(|n| row(n.clone(), "", false, false)));
        }
        self.rows = rows;
    }

    fn ours(&self, row: &Row) -> bool {
        row.saved && self.added.contains(&row.network.name)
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
            Key::WifiBars => Value::Int(known.connected.as_ref().map_or(3, |c| c.1.into())),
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
                let any = self.rows.iter().any(|r| self.ours(r));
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

struct WifiScreen {
    ui: Ui,
    view: View,
    radio: Radio,
    data: Option<PathBuf>,
    post: Post,
    /// The number of the job whose answers are wanted, and what stops it.
    job: u64,
    cancel: Arc<AtomicBool>,
    /// What a password is being typed for, or what the question is about.
    chosen: Option<Network>,
}

impl WifiScreen {
    fn start(&mut self, job: Job) {
        self.stop();
        self.cancel = Arc::default();
        self.job += 1;
        self.view.scanning = matches!(job, Job::Look | Job::Scan | Job::Switch(true));
        self.view.joining = matches!(job, Job::Join(..));
        let (radio, data) = (self.radio.clone(), self.data.clone());
        let (post, cancel, number) = (self.post.clone(), self.cancel.clone(), self.job);
        let started = std::thread::Builder::new()
            .name("wifi".into())
            .stack_size(128 << 10)
            .spawn(move || {
                let tell = |said| post.send(Answer { job: number, said });
                work(job, &radio, data.as_ref(), &cancel, &tell);
            });
        if started.is_err() {
            self.view.scanning = false;
            self.view.note = Joined::Failed.words().into();
        }
    }

    fn stop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    fn join(&mut self, network: Network, password: Option<Zeroizing<String>>) {
        self.view.note = format!("Joining {}…", wifi::shown(&network.name));
        self.start(Job::Join(network, password));
    }

    fn open_network(&mut self, i: usize) {
        let Some(row) = self.view.rows.get(i) else {
            return;
        };
        let (network, connected, saved) = (row.network.clone(), row.connected, row.saved);
        if connected {
            self.ask_to_forget(i);
        } else if network.security == Security::Other {
            self.view.note = Joined::InSettings.words().into();
        } else if saved || network.security == Security::Open {
            self.join(network, None);
        } else {
            self.view.name = wifi::shown(&network.name);
            self.view.password = Zeroizing::new(String::with_capacity(LONGEST));
            self.chosen = Some(network);
            self.view.unfit = false;
            self.ui.open(ScreenId::TextEntry(Purpose::Password));
        }
    }

    /// Only for a network Kashkol added.
    fn ask_to_forget(&mut self, i: usize) -> bool {
        let Some(row) = self.view.rows.get(i).filter(|r| self.view.ours(r)) else {
            return false;
        };
        self.view.name.clone_from(&row.title);
        self.chosen = Some(row.network.clone());
        self.ui.open(ScreenId::ForgetNetwork);
        true
    }

    fn entered(&mut self) {
        if !wifi::fits(&self.view.password) {
            self.view.unfit = true;
            return;
        }
        let password = std::mem::take(&mut self.view.password);
        self.ui.back();
        if let Some(network) = self.chosen.take() {
            self.join(network, Some(password));
        }
    }

    fn reply(&mut self, reply: Reply, context: &mut Context) -> ScreenRequest {
        context.shared.search_anew();
        if !matches!(reply, Reply::Nothing) {
            context.shared.network_in_use();
        }
        match reply {
            Reply::Nothing => return ScreenRequest::Nothing,
            Reply::Closed(_) => return ScreenRequest::Back,
            Reply::Changed(Key::WifiOn) => {
                let on = self.view.seen.state.on;
                // Only a Wi-Fi the Kindle said was off is Kashkol's to
                // switch off again.
                let was = context.shared.wifi_state.unwrap_or(Wifi::Unknown);
                context.shared.wifi_chosen(on, was);
                // What was asked before this is out of date.
                context.shared.changes += 1;
                context.shared.wifi = false;
                context.shared.wifi_state = Some(if on { Wifi::TurningOn } else { Wifi::Off });
                self.view.note.clear();
                self.view.seen.found = None;
                self.view.seen.state.connected = None;
                self.view.lay();
                self.start(Job::Switch(on));
            }
            Reply::Changed(Key::WifiOffAfterUse | Key::WifiStopSearching) => {
                context.shared.settings.wifi_off_after_use = self.view.off_after_use;
                context.shared.settings.wifi_stop_searching = self.view.stop_searching;
                context.shared.save_settings();
            }
            Reply::Do(Action::OpenNetwork(i)) => self.open_network(i),
            Reply::Do(Action::ScanNetworks) if !self.view.scanning => {
                self.view.note.clear();
                self.start(Job::Scan);
            }
            Reply::Do(Action::Entered(Purpose::Password)) => self.entered(),
            Reply::Do(Action::ForgetNetwork) => {
                if let Some(network) = self.chosen.take() {
                    self.view.note.clear();
                    self.start(Job::Forget(network.name));
                }
            }
            _ => {}
        }
        // The typed password goes with its keyboard.
        if !matches!(self.ui.page(), Some(ScreenId::TextEntry(_))) {
            self.view.password.zeroize();
        }
        ScreenRequest::Update(Refresh::Partial)
    }

    fn render(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let (ui, view) = (&mut self.ui, &self.view);
        draw_with_ui(canvas, context.fonts, |c, fonts| {
            ui.render(c, fonts, view)
                .iter()
                .map(|d| Rect::new(d.area.x, d.area.y, d.area.w, d.area.h))
                .collect()
        })
    }

    /// Keeps what the rest of the app shows of the Wi-Fi.
    fn tell_the_app(&self, shared: &mut Shared) {
        let known = &self.view.seen.state;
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
        shared.wifi_seen = Some(self.view.seen.clone());
    }

    fn answer(&mut self, answer: &Answer, context: &mut Context) {
        context.shared.network_in_use();
        match &answer.said {
            Said::State(Some(known)) => {
                // A list that could not be read leaves the one shown.
                let before = self.view.seen.state.saved.take();
                self.view.seen.state = known.clone();
                if known.saved.is_none() {
                    self.view.seen.state.saved = before;
                }
                if let Some(data) = &self.data {
                    self.view.added = wifi::added(data);
                }
                if !known.on {
                    self.view.scanning = false;
                    self.view.seen.found = None;
                }
                self.tell_the_app(context.shared);
            }
            Said::State(None) => {
                self.view.scanning = false;
                self.view.note = Joined::Failed.words().into();
            }
            Said::Found(found) => {
                self.view.scanning = false;
                match found {
                    Some(found) => {
                        self.view.seen.found = Some(found.clone());
                        context.shared.wifi_seen = Some(self.view.seen.clone());
                    }
                    None => self.view.note = Joined::Failed.words().into(),
                }
            }
            Said::Joined(result) => {
                self.view.joining = false;
                self.view.note = result.words().into();
            }
        }
        self.view.lay();
    }
}

impl Screen for WifiScreen {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        (self.view.clock, self.view.date) = clock_and_date(now(), &context.shared.settings);
        self.view.languages = KeyboardLanguages::of(&context.shared.settings);
        self.ui.forget();
        self.render(canvas, context);
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.render(canvas, context)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let panel = Some(Act::Open(ScreenId::Panel));
        if (self.ui.nodes().iter()).any(|n| n.act == panel && n.area.contains(x, y)) {
            return ScreenRequest::Open(ScreenName::QuickPanel);
        }
        let reply = self.ui.tap(x, y, &mut self.view);
        self.reply(reply, context)
    }

    fn hold(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let row = self.ui.nodes().iter().find_map(|node| match node.act {
            Some(Act::Do(Action::OpenNetwork(i))) if node.area.contains(x, y) => Some(i),
            _ => None,
        });
        if let Some(row) = row {
            return if self.ask_to_forget(row) {
                ScreenRequest::Update(Refresh::Partial)
            } else {
                ScreenRequest::Nothing
            };
        }
        let reply = self.ui.long_press(x, y, &mut self.view);
        self.reply(reply, context)
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> ScreenRequest {
        let reply = self.ui.swipe(context.metrics.screen.height / 2, dy);
        self.reply(reply, context)
    }

    fn stays_awake(&self, touched: Instant, minute: Duration) -> Option<Instant> {
        let busy = self.view.scanning || self.view.joining;
        busy.then(|| touched + minute * idle::LIMIT)
    }

    fn needs_wifi(&self) -> bool {
        let entering = matches!(
            self.ui.page(),
            Some(ScreenId::TextEntry(_) | ScreenId::ForgetNetwork)
        );
        entering || self.view.scanning || self.view.joining
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        // Switched off as unused while the page was open.
        let off = event
            .downcast_ref::<Report>()
            .is_some_and(|report| report.wifi == Some(Wifi::Off) && context.shared.accepts(report));
        if off && self.view.seen.state.on {
            self.view.seen.state.on = false;
            self.view.seen.state.connected = None;
            if context.shared.wifi_paused {
                self.view.scanning = false;
                self.view.seen.found = None;
                self.view.note = STOPPED.into();
            }
            self.view.lay();
            return ScreenRequest::Update(Refresh::Partial);
        }
        match event.downcast_ref::<Answer>() {
            Some(answer) if answer.job == self.job => {
                self.answer(answer, context);
                ScreenRequest::Update(Refresh::Partial)
            }
            _ => ScreenRequest::Nothing,
        }
    }

    /// Before sleep and at the end: nothing is left running.
    fn save_now(&mut self) {
        self.stop();
        self.view.password.zeroize();
        self.view.joining = false;
        if std::mem::take(&mut self.view.scanning) {
            self.view.lay();
        }
    }
}

impl Drop for WifiScreen {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn open(context: &mut Context) -> Option<Box<dyn Screen>> {
    Some(Box::new(create(context)))
}

fn create(context: &mut Context) -> WifiScreen {
    let shape = context.metrics.screen;
    let mut ui = Ui::new(ScreenSize::new(shape.width, shape.height, shape.dpi));
    ui.open(ScreenId::Wifi);
    let shared = &context.shared;
    // What was seen last shows at once; the Kindle is asked behind it.
    let mut seen = shared.wifi_seen.clone().unwrap_or_default();
    seen.state.on = match shared.wifi_state {
        Some(state) => state != Wifi::Off,
        None => shared.wifi || seen.state.on,
    };
    let data = shared.sources.data.clone();
    let mut view = View {
        seen,
        off_after_use: shared.settings.wifi_off_after_use,
        stop_searching: shared.settings.wifi_stop_searching,
        note: if shared.wifi_paused {
            STOPPED.to_owned()
        } else {
            String::new()
        },
        added: data.as_deref().map_or_else(Vec::new, wifi::added),
        battery: shared.fixed.map_or_else(battery, |f| f.battery),
        ..View::default()
    };
    view.lay();
    let mut screen = WifiScreen {
        ui,
        view,
        radio: shared.radio.clone(),
        data,
        post: shared.post.clone(),
        job: 0,
        cancel: Arc::default(),
        chosen: None,
    };
    screen.start(Job::Look);
    screen
}

#[cfg(test)]
mod tests;
