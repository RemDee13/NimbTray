//! The sound of a Linux desktop. PipeWire and PulseAudio speak the same language, and every desktop
//! of today has one of them.

use std::sync::{Arc, Mutex, PoisonError};

use nimb_core::support::Support;

use super::{Change, DeviceId, Level, OutputDevice, pulse};
use crate::{Callback, Error, Result};

mod apps;
#[cfg(test)]
mod fake;
pub(super) mod microphone;
pub(super) mod programs;
pub(crate) mod server;
pub(super) mod sources;

#[cfg(target_os = "linux")]
pub use apps::{App, name_apps};
use server::{Listening, Server, Snapshot};

pub(super) fn support() -> Support {
    if server::is_possible() {
        Support::Full
    } else {
        Support::Unavailable("There is no session with a sound server".into())
    }
}

pub(super) fn switch_support() -> Support {
    support()
}

/// The outputs, or the microphones.
pub(super) struct Backend {
    inputs: bool,
    listening: Listening,
}

#[derive(Default, PartialEq)]
struct Known {
    level: Level,
    output: Option<OutputDevice>,
    outputs: Vec<OutputDevice>,
}

impl Known {
    fn new(now: &Snapshot, inputs: bool) -> Self {
        Self {
            level: now.default(inputs).map(level_of).unwrap_or_default(),
            output: now.default(inputs).map(describe),
            outputs: now.devices(inputs).iter().map(describe).collect(),
        }
    }

    /// The device comes before its level, because then nobody takes that for a press on a key.
    fn changes(&self, before: &Self) -> Vec<Change> {
        let mut changes = Vec::new();
        if self.outputs != before.outputs {
            changes.push(Change::Outputs(self.outputs.clone()));
        }
        if self.output != before.output {
            changes.push(Change::Output(self.output.clone()));
        }
        if self.level != before.level {
            changes.push(Change::Level(self.level));
        }
        changes
    }
}

fn describe(device: &pulse::Device) -> OutputDevice {
    OutputDevice { id: DeviceId::new(&*device.name), name: device.title.clone() }
}

fn level_of(device: &pulse::Device) -> Level {
    // More is possible, but the slider ends there.
    let volume = pulse::level(&device.volumes).min(1.0);
    Level { volume: Some(volume), muted: Some(device.muted) }
}

impl Backend {
    pub(super) fn new(on_change: Callback<Change>) -> Result<Self> {
        Ok(Self::with(Server::get(), false, on_change))
    }

    pub(super) fn inputs(on_change: Callback<Change>) -> Result<Self> {
        Ok(Self::with(Server::get(), true, on_change))
    }

    fn with(server: Arc<Server>, inputs: bool, on_change: Callback<Change>) -> Self {
        let known = Mutex::new(Known::new(&server.now(), inputs));
        let listening = Listening::new(server, move |line| {
            let new = Known::new(&line.now(), inputs);
            let changes = {
                let mut known = known.lock().unwrap_or_else(PoisonError::into_inner);
                let changes = new.changes(&known);
                *known = new;
                changes
            };
            changes.into_iter().for_each(&on_change);
        });
        Self { inputs, listening }
    }

    fn now(&self) -> Known {
        Known::new(&self.listening.server().now(), self.inputs)
    }

    fn device(&self) -> Result<pulse::Device> {
        let device = self.listening.server().now().default(self.inputs).cloned();
        device.ok_or_else(|| Error::unavailable("There is no such device"))
    }

    pub(super) fn level(&self) -> Result<Level> {
        Ok(self.now().level)
    }

    pub(super) fn set_volume(&self, volume: f32) -> Result<()> {
        let device = self.device()?;
        let volumes = pulse::with_level(&device.volumes, volume);
        self.listening.server().line().set_volumes(self.inputs, device.index, &volumes)
    }

    pub(super) fn set_muted(&self, muted: bool) -> Result<()> {
        self.listening.server().line().set_muted(self.inputs, self.device()?.index, muted)
    }

    pub(super) fn output(&self) -> Result<Option<OutputDevice>> {
        Ok(self.now().output)
    }

    pub(super) fn outputs(&self) -> Result<Vec<OutputDevice>> {
        Ok(self.now().outputs)
    }

    pub(super) fn set_output(&self, id: &DeviceId) -> Result<()> {
        self.listening.server().line().set_default(self.inputs, id.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        fake::{Fake, device, heard, is_quiet, next},
        pulse::{FULL, Kind},
        *,
    };

    fn fake() -> Fake {
        let fake = Fake::default();
        {
            let mut computer = fake.computer();
            computer.outputs = vec![device(1, "speakers"), device(2, "television")];
            computer.output = "speakers".into();
            computer.inputs = vec![device(7, "webcam")];
            computer.input = "webcam".into();
        }
        fake
    }

    fn level(volume: f32, muted: bool) -> Change {
        Change::Level(Level { volume: Some(volume), muted: Some(muted) })
    }

    #[test]
    fn the_volume_is_changed_and_told() {
        let fake = fake();
        let (on_change, told) = heard();
        let audio = Backend::with(fake.start(), false, on_change);
        assert!(is_quiet(&told), "nothing is new at the beginning");
        fake.edit(Kind::Outputs, |computer| computer.outputs[0].volumes = vec![FULL, FULL / 2]);
        assert_eq!(next(&told), level(1.0, false));

        audio.set_volume(0.5).unwrap();
        assert_eq!(audio.level().unwrap().volume, Some(0.5), "true at once");
        assert_eq!(next(&told), level(0.5, false));
        assert_eq!(fake.computer().outputs[0].volumes, [FULL / 2, FULL / 4]);
        audio.set_muted(true).unwrap();
        assert_eq!(next(&told), level(0.5, true));
        // Louder than the slider goes.
        fake.edit(Kind::Outputs, |computer| computer.outputs[0].volumes = vec![FULL * 2; 2]);
        assert_eq!(next(&told), level(1.0, true));
    }

    #[test]
    fn another_output_comes_before_its_level() {
        let fake = fake();
        fake.computer().outputs[1].muted = true;
        let (on_change, told) = heard();
        let audio = Backend::with(fake.start(), false, on_change);
        let television =
            OutputDevice { id: DeviceId::new("television"), name: "TELEVISION".into() };
        assert_eq!(audio.outputs().unwrap()[1], television);
        audio.set_output(&television.id).unwrap();
        assert_eq!(audio.output().unwrap(), Some(television.clone()));
        assert_eq!(next(&told), Change::Output(Some(television)));
        assert_eq!(next(&told), level(0.5, true));
        fake.edit(Kind::Outputs, |computer| computer.outputs.truncate(1));
        assert!(matches!(next(&told), Change::Outputs(outputs) if outputs.len() == 1));
        assert_eq!(next(&told), Change::Output(None));
        assert_eq!(next(&told), Change::Level(Level::default()));
        assert!(matches!(audio.set_volume(0.5), Err(Error::Unavailable(_))));
    }

    #[test]
    fn a_microphone_has_a_level_of_its_own() {
        let fake = fake();
        let (on_change, told) = heard();
        let microphone = Backend::with(fake.start(), true, on_change);
        assert_eq!(microphone.outputs().unwrap().len(), 1, "what repeats an output is none");
        microphone.set_volume(0.25).unwrap();
        assert_eq!(next(&told), level(0.25, false));
        assert_eq!(fake.computer().inputs[0].volumes, [FULL / 4; 2]);
        assert_eq!(fake.computer().outputs[0].volumes, [FULL / 2; 2]);
    }
}
