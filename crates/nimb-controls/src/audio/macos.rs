//! Core Audio. Property listeners run on a serial dispatch queue, which has no
//! thread of its own while nothing happens.

pub(super) mod microphone;
pub(super) mod sources;

use std::{
    ffi::c_void,
    mem::size_of,
    ptr::{self, NonNull},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use nimb_core::support::Support;
use objc2_core_audio::{
    AudioObjectAddPropertyListenerBlock, AudioObjectGetPropertyData,
    AudioObjectGetPropertyDataSize, AudioObjectHasProperty, AudioObjectID,
    AudioObjectIsPropertySettable, AudioObjectPropertyAddress, AudioObjectPropertyScope,
    AudioObjectPropertySelector, AudioObjectRemovePropertyListenerBlock,
    AudioObjectSetPropertyData, kAudioDevicePropertyDeviceCanBeDefaultDevice,
    kAudioDevicePropertyDeviceUID, kAudioDevicePropertyIsHidden, kAudioDevicePropertyMute,
    kAudioDevicePropertyVolumeScalar, kAudioHardwarePropertyDefaultOutputDevice,
    kAudioHardwarePropertyDevices, kAudioObjectPropertyElementMain, kAudioObjectPropertyName,
    kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject,
    kAudioObjectUnknown,
};
use objc2_core_foundation::{CFRetained, CFString};

use super::{Change, DeviceId, Level, OutputDevice};
use crate::{Callback, Error, Result};

const SYSTEM: AudioObjectID = kAudioObjectSystemObject as AudioObjectID;

/// `kAudioHardwareServiceDeviceProperty_VirtualMainVolume` from
/// AudioToolbox/AudioHardwareService.h. It is the value behind the system's
/// slider and covers devices that only have a volume per channel.
const VIRTUAL_MAIN_VOLUME: AudioObjectPropertySelector = u32::from_be_bytes(*b"vmvc");

pub(super) fn support() -> Support {
    Support::Full
}

pub(super) fn switch_support() -> Support {
    Support::Full
}

pub(super) struct Backend {
    inner: Arc<Inner>,
    /// Listeners on the system object. Dropped together with the backend.
    _system: [Listener; 2],
}

struct Inner {
    queue: DispatchRetained<DispatchQueue>,
    on_change: Callback<Change>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    closed: bool,
    /// Listeners on the current output device.
    device: Vec<Listener>,
    level: Level,
    outputs: Vec<OutputDevice>,
}

impl Backend {
    pub(super) fn new(on_change: Callback<Change>) -> Result<Self> {
        let queue = DispatchQueue::new("nimbtray.audio", DispatchQueueAttr::SERIAL);
        let inner = Arc::new(Inner { queue, on_change, state: Mutex::default() });
        // Listen first, read second, so that no change is lost in between.
        let system = [
            inner.listen(
                SYSTEM,
                global(kAudioHardwarePropertyDefaultOutputDevice),
                Inner::output_changed,
            )?,
            inner.listen(SYSTEM, global(kAudioHardwarePropertyDevices), Inner::outputs_changed)?,
        ];
        // On the queue, so that this cannot interleave with a notification and
        // leave the listeners on a device that is no longer current.
        let mut result = Ok(());
        inner.queue.exec_sync(|| {
            result = outputs().map(|outputs| inner.state().outputs = outputs);
            inner.follow_output();
        });
        result?;
        Ok(Self { inner, _system: system })
    }

    pub(super) fn level(&self) -> Result<Level> {
        Ok(default_device()?.map(level).unwrap_or_default())
    }

    pub(super) fn set_volume(&self, volume: f32) -> Result<()> {
        let device = required_device()?;
        let address = volume_address(device)
            .ok_or_else(|| Error::unavailable("this output device has no volume control"))?;
        // SAFETY: both volume properties hold a Float32.
        unsafe { write(device, address, &volume) }
    }

    pub(super) fn set_muted(&self, muted: bool) -> Result<()> {
        let device = required_device()?;
        let address = settable(device, output(kAudioDevicePropertyMute))
            .ok_or_else(|| Error::unavailable("this output device has no mute control"))?;
        // SAFETY: the mute property holds a UInt32.
        unsafe { write(device, address, &u32::from(muted)) }
    }

    pub(super) fn output(&self) -> Result<Option<OutputDevice>> {
        current_output()
    }

    pub(super) fn outputs(&self) -> Result<Vec<OutputDevice>> {
        outputs()
    }

    pub(super) fn set_output(&self, id: &DeviceId) -> Result<()> {
        let device = output_objects()?
            .into_iter()
            .find(|device| describe(*device).is_ok_and(|found| found.id == *id))
            .ok_or_else(|| Error::unavailable("this output device is not connected"))?;
        // SAFETY: the default device property holds an AudioObjectID.
        unsafe { write(SYSTEM, global(kAudioHardwarePropertyDefaultOutputDevice), &device) }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let listeners = {
            let mut state = self.inner.state();
            state.closed = true;
            std::mem::take(&mut state.device)
        };
        // Removed after the lock is released, in case the system waits for a
        // listener that is running now.
        drop(listeners);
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
            if let Some(inner) = Weak::upgrade(&inner) {
                handler(&inner);
            }
        })
    }

    /// Moves the volume and mute listeners to the current output device.
    fn follow_output(self: &Arc<Self>) {
        let device = default_device().ok().flatten();
        let mut listeners = Vec::new();
        if let Some(device) = device {
            for address in
                [volume_address(device), settable(device, output(kAudioDevicePropertyMute))]
                    .into_iter()
                    .flatten()
            {
                // The device may have been unplugged a moment ago. Another
                // notification follows in that case.
                listeners.extend(self.listen(device, address, Self::level_changed).ok());
            }
        }
        let level = device.map(level).unwrap_or_default();
        let previous = {
            let mut state = self.state();
            if state.closed {
                listeners
            } else {
                state.level = level;
                std::mem::replace(&mut state.device, listeners)
            }
        };
        drop(previous);
    }

    fn output_changed(self: &Arc<Self>) {
        self.follow_output();
        if let Ok(device) = current_output() {
            self.emit(Change::Output(device));
            let level = self.state().level;
            self.emit(Change::Level(level));
        }
    }

    /// Also called for input devices, hence the comparison.
    fn outputs_changed(self: &Arc<Self>) {
        let Ok(outputs) = outputs() else { return };
        {
            let mut state = self.state();
            if state.outputs == outputs {
                return;
            }
            state.outputs.clone_from(&outputs);
        }
        self.emit(Change::Outputs(outputs));
    }

    fn level_changed(self: &Arc<Self>) {
        let level = default_device().ok().flatten().map(level).unwrap_or_default();
        {
            let mut state = self.state();
            if state.level == level {
                return;
            }
            state.level = level;
        }
        self.emit(Change::Level(level));
    }

    /// Must be called without the state lock, so that the callback can drop the handle.
    fn emit(&self, change: Change) {
        if !self.state().closed {
            (self.on_change)(change);
        }
    }
}

type ListenerBlock = RcBlock<dyn Fn(u32, NonNull<AudioObjectPropertyAddress>)>;

/// One registered property listener. Dropping it unregisters the listener.
struct Listener {
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
    queue: DispatchRetained<DispatchQueue>,
    block: ListenerBlock,
}

// SAFETY: the block captures only `Send + Sync` data, which `Listener::new`
// requires, and block reference counts are atomic. The other fields are `Send`.
unsafe impl Send for Listener {}
// SAFETY: a shared `Listener` gives no access to the block. Only `drop` uses it.
unsafe impl Sync for Listener {}

impl Listener {
    fn new(
        object: AudioObjectID,
        address: AudioObjectPropertyAddress,
        queue: &DispatchRetained<DispatchQueue>,
        handler: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        let block: ListenerBlock = RcBlock::new(move |_, _| handler());
        // SAFETY: the address outlives the call, and the system retains the
        // queue and the block for as long as the listener is registered.
        let status = unsafe {
            AudioObjectAddPropertyListenerBlock(
                object,
                NonNull::from(&address),
                Some(queue),
                RcBlock::as_ptr(&block),
            )
        };
        check("AudioObjectAddPropertyListenerBlock", status)?;
        Ok(Self { object, address, queue: queue.clone(), block })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: the same object, address, queue and block were registered in
        // `new`. An error means that the device is gone, and its listeners too.
        let _ = unsafe {
            AudioObjectRemovePropertyListenerBlock(
                self.object,
                NonNull::from(&self.address),
                Some(&self.queue),
                RcBlock::as_ptr(&self.block),
            )
        };
    }
}

fn default_device() -> Result<Option<AudioObjectID>> {
    // SAFETY: the property holds an AudioObjectID, and 0 means no device.
    let device: AudioObjectID =
        unsafe { read(SYSTEM, global(kAudioHardwarePropertyDefaultOutputDevice)) }?;
    Ok((device != kAudioObjectUnknown).then_some(device))
}

fn required_device() -> Result<AudioObjectID> {
    default_device()?.ok_or_else(|| Error::unavailable("there is no output device"))
}

fn current_output() -> Result<Option<OutputDevice>> {
    default_device()?.map(describe).transpose()
}

fn outputs() -> Result<Vec<OutputDevice>> {
    // A device that disappears while we read it is skipped.
    Ok(output_objects()?.into_iter().filter_map(|device| describe(device).ok()).collect())
}

/// Devices the system would offer as an output, without hidden ones.
fn output_objects() -> Result<Vec<AudioObjectID>> {
    let mut devices = objects(global(kAudioHardwarePropertyDevices))?;
    devices.retain(|device| {
        // SAFETY: both properties hold a UInt32.
        let (allowed, hidden) = unsafe {
            (
                read::<u32>(*device, output(kAudioDevicePropertyDeviceCanBeDefaultDevice)),
                read::<u32>(*device, global(kAudioDevicePropertyIsHidden)),
            )
        };
        allowed.is_ok_and(|value| value != 0) && hidden.unwrap_or(0) == 0
    });
    Ok(devices)
}

/// Reads a list that belongs to the whole system.
fn objects(address: AudioObjectPropertyAddress) -> Result<Vec<AudioObjectID>> {
    let mut size = 0;
    // SAFETY: the address and the size outlive the call, and these lists have no qualifier.
    let status = unsafe {
        AudioObjectGetPropertyDataSize(
            SYSTEM,
            NonNull::from(&address),
            0,
            ptr::null(),
            NonNull::from(&mut size),
        )
    };
    check("AudioObjectGetPropertyDataSize", status)?;
    let mut objects = vec![kAudioObjectUnknown; size as usize / size_of::<AudioObjectID>()];
    let Some(first) = NonNull::new(objects.as_mut_ptr()).filter(|_| !objects.is_empty()) else {
        return Ok(objects);
    };
    // SAFETY: the buffer holds `size` bytes, and the call writes at most that
    // many and stores the real number back into `size`.
    let status = unsafe {
        AudioObjectGetPropertyData(
            SYSTEM,
            NonNull::from(&address),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            first.cast(),
        )
    };
    check("AudioObjectGetPropertyData", status)?;
    objects.truncate(size as usize / size_of::<AudioObjectID>());
    Ok(objects)
}

fn describe(device: AudioObjectID) -> Result<OutputDevice> {
    let id = read_string(device, global(kAudioDevicePropertyDeviceUID))?;
    let name = read_string(device, global(kAudioObjectPropertyName))?;
    Ok(OutputDevice { id: DeviceId::new(id), name })
}

fn level(device: AudioObjectID) -> Level {
    // SAFETY: both volume properties hold a Float32.
    let volume =
        volume_address(device).and_then(|address| unsafe { read::<f32>(device, address) }.ok());
    let muted = settable(device, output(kAudioDevicePropertyMute))
        // SAFETY: the mute property holds a UInt32.
        .and_then(|address| unsafe { read::<u32>(device, address) }.ok());
    Level {
        volume: volume.map(|value| value.clamp(0.0, 1.0)),
        muted: muted.map(|value| value != 0),
    }
}

fn volume_address(device: AudioObjectID) -> Option<AudioObjectPropertyAddress> {
    [VIRTUAL_MAIN_VOLUME, kAudioDevicePropertyVolumeScalar]
        .into_iter()
        .find_map(|selector| settable(device, output(selector)))
}

/// Returns the address if the device has this property and lets us change it.
fn settable(
    device: AudioObjectID,
    address: AudioObjectPropertyAddress,
) -> Option<AudioObjectPropertyAddress> {
    // SAFETY: the address outlives the call.
    if !unsafe { AudioObjectHasProperty(device, NonNull::from(&address)) } {
        return None;
    }
    let mut result = 0;
    // SAFETY: the address and the result outlive the call.
    let status = unsafe {
        AudioObjectIsPropertySettable(device, NonNull::from(&address), NonNull::from(&mut result))
    };
    (status == 0 && result != 0).then_some(address)
}

fn global(selector: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
    address(selector, kAudioObjectPropertyScopeGlobal)
}

fn output(selector: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
    address(selector, kAudioObjectPropertyScopeOutput)
}

fn address(
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: scope,
        mElement: kAudioObjectPropertyElementMain,
    }
}

/// # Safety
///
/// The property must hold exactly one `T`, and every bit pattern must be a valid `T`.
unsafe fn read<T: Copy + Default>(
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
) -> Result<T> {
    let mut value = T::default();
    let mut size = size_of::<T>() as u32;
    // SAFETY: `value` has room for `size` bytes, and the caller guarantees the type.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    check("AudioObjectGetPropertyData", status)?;
    Ok(value)
}

/// # Safety
///
/// The property must hold exactly one `T`.
unsafe fn write<T: Copy>(
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
    value: &T,
) -> Result<()> {
    // SAFETY: `value` holds `size_of::<T>()` bytes, and the caller guarantees the type.
    let status = unsafe {
        AudioObjectSetPropertyData(
            object,
            NonNull::from(&address),
            0,
            ptr::null(),
            size_of::<T>() as u32,
            NonNull::from(value).cast(),
        )
    };
    check("AudioObjectSetPropertyData", status)
}

fn read_string(object: AudioObjectID, address: AudioObjectPropertyAddress) -> Result<String> {
    let mut value: *const c_void = ptr::null();
    let mut size = size_of::<*const c_void>() as u32;
    // SAFETY: the caller passes a property that holds one CFString reference,
    // and `value` has room for it.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    check("AudioObjectGetPropertyData", status)?;
    let Some(string) = NonNull::new(value.cast_mut().cast::<CFString>()) else {
        return Ok(String::new());
    };
    // SAFETY: the caller of this property owns the returned string.
    Ok(unsafe { CFRetained::from_raw(string) }.to_string())
}

fn check(call: &'static str, status: i32) -> Result<()> {
    if status == 0 { Ok(()) } else { Err(Error::Os { call, code: status }) }
}
