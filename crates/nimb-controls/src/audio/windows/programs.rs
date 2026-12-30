//! The audio sessions of all programs. Windows itself has a level for each of them and remembers
//! it, so here nobody touches the sound. One worker thread owns every COM object, and the
//! notifications only queue work for it.

use std::{cell::Cell, ffi::c_void, mem::transmute_copy, path::PathBuf};

use nimb_core::support::Support;
use windows::Win32::{
    Foundation::{CloseHandle, PROPERTYKEY, S_OK},
    Media::Audio::{
        AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateActive,
        AudioSessionStateExpired, DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole,
        IAudioSessionControl, IAudioSessionControl2, IAudioSessionEvents, IAudioSessionEvents_Impl,
        IAudioSessionManager2, IAudioSessionNotification, IAudioSessionNotification_Impl,
        IMMDevice, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
        ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eMultimedia, eRender,
    },
    System::{
        Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
        Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        WinRT::RoGetActivationFactory,
    },
};
use windows_core::{
    BOOL, GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, PWSTR, Ref,
    implement, interface,
};

use super::device_id;
use crate::{
    Callback, Result,
    audio::{DeviceId, Level, Program, ProgramChange, ProgramPowers, Wish},
    com::{Com, os},
    worker::{Poster, Worker},
};

/// The page shows whole percents, so less than half of one is no change.
const SAME: f32 = 0.004;

pub(in crate::audio) fn support() -> Support {
    Support::Full
}

pub(in crate::audio) fn powers() -> ProgramPowers {
    ProgramPowers { louder: false, outputs: Policy::is_there(), asks: false, remembers: true }
}

pub(in crate::audio) fn carries(_id: &str) -> bool {
    true
}

pub(in crate::audio) struct Backend(Worker<State>);

impl Backend {
    pub(in crate::audio) fn new(on_change: Callback<ProgramChange>) -> Result<Self> {
        Worker::spawn("nimbtray-programs", move |poster| State::new(on_change, poster)).map(Self)
    }

    pub(in crate::audio) fn set(&self, wishes: Vec<Wish>) {
        // An error means that the worker has ended, and then there is nothing to change.
        let _ = self.0.call(move |state| {
            state.set(wishes);
            Ok(())
        });
    }

    #[allow(clippy::unused_self)]
    pub(in crate::audio) fn ask_again(&self) {}
}

/// Fields are dropped from top to bottom: COM has to stay ready until the end.
struct State {
    on_change: Callback<ProgramChange>,
    poster: Poster<State>,
    sessions: Vec<Session>,
    managers: Vec<Manager>,
    /// The latest one last.
    playing: Vec<String>,
    told: Vec<Program>,
    wishes: Vec<Wish>,
    /// Several events come at once, and one look is enough for all of them.
    looks: Cell<bool>,
    /// Somebody has thrown away what was told before.
    tells: bool,
    policy: Option<Policy>,
    devices: Devices,
    _com: Com,
}

impl State {
    fn new(on_change: Callback<ProgramChange>, poster: Poster<Self>) -> Result<Self> {
        let com = Com::new()?;
        // Listen first, read second, so that no change is lost in between.
        let devices = Devices::new(poster.clone())?;
        let mut state = Self {
            on_change,
            poster,
            sessions: Vec::new(),
            managers: Vec::new(),
            playing: Vec::new(),
            told: Vec::new(),
            wishes: Vec::new(),
            looks: Cell::default(),
            tells: false,
            policy: Policy::new(),
            devices,
            _com: com,
        };
        state.follow_devices();
        // As a job of its own, because the callback may expect the handle to be there.
        state.poster.post(Self::look);
        Ok(state)
    }

    fn look_soon(&mut self) {
        if !self.looks.replace(true) {
            self.poster.post(Self::look);
        }
    }

    /// One manager for each device that is connected.
    fn follow_devices(&mut self) {
        let devices = self.devices.active();
        self.managers.retain(|manager| devices.iter().any(|(id, _)| *id == manager.device));
        for (id, device) in devices {
            if !self.managers.iter().any(|manager| manager.device == id) {
                self.managers.extend(Manager::new(id, &device, self.poster.clone()).ok());
            }
        }
        self.look_soon();
    }

    fn look(&mut self) {
        self.looks.set(false);
        let mut found = Vec::new();
        for manager in &self.managers {
            for control in manager.sessions() {
                // Windows hands out another object every time, but the name stays.
                let Some(name) = name(&control) else { continue };
                let known = self.sessions.iter().position(|session| session.name == name);
                match known {
                    Some(place) => found.push(self.sessions.swap_remove(place)),
                    None => found.extend(Session::new(control, name, self.poster.clone())),
                }
            }
        }
        // Those that have ended go with the old list.
        self.sessions = found;
        let mut programs = self.programs();
        if self.follow_wishes(&programs) {
            programs = self.programs();
        }
        if std::mem::take(&mut self.tells) || self.told != programs {
            self.told.clone_from(&programs);
            (self.on_change)(ProgramChange::Programs(programs));
        }
    }

    fn programs(&mut self) -> Vec<Program> {
        let mut programs: Vec<Program> = Vec::new();
        for session in &self.sessions {
            let Some(state) = session.state() else { continue };
            let plays = state == AudioSessionStateActive;
            let level = session.level();
            if let Some(known) = programs.iter_mut().find(|program| program.id == session.id) {
                // What is heard says more than what was open at some time.
                if plays && !known.plays {
                    known.level = level;
                }
                known.plays |= plays;
                continue;
            }
            let output = self.policy.as_ref().and_then(|policy| policy.output(session.process));
            programs.push(Program {
                id: session.id.clone(),
                app: PathBuf::from(&session.id),
                plays,
                listens: false,
                level,
                output,
            });
        }
        let plays = |id: &String| programs.iter().any(|one| one.id == *id && one.plays);
        self.playing.retain(plays);
        for program in programs.iter().filter(|program| program.plays) {
            if !self.playing.contains(&program.id) {
                self.playing.push(program.id.clone());
            }
        }
        let place = |program: &Program| self.playing.iter().position(|id| *id == program.id);
        programs.sort_by(|one, other| {
            place(one).cmp(&place(other)).then_with(|| one.id.cmp(&other.id))
        });
        programs
    }

    /// Windows does not always give a program its device back when it starts. Returns whether
    /// one had to be sent there.
    fn follow_wishes(&self, programs: &[Program]) -> bool {
        let mut sent = false;
        for wish in self.wishes.iter().filter(|wish| wish.output.is_some()) {
            let known = self.told.iter().any(|program| program.id == wish.id);
            let is_lost =
                |program: &&Program| program.id == wish.id && program.output != wish.output;
            if !known && programs.iter().any(|program| is_lost(&program)) {
                self.send(&wish.id, wish.output.as_ref());
                sent = true;
            }
        }
        sent
    }

    fn set(&mut self, wishes: Vec<Wish>) {
        let before = std::mem::replace(&mut self.wishes, wishes);
        for wish in &self.wishes {
            self.change(wish);
        }
        for gone in before {
            if !self.wishes.iter().any(|wish| wish.id == gone.id) {
                self.change(&Wish { gain: 1.0, muted: false, output: None, ..gone });
            }
        }
        self.tells = true;
        self.look_soon();
    }

    /// Only what is different from how it is. The user can change the same in Windows.
    fn change(&self, wish: &Wish) {
        let gain = wish.gain.clamp(0.0, 1.0);
        for session in self.sessions.iter().filter(|session| session.id == wish.id) {
            let now = session.level().unwrap_or_default();
            // SAFETY: a valid interface, a number in range and no event context.
            unsafe {
                if now.volume.is_none_or(|volume| (volume - gain).abs() > SAME) {
                    let _ = session.volume.SetMasterVolume(gain, std::ptr::null());
                }
                if now.muted != Some(wish.muted) {
                    let _ = session.volume.SetMute(wish.muted, std::ptr::null());
                }
            }
        }
        self.send(&wish.id, wish.output.as_ref());
    }

    fn send(&self, id: &str, output: Option<&DeviceId>) {
        let Some(policy) = &self.policy else { return };
        let mut done = Vec::new();
        for session in self.sessions.iter().filter(|session| session.id == id) {
            if !done.contains(&session.process) {
                done.push(session.process);
                if policy.output(session.process).as_ref() == output {
                    continue;
                }
                if let Err(error) = policy.send(session.process, output) {
                    nimb_core::log_error!("cannot send {id} to another device: {error}");
                }
            }
        }
    }
}

/// The sessions of one device, with the subscription for new ones.
struct Manager {
    device: DeviceId,
    manager: IAudioSessionManager2,
    events: IAudioSessionNotification,
}

impl Manager {
    fn new(id: DeviceId, device: &IMMDevice, poster: Poster<State>) -> Result<Self> {
        // SAFETY: a valid interface. This activation takes no parameters.
        let manager: IAudioSessionManager2 =
            unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(os("IMMDevice::Activate"))?;
        let events: IAudioSessionNotification = NewSessions { poster }.into();
        // SAFETY: both interfaces stay alive until `drop` ends the subscription.
        unsafe { manager.RegisterSessionNotification(&events) }
            .map_err(os("RegisterSessionNotification"))?;
        Ok(Self { device: id, manager, events })
    }

    /// Windows also begins to tell about new ones only after this was asked once.
    fn sessions(&self) -> Vec<IAudioSessionControl> {
        // SAFETY: valid interfaces, and an index below the count.
        unsafe {
            let Ok(sessions) = self.manager.GetSessionEnumerator() else { return Vec::new() };
            let count = sessions.GetCount().unwrap_or_default();
            (0..count).filter_map(|index| sessions.GetSession(index).ok()).collect()
        }
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        // SAFETY: the same object was registered in `new`. Runs on the worker, never inside a
        // notification.
        let _ = unsafe { self.manager.UnregisterSessionNotification(&self.events) };
    }
}

/// What one process plays on one device.
struct Session {
    control: IAudioSessionControl,
    /// Different for each session, also of the same program.
    name: String,
    volume: ISimpleAudioVolume,
    events: IAudioSessionEvents,
    process: u32,
    /// The path of the program.
    id: String,
}

impl Session {
    /// Nothing for the sounds of the system, for ourselves, and for a program that has just ended.
    fn new(control: IAudioSessionControl, name: String, poster: Poster<State>) -> Option<Self> {
        let more: IAudioSessionControl2 = control.cast().ok()?;
        // SAFETY: valid interfaces.
        let (is_system, process) =
            unsafe { (more.IsSystemSoundsSession() == S_OK, more.GetProcessId().ok()?) };
        if is_system || process == 0 || process == std::process::id() {
            return None;
        }
        let id = program(process)?;
        let volume = control.cast().ok()?;
        let events: IAudioSessionEvents = Changes { poster }.into();
        // SAFETY: both interfaces stay alive until `drop` ends the subscription.
        unsafe { control.RegisterAudioSessionNotification(&events) }.ok()?;
        Some(Self { control, name, volume, events, process, id })
    }

    /// Nothing for one that has ended.
    fn state(&self) -> Option<AudioSessionState> {
        // SAFETY: a valid interface.
        let state = unsafe { self.control.GetState() }.ok()?;
        (state != AudioSessionStateExpired).then_some(state)
    }

    fn level(&self) -> Option<Level> {
        // SAFETY: a valid interface.
        let (volume, muted) =
            unsafe { (self.volume.GetMasterVolume().ok()?, self.volume.GetMute().ok()?) };
        Some(Level { volume: Some(volume.clamp(0.0, 1.0)), muted: Some(muted.as_bool()) })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the same object was registered in `new`. Runs on the worker, never inside a
        // notification.
        let _ = unsafe { self.control.UnregisterAudioSessionNotification(&self.events) };
    }
}

fn name(control: &IAudioSessionControl) -> Option<String> {
    let control: IAudioSessionControl2 = control.cast().ok()?;
    // SAFETY: a valid interface. The string is ours, is read before it is freed, and is freed once.
    unsafe {
        let text = control.GetSessionInstanceIdentifier().ok()?;
        let name = text.to_string().ok();
        CoTaskMemFree(Some(text.as_ptr().cast()));
        name
    }
}

/// The path of the executable file.
fn program(process: u32) -> Option<String> {
    let mut path = [0_u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the buffer is as long as the call is told, and the handle is closed once.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &raw mut length,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
    }
    path.get(..length as usize).map(String::from_utf16_lossy)
}

#[implement(IAudioSessionNotification)]
struct NewSessions {
    poster: Poster<State>,
}

impl IAudioSessionNotification_Impl for NewSessions_Impl {
    fn OnSessionCreated(&self, _session: Ref<IAudioSessionControl>) -> windows_core::Result<()> {
        self.poster.post(State::look_soon);
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct Changes {
    poster: Poster<State>,
}

impl IAudioSessionEvents_Impl for Changes_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> windows_core::Result<()> {
        Ok(())
    }

    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> windows_core::Result<()> {
        Ok(())
    }

    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> windows_core::Result<()> {
        self.poster.post(State::look_soon);
        Ok(())
    }

    fn OnChannelVolumeChanged(
        &self,
        _: u32,
        _: *const f32,
        _: u32,
        _: *const GUID,
    ) -> windows_core::Result<()> {
        Ok(())
    }

    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> windows_core::Result<()> {
        Ok(())
    }

    fn OnStateChanged(&self, _: AudioSessionState) -> windows_core::Result<()> {
        self.poster.post(State::look_soon);
        Ok(())
    }

    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> windows_core::Result<()> {
        self.poster.post(State::look_soon);
        Ok(())
    }
}

/// The list of devices, with its subscription.
struct Devices {
    enumerator: IMMDeviceEnumerator,
    events: IMMNotificationClient,
}

impl Devices {
    fn new(poster: Poster<State>) -> Result<Self> {
        // SAFETY: COM is ready on this thread.
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                .map_err(os("CoCreateInstance(MMDeviceEnumerator)"))?;
        let events: IMMNotificationClient = DeviceEvents { poster }.into();
        // SAFETY: both interfaces stay alive until `drop` ends the subscription.
        unsafe { enumerator.RegisterEndpointNotificationCallback(&events) }
            .map_err(os("RegisterEndpointNotificationCallback"))?;
        Ok(Self { enumerator, events })
    }

    fn active(&self) -> Vec<(DeviceId, IMMDevice)> {
        // SAFETY: valid interfaces, and an index below the count.
        unsafe {
            let devices = self.enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE);
            let Ok(devices) = devices else { return Vec::new() };
            let devices = (0..devices.GetCount().unwrap_or_default())
                .filter_map(|index| devices.Item(index).ok());
            devices.filter_map(|device| Some((device_id(&device).ok()?, device))).collect()
        }
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        // SAFETY: the same client was registered in `new`. Runs on the worker, never inside a
        // notification.
        let _ = unsafe { self.enumerator.UnregisterEndpointNotificationCallback(&self.events) };
    }
}

#[implement(IMMNotificationClient)]
struct DeviceEvents {
    poster: Poster<State>,
}

impl IMMNotificationClient_Impl for DeviceEvents_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> windows_core::Result<()> {
        self.poster.post(State::follow_devices);
        Ok(())
    }

    fn OnDeviceAdded(&self, _id: &PCWSTR) -> windows_core::Result<()> {
        self.poster.post(State::follow_devices);
        Ok(())
    }

    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> windows_core::Result<()> {
        self.poster.post(State::follow_devices);
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        _flow: EDataFlow,
        _role: ERole,
        _id: &PCWSTR,
    ) -> windows_core::Result<()> {
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _id: &PCWSTR, _key: &PROPERTYKEY) -> windows_core::Result<()> {
        Ok(())
    }
}

/// Undocumented. The volume mixer of Windows uses it, and there is no public way to give a
/// program a device of its own. The methods that are not called keep the position of the others
/// in the table. Windows 11 has the same table under another identifier.
macro_rules! policy {
    ($name:ident, $id:literal) => {
        #[interface($id)]
        unsafe trait $name: IUnknown {
            // These three belong to every object of the Windows Runtime.
            fn get_iids(&self) -> HRESULT;
            fn get_runtime_class_name(&self) -> HRESULT;
            fn get_trust_level(&self) -> HRESULT;
            fn add_context_volume_change(&self) -> HRESULT;
            fn remove_context_volume_change(&self) -> HRESULT;
            fn add_ringer_vibrate_state_change(&self) -> HRESULT;
            fn remove_ringer_vibrate_state_change(&self) -> HRESULT;
            fn set_volume_group_gain(&self) -> HRESULT;
            fn get_volume_group_gain(&self) -> HRESULT;
            fn get_active_volume_group(&self) -> HRESULT;
            fn get_volume_groups(&self) -> HRESULT;
            fn get_current_volume_context(&self) -> HRESULT;
            fn set_volume_group_mute(&self) -> HRESULT;
            fn get_volume_group_mute(&self) -> HRESULT;
            fn set_ringer_vibrate_state(&self) -> HRESULT;
            fn get_ringer_vibrate_state(&self) -> HRESULT;
            fn set_preferred_chat_application(&self) -> HRESULT;
            fn reset_preferred_chat_application(&self) -> HRESULT;
            fn get_preferred_chat_application(&self) -> HRESULT;
            fn get_current_chat_applications(&self) -> HRESULT;
            fn add_chat_context_change(&self) -> HRESULT;
            fn remove_chat_context_change(&self) -> HRESULT;
            fn set_endpoint(
                &self,
                process: u32,
                flow: EDataFlow,
                role: ERole,
                id: *mut c_void,
            ) -> HRESULT;
            fn get_endpoint(
                &self,
                process: u32,
                flow: EDataFlow,
                role: ERole,
                id: *mut HSTRING,
            ) -> HRESULT;
        }
    };
}

policy!(IPolicy, "ab3d4648-e242-459f-b02f-541c70306324");
policy!(IOlderPolicy, "2a59116d-6c4f-45e0-a74f-707e3fef9258");

enum Policy {
    Now(IPolicy),
    Older(IOlderPolicy),
}

/// Around the identifier of a device that plays.
const BEFORE: &str = r"\\?\SWD#MMDEVAPI#";
const BEHIND: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

impl Policy {
    fn new() -> Option<Self> {
        let name = HSTRING::from("Windows.Media.Internal.AudioPolicyConfig");
        // SAFETY: COM is ready on this thread. A system without it returns an error.
        unsafe {
            let now = RoGetActivationFactory::<IPolicy>(&name).ok().map(Self::Now);
            now.or_else(|| RoGetActivationFactory::<IOlderPolicy>(&name).ok().map(Self::Older))
        }
    }

    /// The thread of the caller may have COM ready in another way, so this uses one of its own.
    fn is_there() -> bool {
        let look = || Com::new().is_ok_and(|_com| Self::new().is_some());
        std::thread::spawn(look).join().unwrap_or(false)
    }

    /// Without a device the program goes back to the one that everything plays on.
    fn send(&self, process: u32, output: Option<&DeviceId>) -> Result<()> {
        let id = output.map(|output| HSTRING::from(format!("{BEFORE}{}{BEHIND}", output.as_str())));
        let id = id.unwrap_or_default();
        for role in [eConsole, eMultimedia] {
            // SAFETY: a string of Windows is one pointer, and the call only borrows it. The
            // arguments match the known signature.
            unsafe {
                let id = transmute_copy::<HSTRING, *mut c_void>(&id);
                match self {
                    Self::Now(policy) => policy.set_endpoint(process, eRender, role, id),
                    Self::Older(policy) => policy.set_endpoint(process, eRender, role, id),
                }
            }
            .ok()
            .map_err(os("SetPersistedDefaultAudioEndpoint"))?;
        }
        Ok(())
    }

    fn output(&self, process: u32) -> Option<DeviceId> {
        let mut id = HSTRING::new();
        // SAFETY: the result is an empty string that outlives the call, and the arguments match
        // the known signature.
        let result = unsafe {
            match self {
                Self::Now(policy) => {
                    policy.get_endpoint(process, eRender, eMultimedia, &raw mut id)
                }
                Self::Older(policy) => {
                    policy.get_endpoint(process, eRender, eMultimedia, &raw mut id)
                }
            }
        };
        result.ok().ok()?;
        inner_id(&id.to_string_lossy()).map(DeviceId::new)
    }
}

fn inner_id(id: &str) -> Option<&str> {
    let id = id.strip_prefix(BEFORE).unwrap_or(id);
    let end = id.rfind("#{").unwrap_or(id.len());
    id.get(..end).filter(|id| !id.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_keeps_its_identifier_on_the_way() {
        let id = "{0.0.0.00000000}.{6f1e4c3b-0000-4000-8000-000000000001}";
        assert_eq!(inner_id(&format!("{BEFORE}{id}{BEHIND}")), Some(id));
        assert_eq!(inner_id(id), Some(id));
        assert_eq!(inner_id(""), None);
    }

    #[test]
    fn a_program_is_known_by_its_file() {
        let own = program(std::process::id());
        assert!(own.is_some_and(|path| path.to_lowercase().ends_with(".exe")));
    }
}
