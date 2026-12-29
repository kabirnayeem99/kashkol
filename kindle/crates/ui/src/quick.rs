//! The quick panel: round buttons, the light, the notices.
//!
//! It holds no state. The app fills a [`Panel`], asks [`height`] what part of
//! the screen it takes (from the top, full width), draws [`panel`]'s nodes with
//! a [`Retained`](crate::draw::Retained) over the pixels already there, and
//! asks [`hit`] what a tap meant. A state that changes redraws only its own
//! button, or its own light bar and number. Closing is the app's: it copies its
//! pixels back and drops the `Retained`.
//!
//! In night mode the screen is inverted by hardware, this with it.

use crate::canvas::{BLACK, PALE, Rect, WHITE};
use crate::icons::{self, Icon};
use crate::size::{self, line};
use crate::text::Fonts;
use crate::widgets::{Act, Kind, Node, ScreenSize, StatusBar};

/// The most notices shown.
pub const NOTICES: usize = 5;

/// From this many notices there is one link to clear them all.
const CLEAR_ALL_FROM: i32 = 3;
/// Room between the panel's sides and what it holds.
const MARGIN: i32 = size::MARGIN;
const BORDER: i32 = line::RULE;
/// The line between the panel's parts and the room around it.
const RULE: i32 = 3;
const GAP: i32 = size::space::S;
/// The status line, the row of buttons and the rows under it: a light, a
/// notice and the handle.
const STATUS_HIGH: i32 = 100;
const BUTTONS_HIGH: i32 = 192;
const ROW: i32 = size::height::TOUCH;
/// The row with the link to clear the notices, and the link's width.
const CLEAR_HIGH: i32 = 100;
const CLEAR_WIDE: i32 = 166;
/// A button: the width of its circle, how far down it starts, how high it is
/// with its word, and its word.
const BUTTON_SLOT: i32 = 130;
const BUTTON_TOP: i32 = 112;
const BUTTON_HIGH: i32 = 164;
const BUTTON_PX: i32 = 32;
/// Where the line under the buttons lies.
const BUTTONS_RULE: i32 = 292;
/// A notice: between its icon and words, its words, and its cross, which
/// reaches into the margin.
const NOTICE_GAP: i32 = 26;
const NOTICE_PX: i32 = size::text::BODY;
const CROSS_LEFT: i32 = 70;
const CROSS_WIDE: i32 = 100;
const CROSS_ICON: i32 = 40;
const WORDS_GAP: i32 = 10;
/// A light's line: its number, the minus and plus, and the room beside the bar.
const NUMBER_WIDE: i32 = 50;
const NUMBER_PX: i32 = size::text::MINOR;
const STEP_WIDE: i32 = 100;
const BAR_GAP: i32 = 9;
/// A light's bar is drawn in thousandths.
const WHOLE: u32 = 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wifi {
    #[default]
    Unknown,
    Off,
    TurningOn,
    Connecting,
    Connected {
        bars: u8,
        no_internet: bool,
    },
    NoKnownNetwork,
    Failed,
    TurningOff,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Toggle {
    #[default]
    Unknown,
    Off,
    On,
    Busy,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Light {
    /// Not known yet: the bar is empty.
    pub level: Option<u8>,
    pub max: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeIcon {
    Battery,
    Books,
    Downloaded,
    Info,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub icon: NoticeIcon,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    pub time: String,
    pub date: String,
    pub battery: u8,
    pub charging: bool,
    pub wifi: Wifi,
    pub night: Toggle,
    /// None where there is no front light: no row.
    pub light: Option<Light>,
    /// None where there is no warm light: no row.
    pub warm: Option<Light>,
    /// None leaves the button out, and the row spreads over the rest.
    pub ssh: Option<Toggle>,
    pub usb: Option<Toggle>,
    pub notices: Vec<Notice>,
}

/// What a tap on the panel asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    /// The arrow at the bottom.
    Close,
    Wifi,
    Night,
    /// To this level, from where on the bar the finger lifted.
    Light(u8),
    LightStep(i8),
    /// The light off, or on again as bright as it was.
    LightSwitch,
    Warm(u8),
    WarmStep(i8),
    Sleep,
    Settings,
    Ssh,
    Usb,
    ClearNotice(usize),
    ClearAll,
    /// The panel's background: nothing to do.
    Inside,
}

/// How far down the panel reaches. It depends only on which lights there are
/// and on the number of notices, not on any state.
pub fn height(screen_size: ScreenSize, panel: &Panel) -> i32 {
    let s = |v| screen_size.s(v);
    let count = panel.notices.len().min(NOTICES) as i32;
    let notices = if count == 0 {
        0
    } else {
        s(RULE)
            + count * s(ROW)
            + if count >= CLEAR_ALL_FROM {
                s(CLEAR_HIGH)
            } else {
                0
            }
    };
    let lights = panel.light.iter().chain(&panel.warm).count() as i32 * s(ROW);
    // Status, buttons, rule, handle, border.
    let top = s(STATUS_HIGH) + s(BUTTONS_HIGH) + s(RULE) + s(GAP);
    let foot = s(GAP) + s(ROW) + s(BORDER);
    let fixed = top + foot;
    (fixed + lights + notices).min(screen_size.height)
}

fn act(node: Node, tap: Tap) -> Node {
    node.act(Act::Quick(tap))
}

fn words(text: &str, px: i32) -> Kind {
    Kind::Text {
        text: text.into(),
        px,
        bold: false,
        centred: false,
        lines: 1,
    }
}

struct Button {
    icon: &'static icons::Shape,
    label: &'static str,
    /// Filled black, its label bold.
    on: bool,
    /// The state is not known.
    faint: bool,
    tap: Tap,
}

fn wifi_button(wifi: Wifi) -> Button {
    let (icon, label, on) = match wifi {
        Wifi::Unknown => (&icons::WIFI, "Wi-Fi", false),
        Wifi::Off => (&icons::WIFIOFF, "Wi-Fi", false),
        Wifi::TurningOn => (&icons::WIFICON, "Starting…", false),
        Wifi::Connecting => (&icons::WIFICON, "Connecting…", false),
        Wifi::Connected {
            no_internet: true, ..
        } => (&icons::NONET, "No internet", true),
        Wifi::Connected { bars, .. } => (wifi_bars(bars), "Wi-Fi", true),
        Wifi::NoKnownNetwork => (&icons::WIFIOFF, "No network", false),
        Wifi::Failed => (&icons::NONET, "Failed", false),
        Wifi::TurningOff => (&icons::WIFICON, "Stopping…", false),
    };
    Button {
        icon,
        label,
        on,
        faint: wifi == Wifi::Unknown,
        tap: Tap::Wifi,
    }
}

fn wifi_bars(bars: u8) -> &'static icons::Shape {
    match bars {
        0 | 1 => &icons::WIFI1,
        2 => &icons::WIFI2,
        _ => &icons::WIFI,
    }
}

/// A switch's button: its icon off and on, its name, and what it says while
/// busy.
fn switch(
    state: Toggle,
    (off, on): (&'static icons::Shape, &'static icons::Shape),
    name: &'static str,
    busy: &'static str,
    tap: Tap,
) -> Button {
    Button {
        icon: if state == Toggle::On { on } else { off },
        label: match state {
            Toggle::Busy => busy,
            Toggle::Failed => "Failed",
            _ => name,
        },
        on: state == Toggle::On,
        faint: matches!(state, Toggle::Unknown | Toggle::Busy),
        tap,
    }
}

/// The panel's nodes.
pub fn panel(screen_size: ScreenSize, fonts: &mut Fonts, panel: &Panel) -> Vec<Node> {
    let s = |v| screen_size.s(v);
    let (width, tall) = (screen_size.width, height(screen_size, panel));
    let border = s(BORDER).max(1);
    let margin = s(MARGIN);
    let inner = width - 2 * margin;
    let mut nodes = vec![
        act(
            Node::new(Rect::new(0, 0, width, tall), Kind::Fill(WHITE)),
            Tap::Inside,
        ),
        Node::new(
            Rect::new(0, tall - border, width, border),
            Kind::Fill(BLACK),
        ),
    ];
    let wifi = wifi_button(panel.wifi);
    let status = StatusBar {
        time: panel.time.clone(),
        date: Some(panel.date.clone()),
        wifi: Icon(wifi.icon),
        battery: format!("{}%", panel.battery),
        battery_icon: icons::battery(panel.battery.into(), panel.charging),
    };
    nodes.push(Node::new(
        Rect::new(0, 0, width, s(STATUS_HIGH)),
        Kind::Status(status),
    ));

    let night = switch(
        panel.night,
        (&icons::NIGHTOFF, &icons::NIGHTON),
        "Night",
        "Night…",
        Tap::Night,
    );
    let ssh = panel.ssh.map(|state| {
        let pictures = (&icons::SSHOFF, &icons::SSHON);
        switch(state, pictures, "SSH", "Starting…", Tap::Ssh)
    });
    let usb = panel
        .usb
        .map(|state| switch(state, (&icons::USB, &icons::USB), "USB", "USB…", Tap::Usb));
    let plain = |icon, label, tap| Button {
        icon,
        label,
        on: false,
        faint: false,
        tap,
    };
    let buttons: Vec<Button> = [Some(wifi), Some(night), ssh, usb]
        .into_iter()
        .flatten()
        .chain([
            plain(&icons::POWER, "Sleep", Tap::Sleep),
            plain(&icons::SETTINGS, "Settings", Tap::Settings),
        ])
        .collect();
    // The first and last circles keep to the margins, the rest spread evenly.
    let (slot, y) = (s(BUTTON_SLOT), s(BUTTON_TOP));
    let steps = (buttons.len() as i32 - 1).max(1);
    for (i, button) in buttons.into_iter().enumerate() {
        let centre = margin + slot / 2 + (inner - slot) * i as i32 / steps;
        // A long word under a button runs on to the sides of its circle.
        let style = screen_size.text(BUTTON_PX).bold();
        let word = fonts.single(button.label, style).width.ceil() as i32 + 2;
        let wide = word.max(slot).min(2 * centre).min(2 * (width - centre));
        let kind = Kind::Quick {
            icon: Icon(button.icon),
            label: button.label,
            on: button.on,
            faint: button.faint,
        };
        let area = Rect::new(centre - wide / 2, y, wide, s(BUTTON_HIGH));
        nodes.push(act(Node::new(area, kind), button.tap));
    }

    let rule = |y: i32| {
        Node::new(
            Rect::new(margin, y, inner, s(RULE).max(1)),
            Kind::Fill(PALE),
        )
    };
    nodes.push(rule(s(BUTTONS_RULE)));
    let mut y = s(BUTTONS_RULE) + s(RULE) + s(GAP);
    let lights = [
        panel.light.map(|light| (light, false)),
        panel.warm.map(|warm| (warm, true)),
    ];
    for (light, warm) in lights.into_iter().flatten() {
        light_line(screen_size, fonts, &mut nodes, y, light, warm);
        y += s(ROW);
    }
    y += s(GAP);

    let count = panel.notices.len().min(NOTICES);
    if count > 0 {
        nodes.push(rule(y));
        y += s(RULE);
    }
    y = notice_rows(screen_size, &mut nodes, y, &panel.notices);
    if count as i32 >= CLEAR_ALL_FROM {
        let wide = s(CLEAR_WIDE);
        let area = Rect::new(width - margin - wide, y, wide, s(CLEAR_HIGH));
        let link = Node::new(area, Kind::Link("Clear all".into()));
        nodes.push(act(link, Tap::ClearAll));
    }

    let handle = Rect::new(0, tall - border - s(ROW), width, s(ROW));
    let kind = Kind::Handle { up: true };
    nodes.push(act(Node::new(handle, kind), Tap::Close));
    nodes
}

/// A row for each notice shown, from `y` down. Says where they end.
fn notice_rows(
    screen_size: ScreenSize,
    nodes: &mut Vec<Node>,
    mut y: i32,
    notices: &[Notice],
) -> i32 {
    let s = |v| screen_size.s(v);
    let (width, margin) = (screen_size.width, s(MARGIN));
    let (row, side) = (s(ROW), s(size::icon::CONTROL));
    for (i, notice) in notices.iter().take(NOTICES).enumerate() {
        let icon = match notice.icon {
            NoticeIcon::Battery => &icons::BATTERY_WARNING,
            NoticeIcon::Books => &icons::BOOKS,
            NoticeIcon::Downloaded => &icons::DLDONE,
            NoticeIcon::Info => &icons::INFO,
        };
        let picture = Rect::new(margin, y, side, row);
        nodes.push(Node::new(picture, Kind::Icon(Icon(icon), side)));
        let x = margin + side + s(NOTICE_GAP);
        let cross = Rect::new(width - margin - s(CROSS_LEFT), y, s(CROSS_WIDE), row);
        let text = Rect::new(x, y, cross.x - s(WORDS_GAP) - x, row);
        nodes.push(Node::new(text, words(&notice.text, NOTICE_PX)));
        let kind = Kind::Icon(Icon(&icons::CLOSE), s(CROSS_ICON));
        nodes.push(act(Node::new(cross, kind), Tap::ClearNotice(i)));
        y += row;
    }
    y
}

/// A light or its warmth on one line: the picture, minus, the bar, plus and the
/// number.
fn light_line(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    nodes: &mut Vec<Node>,
    y: i32,
    light: Light,
    warm: bool,
) {
    let s = |v| screen_size.s(v);
    let (margin, side, tall) = (s(MARGIN), s(size::icon::CONTROL), s(ROW));
    let max = light.max.max(1);
    let level = light.level.map(|l| l.min(max));
    let shown = i64::from(level.unwrap_or(max / 2));
    let icon = if warm {
        icons::warmth(shown, max.into())
    } else {
        icons::light(shown, max.into())
    };
    let picture = Rect::new(margin, y, side, tall);
    if !warm {
        // From the panel's side up to the minus: wide enough for a finger.
        let around = Rect::new(0, y, picture.right(), tall);
        nodes.push(act(Node::new(around, Kind::Fill(WHITE)), Tap::LightSwitch));
    }
    nodes.push(Node::new(picture, Kind::Icon(icon, side)));
    let step = |by: i8| {
        if warm {
            Tap::WarmStep(by)
        } else {
            Tap::LightStep(by)
        }
    };
    let number_wide = s(NUMBER_WIDE);
    let number = Rect::new(
        screen_size.width - margin - number_wide,
        y,
        number_wide,
        tall,
    );
    let step_wide = s(STEP_WIDE);
    let minus = Rect::new(picture.right(), y, step_wide, tall);
    let plus = Rect::new(number.x - step_wide, y, step_wide, tall);
    for (area, icon, by) in [(minus, &icons::MINUS, -1), (plus, &icons::PLUS, 1)] {
        let node = Node::new(area, Kind::Icon(Icon(icon), side));
        nodes.push(act(node, step(by)));
    }
    let x = minus.right() + s(BAR_GAP);
    let bar = Rect::new(x, y, plus.x - s(BAR_GAP) - x, tall);
    let at = level.map(|l| (u32::from(l) * WHOLE / u32::from(max)) as u16);
    let kind = Kind::Position {
        at,
        chapters: [].as_slice().into(),
        rtl: false,
    };
    // Where on it, `hit` finds out from the finger.
    let tap = if warm {
        Tap::Warm(max)
    } else {
        Tap::Light(max)
    };
    nodes.push(act(Node::new(bar, kind), tap));
    let digits = level.map_or_else(|| "…".into(), |l| l.to_string());
    let wide = fonts
        .single(&digits, screen_size.text(NUMBER_PX))
        .width
        .ceil() as i32
        + 1;
    // Kept to the right edge, and as tall as its words only.
    let wide = wide.min(number.w);
    let text = Rect::new(number.right() - wide, number.y, wide, number.h);
    nodes.push(Node::new(text, words(&digits, NUMBER_PX)));
}

/// The level at `x` on a bar.
pub(crate) fn along(bar: Rect, x: i32, max: u8) -> u8 {
    let span = i64::from((bar.w - 1).max(1));
    let at = i64::from(x - bar.x).clamp(0, span);
    ((at * i64::from(max) + span / 2) / span) as u8
}

/// What a tap at (`x`, `y`) asks for; none outside the panel.
pub fn hit(nodes: &[Node], x: i32, y: i32) -> Option<Tap> {
    nodes.iter().rev().find_map(|node| match node.act {
        Some(Act::Quick(tap)) if node.area.contains(x, y) => Some(match (tap, &node.kind) {
            (Tap::Light(max), Kind::Position { .. }) => Tap::Light(along(node.area, x, max)),
            (Tap::Warm(max), Kind::Position { .. }) => Tap::Warm(along(node.area, x, max)),
            (tap, _) => tap,
        }),
        _ => None,
    })
}
