//! All microphones at once, because an application can use another one than the system does.
//! Nothing is watched while they are on.
//!
//! An iPhone nearby is in the list as well, and nobody can silence it. It hears only while a
//! program has chosen it, so it counts only then.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use nimb_core::support::Support;
use objc2_core_audio::{
    AudioObjectID, AudioObjectPropertyAddress, AudioObjectPropertySelector,
    kAudioDevicePropertyDeviceCanBeDefaultDevice, kAudioDevicePropertyDeviceIsRunningSomewhere,
    kAudioDevicePropertyDeviceUID, kAudioDevicePropertyIsHidden, kAudioDevicePropertyMute,
    kAudioDevicePropertyTransportType, kAudioDevicePropertyVolumeScalar,
    kAudioDeviceTransportTypeAggregate, kAudioDeviceTransportTypeBuiltIn,
    kAudioDeviceTransportTypeVirtual, kAudioHardwarePropertyDefaultInputDevice,
    kAudioHardwarePropertyDevices, kAudioObjectPropertyName, kAudioObjectPropertyScopeInput,
};

use super::{Listener, SYSTEM, address, global, objects, read, read_string, settable, write};
use crate::{
    Callback, Error, Result,
    audio::{Input, Microphones},
};

/// For a microphone without a switch that somebody else has turned down to nothing.
const USUAL_VOLUME: f32 = 0.75;

/// Programs need a moment to follow the system to another microphone. How often to look, and
/// how long to wait in between.
const LOOKS: u32 = 10;
const PAUSE: Duration = Duration::from_millis(40);

pub(in crate::audio) fn support() -> Support {
    Support::Full
}

pub(in crate::audio) struct Backend(Arc<Inner>);

struct Inner {
    queue: DispatchRetained<DispatchQueue>,
    on_change: Callback<Microphones>,
    state: Mutex<State>,
}

/// A microphone that was turned off here.
#[derive(Debug, Clone, PartialEq)]
struct Silenced {
    /// Stays the same after it was plugged in again, unlike the number of the device.
    id: String,
    /// The volume from before, where there is no switch.
    volume: Option<f32>,
}

#[derive(Default)]
struct State {
    silenced: Vec<Silenced>,
    /// The system used one without a switch, and now it uses the other one.
    moved: Option<(AudioObjectID, AudioObjectID)>,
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

    pub(in crate::audio) fn resume(kept: &str, on_change: Callback<Microphones>) -> Self {
        let this = Self::new(on_change);
        let (silenced, moved) = parse(kept);
        let devices = microphones().unwrap_or_default();
        let find = |id: String| devices.iter().copied().find(|device| id_of(*device) == id);
        let moved = moved.and_then(|(from, to)| Some((find(from)?, find(to)?)));
        {
            let mut state = this.0.state();
            state.silenced = silenced;
            state.moved = moved;
        }
        // Without this only the news about them is missing.
        let _ = this.0.follow();
        this
    }

    pub(in crate::audio) fn kept(&self) -> String {
        let state = self.0.state();
        let moved = state.moved.map(|(from, to)| (id_of(from), id_of(to)));
        format(&state.silenced, moved.as_ref())
    }

    pub(in crate::audio) fn state(&self) -> Result<Microphones> {
        state()
    }

    pub(in crate::audio) fn turn(&self, on: bool) -> Result<Microphones> {
        let devices = microphones()?;
        // Before the change, so nobody reports what is done here.
        let (silenced, moved, listeners) = {
            let mut state = self.0.state();
            let State { silenced, moved, listeners } = &mut *state;
            (std::mem::take(silenced), moved.take(), std::mem::take(listeners))
        };
        drop(listeners);
        let mut done = Ok(());
        if on {
            let moved = moved.filter(|(from, _)| devices.contains(from));
            for device in devices {
                let Some(control) = Control::of(device).filter(|control| !control.is_live(device))
                else {
                    continue;
                };
                let id = id_of(device);
                let before = silenced.iter().find(|known| known.id == id);
                done = done.and(control.restore(device, before.and_then(|known| known.volume)));
            }
            // Unless the user has picked something else since then.
            if let Some((from, to)) = moved
                && default_input() == Ok(to)
            {
                done = done.and(set_default_input(from));
            }
        } else {
            // Silence matters more than where the system listens.
            let moved = moved.or(leave_stubborn(&devices).unwrap_or_default());
            self.0.state().moved = moved;
            done = self.0.silence(devices);
            done = done.and(self.0.follow());
        }
        done.and_then(|()| state())
    }
}

/// Whoever records with the microphone of the system goes with it to one that can be silenced.
fn leave_stubborn(devices: &[AudioObjectID]) -> Result<Option<(AudioObjectID, AudioObjectID)>> {
    let from = default_input()?;
    if !devices.contains(&from) || Control::of(from).is_some() {
        return Ok(None);
    }
    let own = |device: &&AudioObjectID| {
        transport(**device).is_ok_and(|kind| kind == kAudioDeviceTransportTypeBuiltIn)
    };
    let tame = || devices.iter().filter(|device| Control::of(**device).is_some());
    let Some(to) = tame().find(own).or_else(|| tame().next()) else { return Ok(None) };
    set_default_input(*to)?;
    for _ in 0..LOOKS {
        if !is_used(from) {
            break;
        }
        thread::sleep(PAUSE);
    }
    Ok(Some((from, *to)))
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn silence(&self, devices: Vec<AudioObjectID>) -> Result<()> {
        let mut done = Ok(());
        for device in devices {
            let Some(control) = Control::of(device).filter(|control| control.is_live(device))
            else {
                continue;
            };
            match control.silence(device) {
                Ok(volume) => {
                    let id = id_of(device);
                    let mut state = self.state();
                    // It was plugged in again, and what it had at first counts.
                    if !state.silenced.iter().any(|known| known.id == id) {
                        state.silenced.push(Silenced { id, volume });
                    }
                }
                Err(error) => done = done.and(Err(error)),
            }
        }
        done
    }

    /// Listens to every microphone and to the list of them.
    fn follow(self: &Arc<Self>) -> Result<()> {
        let mut listeners = vec![self.listen(
            SYSTEM,
            global(kAudioHardwarePropertyDevices),
            Self::devices_changed,
        )?];
        for device in microphones()? {
            let used = global(kAudioDevicePropertyDeviceIsRunningSomewhere);
            let address = Control::of(device).map_or(used, Control::address);
            listeners.push(self.listen(device, address, Self::level_changed)?);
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
        let Ok(devices) = microphones() else { return };
        if self.state().listeners.is_empty() {
            return;
        }
        let _ = self.silence(devices);
        let _ = self.follow();
        self.tell();
    }

    /// Another application may have turned one on again, and then it is on. Or it has begun to
    /// use one that has no switch.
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

/// Empty if the system does not tell it.
fn id_of(device: AudioObjectID) -> String {
    read_string(device, global(kAudioDevicePropertyDeviceUID)).unwrap_or_default()
}

const SWITCHED: &str = "switch";
const FROM: &str = "from";
const TO: &str = "to";

/// One line, with a tab between the parts: `switch=`, or the volume, or `from=` and `to=`, each
/// with the microphone behind it.
fn format(silenced: &[Silenced], moved: Option<&(String, String)>) -> String {
    let silenced = silenced.iter().map(|one| {
        let how = one.volume.map_or_else(|| SWITCHED.into(), |volume| volume.to_string());
        format!("{how}={}", one.id)
    });
    let moved = moved.map(|(from, to)| format!("{FROM}={from}\t{TO}={to}"));
    silenced.chain(moved).collect::<Vec<_>>().join("\t")
}

/// Leaves out what makes no sense.
fn parse(line: &str) -> (Vec<Silenced>, Option<(String, String)>) {
    let (mut silenced, mut from, mut to) = (Vec::new(), None, None);
    for (how, id) in line.split('\t').filter_map(|part| part.split_once('=')) {
        let id = id.to_owned();
        match how {
            FROM => from = Some(id),
            TO => to = Some(id),
            SWITCHED => silenced.push(Silenced { id, volume: None }),
            volume => {
                let volume = volume.parse().ok().filter(|volume| (0.0..=1.0).contains(volume));
                silenced.extend(volume.map(|volume| Silenced { id, volume: Some(volume) }));
            }
        }
    }
    (silenced, from.zip(to))
}

/// What one microphone does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ear {
    Silent,
    Live,
    /// It has no switch, and no program uses it.
    Idle(AudioObjectID),
    /// It has no switch, and a program listens.
    Heard(AudioObjectID),
}

fn ear(device: AudioObjectID) -> Ear {
    match Control::of(device) {
        Some(control) if control.is_live(device) => Ear::Live,
        Some(_) => Ear::Silent,
        None if is_used(device) => Ear::Heard(device),
        None => Ear::Idle(device),
    }
}

fn judge(ears: &[Ear], name: impl Fn(AudioObjectID) -> String) -> Microphones {
    if ears.is_empty() {
        return Microphones::Missing;
    }
    if ears.contains(&Ear::Live) {
        return Microphones::On;
    }
    let heard = ears.iter().find_map(|ear| match ear {
        Ear::Heard(device) => Some(*device),
        _ => None,
    });
    // Where nothing can be silenced, nobody may believe that it was.
    let idle = || match ears {
        [Ear::Idle(device), ..] if !ears.contains(&Ear::Silent) => Some(*device),
        _ => None,
    };
    heard.or_else(idle).map_or(Microphones::Off, |device| Microphones::OnlyLeft(name(device)))
}

fn state() -> Result<Microphones> {
    let ears: Vec<_> = microphones()?.into_iter().map(ear).collect();
    Ok(judge(&ears, |device| {
        read_string(device, global(kAudioObjectPropertyName)).unwrap_or_default()
    }))
}

/// Whether any program records with it.
fn is_used(device: AudioObjectID) -> bool {
    // SAFETY: the property holds a UInt32.
    unsafe { read::<u32>(device, global(kAudioDevicePropertyDeviceIsRunningSomewhere)) }
        .is_ok_and(|used| used != 0)
}

fn default_input() -> Result<AudioObjectID> {
    // SAFETY: the default device property holds an AudioObjectID.
    unsafe { read(SYSTEM, global(kAudioHardwarePropertyDefaultInputDevice)) }
}

/// The one that the system uses, with its level.
pub(in crate::audio) fn input_now() -> Option<Input> {
    let device = default_input().ok().filter(|device| *device != 0)?;
    let name = read_string(device, global(kAudioObjectPropertyName)).ok()?;
    let level = settable(device, input(kAudioDevicePropertyVolumeScalar))
        // SAFETY: the volume property holds a Float32.
        .and_then(|address| unsafe { read::<f32>(device, address) }.ok());
    Some(Input { name, level: level.map(|level| level.clamp(0.0, 1.0)) })
}

pub(in crate::audio) fn set_input_level(level: f32) -> Result<()> {
    let device = default_input()?;
    let address = settable(device, input(kAudioDevicePropertyVolumeScalar))
        .ok_or_else(|| Error::unavailable("this microphone has no level"))?;
    // SAFETY: the volume property holds a Float32.
    unsafe { write(device, address, &level) }
}

fn set_default_input(device: AudioObjectID) -> Result<()> {
    // SAFETY: the default device property holds an AudioObjectID.
    unsafe { write(SYSTEM, global(kAudioHardwarePropertyDefaultInputDevice), &device) }
}

fn transport(device: AudioObjectID) -> Result<u32> {
    // SAFETY: the property holds a UInt32.
    unsafe { read(device, global(kAudioDevicePropertyTransportType)) }
}

/// Without what other programs only pretend to be.
fn microphones() -> Result<Vec<AudioObjectID>> {
    let mut devices = objects(global(kAudioHardwarePropertyDevices))?;
    devices.retain(|device| {
        // SAFETY: both properties hold a UInt32.
        let (allowed, hidden) = unsafe {
            (
                read::<u32>(*device, input(kAudioDevicePropertyDeviceCanBeDefaultDevice)),
                read::<u32>(*device, global(kAudioDevicePropertyIsHidden)),
            )
        };
        let pretended = [kAudioDeviceTransportTypeVirtual, kAudioDeviceTransportTypeAggregate];
        allowed.is_ok_and(|value| value != 0)
            && hidden.unwrap_or(0) == 0
            && !transport(*device).is_ok_and(|kind| pretended.contains(&kind))
    });
    Ok(devices)
}

fn input(selector: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
    address(selector, kAudioObjectPropertyScopeInput)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_run_knows_what_was_turned_off() {
        let one = |id: &str, volume| Silenced { id: id.into(), volume };
        let silenced = [one("BuiltInMicrophoneDevice", None), one("USB Audio:1=2,0", Some(0.35))];
        let moved = ("phone=1".to_owned(), "BuiltInMicrophoneDevice".to_owned());
        let line = format(&silenced, Some(&moved));
        assert!(!line.contains('\n'));
        assert_eq!(parse(&line), (silenced.to_vec(), Some(moved)));
        assert_eq!(parse(&format(&silenced, None)), (silenced.to_vec(), None));
        assert_eq!(parse(""), (Vec::new(), None));
        let damaged = "NaN=a\t7=b\tnothing\tto=c\tswitch=d";
        assert_eq!(parse(damaged), (vec![one("d", None)], None));
    }

    #[test]
    fn a_phone_nearby_counts_only_while_somebody_listens_to_it() {
        use Ear::{Heard, Idle, Live, Silent};

        let judge = |ears: &[Ear]| judge(ears, |device| format!("phone {device}"));
        let phone = || Microphones::OnlyLeft("phone 7".into());
        assert_eq!(judge(&[]), Microphones::Missing);
        assert_eq!(judge(&[Idle(7), Live]), Microphones::On);
        assert_eq!(judge(&[Idle(7), Silent]), Microphones::Off);
        assert_eq!(judge(&[Silent, Heard(7)]), phone());
        assert_eq!(judge(&[Heard(7), Live, Silent]), Microphones::On);
        assert_eq!(judge(&[Silent, Silent]), Microphones::Off);
        assert_eq!(judge(&[Idle(7)]), phone(), "nothing was silenced");
    }
}
