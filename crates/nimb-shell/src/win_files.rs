//! The windows of the system for choosing a file.
//!
//! They return only when the user has decided, so each gets a short-lived thread. The answer comes
//! back to the thread of the interface.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    thread,
};

use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::Shell::{
            FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileDialog,
            SIGDN_FILESYSPATH,
        },
    },
    core::{HSTRING, Result},
};

type OnChosen = Box<dyn Fn(PathBuf)>;

thread_local! {
    /// Whoever asked last. An earlier window that is still open answers to nobody.
    static ASKED: RefCell<(u64, Option<OnChosen>)> = const { RefCell::new((0, None)) };
}

/// What the window is for.
enum Wish {
    File,
    Folder,
    /// Of a new file with this name.
    Place(String),
}

pub fn choose_file(on_chosen: impl Fn(PathBuf) + 'static) {
    ask(Wish::File, Box::new(on_chosen));
}

pub fn choose_folder(on_chosen: impl Fn(PathBuf) + 'static) {
    ask(Wish::Folder, Box::new(on_chosen));
}

pub fn save_file(name: &str, on_chosen: impl Fn(PathBuf) + 'static) {
    ask(Wish::Place(name.to_owned()), Box::new(on_chosen));
}

fn ask(wish: Wish, on_chosen: OnChosen) {
    let number = ASKED.with_borrow_mut(|(number, asked)| {
        *number += 1;
        *asked = Some(on_chosen);
        *number
    });
    let work = move || {
        let chosen = show(&wish);
        // Fails only when the event loop has ended.
        let _ = slint::invoke_from_event_loop(move || {
            let on_chosen =
                ASKED.with_borrow_mut(
                    |(latest, asked)| {
                        if *latest == number { asked.take() } else { None }
                    },
                );
            if let (Some(on_chosen), Some(path)) = (on_chosen, chosen) {
                on_chosen(path);
            }
        });
    };
    if let Err(error) = thread::Builder::new().name("nimb-files".into()).spawn(work) {
        nimb_core::log_error!("cannot open the window for files: {error}");
    }
}

fn show(wish: &Wish) -> Option<PathBuf> {
    // SAFETY: this thread is new, and it leaves COM below, after its last object is gone.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok().ok()?;
    let chosen = pick(wish);
    // SAFETY: belongs to the successful call above.
    unsafe { CoUninitialize() };
    // Also an error when the user cancels.
    chosen.ok()
}

fn pick(wish: &Wish) -> Result<PathBuf> {
    let class = if let Wish::Place(_) = wish { &FileSaveDialog } else { &FileOpenDialog };
    let kind = if let Wish::Folder = wish { FOS_PICKFOLDERS } else { FOS_FORCEFILESYSTEM };
    // SAFETY: COM is ready on this thread. Every string lives longer than the call that gets it,
    // and the path is copied before its memory is given back.
    unsafe {
        let dialog: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | kind)?;
        if let Wish::Place(name) = wish {
            dialog.SetFileName(&HSTRING::from(name))?;
            // Otherwise a name that the user types would have no ending.
            if let Some(ending) = Path::new(name).extension() {
                dialog.SetDefaultExtension(&HSTRING::from(ending))?;
            }
        }
        dialog.Show(None)?;
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let chosen = path.to_string();
        CoTaskMemFree(Some(path.as_ptr().cast()));
        Ok(chosen?.into())
    }
}
