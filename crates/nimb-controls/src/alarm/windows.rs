//! A thread pool timer. It takes a moment in system time, which goes on while the computer sleeps,
//! and needs no thread of its own.

use std::{
    ffi::c_void,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use windows::Win32::{
    Foundation::FILETIME,
    System::Threading::{
        CloseThreadpoolTimer, CreateThreadpoolTimer, PTP_CALLBACK_INSTANCE, PTP_TIMER,
        SetThreadpoolTimer,
    },
};

use crate::{Result, com::os, registry::Registry};

/// Lets the system wake up once for several timers, in milliseconds.
const LEEWAY: u32 = 100;
/// From 1601 to 1970 in units of 100 ns, the unit of `FILETIME`.
const UNIX_START: u64 = 116_444_736_000_000_000;

static ALARMS: Registry<dyn Fn() + Send + Sync> = Registry::new();

pub(super) struct Backend {
    id: usize,
    timer: PTP_TIMER,
}

impl Backend {
    pub(super) fn new(at: SystemTime, ring: Box<dyn Fn() + Send + Sync>) -> Result<Self> {
        let id = ALARMS.insert(Arc::from(ring));
        // SAFETY: the context is only a number, and the default environment needs no pointer.
        let timer = unsafe { CreateThreadpoolTimer(Some(rang), Some(id as *mut c_void), None) };
        let timer = timer.map_err(|error| {
            ALARMS.remove(id);
            os("CreateThreadpoolTimer")(error)
        })?;
        let since = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() / 100;
        let due = UNIX_START.saturating_add(u64::try_from(since).unwrap_or(u64::MAX));
        // A negative number would mean a delay instead of a moment.
        let due = due.min(i64::MAX as u64);
        let due = FILETIME { dwLowDateTime: due as u32, dwHighDateTime: (due >> 32) as u32 };
        // SAFETY: the timer was just created, and `due` outlives the call.
        unsafe { SetThreadpoolTimer(timer, Some(&due), 0, Some(LEEWAY)) };
        Ok(Self { id, timer })
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        ALARMS.remove(self.id);
        // SAFETY: the timer is closed once. A callback that is running keeps it alive until it
        // returns, and a late one finds no entry.
        unsafe {
            SetThreadpoolTimer(self.timer, None, 0, None);
            CloseThreadpoolTimer(self.timer);
        }
    }
}

unsafe extern "system" fn rang(_: PTP_CALLBACK_INSTANCE, context: *mut c_void, _: PTP_TIMER) {
    if let Some(ring) = ALARMS.get(context as usize) {
        ring();
    }
}
