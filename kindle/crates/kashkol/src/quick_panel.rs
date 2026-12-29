//! What the quick panel asks of the Kindle: the thread that does it, and the
//! light's steps.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use ui::quick::Wifi;

use crate::hardware::{POWERD, Report, Tools, WIFID};
use crate::screens::Post;

/// The stack of a thread that only starts programs.
pub(crate) const THREAD_STACK: usize = 128 << 10;
/// The brightest the Paperwhite 4's light goes.
pub(crate) const LIGHT_MAX: u8 = 24;
/// How long joining a network is waited for.
const JOINING: Duration = Duration::from_secs(20);

/// How often a network that is being joined is looked at.
const LOOK: Duration = Duration::from_secs(1);

/// Whether a tap on the Wi-Fi switches it on or off; nothing while it is not
/// known yet, or already stopping.
pub(crate) fn wifi_after_tap(wifi: Wifi) -> Option<bool> {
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

/// Does what the panel asks until it is closed.
pub(crate) fn serve(tools: &Tools, commands: &Receiver<Order>, post: &Post) {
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

    #[test]
    fn a_tap_turns_the_wifi_the_other_way() {
        assert_eq!(wifi_after_tap(Wifi::Off), Some(true));
        assert_eq!(wifi_after_tap(Wifi::Failed), Some(true));
        assert_eq!(wifi_after_tap(Wifi::Connecting), Some(false));
        assert_eq!(wifi_after_tap(Wifi::Unknown), None);
        assert_eq!(wifi_after_tap(Wifi::TurningOff), None);
    }

    #[test]
    fn the_light_stays_within_its_steps() {
        assert_eq!(stepped(3, 2), 5);
        assert_eq!(stepped(1, -5), 0);
        assert_eq!(stepped(LIGHT_MAX, 1), LIGHT_MAX);
    }
}
