//! The quick panel, over whatever is open: Wi-Fi, night, the lights, sleep and
//! the settings. It opens with what is known at once; the Kindle is asked and
//! told on a thread of its own, which ends soon after the panel closes.

use std::any::Any;
use std::sync::mpsc::Sender;

use ui::draw::{Refresh as Ink, Retained};
use ui::quick::{self, Panel, Tap};
use ui::screens::ScreenId;
use ui::widgets::{Node, ScreenSize};

use crate::canvas::{Canvas, Rect};
use crate::device::hardware::Report;
use crate::device::hardware::Tools;
use crate::device::refresh::Refresh;
use crate::layout::ScreenMetrics;
pub(crate) use crate::quick_panel::stepped;
use crate::quick_panel::{Order, answered, light_to, night_tapped, opened, warm_to, wifi_tapped};
use crate::screens::settings;
use crate::screens::ssh::PanelTap;
use crate::screens::{
    Context, Screen, ScreenName, ScreenRequest, Shared, WorkerAnswered, draw_with_ui, registry,
};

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
    let (panel, commands) = opened(context.shared, tools);
    QuickPanel {
        panel,
        screen: ScreenSize::new(shape.width, shape.height, shape.dpi),
        drawn: Retained::default(),
        nodes: Vec::new(),
        commands,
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
        if light_to(&mut self.panel, shared, level) {
            ScreenRequest::Update(Refresh::Partial)
        } else {
            ScreenRequest::Nothing
        }
    }

    fn set_warm(&mut self, level: i32, shared: &mut Shared) -> ScreenRequest {
        if warm_to(&mut self.panel, shared, level) {
            ScreenRequest::Update(Refresh::Partial)
        } else {
            ScreenRequest::Nothing
        }
    }

    fn act(&mut self, tap: Tap, context: &mut Context) -> ScreenRequest {
        match tap {
            Tap::Close => ScreenRequest::Back,
            Tap::Wifi => {
                let Some(order) = wifi_tapped(&mut self.panel, context.shared) else {
                    return ScreenRequest::Nothing;
                };
                self.tell(order);
                ScreenRequest::Update(Refresh::Partial)
            }
            Tap::Night => {
                night_tapped(&mut self.panel, context.shared);
                ScreenRequest::Redraw(Refresh::Full)
            }
            Tap::Light(level) => self.set_light(i32::from(level), context.shared),
            Tap::LightStep(step) => match self.panel.light.and_then(|light| light.level) {
                Some(level) => {
                    let level = i32::from(level) + i32::from(step);
                    self.set_light(level, context.shared)
                }
                None => ScreenRequest::Nothing,
            },
            Tap::Warm(level) => self.set_warm(i32::from(level), context.shared),
            Tap::WarmStep(step) => match self.panel.warm.and_then(|warm| warm.level) {
                Some(level) => {
                    let level = i32::from(level) + i32::from(step);
                    self.set_warm(level, context.shared)
                }
                None => ScreenRequest::Nothing,
            },
            Tap::LightSwitch => match context.shared.light_switched() {
                Some(level) => self.set_light(level.into(), context.shared),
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
            Tap::ClearNotice(_) | Tap::ClearAll | Tap::Inside => ScreenRequest::Nothing,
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

    /// A light's bar goes to where the finger is.
    fn slide(
        &mut self,
        from: (i32, i32),
        to: (i32, i32),
        context: &mut Context,
    ) -> Option<ScreenRequest> {
        match quick::hit(&self.nodes, from.0, from.1) {
            Some(Tap::Light(_) | Tap::Warm(_)) => Some(self.tap(to.0, from.1, context)),
            _ => None,
        }
    }

    fn follow(
        &mut self,
        from: (i32, i32),
        to: (i32, i32),
        context: &mut Context,
    ) -> Option<ScreenRequest> {
        self.slide(from, to, context)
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
        if !answered(&mut self.panel, context.shared, report) {
            return ScreenRequest::Nothing;
        }
        self.late = true;
        ScreenRequest::Update(Refresh::Partial)
    }

    fn is_quick_panel(&self) -> bool {
        true
    }
}
