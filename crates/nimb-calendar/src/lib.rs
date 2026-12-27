//! The calendars of the system, and holidays from the network.
//!
//! Nothing here runs by itself. [`Service`] owns one thread while somebody needs the calendars, and
//! that thread only waits for orders and for the note of the system that something has changed.
//! What stands in the calendars belongs to the user: it is never written into a log.

pub mod holidays;
#[cfg(target_os = "macos")]
mod macos;
pub mod samples;
mod service;

use std::sync::Arc;

use nimb_core::calendar::{
    date::{Date, Offset},
    event::{Event, Source, Span},
};

pub use service::{Answer, Order, Service};

/// Whether the calendars of the user can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// The user was never asked. Only [`System::ask`] changes that.
    NotAsked,
    /// Only the user can change it, in the settings of the system.
    Denied,
    Full,
    /// This system has no calendars that we can read.
    Missing,
}

/// Why something could not be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// It was changed or removed in the meantime.
    Gone,
    /// There is no calendar for it, or it takes no changes.
    ReadOnly,
    /// The system said no, and wrote why into the log.
    Failed,
}

/// The way to the calendars. There is one for the system, and one with invented events.
pub trait System: Send + Sync {
    /// Never asks the user.
    fn access(&self) -> Access;
    /// Shows the question of the system. Only a button may call this. `done` comes on any thread.
    fn ask(&self, done: Box<dyn Fn() + Send + Sync>);
    /// Called on the thread that uses it from then on.
    fn open(&self, changed: Box<dyn Fn() + Send + Sync>) -> Box<dyn Store>;
}

/// Open calendars. Everything in here can take a moment.
pub trait Store {
    fn sources(&mut self) -> Vec<Source>;
    /// Everything that touches these days, both ends included, except for the hidden calendars.
    fn events(&mut self, from: Date, to: Date, hidden: &[String]) -> Vec<Event>;
    /// Adds an event without a key, or changes the one with this key. Only what is different from
    /// before is written, so that what we do not know about stays.
    fn save(&mut self, event: &Event, span: Span) -> Result<(), Problem>;
    fn remove(&mut self, key: &str, span: Span) -> Result<(), Problem>;
}

/// The calendars of this system.
pub fn system(offset: Offset) -> Arc<dyn System> {
    #[cfg(target_os = "macos")]
    return Arc::new(macos::Calendars::new(offset));
    #[cfg(not(target_os = "macos"))]
    {
        let _ = offset;
        Arc::new(Nothing)
    }
}

/// Holidays and own days need no access, so the page works without it.
#[cfg(not(target_os = "macos"))]
struct Nothing;

#[cfg(not(target_os = "macos"))]
impl System for Nothing {
    fn access(&self) -> Access {
        Access::Missing
    }

    fn ask(&self, done: Box<dyn Fn() + Send + Sync>) {
        done();
    }

    fn open(&self, _changed: Box<dyn Fn() + Send + Sync>) -> Box<dyn Store> {
        Box::new(Self)
    }
}

#[cfg(not(target_os = "macos"))]
impl Store for Nothing {
    fn sources(&mut self) -> Vec<Source> {
        Vec::new()
    }

    fn events(&mut self, _from: Date, _to: Date, _hidden: &[String]) -> Vec<Event> {
        Vec::new()
    }

    fn save(&mut self, _event: &Event, _span: Span) -> Result<(), Problem> {
        Err(Problem::ReadOnly)
    }

    fn remove(&mut self, _key: &str, _span: Span) -> Result<(), Problem> {
        Err(Problem::ReadOnly)
    }
}
