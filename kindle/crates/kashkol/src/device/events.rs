//! What comes into the app, and the way to send it from another thread. It
//! knows nothing of what a message holds.

use std::any::Any;
use std::sync::mpsc::Sender;

use crate::device::touch::Gesture;

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Touch(Gesture),
    /// A page button was pressed: on, or back.
    PageButton {
        forward: bool,
    },
    Sleep,
    Wake,
    /// The book list has been read.
    Listed,
    /// The touchscreen can no longer be read.
    InputLost,
    /// A result for the screens.
    Message(Message),
    /// The desktop script has ended.
    Quit,
}

impl Event {
    /// Whether the reader did it: by a finger or a button.
    pub fn is_input(&self) -> bool {
        matches!(self, Event::Touch(_) | Event::PageButton { .. })
    }
}

/// A result from another thread, given to the screens.
pub struct Message(pub Box<dyn Any + Send>);

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Message")
    }
}

/// No two messages are the same.
impl PartialEq for Message {
    fn eq(&self, _: &Message) -> bool {
        false
    }
}

impl Eq for Message {}

/// Sends results from any thread to the event loop.
#[derive(Clone, Default)]
pub struct Post(Option<Sender<Event>>);

impl Post {
    pub fn new(events: Sender<Event>) -> Post {
        Post(Some(events))
    }

    /// Whether there is anyone to send to.
    pub fn is_set(&self) -> bool {
        self.0.is_some()
    }

    pub fn send<T: Any + Send>(&self, result: T) {
        if let Some(events) = &self.0 {
            // Nobody is left to tell once the app has ended.
            let _ = events.send(Event::Message(Message(Box::new(result))));
        }
    }
}
