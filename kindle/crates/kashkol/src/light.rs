//! The front light, set and asked for on one thread. In one line behind each
//! other, a question never overtakes a level still on its way, whose old value
//! would then be taken for the present one.

use std::sync::mpsc::{self, Receiver, Sender};

use crate::screens::Post;
use crate::screens::hardware::{POWERD, Tools};

/// The stack of a thread that only starts programs.
const THREAD_STACK: usize = 128 << 10;

enum Order {
    Set(u8),
    /// Asked after so many choices made here: see [`Shared::accepts`].
    ///
    /// [`Shared::accepts`]: crate::screens::Shared::accepts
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
            tools.set(POWERD, "flIntensity", level);
        }
        if let Some(changes) = asked {
            tools.report_light(post, changes);
        }
    }
}
