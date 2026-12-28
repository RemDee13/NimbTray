//! Which applications are playing sound. Core Audio announces both a new process and the moment
//! when it starts or stops, so nothing is polled, and none of this needs a permission.

use std::{
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use nimb_core::support::Support;
use objc2_core_audio::{
    AudioObjectID, kAudioHardwarePropertyProcessObjectList, kAudioProcessPropertyBundleID,
    kAudioProcessPropertyDevices, kAudioProcessPropertyIsRunning,
    kAudioProcessPropertyIsRunningInput, kAudioProcessPropertyIsRunningOutput,
    kAudioProcessPropertyPID,
};
use objc2_core_foundation::{CFArray, CFBundle, CFDictionary, CFRetained, CFString, CFType, CFURL};

use super::{Listener, SYSTEM, global, objects, read, read_string};
use crate::{
    Callback, Result,
    audio::{SoundUser, Source},
};

/// There is no announcement of the output alone. One of these two always comes with it.
const ANNOUNCED: [u32; 2] = [kAudioProcessPropertyIsRunning, kAudioProcessPropertyDevices];

pub(in crate::audio) fn support() -> Support {
    Support::Full
}

pub(in crate::audio) struct Backend {
    inner: Arc<Inner>,
    _list: Listener,
}

struct Inner {
    queue: DispatchRetained<DispatchQueue>,
    on_change: Callback<Vec<Source>>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    closed: bool,
    processes: Vec<Process>,
    /// Those that play, the latest one last.
    playing: Vec<AudioObjectID>,
    told: Vec<Source>,
}

struct Process {
    object: AudioObjectID,
    /// Nothing for browsers and services of the system, which also have no listeners.
    source: Option<Source>,
    _listeners: Vec<Listener>,
}

impl Backend {
    pub(in crate::audio) fn new(on_change: Callback<Vec<Source>>) -> Result<Self> {
        let queue = DispatchQueue::new("nimbtray.sources", DispatchQueueAttr::SERIAL);
        let inner = Arc::new(Inner { queue, on_change, state: Mutex::default() });
        let list = inner.listen(
            SYSTEM,
            kAudioHardwarePropertyProcessObjectList,
            Inner::processes_changed,
        )?;
        let first = inner.clone();
        inner.queue.exec_async(move || first.processes_changed());
        Ok(Self { inner, _list: list })
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let processes = {
            let mut state = self.inner.state();
            state.closed = true;
            std::mem::take(&mut state.processes)
        };
        // Removed after the lock is released, in case the system waits for a listener that is
        // running now.
        drop(processes);
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn listen(
        self: &Arc<Self>,
        object: AudioObjectID,
        selector: u32,
        handler: fn(&Arc<Self>),
    ) -> Result<Listener> {
        // A weak reference, because the block is stored inside `self`.
        let inner = Arc::downgrade(self);
        Listener::new(object, global(selector), &self.queue, move || {
            if let Some(inner) = inner.upgrade() {
                handler(&inner);
            }
        })
    }

    /// Follows new processes and forgets those that have ended.
    fn processes_changed(self: &Arc<Self>) {
        let Ok(objects) = objects(global(kAudioHardwarePropertyProcessObjectList)) else { return };
        let known: Vec<_> = self.state().processes.iter().map(|process| process.object).collect();
        let new = objects.iter().filter(|object| !known.contains(object));
        let new: Vec<_> = new.map(|object| self.follow(*object)).collect();
        let gone = {
            let mut state = self.state();
            if state.closed {
                new
            } else {
                state.processes.extend(new);
                let ended = |process: &mut Process| !objects.contains(&process.object);
                state.processes.extract_if(.., ended).collect()
            }
        };
        drop(gone);
        self.sound_changed();
    }

    fn follow(self: &Arc<Self>, object: AudioObjectID) -> Process {
        let source = source(object);
        let listeners = ANNOUNCED
            .into_iter()
            .filter(|_| source.is_some())
            // The process may have ended a moment ago. The list changes again in that case.
            .filter_map(|selector| self.listen(object, selector, Self::sound_changed).ok())
            .collect();
        Process { object, source, _listeners: listeners }
    }

    fn sound_changed(self: &Arc<Self>) {
        let followed: Vec<_> = {
            let state = self.state();
            let sources = state.processes.iter().filter(|process| process.source.is_some());
            sources.map(|process| process.object).collect()
        };
        let playing: Vec<_> = followed.into_iter().filter(|object| plays(*object)).collect();
        let sources = {
            let mut state = self.state();
            state.playing.retain(|object| playing.contains(object));
            for object in playing {
                if !state.playing.contains(&object) {
                    state.playing.push(object);
                }
            }
            let sources: Vec<_> = state
                .playing
                .iter()
                .filter_map(|object| {
                    let process =
                        state.processes.iter().find(|process| process.object == *object)?;
                    process.source.clone()
                })
                .collect();
            if state.closed || state.told == sources {
                return;
            }
            state.told.clone_from(&sources);
            sources
        };
        // Without the lock, so that the callback can drop the handle.
        (self.on_change)(sources);
    }
}

pub(in crate::audio) fn users() -> Vec<SoundUser> {
    let objects = objects(global(kAudioHardwarePropertyProcessObjectList)).unwrap_or_default();
    let user = |object: &AudioObjectID| {
        // Most of them do neither, and one question is enough for that.
        if !is_set(*object, kAudioProcessPropertyIsRunning) {
            return None;
        }
        // SAFETY: the property holds a pid_t.
        let pid = unsafe { read::<i32>(*object, global(kAudioProcessPropertyPID)) }.ok()?;
        let plays = plays(*object);
        let listens = is_set(*object, kAudioProcessPropertyIsRunningInput);
        Some(SoundUser { process: pid.try_into().ok()?, plays, listens })
    };
    objects.iter().filter_map(user).collect()
}

pub(super) fn plays(process: AudioObjectID) -> bool {
    is_set(process, kAudioProcessPropertyIsRunningOutput)
}

/// Only for properties that are yes or no.
fn is_set(process: AudioObjectID, selector: u32) -> bool {
    // SAFETY: these properties hold a UInt32.
    unsafe { read::<u32>(process, global(selector)) }.is_ok_and(|value| value != 0)
}

fn source(process: AudioObjectID) -> Option<Source> {
    // SAFETY: the property holds a pid_t.
    let pid = unsafe { read::<i32>(process, global(kAudioProcessPropertyPID)) }.ok()?;
    if u32::try_from(pid).ok()? == std::process::id() {
        return None;
    }
    let app = application(&executable(pid)?)?;
    // A browser names every song and video to the system. The rest is a page that keeps the sound
    // open and is often silent, and nobody can tell that apart without a permission.
    if opens_web_pages(&app) {
        return None;
    }
    let id = read_string(process, global(kAudioProcessPropertyBundleID)).unwrap_or_default();
    Some(Source { app, id })
}

pub(super) fn executable(pid: i32) -> Option<PathBuf> {
    let mut buffer = [0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is as large as the call is told, and it writes no more than that.
    let length =
        unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    let path = buffer.get(..usize::try_from(length).ok()?).filter(|path| !path.is_empty())?;
    Some(OsStr::from_bytes(path).into())
}

/// The application that the user knows. Browsers play from helpers deep inside of it. Services
/// of the system answer to every sound and are nobody's application.
pub(super) fn application(executable: &Path) -> Option<PathBuf> {
    if executable.starts_with("/System/Library") {
        return None;
    }
    let bundles =
        executable.ancestors().filter(|folder| folder.extension() == Some("app".as_ref()));
    bundles.last().map(Path::to_owned)
}

/// The application says that it opens addresses of the internet.
fn opens_web_pages(app: &Path) -> bool {
    let schemes = || {
        let info = CFBundle::info_dictionary_for_url(CFURL::from_directory_path(app).as_deref())?;
        // SAFETY: the keys of this file are strings.
        let info = unsafe { info.cast_unchecked::<CFString, CFType>() };
        let kinds = info.get(&CFString::from_static_str("CFBundleURLTypes"))?;
        let name = CFString::from_static_str("CFBundleURLSchemes");
        let kinds = list(&kinds)?.into_iter().filter_map(|kind| {
            // SAFETY: as above.
            let kind = unsafe { kind.downcast_ref::<CFDictionary>()?.cast_unchecked() };
            list(&*CFDictionary::<CFString, CFType>::get(kind, &name)?)
        });
        Some(kinds.flatten().collect::<Vec<_>>())
    };
    let is_web = |scheme: &CFType| {
        scheme.downcast_ref::<CFString>().is_some_and(|scheme| scheme.to_string() == "https")
    };
    schemes().is_some_and(|schemes| schemes.iter().any(|scheme| is_web(scheme)))
}

fn list(value: &CFType) -> Option<Vec<CFRetained<CFType>>> {
    // SAFETY: a list of a settings file holds objects.
    let values = unsafe { value.downcast_ref::<CFArray>()?.cast_unchecked::<CFType>() };
    Some(values.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_helper_belongs_to_its_application() {
        let app = |path: &str| application(Path::new(path));
        let browser = "/Applications/Browser.app";
        let helper =
            "Contents/Frameworks/Browser.framework/Helpers/Helper.app/Contents/MacOS/Helper";
        assert_eq!(app(&format!("{browser}/{helper}")), Some(browser.into()));
        assert_eq!(app(&format!("{browser}/Contents/MacOS/Browser")), Some(browser.into()));
        assert_eq!(
            app("/System/Applications/Music.app/Contents/MacOS/Music"),
            Some("/System/Applications/Music.app".into())
        );
        assert_eq!(app("/usr/bin/afplay"), None);
        let service = "/System/Library/CoreServices/Siri.app/Contents/MacOS/Siri";
        assert_eq!(app(service), None);
    }

    #[test]
    fn whoever_uses_the_sound_does_something_with_it() {
        // This one does nothing with it, and the others belong to whoever runs the test.
        let own = std::process::id();
        assert!(users().iter().all(|user| user.process != own && (user.plays || user.listens)));
    }

    #[test]
    fn a_browser_is_known_by_the_addresses_it_opens() {
        let safari =
            ["/Applications/Safari.app", "/System/Cryptexes/App/System/Applications/Safari.app"];
        let safari = safari.map(Path::new).into_iter().find(|app| app.exists());
        assert!(safari.is_none_or(opens_web_pages));
        for other in
            ["/System/Applications/Music.app", "/System/Applications/Messages.app", "/none.app"]
        {
            assert!(!opens_web_pages(Path::new(other)), "{other}");
        }
    }
}
