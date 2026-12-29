//! The quick panel's state and what its taps do: what is known when it opens,
//! the thread that asks and tells the Kindle, and the lights' steps.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use ui::quick::{Light, Panel, Toggle, Wifi};

use crate::clock::{clock_and_date, now};
use crate::device::events::Post;
use crate::device::hardware::{CONNECTED, POWERD, Report, Tools, WIFID, battery};
use crate::device::light::LIGHT_MAX;
use crate::device::model::Lights;
use crate::screens::Shared;

/// The stack of a thread that only starts programs.
const THREAD_STACK: usize = 128 << 10;
/// How long joining a network is waited for.
const JOINING: Duration = Duration::from_secs(20);

/// How often a network that is being joined is looked at.
const LOOK: Duration = Duration::from_secs(1);

/// Whether a tap on the Wi-Fi switches it on or off; nothing while it is not
/// known yet, or already stopping.
fn wifi_after_tap(wifi: Wifi) -> Option<bool> {
    match wifi {
        Wifi::Off | Wifi::NoKnownNetwork | Wifi::Failed => Some(true),
        Wifi::Connected { .. } | Wifi::Connecting | Wifi::TurningOn => Some(false),
        Wifi::Unknown | Wifi::TurningOff => None,
    }
}

/// The level `steps` brighter, or dimmer for fewer than none.
pub(crate) fn stepped(level: u8, steps: i32) -> u8 {
    i32::from(level)
        .saturating_add(steps)
        .clamp(0, i32::from(LIGHT_MAX)) as u8
}

pub(crate) enum Order {
    Wifi(bool),
    Sleep,
}

fn night(on: bool) -> Toggle {
    if on { Toggle::On } else { Toggle::Off }
}

/// A light's bar at this level.
fn bar(level: Option<u8>) -> Light {
    Light {
        level,
        max: LIGHT_MAX,
    }
}

/// The panel as it opens, with what is known at once, and the way to the thread
/// that asks and tells the Kindle; it ends once this is dropped.
pub(crate) fn opened(shared: &mut Shared, tools: Tools) -> (Panel, Option<Sender<Order>>) {
    let (at, charge) = match shared.fixed {
        Some(fixed) => (fixed.time, fixed.battery),
        None => (now(), battery()),
    };
    let (time, date) = clock_and_date(at, &shared.settings);
    let (percent, charging) = charge.unwrap_or((0, false));
    if shared.ssh_may_run() {
        shared.ssh_refresh();
    }
    let ssh = shared.ssh.as_ref().map(|_| shared.ssh_panel());
    let (commands, received) = mpsc::channel();
    let post = shared.post.clone();
    // The Wi-Fi is asked beside the light: neither waits for the other.
    tools.check_wifi(&post, shared.changes);
    shared.ask_light();
    let started = std::thread::Builder::new()
        .name("panel".into())
        .stack_size(THREAD_STACK)
        .spawn(move || serve(&tools, &received, &post));
    let panel = Panel {
        time,
        date,
        battery: percent.min(crate::PERCENT) as u8,
        charging,
        night: night(shared.settings.night_mode),
        // What was last known; the check behind changes what differs.
        wifi: shared.wifi_state.unwrap_or(if shared.wifi {
            CONNECTED
        } else {
            Wifi::Unknown
        }),
        light: (shared.lights != Lights::None).then(|| bar(shared.light)),
        warm: (shared.lights == Lights::Warm).then(|| bar(shared.warm)),
        usb: Some(Toggle::Off),
        ssh,
        ..Panel::default()
    };
    (panel, started.is_ok().then_some(commands))
}

/// Switches the Wi-Fi the other way, and says what to tell the Kindle.
pub(crate) fn wifi_tapped(panel: &mut Panel, shared: &mut Shared) -> Option<Order> {
    let on = wifi_after_tap(panel.wifi)?;
    shared.wifi_chosen(on, panel.wifi);
    panel.wifi = if on {
        Wifi::TurningOn
    } else {
        Wifi::TurningOff
    };
    shared.changes += 1;
    Some(Order::Wifi(on))
}

pub(crate) fn night_tapped(panel: &mut Panel, shared: &mut Shared) {
    let on = !shared.settings.night_mode;
    shared.settings.night_mode = on;
    shared.save_settings();
    panel.night = night(on);
}

/// Sets the light as near to `level` as it goes. False if it is there already.
pub(crate) fn light_to(panel: &mut Panel, shared: &mut Shared, level: i32) -> bool {
    let level = stepped(0, level);
    if !moved(panel.light.as_mut(), level) {
        return false;
    }
    shared.light_set(level);
    true
}

/// The same for the warmth.
pub(crate) fn warm_to(panel: &mut Panel, shared: &mut Shared, level: i32) -> bool {
    let level = stepped(0, level);
    if !moved(panel.warm.as_mut(), level) {
        return false;
    }
    shared.warm_set(level);
    true
}

/// Takes a bar to `level`. False if there is none, or it is there already.
fn moved(bar: Option<&mut Light>, level: u8) -> bool {
    let Some(bar) = bar.filter(|bar| bar.level != Some(level)) else {
        return false;
    };
    bar.level = Some(level);
    true
}

/// Takes in what the Kindle said. False for an answer asked before something
/// was chosen here, which is old news.
pub(crate) fn answered(panel: &mut Panel, shared: &Shared, report: &Report) -> bool {
    if !shared.accepts(report) {
        return false;
    }
    if let Some(wifi) = report.wifi {
        panel.wifi = wifi;
    }
    if let Some(light) = panel.light.as_mut().filter(|_| report.light.is_some()) {
        light.level = shared.light;
    }
    if let Some(warm) = panel.warm.as_mut().filter(|_| report.warm.is_some()) {
        warm.level = shared.warm;
    }
    true
}

/// Does what the panel asks until it is closed.
fn serve(tools: &Tools, commands: &Receiver<Order>, post: &Post) {
    // Set while a network is being joined.
    let mut joining: Option<Instant> = None;
    loop {
        let next = if joining.is_some() {
            commands.recv_timeout(LOOK)
        } else {
            commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match next {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::Sources;

    #[test]
    fn a_tap_turns_the_wifi_the_other_way() {
        assert_eq!(wifi_after_tap(Wifi::Off), Some(true));
        assert_eq!(wifi_after_tap(Wifi::Failed), Some(true));
        assert_eq!(wifi_after_tap(Wifi::Connecting), Some(false));
        assert_eq!(wifi_after_tap(Wifi::Unknown), None);
        assert_eq!(wifi_after_tap(Wifi::TurningOff), None);
    }

    #[test]
    fn a_tap_on_wifi_is_counted_so_that_older_answers_are_dropped() {
        let mut shared = Shared::default();
        let mut panel = Panel {
            wifi: Wifi::Off,
            ..Panel::default()
        };
        let old = Report {
            wifi: Some(Wifi::Off),
            asked: Some(shared.changes),
            light: None,
            warm: None,
        };
        assert!(matches!(
            wifi_tapped(&mut panel, &mut shared),
            Some(Order::Wifi(true))
        ));
        assert!(!answered(&mut panel, &shared, &old));
        assert_eq!(panel.wifi, Wifi::TurningOn);
        assert!(wifi_tapped(&mut panel, &mut shared).is_some());
        assert!(wifi_tapped(&mut panel, &mut shared).is_none(), "stopping");
    }

    #[test]
    fn a_warmth_answer_older_than_a_choice_is_not_taken() {
        let mut shared = Shared::new(Sources::default());
        shared.lights = Lights::Warm;
        shared.tools = Some(Tools {
            get: "/usr/bin/false".into(),
            set: "/usr/bin/true".into(),
            ..Tools::default()
        });
        let mut panel = Panel {
            warm: Some(bar(Some(3))),
            ..Panel::default()
        };
        let old = Report {
            wifi: None,
            light: None,
            warm: Some(3),
            asked: Some(shared.changes),
        };
        assert!(warm_to(&mut panel, &mut shared, 9));
        shared.note(&old);
        assert!(!answered(&mut panel, &shared, &old));
        assert_eq!(shared.warm, Some(9));
        assert_eq!(panel.warm, Some(bar(Some(9))));
    }

    #[test]
    fn there_is_a_bar_only_for_a_light_that_is_there() {
        for (lights, light, warm) in [
            (Lights::None, false, false),
            (Lights::White, true, false),
            (Lights::Warm, true, true),
        ] {
            let mut shared = Shared::new(Sources::default());
            shared.lights = lights;
            let tools = Tools {
                get: "/usr/bin/false".into(),
                set: "/usr/bin/false".into(),
                ..Tools::default()
            };
            let (panel, _commands) = opened(&mut shared, tools);
            assert_eq!(
                (panel.light.is_some(), panel.warm.is_some()),
                (light, warm),
                "{lights:?}"
            );
        }
    }

    #[test]
    fn the_light_stays_within_its_steps() {
        assert_eq!(stepped(3, 2), 5);
        assert_eq!(stepped(1, -5), 0);
        assert_eq!(stepped(LIGHT_MAX, 1), LIGHT_MAX);
    }
}
