//! File system events. The system keeps them for whole folders, so this costs nothing until
//! something is written.

use std::{
    ffi::{c_char, c_void},
    path::PathBuf,
    ptr::NonNull,
    sync::Arc,
};

use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use objc2_core_foundation::{CFArray, CFString};

use super::OnChange;

/// Seconds during which further changes are reported together.
const LATENCY: f64 = 3.0;
/// `kFSEventStreamEventIdSinceNow`
const SINCE_NOW: u64 = u64::MAX;
/// `kFSEventStreamCreateFlagNoDefer`: the first change after a pause is reported at once.
const NO_DEFER: u32 = 2;

#[repr(C)]
struct Stream {
    _opaque: [u8; 0],
}

#[repr(C)]
struct Context {
    version: isize,
    info: *mut c_void,
    retain: Option<extern "C" fn(*const c_void) -> *const c_void>,
    release: Option<unsafe extern "C" fn(*const c_void)>,
    describe: Option<extern "C" fn(*const c_void) -> *const c_void>,
}

type Callback = unsafe extern "C" fn(
    *const Stream,
    *mut c_void,
    usize,
    *mut *const c_char,
    *const u32,
    *const u64,
);

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventStreamCreate(
        allocator: *const c_void,
        callback: Callback,
        context: *const Context,
        paths: &CFArray<CFString>,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> *mut Stream;
    fn FSEventStreamSetDispatchQueue(stream: *mut Stream, queue: &DispatchQueue);
    fn FSEventStreamStart(stream: *mut Stream) -> u8;
    fn FSEventStreamStop(stream: *mut Stream);
    fn FSEventStreamInvalidate(stream: *mut Stream);
    fn FSEventStreamRelease(stream: *mut Stream);
}

pub(super) struct Watch {
    stream: NonNull<Stream>,
    queue: DispatchRetained<DispatchQueue>,
    started: bool,
}

/// One stream for all folders. A folder that does not exist yet is reported when it appears.
pub(super) fn watch(folders: &[PathBuf], on_change: &OnChange) -> Vec<Watch> {
    let paths: Vec<_> =
        folders.iter().filter_map(|folder| folder.to_str()).map(CFString::from_str).collect();
    if paths.is_empty() {
        return Vec::new();
    }
    let info = Arc::into_raw(Arc::new(Arc::clone(on_change)));
    let context = Context {
        version: 0,
        info: info.cast_mut().cast(),
        retain: None,
        release: Some(release),
        describe: None,
    };
    // SAFETY: the stream copies the context and the paths. It owns `info` from now on and gives
    // it back through `release`.
    let stream = unsafe {
        FSEventStreamCreate(
            std::ptr::null(),
            changed,
            &raw const context,
            &CFArray::from_retained_objects(&paths),
            SINCE_NOW,
            LATENCY,
            NO_DEFER,
        )
    };
    let Some(stream) = NonNull::new(stream) else {
        // SAFETY: nobody took the pointer, so it is taken back here.
        unsafe { release(info.cast()) };
        return Vec::new();
    };
    let queue = DispatchQueue::new("nimbtray.activity", DispatchQueueAttr::SERIAL);
    // SAFETY: the stream is new. It gets its queue before it starts, as the system demands.
    let started = unsafe {
        FSEventStreamSetDispatchQueue(stream.as_ptr(), &queue);
        FSEventStreamStart(stream.as_ptr()) != 0
    };
    vec![Watch { stream, queue, started }]
}

impl Drop for Watch {
    fn drop(&mut self) {
        struct Ending(NonNull<Stream>);
        // SAFETY: the stream is used by one thread at a time, and the owner waits for this one.
        unsafe impl Send for Ending {}
        let (ending, started) = (Ending(self.stream), self.started);
        // On the queue of the callback, so none is running while the stream goes away.
        self.queue.exec_sync(move || {
            let Ending(stream) = { ending };
            // SAFETY: the stream is ended once, in the order the system demands.
            unsafe {
                if started {
                    FSEventStreamStop(stream.as_ptr());
                }
                FSEventStreamInvalidate(stream.as_ptr());
                FSEventStreamRelease(stream.as_ptr());
            }
        });
    }
}

unsafe extern "C" fn changed(
    _: *const Stream,
    info: *mut c_void,
    _: usize,
    _: *mut *const c_char,
    _: *const u32,
    _: *const u64,
) {
    // SAFETY: `info` is the pointer given to the stream, which is alive during its callback.
    let on_change = unsafe { &*info.cast_const().cast::<OnChange>() };
    on_change();
}

unsafe extern "C" fn release(info: *const c_void) {
    // SAFETY: called once, with the pointer that came from `Arc::into_raw`.
    drop(unsafe { Arc::from_raw(info.cast::<OnChange>()) });
}
