//! Checks against the real system. They briefly change volume, mute, output and
//! brightness and put the old values back, also when a check fails.
//!
//! `cargo test -p nimb-controls --test live -- --ignored --test-threads=1`

#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used)]

use std::{
    process::Command,
    ptr::NonNull,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

use nimb_controls::{
    audio::{AudioControl, Change, Level, Microphone, Microphones, OutputDevice},
    awake::{KeepAwake, Scope},
    battery::{self, PowerMonitor},
    brightness::Brightness,
    sound,
};
use objc2_core_audio::{
    AudioHardwareCreateAggregateDevice, AudioHardwareDestroyAggregateDevice, AudioObjectID,
};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFString, CFType};

const WAIT: Duration = Duration::from_secs(3);
/// Long enough to notice an event that should not come.
const QUIET: Duration = Duration::from_millis(400);
const STEP: f32 = 0.03;

/// Runs a closure on drop, so that a failed check also restores the old value.
struct Restore<F: FnMut()>(F);

impl<F: FnMut()> Drop for Restore<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

#[test]
fn old_values_return_after_a_failure() {
    let value = std::cell::Cell::new(1);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _restore = Restore(|| value.set(1));
        value.set(2);
        // Unlike `panic!`, this does not print a message that looks like a failed test.
        std::panic::resume_unwind(Box::new(()));
    }));
    assert!(result.is_err());
    assert_eq!(value.get(), 1);
}

/// Off for less than a second. Do not run it while somebody is in a call.
#[test]
#[ignore = "turns the microphones off for a moment"]
fn microphones_go_off_and_come_back() {
    let (sender, changes) = mpsc::channel();
    let sender = Mutex::new(sender);
    let microphone = Microphone::new(move |now| drop(sender.lock().unwrap().send(now)));
    let before = microphone.state().unwrap();
    assert_eq!(before, Microphones::On, "a microphone that is off already is left alone");
    let _restore = Restore(|| drop(microphone.turn(true)));
    let off = microphone.turn(false).unwrap();
    assert_eq!(off, Microphones::Off);
    assert_eq!(changes.recv_timeout(QUIET).ok(), None, "nobody has to hear about it");
    // Another program turns them on.
    let other = Microphone::new(|_| {});
    assert_eq!(other.turn(true).unwrap(), Microphones::On);
    assert_eq!(changes.recv_timeout(WAIT).unwrap(), Microphones::On);
    assert_eq!(microphone.turn(true).unwrap(), Microphones::On);
}

fn audio() -> (AudioControl, Receiver<Change>) {
    let (sender, changes) = mpsc::channel();
    let control = AudioControl::new(move |change| {
        let _ = sender.send(change);
    })
    .unwrap();
    (control, changes)
}

/// Skips other events, such as an extra step of a volume ramp.
fn wait_for<T: std::fmt::Debug>(changes: &Receiver<T>, matches: impl Fn(&T) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        let change = changes
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("no matching change was reported");
        if matches(&change) {
            return;
        }
    }
}

fn nudge(value: f32) -> f32 {
    if value > 0.5 { value - STEP } else { value + STEP }
}

fn close(left: f32, right: f32) -> bool {
    (left - right).abs() < 0.01
}

fn volume_is(change: &Change, expected: f32) -> bool {
    matches!(change, Change::Level(Level { volume: Some(volume), .. }) if close(*volume, expected))
}

#[test]
#[ignore = "changes the volume for a moment"]
fn volume_changes_and_is_reported() {
    let (control, changes) = audio();
    let old = control.level().unwrap().volume.expect("the output has no volume control");
    {
        let _restore = Restore(|| control.set_volume(old).unwrap());
        control.set_volume(nudge(old)).unwrap();
        wait_for(&changes, |change| volume_is(change, nudge(old)));
    }
    wait_for(&changes, |change| volume_is(change, old));
    assert!(close(control.level().unwrap().volume.unwrap(), old));
}

#[test]
#[ignore = "toggles mute for a moment"]
fn mute_changes_and_is_reported() {
    let (control, changes) = audio();
    let old = control.level().unwrap();
    let muted = old.muted.expect("the output has no mute control");
    let is = |change: &Change, expected: bool| matches!(change, Change::Level(level) if level.muted == Some(expected));
    {
        let _restore = Restore(|| control.set_muted(muted).unwrap());
        control.set_muted(!muted).unwrap();
        wait_for(&changes, |change| is(change, !muted));
    }
    wait_for(&changes, |change| is(change, muted));
    assert_eq!(control.level().unwrap(), old);
}

/// A temporary second output that plays through an existing device. As a
/// multi-output device it has no volume control.
struct SecondOutput(AudioObjectID);

impl SecondOutput {
    const NAME: &str = "NimbTray test output";

    fn new(target: &OutputDevice) -> Self {
        let text = CFString::from_str;
        let part = CFDictionary::<CFString, CFType>::from_slices(
            &[&text("uid")],
            &[text(target.id.as_str()).as_ref()],
        );
        let parts = CFArray::from_objects(&[&*part]);
        let description = CFDictionary::<CFString, CFType>::from_slices(
            &[&text("uid"), &text("name"), &text("stacked"), &text("subdevices")],
            &[
                text("nimbtray.test.output").as_ref(),
                text(Self::NAME).as_ref(),
                CFBoolean::new(true).as_ref(),
                parts.as_ref(),
            ],
        );
        let mut id = 0;
        // SAFETY: the keys and value types are the ones AudioHardware.h lists
        // for an aggregate device, and `id` outlives the call.
        let status = unsafe {
            AudioHardwareCreateAggregateDevice(description.as_ref(), NonNull::from(&mut id))
        };
        assert_eq!(status, 0, "the temporary output was not created");
        Self(id)
    }
}

impl Drop for SecondOutput {
    fn drop(&mut self) {
        // SAFETY: the id came from `AudioHardwareCreateAggregateDevice`.
        unsafe { AudioHardwareDestroyAggregateDevice(self.0) };
    }
}

#[test]
#[ignore = "adds a temporary output and switches to it for a moment"]
fn output_switches_and_listeners_follow() {
    let (control, changes) = audio();
    let old = control.output().unwrap().expect("there is no output device");
    let old_level = control.level().unwrap();
    let old_outputs = control.outputs().unwrap();
    let is = |change: &Change, expected: &OutputDevice| matches!(change, Change::Output(Some(device)) if device == expected);

    let second = SecondOutput::new(&old);
    let find = |devices: &[OutputDevice]| {
        devices.iter().find(|device| device.name == SecondOutput::NAME).cloned()
    };
    wait_for(
        &changes,
        |change| matches!(change, Change::Outputs(devices) if find(devices).is_some()),
    );
    let other = find(&control.outputs().unwrap()).unwrap();
    {
        let _restore = Restore(|| control.set_output(&old.id).unwrap());
        control.set_output(&other.id).unwrap();
        wait_for(&changes, |change| is(change, &other));
        assert_eq!(control.output().unwrap(), Some(other));
        assert_eq!(control.level().unwrap().volume, None);
        assert!(control.set_volume(0.5).is_err());
    }
    wait_for(&changes, |change| is(change, &old));
    assert_eq!(control.output().unwrap(), Some(old));
    assert_eq!(control.level().unwrap(), old_level);
    drop(second);
    wait_for(&changes, |change| *change == Change::Outputs(old_outputs.clone()));

    // The listeners must be back on the first device.
    let volume = old_level.volume.expect("the output has no volume control");
    let _restore = Restore(|| control.set_volume(volume).unwrap());
    control.set_volume(nudge(volume)).unwrap();
    wait_for(&changes, |change| volume_is(change, nudge(volume)));
}

#[test]
#[ignore = "changes the brightness for a moment"]
fn brightness_changes_and_is_reported() {
    let (sender, changes) = mpsc::channel();
    let control = Brightness::new(move |level| {
        let _ = sender.send(level);
    })
    .unwrap();
    assert!(control.reports_changes());
    let old = control.level().unwrap();
    {
        let _restore = Restore(|| control.set_level(old).unwrap());
        control.set_level(nudge(old)).unwrap();
        wait_for(&changes, |level| close(*level, nudge(old)));
    }
    wait_for(&changes, |level| close(*level, old));
    assert!(close(control.level().unwrap(), old));
}

#[test]
#[ignore = "changes volume and brightness for a moment"]
fn dropped_handles_report_nothing() {
    let (dropped, silent) = audio();
    drop(dropped);
    let (sender, dark) = mpsc::channel();
    drop(
        Brightness::new(move |level| {
            let _ = sender.send(level);
        })
        .unwrap(),
    );

    let (control, changes) = audio();
    let old = control.level().unwrap().volume.expect("the output has no volume control");
    let brightness = Brightness::new(|_| ()).unwrap();
    let old_brightness = brightness.level().unwrap();
    let _volume = Restore(|| control.set_volume(old).unwrap());
    let _brightness = Restore(|| brightness.set_level(old_brightness).unwrap());
    control.set_volume(nudge(old)).unwrap();
    brightness.set_level(nudge(old_brightness)).unwrap();
    wait_for(&changes, |change| volume_is(change, nudge(old)));
    // The callback is gone as well, so the channel reports a disconnect.
    assert_eq!(silent.recv_timeout(QUIET), Err(mpsc::RecvTimeoutError::Disconnected));
    assert_eq!(dark.recv_timeout(QUIET), Err(mpsc::RecvTimeoutError::Disconnected));
}

#[test]
#[ignore = "changes volume and brightness for a moment"]
fn a_callback_can_drop_its_own_handle() {
    let (sender, dropped) = mpsc::channel();

    let slot = Arc::new(Mutex::new(None::<AudioControl>));
    let (inner, done) = (Arc::clone(&slot), sender.clone());
    let control = AudioControl::new(move |_| {
        drop(inner.lock().unwrap().take());
        let _ = done.send("audio");
    })
    .unwrap();
    let old = control.level().unwrap().volume.expect("the output has no volume control");
    slot.lock().unwrap().replace(control);
    let (other, _changes) = audio();
    let _volume = Restore(|| other.set_volume(old).unwrap());
    other.set_volume(nudge(old)).unwrap();
    assert_eq!(dropped.recv_timeout(WAIT), Ok("audio"));

    let slot = Arc::new(Mutex::new(None::<Brightness>));
    let inner = Arc::clone(&slot);
    let control = Brightness::new(move |_| {
        drop(inner.lock().unwrap().take());
        let _ = sender.send("brightness");
    })
    .unwrap();
    let old = control.level().unwrap();
    slot.lock().unwrap().replace(control);
    let other = Brightness::new(|_| ()).unwrap();
    let _brightness = Restore(|| other.set_level(old).unwrap());
    other.set_level(nudge(old)).unwrap();
    assert_eq!(dropped.recv_timeout(WAIT), Ok("brightness"));
}

#[test]
#[ignore = "reads the real battery"]
fn battery_status_is_plausible() {
    let _monitor = PowerMonitor::new(|_| ()).unwrap();
    if let Some(battery) = battery::status().unwrap().battery {
        assert!(battery.charge.is_some_and(|charge| charge > 0.0 && charge <= 1.0));
    }
}

#[test]
#[ignore = "holds a power assertion for a moment"]
fn keep_awake_lasts_as_long_as_the_guard() {
    let kinds = || {
        let output = Command::new("pmset").args(["-g", "assertions"]).output().unwrap();
        let own = format!("pid {}(", std::process::id());
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| line.contains(&own) && line.contains("NimbTray keep awake"))
            .map(|line| line.contains("PreventUserIdleDisplaySleep"))
            .collect::<Vec<_>>()
    };
    let system = KeepAwake::new(Scope::System).unwrap();
    assert_eq!(kinds(), [false]);
    let display = KeepAwake::new(Scope::Display).unwrap();
    drop(system);
    assert_eq!(kinds(), [true]);
    drop(display);
    assert!(kinds().is_empty());
}

#[test]
#[ignore = "plays a sound"]
fn a_sound_starts_without_waiting_for_its_end() {
    let started = Instant::now();
    sound::play().unwrap();
    assert!(started.elapsed() < Duration::from_secs(1));
    // The process must live until the sound is over.
    std::thread::sleep(Duration::from_secs(2));
}
