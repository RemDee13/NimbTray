//! Change notifications, one for each folder. The thread pool waits for them, so no thread of our
//! own is needed.

use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use windows::{
    Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
            FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
        },
        System::Threading::{
            CloseThreadpoolWait, CreateThreadpoolWait, PTP_CALLBACK_INSTANCE, PTP_WAIT,
            SetThreadpoolWait, WaitForThreadpoolWaitCallbacks,
        },
    },
    core::HSTRING,
};

use super::OnChange;

pub(super) struct Watch {
    wait: PTP_WAIT,
    context: *mut Context,
}

struct Context {
    change: HANDLE,
    ending: AtomicBool,
    on_change: OnChange,
}

/// A folder that does not exist cannot be followed and is left out.
pub(super) fn watch(folders: &[PathBuf], on_change: &OnChange) -> Vec<Watch> {
    folders.iter().filter_map(|folder| Watch::new(folder, on_change)).collect()
}

impl Watch {
    fn new(folder: &Path, on_change: &OnChange) -> Option<Self> {
        let news =
            FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
        // SAFETY: the path ends with a zero and lives until the call returns.
        let change =
            unsafe { FindFirstChangeNotificationW(&HSTRING::from(folder.as_os_str()), true, news) }
                .ok()?;
        let context = Box::into_raw(Box::new(Context {
            change,
            ending: AtomicBool::new(false),
            on_change: Arc::clone(on_change),
        }));
        // SAFETY: the context lives until `drop`, which first waits for the last callback.
        match unsafe { CreateThreadpoolWait(Some(changed), Some(context.cast()), None) } {
            Ok(wait) => {
                // SAFETY: both handles were just created.
                unsafe { SetThreadpoolWait(wait, Some(change), None) };
                Some(Self { wait, context })
            }
            Err(_) => {
                // SAFETY: nobody else has the handle or the context.
                unsafe {
                    let _ = FindCloseChangeNotification(change);
                    drop(Box::from_raw(context));
                }
                None
            }
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: a callback that began before `ending` was set can ask for one more, so the
        // second round ends that one. After it nobody uses the handle and the context.
        unsafe {
            (*self.context).ending.store(true, Ordering::SeqCst);
            for _ in 0..2 {
                SetThreadpoolWait(self.wait, None, None);
                WaitForThreadpoolWaitCallbacks(self.wait, true);
            }
            CloseThreadpoolWait(self.wait);
            let context = Box::from_raw(self.context);
            let _ = FindCloseChangeNotification(context.change);
        }
    }
}

unsafe extern "system" fn changed(
    _: PTP_CALLBACK_INSTANCE,
    context: *mut c_void,
    wait: PTP_WAIT,
    _: u32,
) {
    // SAFETY: the context outlives every callback, see `drop`.
    let context = unsafe { &*context.cast_const().cast::<Context>() };
    if context.ending.load(Ordering::SeqCst) {
        return;
    }
    (context.on_change)();
    // SAFETY: the handle is open while `ending` can still be false.
    unsafe {
        if FindNextChangeNotification(context.change).is_ok() {
            SetThreadpoolWait(wait, Some(context.change), None);
        }
    }
}
