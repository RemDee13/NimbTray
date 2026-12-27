//! Lets go of a disk, as the button in the file manager does it.

use std::{cell::RefCell, path::Path};

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2_foundation::{
    NSError, NSFileManager, NSFileManagerUnmountBusyError, NSFileManagerUnmountOptions,
};

use super::drag::file_url;
use crate::Ejected;

type Waiting = (u64, Box<dyn FnOnce(Ejected)>);

thread_local! {
    /// Who waits for an answer. The answer comes on any thread and cannot carry them along.
    static WAITING: RefCell<(u64, Vec<Waiting>)> = const { RefCell::new((0, Vec::new())) };
}

pub const EJECTS: bool = true;

/// Writes what is not written yet, which can take a while, and calls back on this thread.
/// `device` also lets go of the other disks on the same device, so it can be pulled out.
pub fn eject(path: &Path, device: bool, on_answer: impl FnOnce(Ejected) + 'static) {
    let id = WAITING.with_borrow_mut(|(last, waiting)| {
        *last += 1;
        waiting.push((*last, Box::new(on_answer)));
        *last
    });
    let mut options = NSFileManagerUnmountOptions::WithoutUI;
    if device {
        options |= NSFileManagerUnmountOptions::AllPartitionsAndEjectDisk;
    }
    let answer = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: the system passes nothing or an error that lives during the call.
        let answer = match unsafe { error.as_ref() } {
            None => Ejected::Done,
            Some(error) if error.code() == NSFileManagerUnmountBusyError => Ejected::Busy,
            Some(_) => Ejected::Failed,
        };
        DispatchQueue::main().exec_async(move || tell(id, answer));
    });
    let files = NSFileManager::defaultManager();
    // SAFETY: the block holds only a number, so it may run on any thread.
    unsafe {
        files.unmountVolumeAtURL_options_completionHandler(&file_url(path), options, &answer);
    }
}

fn tell(id: u64, answer: Ejected) {
    let on_answer = WAITING.with_borrow_mut(|(_, waiting)| {
        let index = waiting.iter().position(|(waiting, _)| *waiting == id)?;
        Some(waiting.swap_remove(index).1)
    });
    if let Some(on_answer) = on_answer {
        on_answer(answer);
    }
}
