//! The front light, set and asked for on one thread. In one line behind each
//! other, a question never overtakes a level still on its way, whose old value
//! would then be taken for the present one.

use std::sync::mpsc::{self, Receiver, Sender};

use crate::device::events::Post;
use crate::device::hardware::{LIGHT_PROPERTY, POWERD, Tools};

/// The stack of a thread that only starts programs.
const THREAD_STACK: usize = 128 << 10;

enum Order {
    Set(u8),
    /// Asked after so many choices made here, so that whoever gets the answer
    /// can tell whether a later choice has overtaken it.
    Ask(u32),
}

/// The way to the thread; none if it could not be started, and then the light
/// stays as it is.
pub(crate) struct LightLine(Option<Sender<Order>>);

impl LightLine {
    pub(crate) fn open(tools: Tools, post: Post) -> LightLine {
        let (orders, received) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("light".into())
            .stack_size(THREAD_STACK)
            .spawn(move || serve(&tools, &received, &post));
        LightLine(started.is_ok().then_some(orders))
    }

    pub(crate) fn set(&self, level: u8) {
        self.tell(Order::Set(level));
    }

    pub(crate) fn ask(&self, changes: u32) {
        self.tell(Order::Ask(changes));
    }

    fn tell(&self, order: Order) {
        if let Some(orders) = &self.0 {
            // The thread only ends when this end is dropped.
            let _ = orders.send(order);
        }
    }
}

fn serve(tools: &Tools, orders: &Receiver<Order>, post: &Post) {
    while let Ok(first) = orders.recv() {
        // Of several levels only the last matters, and it goes first.
        let (mut level, mut asked) = (None, None);
        for order in std::iter::once(first).chain(orders.try_iter()) {
            match order {
                Order::Set(to) => level = Some(to),
                Order::Ask(changes) => asked = Some(changes),
            }
        }
        if let Some(level) = level {
            tools.set(POWERD, LIGHT_PROPERTY, level);
        }
        if let Some(changes) = asked {
            tools.report_light(post, changes);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn of_quick_light_taps_only_the_last_is_set() {
        let folder = tempfile::tempdir().expect("a folder");
        let log = folder.path().join("log");
        let set = folder.path().join("set");
        let script = format!("#!/bin/sh\necho \"$4\" >> '{}'\n", log.display());
        std::fs::write(&set, script).expect("a program");
        std::fs::set_permissions(&set, std::fs::Permissions::from_mode(0o755)).expect("to run");
        let tools = Tools {
            get: "/usr/bin/false".into(),
            set,
            link: folder.path().join("link"),
            backlight: folder.path().join("backlight"),
        };
        let (commands, received) = mpsc::channel();
        for level in [3, 4, 9] {
            commands.send(Order::Set(level)).expect("sent");
        }
        drop(commands);
        serve(&tools, &received, &Post::default());
        let set = std::fs::read_to_string(log).expect("the log");
        assert_eq!(set.lines().collect::<Vec<_>>(), ["9"]);
    }
}
