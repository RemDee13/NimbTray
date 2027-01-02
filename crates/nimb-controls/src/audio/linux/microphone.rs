//! All microphones at once, because an application can use another one than the system does.
//! Every one of them has a switch.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use nimb_core::support::Support;

use super::server::{Line, Listening, Server, Snapshot};
use crate::{Callback, Result, audio::Microphones};

/// Between the names of devices, which have no such letter.
const BETWEEN: char = '\t';

pub(in crate::audio) fn support() -> Support {
    super::support()
}

#[derive(Default)]
struct Silence {
    /// They are off because of us.
    on: bool,
    /// Those that were turned off here. Somebody else may have done it with the others.
    ours: HashSet<String>,
    /// Those that were there the last time. Any other one is new.
    known: HashSet<String>,
}

pub(in crate::audio) struct Backend {
    silence: Arc<Mutex<Silence>>,
    listening: Listening,
}

fn lock(silence: &Mutex<Silence>) -> MutexGuard<'_, Silence> {
    silence.lock().unwrap_or_else(PoisonError::into_inner)
}

fn state(now: &Snapshot) -> Microphones {
    if now.inputs.is_empty() {
        Microphones::Missing
    } else if now.inputs.iter().all(|input| input.muted) {
        Microphones::Off
    } else {
        Microphones::On
    }
}

fn names_of(now: &Snapshot) -> HashSet<String> {
    now.inputs.iter().map(|input| input.name.clone()).collect()
}

impl Silence {
    /// Something has changed while they are off. Returns whether anybody has to know.
    fn follow(&mut self, line: &Line) -> bool {
        if !self.on {
            return false;
        }
        let now = line.now();
        let before = std::mem::replace(&mut self.known, names_of(&now));
        let mut tells = false;
        for input in &now.inputs {
            let is_new = !before.contains(&input.name);
            if is_new && !input.muted {
                self.turn_off(line, input.index, &input.name);
            }
            tells |= is_new || !input.muted;
        }
        tells
    }

    fn turn_off(&mut self, line: &Line, index: u32, name: &str) {
        // An error means that it has gone together with the server.
        if line.set_muted(true, index, true).is_ok() {
            self.ours.insert(name.to_owned());
        }
    }
}

impl Backend {
    pub(in crate::audio) fn new(on_change: Callback<Microphones>) -> Self {
        Self::with(Server::get(), Silence::default(), on_change)
    }

    pub(in crate::audio) fn resume(kept: &str, on_change: Callback<Microphones>) -> Self {
        Self::with(Server::get(), Silence::resume(kept), on_change)
    }

    fn with(server: Arc<Server>, mut silence: Silence, on_change: Callback<Microphones>) -> Self {
        silence.known = names_of(&server.now());
        let silence = Arc::new(Mutex::new(silence));
        let own = silence.clone();
        let listening = Listening::new(server, move |line| {
            if lock(&own).follow(line) {
                on_change(state(&line.now()));
            }
        });
        Self { silence, listening }
    }

    pub(in crate::audio) fn kept(&self) -> String {
        let silence = lock(&self.silence);
        let mut ours: Vec<&str> = silence.ours.iter().map(String::as_str).collect();
        ours.sort_unstable();
        ours.join(&BETWEEN.to_string())
    }

    pub(in crate::audio) fn state(&self) -> Result<Microphones> {
        Ok(state(&self.listening.server().now()))
    }

    pub(in crate::audio) fn turn(&self, on: bool) -> Result<Microphones> {
        let server = self.listening.server();
        // Held until the end, or the listener would take our own changes for those of others.
        let mut silence = lock(&self.silence);
        let (line, now) = (server.line(), server.now());
        silence.on = !on;
        silence.known = names_of(&now);
        if on {
            let ours = std::mem::take(&mut silence.ours);
            let was_ours = |name: &str| ours.contains(name);
            // Without one of ours the user wants to be heard all the same.
            let all = !now.inputs.iter().any(|input| !input.muted || was_ours(&input.name));
            for input in now.inputs.iter().filter(|input| input.muted) {
                if all || was_ours(&input.name) {
                    line.set_muted(true, input.index, false)?;
                }
            }
        } else {
            for input in now.inputs.iter().filter(|input| !input.muted) {
                silence.turn_off(line, input.index, &input.name);
            }
        }
        Ok(state(&line.now()))
    }
}

impl Silence {
    fn resume(kept: &str) -> Self {
        let ours: HashSet<String> =
            kept.split(BETWEEN).filter(|name| !name.is_empty()).map(str::to_owned).collect();
        Self { on: true, ours, known: HashSet::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::fake::{Fake, device, heard, is_quiet, next, until},
        *,
    };
    use crate::audio::pulse::Kind;

    fn fake() -> Fake {
        let fake = Fake::default();
        {
            let mut computer = fake.computer();
            computer.outputs = vec![device(1, "speakers")];
            computer.output = "speakers".into();
            computer.inputs = vec![device(7, "webcam"), device(8, "headset")];
            computer.inputs[1].muted = true;
        }
        fake
    }

    fn muted(fake: &Fake) -> Vec<bool> {
        fake.computer().inputs.iter().map(|input| input.muted).collect()
    }

    #[test]
    fn those_that_were_off_stay_off() {
        let fake = fake();
        let (on_change, told) = heard();
        let microphone = Backend::with(fake.start(), Silence::default(), on_change);
        assert_eq!(microphone.state(), Ok(Microphones::On));
        assert_eq!(microphone.turn(false), Ok(Microphones::Off));
        assert_eq!(microphone.kept(), "webcam");
        until(|| muted(&fake) == [true, true]);
        assert!(is_quiet(&told), "nobody has to hear about it");
        assert_eq!(microphone.turn(true), Ok(Microphones::On));
        until(|| muted(&fake) == [false, true]);
    }

    #[test]
    fn a_new_one_goes_off_and_another_program_is_heard() {
        let fake = fake();
        let (on_change, told) = heard();
        let microphone = Backend::with(fake.start(), Silence::default(), on_change);
        microphone.turn(false).unwrap();
        fake.edit(Kind::Inputs, |computer| computer.inputs.push(device(9, "phone")));
        assert_eq!(next(&told), Microphones::Off);
        until(|| muted(&fake) == [true, true, true]);
        assert_eq!(microphone.kept(), "phone\twebcam");
        fake.edit(Kind::Inputs, |computer| computer.inputs[1].muted = false);
        assert_eq!(next(&told), Microphones::On);
        assert_eq!(microphone.turn(true), Ok(Microphones::On));
        until(|| muted(&fake) == [false, false, false]);
        fake.edit(Kind::Inputs, |computer| computer.inputs[1].muted = true);
        assert!(is_quiet(&told), "while they are on nobody cares");
    }

    #[test]
    fn another_run_of_the_program_takes_over() {
        let fake = fake();
        fake.computer().inputs[0].muted = true;
        let (on_change, _) = heard();
        let microphone = Backend::with(fake.start(), Silence::resume("webcam\tgone"), on_change);
        assert_eq!(microphone.state(), Ok(Microphones::Off));
        assert_eq!(microphone.turn(true), Ok(Microphones::On));
        until(|| muted(&fake) == [false, true]);
    }

    #[test]
    fn somebody_else_has_turned_them_off() {
        let fake = fake();
        fake.computer().inputs[0].muted = true;
        let (on_change, _) = heard();
        let microphone = Backend::with(fake.start(), Silence::default(), on_change);
        assert_eq!(microphone.turn(true), Ok(Microphones::On));
        until(|| muted(&fake) == [false, false]);
        fake.edit(Kind::Inputs, |computer| computer.inputs.clear());
        until(|| microphone.state() == Ok(Microphones::Missing));
    }
}
