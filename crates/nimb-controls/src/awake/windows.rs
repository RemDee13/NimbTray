//! `SetThreadExecutionState` belongs to the thread that calls it and ends with
//! that thread. The guard can be moved between threads, so it owns a thread that
//! sets the state, sleeps, and clears the state.

use nimb_core::support::Support;
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, EXECUTION_STATE,
    SetThreadExecutionState,
};

use super::Scope;
use crate::{Error, Result, worker::Worker};

pub(super) fn support() -> Support {
    Support::Full
}

pub(super) struct Backend {
    /// Dropping it wakes the thread, which then clears the state and ends.
    _worker: Worker<State>,
}

impl Backend {
    pub(super) fn new(scope: Scope) -> Result<Self> {
        let flags = match scope {
            Scope::System => ES_SYSTEM_REQUIRED,
            Scope::Display => ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
        };
        Ok(Self { _worker: Worker::spawn("nimbtray-awake", move |_| State::new(flags))? })
    }
}

/// The execution state of the worker thread.
struct State;

impl State {
    fn new(flags: EXECUTION_STATE) -> Result<Self> {
        // SAFETY: the call takes only flags.
        let previous = unsafe { SetThreadExecutionState(ES_CONTINUOUS | flags) };
        // The previous state of a thread always has a bit set. Zero means failure.
        if previous.0 == 0 {
            let code = windows_core::Error::from_thread().code().0;
            return Err(Error::Os { call: "SetThreadExecutionState", code });
        }
        Ok(Self)
    }
}

impl Drop for State {
    fn drop(&mut self) {
        // SAFETY: the call takes only flags. The worker drops its state on its own thread.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}
