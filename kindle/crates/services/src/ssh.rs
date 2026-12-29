//! SSH, off until the reader turns it on: KOReader's dropbear, run by Kashkol
//! with keys only. [`Ssh`] is what screens use; it never blocks them.

mod keys;
mod processes;
mod server;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub use keys::{FILE as KEYS_FILE, KeySource, Keys};
pub use processes::Processes;
pub use server::{PID_FILE, Places, Problem, Programs, RULE_NOTE, Server, Status};

use crate::lane::{Lane, State, Wake, lock};

/// What is known now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    /// It is starting or stopping.
    pub busy: bool,
    /// None until it has been asked.
    pub status: Option<Status>,
    /// What went wrong with the last start or stop.
    pub failed: Option<Problem>,
}

impl State for Server {
    type Target = Self;
    type Token = ();

    fn target(&mut self) -> &mut Self {
        self
    }

    /// The server goes on: it is stopped only when asked to.
    fn release(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Default)]
struct Known {
    /// Starts and stops not yet done.
    waiting: u32,
    view: View,
}

/// The way to the server: each order runs on a thread of its own, in turn.
pub struct Ssh {
    lane: Lane<Server>,
    known: Arc<Mutex<Known>>,
    note: PathBuf,
}

impl Ssh {
    /// Touches no file and starts nothing.
    pub fn new(places: Places, programs: Programs, wake: Wake) -> Self {
        Self {
            note: places.run.join(RULE_NOTE),
            lane: Lane::new(Server::new(places, programs), wake),
            known: Arc::default(),
        }
    }

    pub fn view(&self) -> View {
        lock(&self.known).view.clone()
    }

    /// Whether a server may be running: one was asked for, or a port is open.
    pub fn may_run(&self) -> bool {
        let view = self.view();
        view.busy || view.status.is_some_and(|s| s.running) || self.note.exists()
    }

    /// Looks how things stand.
    pub fn refresh(&self) {
        let known = Arc::clone(&self.known);
        drop(self.lane.run(move |server, _| {
            let status = server.status();
            lock(&known).view.status = Some(status);
        }));
    }

    fn order(&self, job: impl FnOnce(&mut Server) -> Result<(), Problem> + Send + 'static) {
        {
            let mut known = lock(&self.known);
            known.waiting += 1;
            known.view.busy = true;
            known.view.failed = None;
        }
        let known = Arc::clone(&self.known);
        drop(self.lane.run(move |server, _| {
            let done = job(server);
            let status = server.status();
            let mut known = lock(&known);
            known.waiting -= 1;
            known.view = View {
                busy: known.waiting > 0,
                status: Some(status),
                failed: done.err(),
            };
        }));
    }

    pub fn start(&self, port: u32) {
        self.order(move |server| server.start(port));
    }

    pub fn stop(&self) {
        self.order(Server::stop);
    }

    /// Waits for what was ordered.
    pub fn wait(&self) {
        let _ = self.lane.end(false);
    }

    /// Stops and waits for it, before sleep or the end of the app. Costs
    /// nothing if there can be no server.
    pub fn stop_now(&self) {
        if self.may_run() {
            self.stop();
            self.wait();
        }
    }
}
