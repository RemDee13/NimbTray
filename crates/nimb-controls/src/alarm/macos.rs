//! A dispatch timer on the wall clock. The system sets it again after sleep and when the user
//! changes the time.

use std::time::SystemTime;

use block2::RcBlock;
use dispatch2::{
    _dispatch_source_type_timer, DispatchObject, DispatchQueue, DispatchQueueAttr,
    DispatchRetained, DispatchSource, DispatchTime,
};

use crate::Result;

/// Lets the system wake up once for several timers, in nanoseconds.
const LEEWAY: u64 = 100_000_000;
/// `DISPATCH_TIME_FOREVER` as an interval: the timer does not repeat.
const ONCE: u64 = u64::MAX;

pub(super) struct Backend(DispatchRetained<DispatchSource>);

impl Backend {
    pub(super) fn new(at: SystemTime, ring: Box<dyn Fn() + Send + Sync>) -> Result<Self> {
        let delay = at.duration_since(SystemTime::now()).unwrap_or_default();
        let delay = i64::try_from(delay.as_nanos()).unwrap_or(i64::MAX);
        let queue = DispatchQueue::new("nimbtray.alarm", DispatchQueueAttr::SERIAL);
        let kind = (&raw const _dispatch_source_type_timer).cast_mut();
        // SAFETY: a timer takes no handle, and a mask of zero is an ordinary one.
        let source = unsafe { DispatchSource::new(kind, 0, 0, Some(&queue)) };
        let handler = RcBlock::new(ring);
        // SAFETY: the source copies the block and releases it after it is cancelled. The block
        // may run on any thread, because `ring` is `Send` and `Sync`.
        unsafe { source.set_event_handler_with_block(RcBlock::as_ptr(&handler)) };
        source.set_timer(DispatchTime::WALLTIME_NOW.time(delay), ONCE, LEEWAY);
        source.activate();
        Ok(Self(source))
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
