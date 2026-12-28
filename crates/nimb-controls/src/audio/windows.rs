//! WASAPI endpoint volume. One worker thread owns every COM object. System
//! notifications only queue work for it, because they must not block or release
//! audio objects.

pub(super) mod microphone;
pub(super) mod programs;

use nimb_core::support::Support;
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Foundation::{ERROR_NOT_FOUND, PROPERTYKEY},
    Media::Audio::{
        AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole,
        Endpoints::{
            IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
        },
        IMMDevice, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
        MMDeviceEnumerator, eCapture, eCommunications, eConsole, eMultimedia, eRender,
    },
    System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ},
};
use windows_core::{GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, PCWSTR, implement, interface};

use super::{Change, DeviceId, Level, OutputDevice};
use crate::{
    Callback, Error, Result,
    com::{Com, os},
    worker::{Poster, Worker},
};

pub(super) fn support() -> Support {
    Support::Full
}

pub(super) fn switch_support() -> Support {
    Support::Limited("Uses an undocumented Windows interface that an update can break".into())
}

pub(super) struct Backend(Worker<State>);

impl Backend {
    pub(super) fn new(on_change: Callback<Change>) -> Result<Self> {
        Self::of(eRender, on_change)
    }

    pub(super) fn inputs(on_change: Callback<Change>) -> Result<Self> {
        Self::of(eCapture, on_change)
    }

    fn of(flow: EDataFlow, on_change: Callback<Change>) -> Result<Self> {
        Worker::spawn("nimbtray-audio", move |poster| State::new(flow, on_change, poster)).map(Self)
    }

    pub(super) fn level(&self) -> Result<Level> {
        self.0.call(|state| state.read_level())
    }

    pub(super) fn set_volume(&self, volume: f32) -> Result<()> {
        self.0.call(move |state| {
            let endpoint = state.endpoint()?;
            // SAFETY: a valid interface, a number in range and no event context.
            unsafe { endpoint.SetMasterVolumeLevelScalar(volume, std::ptr::null()) }
                .map_err(os("SetMasterVolumeLevelScalar"))
        })
    }

    pub(super) fn set_muted(&self, muted: bool) -> Result<()> {
        self.0.call(move |state| {
            let endpoint = state.endpoint()?;
            // SAFETY: a valid interface and no event context.
            unsafe { endpoint.SetMute(muted, std::ptr::null()) }.map_err(os("SetMute"))
        })
    }

    pub(super) fn output(&self) -> Result<Option<OutputDevice>> {
        self.0.call(|state| state.devices.output())
    }

    pub(super) fn outputs(&self) -> Result<Vec<OutputDevice>> {
        self.0.call(|state| state.devices.outputs())
    }

    pub(super) fn set_output(&self, id: &DeviceId) -> Result<()> {
        let id = id.clone();
        self.0.call(move |state| {
            if !state.devices.outputs()?.iter().any(|device| device.id == id) {
                return Err(Error::unavailable("this device is not connected"));
            }
            set_default_endpoint(&id, state.devices.flow)
        })
    }
}

/// Fields are dropped from top to bottom: COM has to stay ready until the end.
struct State {
    on_change: Callback<Change>,
    poster: Poster<State>,
    endpoint: Option<Endpoint>,
    level: Level,
    outputs: Vec<OutputDevice>,
    devices: Devices,
    _com: Com,
}

impl State {
    fn new(flow: EDataFlow, on_change: Callback<Change>, poster: Poster<Self>) -> Result<Self> {
        let com = Com::new()?;
        // Listen first, read second, so that no change is lost in between.
        let devices = Devices::new(flow, poster.clone())?;
        let mut state = Self {
            on_change,
            poster,
            endpoint: None,
            level: Level::default(),
            outputs: devices.outputs()?,
            devices,
            _com: com,
        };
        state.follow_output()?;
        state.level = state.read_level()?;
        Ok(state)
    }

    fn endpoint(&self) -> Result<&IAudioEndpointVolume> {
        self.endpoint
            .as_ref()
            .map(|endpoint| &endpoint.volume)
            .ok_or_else(|| Error::unavailable("there is no output device"))
    }

    fn read_level(&self) -> Result<Level> {
        let Some(endpoint) = &self.endpoint else { return Ok(Level::default()) };
        // SAFETY: a valid interface.
        let volume = unsafe { endpoint.volume.GetMasterVolumeLevelScalar() }
            .map_err(os("GetMasterVolumeLevelScalar"))?;
        // SAFETY: a valid interface.
        let muted = unsafe { endpoint.volume.GetMute() }.map_err(os("GetMute"))?;
        Ok(Level { volume: Some(volume.clamp(0.0, 1.0)), muted: Some(muted.as_bool()) })
    }

    /// Returns true if another device became the output.
    fn follow_output(&mut self) -> Result<bool> {
        let device = self.devices.default_device()?;
        let id = device.as_ref().map(device_id).transpose()?;
        if self.endpoint.as_ref().map(|endpoint| &endpoint.id) == id.as_ref() {
            return Ok(false);
        }
        self.endpoint = None;
        if let Some((device, id)) = device.zip(id) {
            self.endpoint = Some(Endpoint::new(&device, id, self.poster.clone())?);
        }
        Ok(true)
    }

    fn output_changed(&mut self) {
        // On an error the device disappeared again, and another notification follows.
        if !self.follow_output().unwrap_or(false) {
            return;
        }
        if let Ok(output) = self.devices.output() {
            (self.on_change)(Change::Output(output));
        }
        // As a separate job, which does not run if the callback dropped the handle.
        self.poster.post(|state| {
            state.level = state.read_level().unwrap_or_default();
            (state.on_change)(Change::Level(state.level));
        });
    }

    fn outputs_changed(&mut self) {
        let Ok(outputs) = self.devices.outputs() else { return };
        if self.outputs != outputs {
            self.outputs.clone_from(&outputs);
            (self.on_change)(Change::Outputs(outputs));
        }
    }

    fn level_changed(&mut self) {
        let Ok(level) = self.read_level() else { return };
        if self.level != level {
            self.level = level;
            (self.on_change)(Change::Level(level));
        }
    }
}

/// Volume of one device, with its subscription.
struct Endpoint {
    id: DeviceId,
    volume: IAudioEndpointVolume,
    events: IAudioEndpointVolumeCallback,
}

impl Endpoint {
    fn new(device: &IMMDevice, id: DeviceId, poster: Poster<State>) -> Result<Self> {
        // SAFETY: a valid interface. This activation takes no parameters.
        let volume: IAudioEndpointVolume =
            unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(os("IMMDevice::Activate"))?;
        let events: IAudioEndpointVolumeCallback = VolumeEvents { poster }.into();
        // SAFETY: both interfaces stay alive until `drop` ends the subscription.
        unsafe { volume.RegisterControlChangeNotify(&events) }
            .map_err(os("RegisterControlChangeNotify"))?;
        Ok(Self { id, volume, events })
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        // SAFETY: the same callback was registered in `new`. Runs on the worker,
        // never inside a notification.
        let _ = unsafe { self.volume.UnregisterControlChangeNotify(&self.events) };
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeEvents {
    poster: Poster<State>,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeEvents_Impl {
    fn OnNotify(&self, _data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows_core::Result<()> {
        // The worker reads the level itself, because the output may have changed since.
        self.poster.post(State::level_changed);
        Ok(())
    }
}

/// The list of devices, with its subscription.
struct Devices {
    /// Whether they play or hear.
    flow: EDataFlow,
    enumerator: IMMDeviceEnumerator,
    events: IMMNotificationClient,
}

impl Devices {
    fn new(flow: EDataFlow, poster: Poster<State>) -> Result<Self> {
        // SAFETY: COM is ready on this thread.
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                .map_err(os("CoCreateInstance(MMDeviceEnumerator)"))?;
        let events: IMMNotificationClient = DeviceEvents { flow, poster }.into();
        // SAFETY: both interfaces stay alive until `drop` ends the subscription.
        unsafe { enumerator.RegisterEndpointNotificationCallback(&events) }
            .map_err(os("RegisterEndpointNotificationCallback"))?;
        Ok(Self { flow, enumerator, events })
    }

    /// The device for music and apps. Windows has a separate one for calls.
    fn default_device(&self) -> Result<Option<IMMDevice>> {
        // SAFETY: a valid interface.
        match unsafe { self.enumerator.GetDefaultAudioEndpoint(self.flow, eMultimedia) } {
            Ok(device) => Ok(Some(device)),
            Err(error) if error.code() == HRESULT::from_win32(ERROR_NOT_FOUND.0) => Ok(None),
            Err(error) => Err(os("GetDefaultAudioEndpoint")(error)),
        }
    }

    fn output(&self) -> Result<Option<OutputDevice>> {
        self.default_device()?.as_ref().map(describe).transpose()
    }

    fn outputs(&self) -> Result<Vec<OutputDevice>> {
        // SAFETY: a valid interface.
        let devices = unsafe { self.enumerator.EnumAudioEndpoints(self.flow, DEVICE_STATE_ACTIVE) }
            .map_err(os("EnumAudioEndpoints"))?;
        // SAFETY: a valid interface.
        let count = unsafe { devices.GetCount() }.map_err(os("IMMDeviceCollection::GetCount"))?;
        // A device that disappears while we read it is skipped.
        Ok((0..count)
            // SAFETY: a valid interface and an index below the count.
            .filter_map(|index| unsafe { devices.Item(index) }.ok())
            .filter_map(|device| describe(&device).ok())
            .collect())
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        // SAFETY: the same client was registered in `new`. Runs on the worker,
        // never inside a notification.
        let _ = unsafe { self.enumerator.UnregisterEndpointNotificationCallback(&self.events) };
    }
}

#[implement(IMMNotificationClient)]
struct DeviceEvents {
    flow: EDataFlow,
    poster: Poster<State>,
}

impl IMMNotificationClient_Impl for DeviceEvents_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> windows_core::Result<()> {
        self.poster.post(State::outputs_changed);
        Ok(())
    }

    fn OnDeviceAdded(&self, _id: &PCWSTR) -> windows_core::Result<()> {
        self.poster.post(State::outputs_changed);
        Ok(())
    }

    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> windows_core::Result<()> {
        self.poster.post(State::outputs_changed);
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _id: &PCWSTR,
    ) -> windows_core::Result<()> {
        if flow == self.flow && role == eMultimedia {
            self.poster.post(State::output_changed);
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _id: &PCWSTR, key: &PROPERTYKEY) -> windows_core::Result<()> {
        // Sent for many properties, but only a new name matters to the list.
        if *key == PKEY_Device_FriendlyName {
            self.poster.post(State::outputs_changed);
        }
        Ok(())
    }
}

fn describe(device: &IMMDevice) -> Result<OutputDevice> {
    let id = device_id(device)?;
    // SAFETY: a valid interface.
    let properties = unsafe { device.OpenPropertyStore(STGM_READ) }
        .map_err(os("IMMDevice::OpenPropertyStore"))?;
    // SAFETY: a valid interface and a key that outlives the call.
    let name = unsafe { properties.GetValue(&PKEY_Device_FriendlyName) }
        .map_err(os("IPropertyStore::GetValue"))?;
    Ok(OutputDevice { id, name: name.to_string() })
}

fn device_id(device: &IMMDevice) -> Result<DeviceId> {
    // SAFETY: a valid interface.
    let id = unsafe { device.GetId() }.map_err(os("IMMDevice::GetId"))?;
    // SAFETY: the call returned a string that ends with a zero.
    let text = String::from_utf16_lossy(unsafe { id.as_wide() });
    // SAFETY: the caller owns the string and frees it once.
    unsafe { CoTaskMemFree(Some(id.as_ptr().cast())) };
    Ok(DeviceId::new(text))
}

const POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Undocumented. The system's own sound settings use it, and there is no public
/// way to change the default device. Only the last method is called, the others
/// keep its position in the table.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn get_mix_format(&self) -> HRESULT;
    fn get_device_format(&self) -> HRESULT;
    fn reset_device_format(&self) -> HRESULT;
    fn set_device_format(&self) -> HRESULT;
    fn get_processing_period(&self) -> HRESULT;
    fn set_processing_period(&self) -> HRESULT;
    fn get_share_mode(&self) -> HRESULT;
    fn set_share_mode(&self) -> HRESULT;
    fn get_property_value(&self) -> HRESULT;
    fn set_property_value(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

/// Leaves the separate device for calls alone. A microphone is there for calls, so with it the
/// choice is for them as well.
fn set_default_endpoint(id: &DeviceId, flow: EDataFlow) -> Result<()> {
    // SAFETY: COM is ready on this thread. A system without the interface returns an error.
    let policy: IPolicyConfig =
        unsafe { CoCreateInstance(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) }
            .map_err(|_| Error::unavailable("this version of Windows does not allow switching"))?;
    let id = HSTRING::from(id.as_str());
    let roles: &[ERole] = if flow == eCapture {
        &[eConsole, eMultimedia, eCommunications]
    } else {
        &[eConsole, eMultimedia]
    };
    for role in roles {
        // SAFETY: the string outlives the call, and the arguments match the known signature.
        unsafe { policy.set_default_endpoint(PCWSTR(id.as_ptr()), *role) }
            .ok()
            .map_err(os("IPolicyConfig::SetDefaultEndpoint"))?;
    }
    Ok(())
}
