//! One queue of work for each service. A thread runs while there is work and
//! ends with it; jobs of one service run one at a time, in order.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

/// Called, from any thread, when there is something new to take.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// What a running job looks at to know it should stop.
pub trait Token: Clone + Default + Send + Sync + 'static {
    fn stop(&self) {}
}

/// For work that is not interrupted: writing what was read or marked.
impl Token for () {}

impl Token for kashkol_lookup::Cancel {
    fn stop(&self) {
        self.cancel();
    }
}

impl Token for kashkol_wiki::Cancel {
    fn stop(&self) {
        self.cancel();
    }
}

#[derive(Default)]
struct Stop<T> {
    skip: AtomicBool,
    token: T,
}

impl<T: Token> Stop<T> {
    fn stop(&self) {
        self.skip.store(true, Ordering::SeqCst);
        self.token.stop();
    }
}

/// The answer of a job. Dropping it does not stop the job.
pub struct Task<R, T: Token> {
    answer: Receiver<R>,
    stop: Arc<Stop<T>>,
}

impl<R, T: Token> Task<R, T> {
    /// The answer, if it has come. It is given once.
    pub fn try_take(&self) -> Option<R> {
        self.answer.try_recv().ok()
    }

    /// `None` if the job was cancelled before it started.
    pub fn wait(self) -> Option<R> {
        self.answer.recv().ok()
    }

    /// A job not yet started never runs; a running one is told to stop.
    pub fn cancel(&self) {
        self.stop.stop();
    }
}

/// What a lane works on.
pub trait State: Send + 'static {
    /// What jobs are given.
    type Target;
    type Token: Token;

    /// Makes the target on first use.
    fn target(&mut self) -> &mut Self::Target;

    /// Writes what is unsaved and frees what can be made again.
    fn release(&mut self) -> Result<(), String>;

    /// As [`State::release`], and nothing is left open.
    fn close(&mut self) -> Result<(), String> {
        self.release()
    }
}

type Job<S> = Box<dyn FnOnce(&mut S) + Send>;
type Queued<S> = (Option<Arc<Stop<<S as State>::Token>>>, Job<S>);

struct Queue<S: State> {
    jobs: VecDeque<Queued<S>>,
    current: Option<Arc<Stop<S::Token>>>,
    running: bool,
}

struct Inner<S: State> {
    queue: Mutex<Queue<S>>,
    state: Mutex<S>,
    wake: Wake,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn drain<S: State>(inner: &Inner<S>) {
    loop {
        let job = {
            let mut queue = lock(&inner.queue);
            let Some((stop, job)) = queue.jobs.pop_front() else {
                queue.running = false;
                queue.current = None;
                return;
            };
            queue.current = stop;
            job
        };
        job(&mut lock(&inner.state));
        (inner.wake)();
    }
}

/// The way to one service.
pub struct Lane<S: State> {
    inner: Arc<Inner<S>>,
}

impl<S: State> Lane<S> {
    pub(crate) fn new(state: S, wake: Wake) -> Self {
        let queue = Queue {
            jobs: VecDeque::new(),
            current: None,
            running: false,
        };
        Self {
            inner: Arc::new(Inner {
                queue: Mutex::new(queue),
                state: Mutex::new(state),
                wake,
            }),
        }
    }

    /// Whether a job is running or waits.
    pub fn busy(&self) -> bool {
        lock(&self.inner.queue).running
    }

    /// Queues `job`, which runs off the caller's thread.
    pub fn run<R: Send + 'static>(
        &self,
        job: impl FnOnce(&mut S::Target, &S::Token) -> R + Send + 'static,
    ) -> Task<R, S::Token> {
        let stop = Arc::<Stop<S::Token>>::default();
        let (send, answer) = sync_channel(1);
        let own = Arc::clone(&stop);
        self.push(
            Some(Arc::clone(&stop)),
            Box::new(move |state: &mut S| {
                if !own.skip.load(Ordering::SeqCst) {
                    let _ = send.send(job(state.target(), &own.token));
                }
            }),
        );
        Task { answer, stop }
    }

    fn push(&self, stop: Option<Arc<Stop<S::Token>>>, job: Job<S>) {
        let mut queue = lock(&self.inner.queue);
        queue.jobs.push_back((stop, job));
        if queue.running {
            return;
        }
        queue.running = true;
        drop(queue);
        let inner = Arc::clone(&self.inner);
        if thread::Builder::new().spawn(move || drain(&inner)).is_err() {
            // No memory for a thread: late is better than never
            drain(&self.inner);
        }
    }

    /// Stops all that was asked for and has not finished.
    pub(crate) fn cancel_all(&self) {
        let queue = lock(&self.inner.queue);
        let waiting = queue.jobs.iter().filter_map(|(stop, _)| stop.as_ref());
        for stop in queue.current.iter().chain(waiting) {
            stop.stop();
        }
    }

    /// Releases or closes after the jobs already queued, and waits for it.
    pub(crate) fn end(&self, close: bool) -> Result<(), String> {
        let (send, answer) = sync_channel(1);
        self.push(
            None,
            Box::new(move |state: &mut S| {
                let _ = send.send(if close {
                    state.close()
                } else {
                    state.release()
                });
            }),
        );
        answer.recv().unwrap_or(Ok(()))
    }
}
