//! The quick panel, over whatever is open: Wi-Fi, night, the light, sleep and
//! the settings. It opens with what is known at once; the Kindle is asked and
//! told on a thread of its own, which ends soon after the panel closes.

use std::any::Any;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use ui::draw::{Refresh as Ink, Retained};
use ui::quick::{self, Light, Panel, Tap, Toggle, Wifi};
use ui::widgets::{Look, Node};

use crate::canvas::{Canvas, Rect};
use crate::layout::Layout;
use crate::screens::settings::{battery, clock_and_date, now};
use crate::screens::{Context, Outcome, Place, Post, Refresh, Screen, registry};

/// The brightest the Paperwhite 4's light goes.
const LIGHT_MAX: u8 = 24;
const PATIENCE: Duration = Duration::from_secs(5);
/// How long joining a network is waited for.
const JOINING: Duration = Duration::from_secs(20);
const POWERD: &str = "com.lab126.powerd";
const WIFID: &str = "com.lab126.wifid";

/// The programs that read and set the Kindle's properties.
#[derive(Clone, Debug)]
pub struct Tools {
    pub get: PathBuf,
    pub set: PathBuf,
}

impl Default for Tools {
    fn default() -> Self {
        Tools {
            get: "lipc-get-prop".into(),
            set: "lipc-set-prop".into(),
        }
    }
}

enum Order {
    Wifi(bool),
    Light(u8),
    Sleep,
}

/// What the Kindle said.
#[derive(Clone, Copy, Default)]
struct Report {
    wifi: Option<Wifi>,
    light: Option<u8>,
}

impl Tools {
    /// A command's output, if it ends well and in time.
    fn run(&self, program: &PathBuf, arguments: &[&str]) -> Option<String> {
        let mut child = Command::new(program)
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => return None,
                Ok(None) if started.elapsed() < PATIENCE => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        let output = child.wait_with_output().ok()?;
        Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    fn get(&self, service: &str, property: &str) -> Option<String> {
        self.run(&self.get, &[service, property])
    }

    fn set(&self, service: &str, property: &str, value: u8) {
        // One that fails shows in what is read back.
        let value = value.to_string();
        self.run(&self.set, &["-i", service, property, &value]);
    }

    fn wifi(&self) -> Option<Wifi> {
        if self.get(WIFID, "enable")? != "1" {
            return Some(Wifi::Off);
        }
        Some(match self.get("com.lab126.wifid", "cmState")?.as_str() {
            "CONNECTED" => Wifi::Connected {
                bars: 3,
                no_internet: false,
            },
            "PENDING" | "CONNECTING" => Wifi::Connecting,
            _ => Wifi::NoKnownNetwork,
        })
    }

    fn light(&self) -> Option<u8> {
        self.get(POWERD, "flIntensity")?.parse().ok()
    }
}

/// Does what the panel asks until it is closed.
fn serve(tools: &Tools, commands: &Receiver<Order>, post: &Post) {
    post.send(Report {
        wifi: tools.wifi(),
        light: tools.light(),
    });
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
                    tools.set(WIFID, "enable", 0);
                    tools.set("com.lab126.cmd", "wirelessEnable", 0);
                    joining = None;
                    post.send(Report {
                        wifi: tools.wifi().or(Some(Wifi::Failed)),
                        light: None,
                    });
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
                post.send(Report {
                    wifi: Some(state),
                    light: None,
                });
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

pub struct QuickPanel {
    panel: Panel,
    look: Look,
    drawn: Retained,
    nodes: Vec<Node>,
    commands: Option<Sender<Order>>,
}

pub fn open(context: &mut Context) -> QuickPanel {
    open_with(context, Tools::default())
}

pub fn open_with(context: &mut Context, tools: Tools) -> QuickPanel {
    let key = context.layout.key;
    let settings = &context.shared.settings;
    let (time, date) = clock_and_date(now(), settings);
    let (percent, charging) = battery().unwrap_or((0, false));
    let night = if settings.night_mode {
        Toggle::On
    } else {
        Toggle::Off
    };
    let (commands, received) = mpsc::channel();
    let post = context.shared.post.clone();
    let started = std::thread::Builder::new()
        .name("panel".into())
        .stack_size(128 << 10)
        .spawn(move || serve(&tools, &received, &post));
    QuickPanel {
        panel: Panel {
            time,
            date,
            battery: u8::try_from(percent.min(100)).unwrap_or(100),
            charging,
            night,
            wifi: if context.shared.wifi {
                Wifi::Connected {
                    bars: 3,
                    no_internet: false,
                }
            } else {
                Wifi::Unknown
            },
            light: Light {
                level: None,
                max: LIGHT_MAX,
            },
            ..Panel::default()
        },
        look: Look::new(key.width, key.height, key.dpi),
        drawn: Retained::default(),
        nodes: Vec::new(),
        commands: started.is_ok().then_some(commands),
    }
}

impl QuickPanel {
    fn render(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let (panel, look, drawn) = (&self.panel, self.look, &mut self.drawn);
        let result = context.shared.with_ui(canvas, |canvas, fonts| {
            let nodes = quick::panel(look, fonts, panel);
            let damage = drawn.render(look, canvas, fonts, &(), nodes.clone(), Ink::Normal);
            (nodes, damage)
        });
        let Some((nodes, damage)) = result else {
            return Vec::new();
        };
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

    fn set_light(&mut self, level: i32) -> Outcome {
        let level = level.clamp(0, i32::from(LIGHT_MAX)) as u8;
        if self.panel.light.level == Some(level) {
            return Outcome::Nothing;
        }
        self.panel.light.level = Some(level);
        self.tell(Order::Light(level));
        Outcome::Update(Refresh::Fast)
    }

    fn act(&mut self, tap: Tap, context: &mut Context) -> Outcome {
        match tap {
            Tap::Close => Outcome::Back,
            Tap::Wifi => {
                let on = match self.panel.wifi {
                    Wifi::Off | Wifi::NoKnownNetwork | Wifi::Failed => true,
                    Wifi::Connected { .. } | Wifi::Connecting | Wifi::TurningOn => false,
                    // Not known yet, or already stopping.
                    Wifi::Unknown | Wifi::TurningOff => return Outcome::Nothing,
                };
                self.panel.wifi = if on {
                    Wifi::TurningOn
                } else {
                    Wifi::TurningOff
                };
                self.tell(Order::Wifi(on));
                Outcome::Update(Refresh::Fast)
            }
            Tap::Night => {
                let on = !context.shared.settings.night_mode;
                context.shared.settings.night_mode = on;
                context.shared.save_settings();
                self.panel.night = if on { Toggle::On } else { Toggle::Off };
                Outcome::Redraw(Refresh::Full)
            }
            Tap::Light(level) => self.set_light(i32::from(level)),
            Tap::LightStep(step) => match self.panel.light.level {
                Some(level) => self.set_light(i32::from(level) + i32::from(step)),
                None => Outcome::Nothing,
            },
            Tap::Sleep => {
                self.tell(Order::Sleep);
                Outcome::Back
            }
            Tap::Settings => {
                registry::open(Place::Settings, context).map_or(Outcome::Nothing, Outcome::Replace)
            }
            // Not shown, or nothing to do.
            Tap::Warm(_)
            | Tap::WarmStep(_)
            | Tap::Ssh
            | Tap::Usb
            | Tap::ClearNotice(_)
            | Tap::ClearAll
            | Tap::Inside => Outcome::Nothing,
        }
    }
}

impl Screen for QuickPanel {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        // What was drawn before is no longer on this canvas.
        self.drawn = Retained::default();
        self.render(canvas, context);
    }

    fn area(&self, _: &Layout) -> Option<Rect> {
        let height = quick::height(self.look, &self.panel);
        Some(Rect::new(0, 0, self.look.width, height))
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        self.render(canvas, context)
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        match quick::hit(&self.nodes, x, y) {
            Some(tap) => self.act(tap, context),
            None => Outcome::Back,
        }
    }

    /// The light's bar follows where the finger is let go.
    fn slide(
        &mut self,
        from: (i32, i32),
        to: (i32, i32),
        context: &mut Context,
    ) -> Option<Outcome> {
        match quick::hit(&self.nodes, from.0, from.1) {
            Some(Tap::Light(_)) => Some(self.tap(to.0, from.1, context)),
            _ => None,
        }
    }

    fn swipe(&mut self, dy: i32, _: &mut Context) -> Outcome {
        if dy < 0 {
            Outcome::Back
        } else {
            Outcome::Nothing
        }
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> Outcome {
        let Some(report) = event.downcast_ref::<Report>() else {
            return Outcome::Nothing;
        };
        if let Some(wifi) = report.wifi {
            self.panel.wifi = wifi;
            context.shared.wifi = matches!(wifi, Wifi::Connected { .. });
        }
        // A level chosen since is newer than one read.
        if let Some(level) = report.light
            && self.panel.light.level.is_none()
        {
            self.panel.light.level = Some(level.min(LIGHT_MAX));
        }
        Outcome::Update(Refresh::Partial)
    }

    fn is_quick_panel(&self) -> bool {
        true
    }
}
