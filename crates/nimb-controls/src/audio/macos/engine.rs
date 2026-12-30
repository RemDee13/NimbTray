//! Plays programs at a level that macOS does not offer, and on a device of their own.
//!
//! For each program that was changed, macOS hands over its sound (a process tap) and mutes the
//! original. A private device made of the wanted output and of that sound plays it again. Nothing
//! exists for a program that nobody has changed, and nothing runs while a changed one is silent.
//!
//! macOS asks the user before it hands over the sound of others, and it does not say what the
//! answer was: without a permission there is only silence. So a first look goes to the programs
//! with their own sound still on, together with a signal of ours that is too quiet to hear.
//!
//! Everything here happens on one queue. Making the first device takes as long as the user thinks
//! about the question.

use std::{
    ffi::{CStr, c_void},
    mem::transmute,
    ptr::NonNull,
    slice,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
    time::Duration,
};

use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained, DispatchTime};
use objc2::{AnyThread, rc::Retained, runtime::AnyClass};
use objc2_core_audio::{
    AudioHardwareCreateAggregateDevice, AudioHardwareDestroyAggregateDevice, AudioObjectID,
    CATapDescription, CATapMuteBehavior, kAudioAggregateDeviceIsPrivateKey,
    kAudioAggregateDeviceIsStackedKey, kAudioAggregateDeviceMainSubDeviceKey,
    kAudioAggregateDeviceNameKey, kAudioAggregateDeviceSubDeviceListKey,
    kAudioAggregateDeviceTapListKey, kAudioAggregateDeviceUIDKey,
    kAudioDevicePropertyNominalSampleRate, kAudioSubDeviceUIDKey, kAudioSubTapDriftCompensationKey,
    kAudioSubTapUIDKey,
};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFRetained, CFString, CFType, Type};
use objc2_foundation::{NSArray, NSNumber, NSString, NSUUID};

use super::{
    Listener,
    blend::{Blend, Block},
    check, global,
};
use crate::{Callback, Error, Result, audio::Access};

const NAME: &str = "NimbTray";
/// The smallest step of 16 bits. Nobody hears it, and it is not nothing.
const SIGNAL: f32 = 1.0 / 32_768.0;
/// How long the first look takes at most, and how often it looks.
const LOOK: Duration = Duration::from_secs(1);
const GLANCE: Duration = Duration::from_millis(20);
/// How often something that runs is looked after.
const TICK: i64 = 1_000_000_000;
/// A device that does not move after so many attempts is left alone.
const ATTEMPTS: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Device {
    pub object: AudioObjectID,
    pub id: String,
}

/// What should happen to one program.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Want {
    pub id: String,
    /// All processes of it that know the audio system, in order.
    pub processes: Vec<AudioObjectID>,
    /// The device that it plays on, and the one that it should be heard on.
    pub from: Device,
    pub to: Device,
    pub gain: f32,
    pub plays: bool,
}

impl Want {
    fn is_same_way(&self, other: &Self) -> bool {
        self.id == other.id
            && self.processes == other.processes
            && self.from == other.from
            && self.to == other.to
    }
}

pub(super) struct Engine(Arc<Inner>);

struct Inner {
    queue: DispatchRetained<DispatchQueue>,
    on_access: Callback<Access>,
    /// The latest wishes. Only they matter when the queue is free again.
    wants: Mutex<Vec<Want>>,
    is_new: AtomicBool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    access: Access,
    voices: Vec<Voice>,
    ticks: bool,
    closed: bool,
}

impl Engine {
    pub(super) fn new(on_access: Callback<Access>) -> Self {
        let queue = DispatchQueue::new("nimbtray.engine", DispatchQueueAttr::SERIAL);
        let (wants, is_new) = (Mutex::default(), AtomicBool::default());
        Self(Arc::new(Inner { queue, on_access, wants, is_new, state: Mutex::default() }))
    }

    pub(super) fn set(&self, wants: Vec<Want>) {
        {
            let mut latest = lock(&self.0.wants);
            if *latest == wants {
                return;
            }
            *latest = wants;
        }
        self.0.post();
    }

    /// The user may have answered differently in the meantime.
    pub(super) fn ask_again(&self) {
        let inner = self.0.clone();
        self.0.queue.exec_async(move || {
            {
                let mut state = lock(&inner.state);
                if state.access != Access::Refused {
                    return;
                }
                state.access = Access::Unknown;
            }
            inner.settle();
        });
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        lock(&self.0.wants).clear();
        // Not here, because a question may still be open. The end of the program has the same
        // effect: the system gives the sound back.
        let inner = self.0.clone();
        self.0.queue.exec_async(move || {
            let voices = {
                let mut state = lock(&inner.state);
                state.closed = true;
                std::mem::take(&mut state.voices)
            };
            drop(voices);
        });
    }
}

impl Inner {
    fn post(self: &Arc<Self>) {
        if !self.is_new.swap(true, Relaxed) {
            let inner = self.clone();
            self.queue.exec_async(move || inner.settle());
        }
    }

    /// Makes the wishes come true. Only on the queue.
    fn settle(self: &Arc<Self>) {
        self.is_new.store(false, Relaxed);
        let mut wants = lock(&self.wants).clone();
        let access = lock(&self.state).access;
        if !wants.is_empty() && access == Access::Unknown {
            let access = look(&wants);
            lock(&self.state).access = access;
            (self.on_access)(access);
            // The user has thought about the question, and the hand has gone on.
            self.is_new.store(false, Relaxed);
            wants.clone_from(&lock(&self.wants));
        }
        let mut state = lock(&self.state);
        if state.closed || state.access != Access::Granted {
            wants.clear();
        }
        let mut before = std::mem::take(&mut state.voices);
        for want in wants {
            let known = before.iter().position(|voice| voice.want.is_same_way(&want));
            let voice = match known.and_then(|place| before.get(place).map(|voice| (place, voice)))
            {
                Some((place, voice)) if !voice.is_stale() => Ok(before.swap_remove(place)),
                stale => {
                    let attempts = stale.map_or(0, |(_, voice)| voice.attempts + 1);
                    Voice::new(&want, self).map(|voice| Voice { attempts, ..voice })
                }
            };
            match voice {
                Ok(mut voice) => {
                    voice.follow(want);
                    state.voices.push(voice);
                }
                Err(error) => {
                    nimb_core::log_error!("cannot change the sound of {}: {error}", want.id)
                }
            }
        }
        // Only now, or a program that got a new way would be heard as it is in between.
        drop(before);
        if !state.ticks && state.voices.iter().any(Voice::runs) {
            state.ticks = true;
            self.tick_later();
        }
    }

    fn tick_later(self: &Arc<Self>) {
        // A weak one, so that nothing stays only for a clock.
        let inner = Arc::downgrade(self);
        let _ = self.queue.after(DispatchTime::NOW.time(TICK), move || {
            if let Some(inner) = inner.upgrade() {
                inner.tick();
            }
        });
    }

    /// Only while something runs.
    fn tick(self: &Arc<Self>) {
        let mut state = lock(&self.state);
        state.ticks = false;
        let mut suspicious = false;
        for voice in &mut state.voices {
            suspicious |= voice.look_after();
        }
        if suspicious {
            // The permission may have been taken away, and then the program would stay silent.
            let wants: Vec<_> = state.voices.iter().map(|voice| voice.want.clone()).collect();
            let access = look(&wants);
            if access == Access::Granted {
                state.voices.iter_mut().for_each(|voice| voice.may_be_silent = true);
            } else {
                state.access = access;
                state.voices.clear();
                drop(state);
                (self.on_access)(access);
                return;
            }
        }
        let is_stale = state.voices.iter().any(Voice::is_stale);
        if state.voices.iter().any(Voice::runs) {
            state.ticks = true;
            self.tick_later();
        }
        drop(state);
        if is_stale {
            self.settle();
        }
    }
}

/// Whether we may hear other programs. Asks the user the first time, and returns when there is
/// an answer. Nothing is muted meanwhile.
fn look(wants: &[Want]) -> Access {
    let Some(want) = wants.first() else { return Access::Unknown };
    // A device that has just changed, or a busy computer, looks like a refusal for a moment.
    match look_once(want) {
        Access::Granted => Access::Granted,
        _ => look_once(want),
    }
}

fn look_once(want: &Want) -> Access {
    let mut processes = want.processes.clone();
    // Ours is there as well, or a program that is silent at the moment would look like a refusal.
    processes.extend(own_process());
    let blend = Blend::new(0.0);
    let heard = Tap::new(&processes, &want.from.id, CATapMuteBehavior::Unmuted).and_then(|tap| {
        let joint = Joint::new(&tap, &want.from.id, Work { blend, signal: SIGNAL })?;
        joint.start()?;
        let mut waited = Duration::ZERO;
        while waited < LOOK {
            if joint.work.blend.buffers() > 0 && joint.work.blend.silent() == 0 {
                return Ok(true);
            }
            thread::sleep(GLANCE);
            waited += GLANCE;
        }
        Ok(false)
    });
    match heard {
        Ok(true) => Access::Granted,
        Ok(false) => Access::Refused,
        Err(error) => {
            nimb_core::log_error!("cannot hear other programs: {error}");
            Access::Refused
        }
    }
}

fn own_process() -> Option<AudioObjectID> {
    super::programs::processes().ok()?.into_iter().find(|process| {
        super::programs::pid(*process)
            .is_some_and(|pid| u32::try_from(pid) == Ok(std::process::id()))
    })
}

/// The sound of one program on its way.
struct Voice {
    want: Want,
    /// Stands before the tap, because it goes first.
    joint: Option<Joint>,
    tap: Tap,
    /// The rates of both devices.
    _rates: Vec<Listener>,
    has_new_rate: Arc<AtomicBool>,
    /// Buffers at the last look, and whether there were no more since then.
    buffers: u32,
    is_stuck: bool,
    /// How often it was made again for that.
    attempts: u32,
    /// It was looked at, and it is silent by itself.
    may_be_silent: bool,
}

impl Voice {
    /// The program is silent from here on, until [`Self::follow`] lets its sound through.
    fn new(want: &Want, inner: &Arc<Inner>) -> Result<Self> {
        let tap = Tap::new(&want.processes, &want.from.id, CATapMuteBehavior::Muted)?;
        let has_new_rate = Arc::new(AtomicBool::default());
        let rate = |device: &Device| {
            let (changed, weak) = (has_new_rate.clone(), Arc::downgrade(inner));
            let rate = global(kAudioDevicePropertyNominalSampleRate);
            // Without it the look after a second still finds out.
            Listener::new(device.object, rate, &inner.queue, move || {
                changed.store(true, Relaxed);
                if let Some(inner) = weak.upgrade() {
                    inner.settle();
                }
            })
            .ok()
        };
        let devices = [Some(&want.from), Some(&want.to).filter(|to| **to != want.from)];
        let rates = devices.into_iter().flatten().filter_map(rate).collect();
        Ok(Self {
            want: want.clone(),
            joint: None,
            tap,
            _rates: rates,
            has_new_rate,
            buffers: 0,
            is_stuck: false,
            attempts: 0,
            may_be_silent: false,
        })
    }

    fn runs(&self) -> bool {
        self.joint.as_ref().is_some_and(|joint| joint.runs)
    }

    /// Has to be made again.
    fn is_stale(&self) -> bool {
        self.has_new_rate.load(Relaxed) || (self.is_stuck && self.attempts < ATTEMPTS)
    }

    fn follow(&mut self, want: Want) {
        let (gain, plays) = (want.gain, want.plays);
        self.want = want;
        // For nothing at all the original is muted, and that is enough.
        if self.joint.is_none() && gain > 0.0 {
            let work = Work { blend: Blend::new(gain), signal: 0.0 };
            match Joint::new(&self.tap, &self.want.to.id, work) {
                Ok(joint) => self.joint = Some(joint),
                Err(error) => nimb_core::log_error!("cannot play {}: {error}", self.want.id),
            }
        }
        let Some(joint) = &mut self.joint else { return };
        joint.work.blend.wanted.set(gain);
        // One that goes to nothing runs on until the next look, or the end would click.
        if plays && gain > 0.0 && !joint.runs {
            match joint.start() {
                Ok(()) => joint.runs = true,
                Err(error) => nimb_core::log_error!("cannot play {}: {error}", self.want.id),
            }
            self.buffers = joint.work.blend.buffers();
        } else if !plays && joint.runs {
            joint.stop();
        }
    }

    /// Returns true when there is only silence, although the program plays.
    fn look_after(&mut self) -> bool {
        let Some(joint) = self.joint.as_mut().filter(|joint| joint.runs) else { return false };
        if self.want.gain == 0.0 {
            joint.stop();
            return false;
        }
        let (buffers, silent) = (joint.work.blend.buffers(), joint.work.blend.silent());
        self.is_stuck = buffers == self.buffers;
        self.buffers = buffers;
        if !self.is_stuck {
            self.attempts = 0;
        }
        if silent == 0 {
            self.may_be_silent = false;
        }
        // At least a second, whatever the rate is.
        silent > 48_000 && !self.may_be_silent
    }
}

/// The sound of some processes, before it reaches a device.
struct Tap {
    object: AudioObjectID,
    id: Retained<NSUUID>,
}

type CreateTap = unsafe extern "C-unwind" fn(*const CATapDescription, *mut AudioObjectID) -> i32;
type DestroyTap = unsafe extern "C-unwind" fn(AudioObjectID) -> i32;

/// macOS has it since 14.2. A link to it would keep the program from starting on 14.0.
fn function(name: &CStr) -> Option<NonNull<c_void>> {
    // SAFETY: the name ends with a zero, and the search has no other conditions.
    NonNull::new(unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) })
}

/// Whether this macOS hands over the sound of programs.
pub(super) fn is_possible() -> bool {
    function(c"AudioHardwareCreateProcessTap").is_some()
        && function(c"AudioHardwareDestroyProcessTap").is_some()
        && AnyClass::get(c"CATapDescription").is_some()
}

impl Tap {
    fn new(processes: &[AudioObjectID], from: &str, mutes: CATapMuteBehavior) -> Result<Self> {
        let unavailable = || Error::unavailable("this macOS keeps the sound of programs apart");
        if !is_possible() {
            return Err(unavailable());
        }
        let create = function(c"AudioHardwareCreateProcessTap").ok_or_else(unavailable)?;
        // SAFETY: the function has this signature since it exists.
        let create = unsafe { transmute::<NonNull<c_void>, CreateTap>(create) };
        let processes: Vec<_> = processes.iter().map(|object| NSNumber::new_u32(*object)).collect();
        let processes = NSArray::from_retained_slice(&processes);
        // The stream of the device itself. A mix for two ears is quieter on devices with more.
        // SAFETY: the list holds numbers of processes, and the class exists.
        let description = unsafe {
            CATapDescription::initWithProcesses_andDeviceUID_withStream(
                CATapDescription::alloc(),
                &processes,
                &NSString::from_str(from),
                0,
            )
        };
        // SAFETY: plain settings of an object that nobody else has yet.
        let id = unsafe {
            description.setName(&NSString::from_str(NAME));
            description.setPrivate(true);
            description.setMuteBehavior(mutes);
            description.UUID()
        };
        let mut object = 0;
        // SAFETY: the description and the result outlive the call.
        let status = unsafe { create(&raw const *description, &raw mut object) };
        check("AudioHardwareCreateProcessTap", status)?;
        Ok(Self { object, id })
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        let Some(destroy) = function(c"AudioHardwareDestroyProcessTap") else { return };
        // SAFETY: the function has this signature, and the tap was created in `new`.
        unsafe { transmute::<NonNull<c_void>, DestroyTap>(destroy)(self.object) };
    }
}

/// What the thread of the audio system does.
struct Work {
    blend: Blend,
    /// Added to the output, so that there is something to hear for the first look.
    signal: f32,
}

/// A private device: one output together with the sound of a tap.
struct Joint {
    device: AudioObjectID,
    callback: Option<IoProc>,
    /// Shared with the callback, which is gone before this is.
    work: Box<Work>,
    runs: bool,
}

impl Joint {
    fn new(tap: &Tap, to: &str, work: Work) -> Result<Self> {
        let text = |text: &str| CFString::from_str(text).into();
        let key = |key: &CStr| CFString::from_str(&key.to_string_lossy());
        let flag = |on: bool| CFBoolean::new(on).retain().into();
        let part = dictionary([(key(kAudioSubDeviceUIDKey), text(to))]);
        let sound = dictionary([
            (key(kAudioSubTapUIDKey), text(&tap.id.UUIDString().to_string())),
            (key(kAudioSubTapDriftCompensationKey), flag(true)),
        ]);
        let list = |one| CFArray::from_retained_objects(&[one]).as_opaque().retain().into();
        let description = dictionary([
            (key(kAudioAggregateDeviceNameKey), text(NAME)),
            (key(kAudioAggregateDeviceUIDKey), text(&NSUUID::new().UUIDString().to_string())),
            (key(kAudioAggregateDeviceMainSubDeviceKey), text(to)),
            (key(kAudioAggregateDeviceIsPrivateKey), flag(true)),
            (key(kAudioAggregateDeviceIsStackedKey), flag(false)),
            (key(kAudioAggregateDeviceSubDeviceListKey), list(part)),
            (key(kAudioAggregateDeviceTapListKey), list(sound)),
        ]);
        let mut device = 0;
        // SAFETY: the description has the keys and types that the header asks for, and the result
        // outlives the call.
        let status = unsafe {
            AudioHardwareCreateAggregateDevice(description.as_opaque(), NonNull::from(&mut device))
        };
        check("AudioHardwareCreateAggregateDevice", status)?;
        let mut joint = Self { device, callback: None, work: Box::new(work), runs: false };
        let data = (&raw const *joint.work).cast_mut().cast();
        let mut callback = None;
        // SAFETY: the callback has the right signature, and the data live until it is gone.
        let status =
            unsafe { AudioDeviceCreateIOProcID(device, play, data, NonNull::from(&mut callback)) };
        check("AudioDeviceCreateIOProcID", status)?;
        joint.callback = callback;
        Ok(joint)
    }

    fn start(&self) -> Result<()> {
        // SAFETY: both were created in `new`.
        check("AudioDeviceStart", unsafe { AudioDeviceStart(self.device, self.callback) })
    }

    fn stop(&mut self) {
        // SAFETY: as above.
        unsafe { AudioDeviceStop(self.device, self.callback) };
        self.runs = false;
    }
}

impl Drop for Joint {
    fn drop(&mut self) {
        self.stop();
        // SAFETY: both were created in `new`, and this is the end of them.
        unsafe {
            if self.callback.is_some() {
                AudioDeviceDestroyIOProcID(self.device, self.callback);
            }
            AudioHardwareDestroyAggregateDevice(self.device);
        }
    }
}

type Description = CFDictionary<CFString, CFType>;

fn dictionary<const N: usize>(
    entries: [(CFRetained<CFString>, CFRetained<CFType>); N],
) -> CFRetained<Description> {
    let keys: Vec<&CFString> = entries.iter().map(|(key, _)| &**key).collect();
    let values: Vec<&CFType> = entries.iter().map(|(_, value)| &**value).collect();
    CFDictionary::from_slices(&keys, &values)
}

/// `AudioBuffer` of CoreAudioBaseTypes.h.
#[repr(C)]
struct AudioBuffer {
    channels: u32,
    bytes: u32,
    data: *mut f32,
}

/// `AudioBufferList` of the same file. More buffers follow the first one.
#[repr(C)]
struct AudioBufferList {
    count: u32,
    first: [AudioBuffer; 1],
}

type IoProc = unsafe extern "C-unwind" fn(
    AudioObjectID,
    *const c_void,
    *const AudioBufferList,
    *const c_void,
    *mut AudioBufferList,
    *const c_void,
    *mut c_void,
) -> i32;

// AudioHardware.h. The bindings have them only together with one more crate for the types above.
unsafe extern "C-unwind" {
    fn AudioDeviceCreateIOProcID(
        device: AudioObjectID,
        callback: IoProc,
        data: *mut c_void,
        id: NonNull<Option<IoProc>>,
    ) -> i32;
    fn AudioDeviceDestroyIOProcID(device: AudioObjectID, id: Option<IoProc>) -> i32;
    fn AudioDeviceStart(device: AudioObjectID, id: Option<IoProc>) -> i32;
    fn AudioDeviceStop(device: AudioObjectID, id: Option<IoProc>) -> i32;
}

/// # Safety
///
/// The list is the one of the running callback.
unsafe fn buffers<'a>(list: *const AudioBufferList) -> &'a [AudioBuffer] {
    if list.is_null() {
        return &[];
    }
    // SAFETY: the system passes a valid list with so many buffers behind each other.
    unsafe { slice::from_raw_parts((&raw const (*list).first).cast(), (*list).count as usize) }
}

/// Runs on the thread of the audio system.
///
/// # Safety
///
/// Only the system calls it, with the data that it was registered with.
unsafe extern "C-unwind" fn play(
    _device: AudioObjectID,
    _now: *const c_void,
    input: *const AudioBufferList,
    _input_time: *const c_void,
    output: *mut AudioBufferList,
    _output_time: *const c_void,
    data: *mut c_void,
) -> i32 {
    // SAFETY: `Joint` keeps the data until the callback is gone, and shares them only as a
    // reference. Both lists are valid during the call.
    let (work, input, output) =
        unsafe { (&*data.cast::<Work>(), buffers(input), buffers(output.cast_const())) };
    let length = |buffer: &AudioBuffer| buffer.bytes as usize / size_of::<f32>();
    let mut outputs = output.iter().filter(|buffer| !buffer.data.is_null());
    let Some(first) = outputs.next() else { return 0 };
    for other in outputs {
        // SAFETY: a buffer of the system for this call, of the length that it says.
        unsafe { slice::from_raw_parts_mut(other.data, length(other)) }.fill(0.0);
    }
    // The sound of the tap comes after everything that the device itself hears.
    let source = input.last().filter(|buffer| !buffer.data.is_null());
    let samples: &[f32] = match source {
        // SAFETY: as above, and nobody writes to it.
        Some(source) => unsafe { slice::from_raw_parts(source.data, length(source)) },
        None => &[],
    };
    let source = Block { samples, channels: source.map_or(0, |source| source.channels as usize) };
    // SAFETY: as above, and it is another buffer than the input.
    let samples = unsafe { slice::from_raw_parts_mut(first.data, length(first)) };
    let mut target = Block { samples, channels: first.channels as usize };
    work.blend.run(&source, &mut target);
    if work.signal != 0.0 {
        for (index, sample) in target.samples.iter_mut().enumerate() {
            *sample += if index / 64 % 2 == 0 { work.signal } else { -work.signal };
        }
    }
    0
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}
