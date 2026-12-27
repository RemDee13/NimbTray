//! All microphones at once, because an application can use another one than the system does.
//! Nothing is watched while they are on.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use nimb_core::support::Support;
use objc2_core_audio::{
    AudioObjectID, AudioObjectPropertyAddress, AudioObjectPropertySelector,
    kAudioDevicePropertyDeviceCanBeDefaultDevice, kAudioDevicePropertyIsHidden,
    kAudioDevicePropertyMute, kAudioDevicePropertyTransportType, kAudioDevicePropertyVolumeScalar,
    kAudioDeviceTransportTypeAggregate, kAudioDeviceTransportTypeVirtual,
    kAudioHardwarePropertyDevices, kAudioObjectPropertyName, kAudioObjectPropertyScopeInput,
};

use super::{Listener, SYSTEM, address, global, objects, read, read_string, settable, write};
use crate::{Callback, Result, audio::Microphones};

/// For a microphone without a switch that somebody else has turned down to nothing.
const USUAL_VOLUME: f32 = 0.75;

pub(in crate::audio) fn support() -> Support {
    Support::Full
}

pub(in crate::audio) struct Backend(Arc<Inner>);

struct Inner {
    queue: DispatchRetained<DispatchQueue>,
    on_change: Callback<Microphones>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// What was turned off here, with the volume from before where there is no switch.
    silenced: Vec<(AudioObjectID, Option<f32>)>,
    /// Follow them, and wait for new ones.
    listeners: Vec<Listener>,
}

/// How a microphone is turned off.
#[derive(Clone, Copy)]
enum Control {
    Switch(AudioObjectPropertyAddress),
    Volume(AudioObjectPropertyAddress),
}

impl Control {
    fn of(device: AudioObjectID) -> Option<Self> {
        let switch = settable(device, input(kAudioDevicePropertyMute)).map(Self::Switch);
        switch
            .or_else(|| settable(device, input(kAudioDevicePropertyVolumeScalar)).map(Self::Volume))
    }

    fn address(self) -> AudioObjectPropertyAddress {
        match self {
            Self::Switch(address) | Self::Volume(address) => address,
        }
    }

    fn is_live(self, device: AudioObjectID) -> bool {
        match self {
            // SAFETY: the mute property holds a UInt32.
            Self::Switch(address) => unsafe { read::<u32>(device, address) != Ok(1) },
            // SAFETY: the volume property holds a Float32.
            Self::Volume(address) => unsafe {
                read::<f32>(device, address).is_ok_and(|volume| volume > 0.0)
            },
        }
    }

    /// Returns the volume from before, if that is what was changed.
    fn silence(self, device: AudioObjectID) -> Result<Option<f32>> {
        match self {
            Self::Switch(address) => {
                // SAFETY: the mute property holds a UInt32.
                unsafe { write(device, address, &1_u32) }.map(|()| None)
            }
            Self::Volume(address) => {
                // SAFETY: the volume property holds a Float32.
                let before = unsafe { read::<f32>(device, address) }?;
                // SAFETY: as above.
                unsafe { write(device, address, &0.0_f32) }.map(|()| Some(before))
            }
        }
    }

    fn restore(self, device: AudioObjectID, before: Option<f32>) -> Result<()> {
        match self {
            // SAFETY: the mute property holds a UInt32.
            Self::Switch(address) => unsafe { write(device, address, &0_u32) },
            Self::Volume(address) => {
                let volume = before.filter(|volume| *volume > 0.0).unwrap_or(USUAL_VOLUME);
                // SAFETY: the volume property holds a Float32.
                unsafe { write(device, address, &volume) }
            }
        }
    }
}

impl Backend {
    pub(in crate::audio) fn new(on_change: Callback<Microphones>) -> Self {
        let queue = DispatchQueue::new("nimbtray.microphone", DispatchQueueAttr::SERIAL);
        Self(Arc::new(Inner { queue, on_change, state: Mutex::default() }))
    }

    pub(in crate::audio) fn state(&self) -> Result<Microphones> {
        state()
    }

    pub(in crate::audio) fn turn(&self, on: bool) -> Result<Microphones> {
        let devices = microphones()?;
        // Before the change, so nobody reports what is done here.
        let (silenced, listeners) = {
            let mut state = self.0.state();
            (std::mem::take(&mut state.silenced), std::mem::take(&mut state.listeners))
        };
        drop(listeners);
        if on {
            for device in devices {
                let before = silenced.iter().find(|(known, _)| *known == device);
                let Some(control) = Control::of(device).filter(|control| !control.is_live(device))
                else {
                    continue;
                };
                control.restore(device, before.and_then(|(_, volume)| *volume))?;
            }
        } else {
            self.0.silence(devices)?;
            self.0.follow()?;
        }
        state()
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn silence(&self, devices: Vec<AudioObjectID>) -> Result<()> {
        for device in devices {
            if let Some(control) = Control::of(device).filter(|control| control.is_live(device)) {
                let before = control.silence(device)?;
                self.state().silenced.push((device, before));
            }
        }
        Ok(())
    }

    /// Listens to every microphone and to the list of them.
    fn follow(self: &Arc<Self>) -> Result<()> {
        let mut listeners = vec![self.listen(
            SYSTEM,
            global(kAudioHardwarePropertyDevices),
            Self::devices_changed,
        )?];
        for device in microphones()? {
            if let Some(control) = Control::of(device) {
                listeners.push(self.listen(device, control.address(), Self::level_changed)?);
            }
        }
        let before = std::mem::replace(&mut self.state().listeners, listeners);
        drop(before);
        Ok(())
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

    /// Whoever turns the microphones off means the one as well that is plugged in later.
    fn devices_changed(self: &Arc<Self>) {
        let Ok(mut devices) = microphones() else { return };
        {
            let state = self.state();
            if state.listeners.is_empty() {
                return;
            }
            devices.retain(|device| !state.silenced.iter().any(|(known, _)| known == device));
        }
        let _ = self.silence(devices);
        let _ = self.follow();
        self.tell();
    }

    /// Another application may have turned one on again, and then it is on.
    fn level_changed(self: &Arc<Self>) {
        if self.state().listeners.is_empty() {
            return;
        }
        self.tell();
    }

    /// Must be called without the state lock, so that the callback can drop the handle.
    fn tell(&self) {
        if let Ok(now) = state() {
            (self.on_change)(now);
        }
    }
}

fn state() -> Result<Microphones> {
    let devices = microphones()?;
    if devices.is_empty() {
        return Ok(Microphones::Missing);
    }
    let live = devices
        .into_iter()
        .filter(|device| Control::of(*device).is_none_or(|control| control.is_live(*device)));
    let live: Vec<_> = live.collect();
    let Some(stubborn) = live.iter().find(|device| Control::of(**device).is_none()) else {
        return Ok(if live.is_empty() { Microphones::Off } else { Microphones::On });
    };
    if live.iter().any(|device| Control::of(*device).is_some()) {
        return Ok(Microphones::On);
    }
    let name = read_string(*stubborn, global(kAudioObjectPropertyName)).unwrap_or_default();
    Ok(Microphones::OnlyLeft(name))
}

/// Without what other programs only pretend to be.
fn microphones() -> Result<Vec<AudioObjectID>> {
    let mut devices = objects(global(kAudioHardwarePropertyDevices))?;
    devices.retain(|device| {
        // SAFETY: the three properties hold a UInt32.
        let (allowed, hidden, transport) = unsafe {
            (
                read::<u32>(*device, input(kAudioDevicePropertyDeviceCanBeDefaultDevice)),
                read::<u32>(*device, global(kAudioDevicePropertyIsHidden)),
                read::<u32>(*device, global(kAudioDevicePropertyTransportType)),
            )
        };
        let pretended = [kAudioDeviceTransportTypeVirtual, kAudioDeviceTransportTypeAggregate];
        allowed.is_ok_and(|value| value != 0)
            && hidden.unwrap_or(0) == 0
            && !transport.is_ok_and(|kind| pretended.contains(&kind))
    });
    Ok(devices)
}

fn input(selector: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
    address(selector, kAudioObjectPropertyScopeInput)
}
