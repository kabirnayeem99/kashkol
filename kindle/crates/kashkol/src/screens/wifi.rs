//! The Wi-Fi page: what is known at once, what a look round finds, joining and
//! forgetting. See [`crate::wifi_page`] for what it does.

use std::any::Any;
use std::time::{Duration, Instant};

use ui::data::{Action, Key, Purpose};
use ui::screens::ScreenId;
use ui::ui::{Reply, Ui};
use ui::widgets::{Act, ScreenSize};
use zeroize::Zeroize;

use crate::canvas::{Canvas, Rect};
use crate::device::hardware::Report;
use crate::device::idle;
use crate::device::refresh::Refresh;
use crate::device::wifi::Network;
use crate::screens::{Context, Screen, ScreenName, ScreenRequest, draw_with_ui};
pub use crate::wifi_networks::Seen;
use crate::wifi_networks::{Answer, Job, Tapped};
use crate::wifi_page::{Jobs, View};

struct WifiScreen {
    ui: Ui,
    view: View,
    jobs: Jobs,
    /// What a password is being typed for, or what the question is about.
    chosen: Option<Network>,
}

impl WifiScreen {
    fn open_network(&mut self, i: usize) {
        let Some((network, tapped)) = self.view.tapped(i) else {
            return;
        };
        match tapped {
            Tapped::AskToForget => {
                self.ask_to_forget(i);
            }
            Tapped::InSettings => {}
            Tapped::Join => self.jobs.join(network, None, &mut self.view),
            Tapped::AskForPassword => {
                self.view.ask_password(&network);
                self.chosen = Some(network);
                self.ui.open(ScreenId::TextEntry(Purpose::Password));
            }
        }
    }

    fn ask_to_forget(&mut self, i: usize) -> bool {
        let Some(network) = self.view.may_forget(i) else {
            return false;
        };
        self.chosen = Some(network);
        self.ui.open(ScreenId::ForgetNetwork);
        true
    }

    fn entered(&mut self) {
        let Some(password) = self.view.take_password() else {
            return;
        };
        self.ui.back();
        if let Some(network) = self.chosen.take() {
            self.jobs.join(network, Some(password), &mut self.view);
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
                let job = self.view.switched(context.shared);
                self.jobs.start(job, &mut self.view);
            }
            Reply::Changed(Key::WifiOffAfterUse | Key::WifiStopSearching) => {
                self.view.keep_settings(context.shared);
            }
            Reply::Do(Action::OpenNetwork(i)) => self.open_network(i),
            Reply::Do(Action::ScanNetworks) if !self.view.scanning => {
                self.view.note.clear();
                self.jobs.start(Job::Scan, &mut self.view);
            }
            Reply::Do(Action::Entered(Purpose::Password)) => self.entered(),
            Reply::Do(Action::ForgetNetwork) => {
                if let Some(network) = self.chosen.take() {
                    self.view.note.clear();
                    let job = Job::Forget(network.name);
                    self.jobs.start(job, &mut self.view);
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
}

impl Screen for WifiScreen {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        self.view.refresh(context.shared);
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
        let report = event.downcast_ref::<Report>();
        if report.is_some_and(|r| self.view.switched_off(r, context.shared)) {
            return ScreenRequest::Update(Refresh::Partial);
        }
        match event.downcast_ref::<Answer>() {
            Some(answer) if answer.job == self.jobs.job => {
                let data = self.jobs.data.as_deref();
                self.view.answer(answer, data, context.shared);
                ScreenRequest::Update(Refresh::Partial)
            }
            _ => ScreenRequest::Nothing,
        }
    }

    /// Before sleep and at the end: nothing is left running.
    fn save_now(&mut self) {
        self.jobs.stop();
        self.view.rest();
    }
}

pub fn open(context: &mut Context) -> Option<Box<dyn Screen>> {
    Some(Box::new(create(context)))
}

fn create(context: &mut Context) -> WifiScreen {
    let shape = context.metrics.screen;
    let mut ui = Ui::new(ScreenSize::new(shape.width, shape.height, shape.dpi));
    ui.open(ScreenId::Wifi);
    let mut screen = WifiScreen {
        ui,
        view: View::of(context.shared),
        jobs: Jobs::new(context.shared),
        chosen: None,
    };
    screen.jobs.start(Job::Look, &mut screen.view);
    screen
}

#[cfg(test)]
mod tests;
