//! COM set-up for the worker threads.

use std::marker::PhantomData;

use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

use crate::{Error, Result};

/// Keeps COM ready on the current thread. Store it as the last field, so that
/// the interfaces next to it are released first.
pub(crate) struct Com {
    /// Must be dropped on the thread that created it.
    _not_send: PhantomData<*const ()>,
}

impl Com {
    /// Our worker threads pump no messages, so they use the multithreaded apartment.
    pub(crate) fn new() -> Result<Self> {
        // SAFETY: balanced by `CoUninitialize` in `drop`, on the same thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().map_err(os("CoInitializeEx"))?;
        Ok(Self { _not_send: PhantomData })
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: `new` succeeded on this thread.
        unsafe { CoUninitialize() };
    }
}

/// Converts the error of the named call.
pub(crate) fn os(call: &'static str) -> impl Fn(windows_core::Error) -> Error {
    move |error| Error::Os { call, code: error.code().0 }
}
