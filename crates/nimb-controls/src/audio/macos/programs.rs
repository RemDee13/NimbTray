//! All programs that play or use the microphone, and what the user wants of them. Core Audio
//! announces each change, so nothing is polled, and to look at them needs no permission. That
//! begins in the engine, with the first program that sounds different.

use std::{
    collections::HashMap,
    ffi::c_void,
    mem::transmute,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use nimb_core::support::Support;
use objc2_core_audio::{
    AudioObjectID, AudioObjectPropertyAddress, kAudioDevicePropertyStreams,
    kAudioHardwarePropertyDefaultOutputDevice, kAudioHardwarePropertyDevices,
    kAudioHardwarePropertyProcessObjectList, kAudioProcessPropertyDevices,
    kAudioProcessPropertyIsRunning, kAudioProcessPropertyIsRunningInput, kAudioProcessPropertyPID,
};
use objc2_core_foundation::{CFBundle, CFString, CFURL};
use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo};

use super::{
    INPUTS, Listener, OUTPUTS, SYSTEM, describe,
    engine::{self, Device, Engine, Want},
    global, list, objects, read,
    sources::{application, executable, plays},
};
use crate::{
    Callback, Result,
    audio::{Program, ProgramChange, ProgramPowers, Wish},
};

/// Before that the sound of a program could not be had in a way that lasts.
const SINCE: NSOperatingSystemVersion =
    NSOperatingSystemVersion { majorVersion: 14, minorVersion: 4, patchVersion: 0 };

pub(in crate::audio) fn support() -> Support {
    if NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(SINCE) && engine::is_possible()
    {
        Support::Full
    } else {
        Support::Unavailable("This needs macOS 14.4 or newer".into())
    }
}

pub(in crate::audio) fn powers() -> ProgramPowers {
    ProgramPowers { louder: true, outputs: true, asks: true, remembers: false }
}

/// A device that also hears would be opened as a whole, and nobody asked for its microphone.
pub(in crate::audio) fn carries(id: &str) -> bool {
    let devices = OUTPUTS.objects().unwrap_or_default();
    let device = devices
        .into_iter()
        .find(|device| describe(*device).is_ok_and(|described| described.id.as_str() == id));
    device.is_some_and(|device| !hears(device))
}

pub(in crate::audio) struct Backend {
    inner: Arc<Inner>,
    /// Listeners on the system object.
    _system: Vec<Listener>,
}

struct Inner {
    queue: DispatchRetained<DispatchQueue>,
    on_change: Arc<Callback<ProgramChange>>,
    engine: Engine,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    closed: bool,
    processes: Vec<Process>,
    /// The latest one last.
    playing: Vec<String>,
    told: Vec<Program>,
    wishes: Vec<Wish>,
    /// The queue will look at them soon.
    waits: bool,
}

struct Process {
    object: AudioObjectID,
    /// Nothing for services of the system, which also have no listeners.
    owner: Option<Owner>,
    _listeners: Vec<Listener>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Owner {
    id: String,
    app: PathBuf,
}

/// What one process does at the moment.
struct Part {
    object: AudioObjectID,
    owner: Owner,
    plays: bool,
    listens: bool,
}

impl Backend {
    pub(in crate::audio) fn new(on_change: Callback<ProgramChange>) -> Result<Self> {
        let queue = DispatchQueue::new("nimbtray.programs", DispatchQueueAttr::SERIAL);
        let on_change = Arc::new(on_change);
        let tell = on_change.clone();
        let engine = Engine::new(Box::new(move |access| tell(ProgramChange::Access(access))));
        let inner = Arc::new(Inner { queue, on_change, engine, state: Mutex::default() });
        let system = vec![
            inner.listen(
                SYSTEM,
                global(kAudioHardwarePropertyProcessObjectList),
                Inner::processes_changed,
            )?,
            inner.listen(
                SYSTEM,
                global(kAudioHardwarePropertyDefaultOutputDevice),
                Inner::devices_changed,
            )?,
            inner.listen(SYSTEM, global(kAudioHardwarePropertyDevices), Inner::devices_changed)?,
        ];
        let first = inner.clone();
        inner.queue.exec_async(move || first.processes_changed());
        Ok(Self { inner, _system: system })
    }

    pub(in crate::audio) fn set(&self, wishes: Vec<Wish>) {
        let waits = {
            let mut state = self.inner.state();
            state.wishes = wishes;
            std::mem::replace(&mut state.waits, true)
        };
        // A hand on a slider is faster than the system.
        if !waits {
            let inner = self.inner.clone();
            self.inner.queue.exec_async(move || {
                inner.state().waits = false;
                inner.devices_changed();
            });
        }
    }

    pub(in crate::audio) fn ask_again(&self) {
        self.inner.engine.ask_again();
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let processes = {
            let mut state = self.inner.state();
            state.closed = true;
            state.wishes.clear();
            std::mem::take(&mut state.processes)
        };
        // At once, because a job of the queue can keep the rest alive for a moment.
        self.inner.engine.set(Vec::new());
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
        address: AudioObjectPropertyAddress,
        handler: fn(&Arc<Self>),
    ) -> Result<Listener> {
        // A weak reference, because the block is stored inside `self`.
        let inner = Arc::downgrade(self);
        Listener::new(object, address, &self.queue, move || {
            if let Some(inner) = inner.upgrade() {
                handler(&inner);
            }
        })
    }

    /// Follows new processes and forgets those that have ended.
    fn processes_changed(self: &Arc<Self>) {
        let Ok(objects) = processes() else { return };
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
        let owner = owner(object);
        // Neither the output nor the microphone alone is announced. One of these always comes
        // with them, and the last one also when a program that plays begins to listen.
        let announced = [
            global(kAudioProcessPropertyIsRunning),
            OUTPUTS.at(kAudioProcessPropertyDevices),
            INPUTS.at(kAudioProcessPropertyDevices),
        ];
        let listeners = announced
            .into_iter()
            .filter(|_| owner.is_some())
            // The process may have ended a moment ago. The list changes again in that case.
            .filter_map(|address| self.listen(object, address, Self::sound_changed).ok())
            .collect();
        Process { object, owner, _listeners: listeners }
    }

    fn sound_changed(self: &Arc<Self>) {
        let parts = self.parts();
        let programs = {
            let mut state = self.state();
            let programs = programs(&parts, &mut state.playing);
            if state.closed || state.told == programs {
                None
            } else {
                state.told.clone_from(&programs);
                Some(programs)
            }
        };
        self.apply(&parts);
        // Without the lock, so that the callback can drop the handle.
        if let Some(programs) = programs {
            (self.on_change)(ProgramChange::Programs(programs));
        }
    }

    fn devices_changed(self: &Arc<Self>) {
        self.apply(&self.parts());
    }

    fn parts(&self) -> Vec<Part> {
        let known: Vec<_> = {
            let state = self.state();
            let owned = |process: &Process| Some((process.object, process.owner.clone()?));
            state.processes.iter().filter_map(owned).collect()
        };
        let part = |(object, owner)| Part {
            object,
            owner,
            plays: plays(object),
            listens: listens(object),
        };
        known.into_iter().map(part).collect()
    }

    fn apply(&self, parts: &[Part]) {
        let wishes = self.state().wishes.clone();
        // Nobody has changed anything, so there is nothing to look at.
        if wishes.is_empty() {
            return self.engine.set(Vec::new());
        }
        let everywhere = OUTPUTS.device().ok().flatten();
        let outputs = OUTPUTS.objects().unwrap_or_default();
        let device =
            |object| Some(Device { object, id: describe(object).ok()?.id.as_str().into() });
        let wants = wishes.into_iter().filter_map(|wish| {
            let gain = if wish.muted { 0.0 } else { wish.gain };
            let own = parts.iter().filter(|part| part.owner.id == wish.id);
            let mut processes: Vec<_> = own.clone().map(|part| part.object).collect();
            processes.sort_unstable();
            // It may have chosen a device for itself.
            let used = own.clone().filter(|part| part.plays).find_map(|part| used(part.object));
            let from = used.or(everywhere).filter(|_| !processes.is_empty())?;
            let place = wish.output.as_ref().map(|output| {
                let is_it = |object: &AudioObjectID| {
                    describe(*object).is_ok_and(|described| described.id == *output)
                };
                outputs.iter().copied().find(is_it)
            });
            // The device has just gone. Nobody hears it anywhere else until there is a new wish.
            let gain = if place == Some(None) { 0.0 } else { gain };
            let to = place.flatten().unwrap_or(from);
            if hears(from) || hears(to) {
                return None;
            }
            let plays = own.clone().any(|part| part.plays);
            let (from, to) = (device(from)?, device(to)?);
            // On its usual device at its usual level there is nothing to do.
            let is_usual = from == to && (gain - 1.0).abs() < f32::EPSILON;
            (!is_usual).then_some(Want { id: wish.id, processes, from, to, gain, plays })
        });
        self.engine.set(wants.collect());
    }
}

/// One line for each program, the latest one that plays last.
fn programs(parts: &[Part], playing: &mut Vec<String>) -> Vec<Program> {
    let mut found: HashMap<&str, Program> = HashMap::new();
    for part in parts {
        let program = found.entry(&part.owner.id).or_insert_with(|| Program {
            id: part.owner.id.clone(),
            app: part.owner.app.clone(),
            plays: false,
            listens: false,
            level: None,
            output: None,
        });
        program.plays |= part.plays;
        program.listens |= part.listens;
    }
    playing.retain(|id| found.get(id.as_str()).is_some_and(|program| program.plays));
    // In the order of the system, because a map has none.
    for part in parts.iter().filter(|part| part.plays) {
        if !playing.contains(&part.owner.id) {
            playing.push(part.owner.id.clone());
        }
    }
    let mut programs: Vec<_> = found.into_values().collect();
    programs.sort_by(|one, other| {
        let place = |program: &Program| playing.iter().position(|id| *id == program.id);
        place(one).cmp(&place(other)).then_with(|| one.id.cmp(&other.id))
    });
    programs
}

pub(super) fn processes() -> Result<Vec<AudioObjectID>> {
    objects(global(kAudioHardwarePropertyProcessObjectList))
}

pub(super) fn pid(process: AudioObjectID) -> Option<i32> {
    // SAFETY: the property holds a pid_t.
    unsafe { read::<i32>(process, global(kAudioProcessPropertyPID)) }.ok()
}

fn listens(process: AudioObjectID) -> bool {
    // SAFETY: the property holds a UInt32.
    unsafe { read::<u32>(process, global(kAudioProcessPropertyIsRunningInput)) }
        .is_ok_and(|listens| listens != 0)
}

/// The first device that a process plays on.
fn used(process: AudioObjectID) -> Option<AudioObjectID> {
    list(process, OUTPUTS.at(kAudioProcessPropertyDevices)).ok()?.first().copied()
}

/// Whether a device has a microphone of its own.
fn hears(device: AudioObjectID) -> bool {
    let streams = INPUTS.at(kAudioDevicePropertyStreams);
    list(device, streams).is_ok_and(|streams| !streams.is_empty())
}

fn owner(process: AudioObjectID) -> Option<Owner> {
    let pid = pid(process)?;
    if u32::try_from(pid).ok()? == std::process::id() {
        return None;
    }
    // Pages of the internet play from a process of the system, for whoever shows them.
    let app = application(&executable(pid)?).or_else(|| application(&executable(asker(pid)?)?))?;
    let id = identifier(&app).unwrap_or_else(|| app.to_string_lossy().into_owned());
    Some(Owner { id, app })
}

fn identifier(app: &Path) -> Option<String> {
    let info = CFBundle::info_dictionary_for_url(CFURL::from_directory_path(app).as_deref())?;
    // SAFETY: the keys of this file are strings.
    let info = unsafe { info.cast_unchecked::<CFString, objc2_core_foundation::CFType>() };
    let id = info.get(&CFString::from_static_str("CFBundleIdentifier"))?;
    id.downcast_ref::<CFString>().map(ToString::to_string)
}

/// The process that another one works for. macOS knows that, and shows it in its own lists, but
/// has no public function for it. Without it such a sound belongs to nobody.
fn asker(pid: i32) -> Option<i32> {
    type Responsible = unsafe extern "C" fn(i32) -> i32;
    let name = c"responsibility_get_pid_responsible_for_pid";
    // SAFETY: the name ends with a zero, and the search has no other conditions.
    let function = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    if function.is_null() {
        return None;
    }
    // SAFETY: the function takes a pid_t and returns one. It only reads.
    let asker = unsafe { transmute::<*mut c_void, Responsible>(function)(pid) };
    (asker > 0 && asker != pid).then_some(asker)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(object: AudioObjectID, id: &str, plays: bool, listens: bool) -> Part {
        let owner = Owner { id: id.into(), app: format!("/Applications/{id}.app").into() };
        Part { object, owner, plays, listens }
    }

    #[test]
    fn many_processes_are_one_program() {
        let mut playing = Vec::new();
        let parts = [
            part(1, "browser", false, true),
            part(2, "browser", true, false),
            part(3, "x", false, false),
        ];
        let found = programs(&parts, &mut playing);
        let short: Vec<_> =
            found.iter().map(|one| (one.id.as_str(), one.plays, one.listens)).collect();
        assert_eq!(short, [("x", false, false), ("browser", true, true)]);
        assert_eq!(playing, ["browser"]);
    }

    #[test]
    fn the_latest_one_is_the_last() {
        let mut playing = Vec::new();
        let mut order = |parts: &[Part]| {
            let found = programs(parts, &mut playing);
            found.into_iter().map(|program| program.id).collect::<Vec<_>>()
        };
        order(&[part(1, "music", false, false), part(2, "game", true, false)]);
        let both = [part(1, "music", true, false), part(2, "game", true, false)];
        assert_eq!(order(&both), ["game", "music"]);
        assert_eq!(order(&both), ["game", "music"], "it does not jump");
    }

    #[test]
    fn a_process_works_for_whoever_started_it() {
        // Tests run without a window, so this only has to answer.
        let pid = i32::try_from(std::process::id()).unwrap_or_default();
        assert!(asker(pid).is_none_or(|asker| asker > 0));
        assert_eq!(identifier(Path::new("/none.app")), None);
        let music = Path::new("/System/Applications/Music.app");
        assert!(!music.exists() || identifier(music).as_deref() == Some("com.apple.Music"));
    }
}
