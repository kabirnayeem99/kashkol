//! The quick panel, over whatever is open: Wi-Fi, night, the light, sleep and
//! the settings. It opens with what is known at once; the Kindle is asked and
//! told on a thread of its own, which ends soon after the panel closes.

use std::any::Any;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use ui::draw::{Refresh as Ink, Retained};
use ui::quick::{self, Light, Panel, Tap, Toggle, Wifi};
use ui::screens::ScreenId;
use ui::widgets::{Node, ScreenSize};

use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
pub use crate::screens::hardware::Tools;
use crate::screens::hardware::{CONNECTED, POWERD, Report, WIFID};
use crate::screens::settings::{self, battery, clock_and_date, now};
use crate::screens::ssh::PanelTap;
use crate::screens::{
    Context, Post, Refresh, Screen, ScreenName, ScreenRequest, Shared, WorkerAnswered,
    draw_with_ui, registry,
};

/// The stack of a thread that only starts programs.
const THREAD_STACK: usize = 128 << 10;
/// The brightest the Paperwhite 4's light goes.
const LIGHT_MAX: u8 = 24;
/// How long joining a network is waited for.
const JOINING: Duration = Duration::from_secs(20);

/// The level `steps` brighter, or dimmer for fewer than none.
pub(crate) fn stepped(level: u8, steps: i32) -> u8 {
    i32::from(level)
        .saturating_add(steps)
        .clamp(0, i32::from(LIGHT_MAX)) as u8
}

/// The light told from a screen other than the panel, in the same way.
pub(crate) struct LightLine(Option<Sender<Order>>);

impl LightLine {
    pub(crate) fn open(shared: &Shared) -> LightLine {
        let tools = shared.tools.clone().unwrap_or_default();
        let (post, changes) = (shared.post.clone(), shared.changes);
        let (commands, received) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("light".into())
            .stack_size(THREAD_STACK)
            .spawn(move || serve(&tools, &received, &post, changes));
        LightLine(started.is_ok().then_some(commands))
    }

    pub(crate) fn set(&self, level: u8) {
        if let Some(commands) = &self.0 {
            // The thread only ends when this end is dropped.
            let _ = commands.send(Order::Light(level));
        }
    }
}

enum Order {
    Wifi(bool),
    Light(u8),
    Sleep,
}

/// Does what the panel asks until it is closed, the light read first.
fn serve(tools: &Tools, commands: &Receiver<Order>, post: &Post, changes: u32) {
    tools.report_light(post, changes);
    // Set while a network is being joined.
    let mut joining: Option<Instant> = None;
    let mut waiting = Vec::new();
    loop {
        let next = if let Some(command) = waiting.pop() {
            Ok(command)
        } else if joining.is_some() {
            commands.recv_timeout(Duration::from_secs(1))
        } else {
            commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match next {
            Ok(Order::Light(mut level)) => {
                // Of several quick taps only the last matters.
                while let Ok(command) = commands.try_recv() {
                    match command {
                        Order::Light(later) => level = later,
                        other => {
                            waiting.push(other);
                            break;
                        }
                    }
                }
                tools.set(POWERD, "flIntensity", level);
            }
            Ok(Order::Wifi(on)) => {
                if on {
                    tools.set("com.lab126.cmd", "wirelessEnable", 1);
                    tools.set(WIFID, "enable", 1);
                    joining = Some(Instant::now());
                } else {
                    joining = None;
                    tools.wifi_off(post);
                }
            }
            Ok(Order::Sleep) => tools.set(POWERD, "powerButton", 1),
            Err(RecvTimeoutError::Timeout) => {
                let state = tools.wifi();
                let over = joining.is_some_and(|at| at.elapsed() >= JOINING);
                let state = match state {
                    Some(state @ Wifi::Connected { .. }) => state,
                    _ if !over => continue,
                    Some(Wifi::NoKnownNetwork) => Wifi::NoKnownNetwork,
                    _ => Wifi::Failed,
                };
                joining = None;
                post.send(Report::done(state));
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

pub struct QuickPanel {
    panel: Panel,
    screen: ScreenSize,
    drawn: Retained,
    nodes: Vec<Node>,
    commands: Option<Sender<Order>>,
    /// The next drawing is of what the Kindle said late.
    late: bool,
}

pub fn open(context: &mut Context) -> QuickPanel {
    let tools = context.shared.tools.clone().unwrap_or_default();
    open_with(context, tools)
}

pub fn open_with(context: &mut Context, tools: Tools) -> QuickPanel {
    let shape = context.metrics.screen;
    let settings = &context.shared.settings;
    let (at, charge) = match context.shared.fixed {
        Some(fixed) => (fixed.time, fixed.battery),
        None => (now(), battery()),
    };
    let (time, date) = clock_and_date(at, settings);
    let (percent, charging) = charge.unwrap_or((0, false));
    let night = if settings.night_mode {
        Toggle::On
    } else {
        Toggle::Off
    };
    if context.shared.ssh_may_run() {
        context.shared.ssh_refresh();
    }
    let ssh = context
        .shared
        .ssh
        .as_ref()
        .map(|_| context.shared.ssh_panel());
    let (commands, received) = mpsc::channel();
    let post = context.shared.post.clone();
    let changes = context.shared.changes;
    // The Wi-Fi is asked beside the light: neither waits for the other.
    tools.check_wifi(&post, changes);
    let started = std::thread::Builder::new()
        .name("panel".into())
        .stack_size(THREAD_STACK)
        .spawn(move || serve(&tools, &received, &post, changes));
    QuickPanel {
        panel: Panel {
            time,
            date,
            battery: u8::try_from(percent.min(100)).unwrap_or(100),
            charging,
            night,
            // What was last known; the check behind changes what differs.
            wifi: context.shared.wifi_state.unwrap_or(if context.shared.wifi {
                CONNECTED
            } else {
                Wifi::Unknown
            }),
            light: Light {
                level: context.shared.light,
                max: LIGHT_MAX,
            },
            usb: Some(Toggle::Off),
            ssh,
            ..Panel::default()
        },
        screen: ScreenSize::new(shape.width, shape.height, shape.dpi),
        drawn: Retained::default(),
        nodes: Vec::new(),
        commands: started.is_ok().then_some(commands),
        late: false,
    }
}

impl QuickPanel {
    fn render(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let (panel, screen, drawn) = (&self.panel, self.screen, &mut self.drawn);
        let (nodes, damage) = draw_with_ui(canvas, context.fonts, |canvas, fonts| {
            let nodes = quick::panel(screen, fonts, panel);
            let damage = drawn.render(screen, canvas, fonts, &(), nodes.clone(), Ink::Normal);
            (nodes, damage)
        });
        self.nodes = nodes;
        damage
            .into_iter()
            .map(|d| Rect::new(d.area.x, d.area.y, d.area.w, d.area.h))
            .collect()
    }

    fn tell(&self, command: Order) {
        if let Some(commands) = &self.commands {
            // The thread only ends when this end is dropped.
            let _ = commands.send(command);
        }
    }

    fn set_light(&mut self, level: i32, shared: &mut Shared) -> ScreenRequest {
        let level = stepped(0, level);
        if self.panel.light.level == Some(level) {
            return ScreenRequest::Nothing;
        }
        self.panel.light.level = Some(level);
        shared.light_set(level);
        self.tell(Order::Light(level));
        ScreenRequest::Update(Refresh::Partial)
    }

    fn act(&mut self, tap: Tap, context: &mut Context) -> ScreenRequest {
        match tap {
            Tap::Close => ScreenRequest::Back,
            Tap::Wifi => {
                let on = match self.panel.wifi {
                    Wifi::Off | Wifi::NoKnownNetwork | Wifi::Failed => true,
                    Wifi::Connected { .. } | Wifi::Connecting | Wifi::TurningOn => false,
                    // Not known yet, or already stopping.
                    Wifi::Unknown | Wifi::TurningOff => return ScreenRequest::Nothing,
                };
                context.shared.wifi_chosen(on, self.panel.wifi);
                self.panel.wifi = if on {
                    Wifi::TurningOn
                } else {
                    Wifi::TurningOff
                };
                context.shared.changes += 1;
                self.tell(Order::Wifi(on));
                ScreenRequest::Update(Refresh::Partial)
            }
            Tap::Night => {
                let on = !context.shared.settings.night_mode;
                context.shared.settings.night_mode = on;
                context.shared.save_settings();
                self.panel.night = if on { Toggle::On } else { Toggle::Off };
                ScreenRequest::Redraw(Refresh::Full)
            }
            Tap::Light(level) => self.set_light(i32::from(level), context.shared),
            Tap::LightStep(step) => match self.panel.light.level {
                Some(level) => {
                    let level = i32::from(level) + i32::from(step);
                    self.set_light(level, context.shared)
                }
                None => ScreenRequest::Nothing,
            },
            Tap::Sleep => {
                self.tell(Order::Sleep);
                // It stays on the screen until the sleep picture covers it.
                context.shared.sleep_asked = true;
                ScreenRequest::Nothing
            }
            Tap::Settings => registry::open(ScreenName::Settings, context)
                .map_or(ScreenRequest::Nothing, ScreenRequest::Replace),
            Tap::Usb => ScreenRequest::Replace(settings::open_at(context, ScreenId::Usb)),
            Tap::Ssh => match context.shared.ssh_tapped() {
                PanelTap::Done => {
                    self.panel.ssh = Some(context.shared.ssh_panel());
                    ScreenRequest::Update(Refresh::Fast)
                }
                PanelTap::ShowPage => {
                    ScreenRequest::Replace(settings::open_at(context, ScreenId::Ssh))
                }
            },
            // Not shown, or nothing to do.
            Tap::Warm(_) | Tap::WarmStep(_) | Tap::ClearNotice(_) | Tap::ClearAll | Tap::Inside => {
                ScreenRequest::Nothing
            }
        }
    }
}

impl Screen for QuickPanel {
    /// A held finger on Wi-Fi opens its page.
    fn hold(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        match quick::hit(&self.nodes, x, y) {
            Some(Tap::Wifi) => registry::open(ScreenName::Wifi, context)
                .map_or(ScreenRequest::Nothing, ScreenRequest::Replace),
            _ => ScreenRequest::Nothing,
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        // What was drawn before is no longer on this canvas.
        self.drawn = Retained::default();
        self.render(canvas, context);
    }

    fn area(&self, _: &ScreenMetrics) -> Option<Rect> {
        let height = quick::height(self.screen, &self.panel);
        Some(Rect::new(0, 0, self.screen.width, height))
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let areas = self.render(canvas, context);
        if !std::mem::take(&mut self.late) {
            return areas;
        }
        // One refresh for all that a late answer changes.
        let right = areas.iter().map(|a| a.x + a.w).max().unwrap_or(0);
        let bottom = areas.iter().map(|a| a.y + a.h).max().unwrap_or(0);
        let whole = areas
            .iter()
            .map(|a| (a.x, a.y))
            .reduce(|(x, y), (i, j)| (x.min(i), y.min(j)));
        whole
            .map(|(x, y)| Rect::new(x, y, right - x, bottom - y))
            .into_iter()
            .collect()
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        match quick::hit(&self.nodes, x, y) {
            Some(tap) => self.act(tap, context),
            None => ScreenRequest::Back,
        }
    }

    /// The light's bar follows where the finger is let go.
    fn slide(
        &mut self,
        from: (i32, i32),
        to: (i32, i32),
        context: &mut Context,
    ) -> Option<ScreenRequest> {
        match quick::hit(&self.nodes, from.0, from.1) {
            Some(Tap::Light(_)) => Some(self.tap(to.0, from.1, context)),
            _ => None,
        }
    }

    fn swipe(&mut self, dy: i32, _: &mut Context) -> ScreenRequest {
        if dy < 0 {
            ScreenRequest::Back
        } else {
            ScreenRequest::Nothing
        }
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        if event.is::<WorkerAnswered>() && self.panel.ssh.is_some() {
            self.panel.ssh = Some(context.shared.ssh_panel());
            return ScreenRequest::Update(Refresh::Partial);
        }
        let Some(report) = event.downcast_ref::<Report>() else {
            return ScreenRequest::Nothing;
        };
        // Asked before something was chosen here: it is old news.
        if !context.shared.accepts(report) {
            return ScreenRequest::Nothing;
        }
        if let Some(wifi) = report.wifi {
            self.panel.wifi = wifi;
        }
        if let Some(level) = report.light {
            self.panel.light.level = Some(level.min(LIGHT_MAX));
        }
        self.late = true;
        ScreenRequest::Update(Refresh::Partial)
    }

    fn is_quick_panel(&self) -> bool {
        true
    }
}
