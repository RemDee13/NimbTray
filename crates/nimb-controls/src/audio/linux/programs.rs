//! The sound of single programs. The server has a level and a device for each of them and
//! remembers both, so here nobody touches the sound.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use nimb_core::support::Support;

use super::{
    apps::{App, Apps},
    server::{Line, Listening, Server, Snapshot},
};
use crate::{
    Callback, Result,
    audio::{
        DeviceId, Level, Program, ProgramChange, ProgramPowers, Wish,
        pulse::{self, Device, Stream},
    },
};

/// The page shows whole percents, so less than half of one is no change.
const SAME: f32 = 0.004;

pub(in crate::audio) fn support() -> Support {
    super::support()
}

pub(in crate::audio) fn powers() -> ProgramPowers {
    ProgramPowers { louder: true, outputs: true, asks: false, remembers: true }
}

pub(in crate::audio) fn carries(_id: &str) -> bool {
    true
}

pub(in crate::audio) struct Backend {
    state: Arc<Mutex<State>>,
    listening: Listening,
}

#[derive(Default)]
struct State {
    apps: Apps,
    /// The latest one last.
    playing: Vec<String>,
    told: Option<Vec<Program>>,
    wishes: Vec<Wish>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where the level of a program begins to count.
fn base(now: &Snapshot, stream: &Stream) -> f32 {
    let output = now.outputs.iter().find(|output| output.index == stream.device);
    let flat = output.filter(|output| output.flat).map(|output| pulse::level(&output.volumes));
    flat.filter(|level| *level > 0.0).unwrap_or(1.0)
}

fn level_of(now: &Snapshot, stream: &Stream) -> Option<Level> {
    // Some decide by themselves how loud they are.
    let volume =
        (!stream.volumes.is_empty()).then(|| pulse::level(&stream.volumes) / base(now, stream));
    volume.map(|volume| Level { volume: Some(volume), muted: Some(stream.muted) })
}

/// The device of a program, if it is another one than that of the system.
fn output_of(now: &Snapshot, stream: &Stream) -> Option<DeviceId> {
    let output = now.outputs.iter().find(|output| output.index == stream.device)?;
    let usual = now.default(false)?;
    (usual.index != output.index).then(|| DeviceId::new(&*output.name))
}

impl State {
    /// What each program plays now.
    fn streams<'a>(&mut self, now: &'a Snapshot) -> Vec<(App, &'a Stream)> {
        self.apps.keep(&now.playing);
        let app = |stream| Some((self.apps.of(now, stream)?, stream));
        now.playing.iter().filter_map(app).collect()
    }

    fn programs(&mut self, now: &Snapshot) -> Vec<Program> {
        let listening = {
            // The numbers of both lists have nothing to do with each other.
            let mut apps = Apps::default();
            let all = now.recording.iter().filter(|stream| !stream.paused);
            all.filter_map(|stream| apps.of(now, stream)).collect::<Vec<_>>()
        };
        let mut programs: Vec<Program> = Vec::new();
        for (app, stream) in self.streams(now) {
            let (plays, level) = (!stream.paused, level_of(now, stream));
            let output = output_of(now, stream);
            if let Some(known) = programs.iter_mut().find(|program| program.id == app.id) {
                // What is heard says more than what was open at some time.
                if plays && !known.plays {
                    (known.level, known.output) = (level, output);
                }
                known.plays |= plays;
                continue;
            }
            let listens = listening.iter().any(|one| one.id == app.id);
            programs.push(Program { id: app.id, app: app.path, plays, listens, level, output });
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

    /// Returns what has to be told.
    fn follow(&mut self, line: &Line) -> Option<Vec<Program>> {
        let now = line.now();
        let mut programs = self.programs(&now);
        if self.follow_wishes(line, &now, &programs) {
            programs = self.programs(&line.now());
        }
        if self.told.as_ref() == Some(&programs) {
            return None;
        }
        self.told = Some(programs.clone());
        Some(programs)
    }

    /// The server does not always give a program its device back when it starts. Returns whether
    /// one had to be sent there.
    fn follow_wishes(&mut self, line: &Line, now: &Snapshot, programs: &[Program]) -> bool {
        let told = self.told.as_deref().unwrap_or_default();
        let is_new = |id: &str| !told.iter().any(|program| program.id == id);
        let is_lost = |wish: &&Wish| {
            let other = |one: &Program| one.id == wish.id && one.output != wish.output;
            wish.output.is_some() && is_new(&wish.id) && programs.iter().any(other)
        };
        let lost: Vec<Wish> = self.wishes.iter().filter(is_lost).cloned().collect();
        for wish in &lost {
            self.send(line, now, wish);
        }
        !lost.is_empty()
    }

    fn set(&mut self, line: &Line, now: &Snapshot, wishes: Vec<Wish>) {
        let before = std::mem::replace(&mut self.wishes, wishes.clone());
        let gone = before.into_iter().filter(|old| !wishes.iter().any(|wish| wish.id == old.id));
        let gone = gone.map(|old| Wish { gain: 1.0, muted: false, output: None, ..old });
        for wish in gone.chain(wishes.iter().cloned()) {
            self.change(line, now, &wish);
            self.send(line, now, &wish);
        }
        self.told = None;
    }

    /// Only what is different from how it is. The user can change the same in the settings of the
    /// desktop.
    fn change(&mut self, line: &Line, now: &Snapshot, wish: &Wish) {
        for (_, stream) in self.streams(now).iter().filter(|(app, _)| app.id == wish.id) {
            let Some(level) = level_of(now, stream) else { continue };
            // An error means that the server has gone, and the sound with it.
            if level.volume.is_none_or(|volume| (volume - wish.gain).abs() > SAME) {
                let volumes = pulse::with_level(&stream.volumes, wish.gain * base(now, stream));
                let _ = line.set_program_volumes(stream.index, &volumes);
            }
            if level.muted != Some(wish.muted) {
                let _ = line.set_program_muted(stream.index, wish.muted);
            }
        }
    }

    fn send(&mut self, line: &Line, now: &Snapshot, wish: &Wish) {
        let is_it = |output: &&Device| {
            wish.output.as_ref().is_some_and(|wanted| output.name == wanted.as_str())
        };
        let to = match &wish.output {
            // One that is away comes back by itself.
            Some(_) => now.outputs.iter().find(is_it),
            None => now.default(false),
        };
        let Some(to) = to else { return };
        for (_, stream) in self.streams(now).iter().filter(|(app, _)| app.id == wish.id) {
            if stream.device != to.index {
                let _ = line.move_program(stream.index, to.index);
            }
        }
    }
}

impl Backend {
    pub(in crate::audio) fn new(on_change: Callback<ProgramChange>) -> Result<Self> {
        Ok(Self::with(Server::get(), on_change))
    }

    fn with(server: Arc<Server>, on_change: Callback<ProgramChange>) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let own = state.clone();
        let listening = Listening::new(server, move |line| {
            let programs = lock(&own).follow(line);
            if let Some(programs) = programs {
                on_change(ProgramChange::Programs(programs));
            }
        });
        Self { state, listening }
    }

    pub(in crate::audio) fn set(&self, wishes: Vec<Wish>) {
        let server = self.listening.server();
        lock(&self.state).set(server.line(), &server.now(), wishes);
        server.line().wake();
    }

    #[allow(clippy::unused_self)]
    pub(in crate::audio) fn ask_again(&self) {}
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Receiver;

    use super::{
        super::fake::{Fake, device, heard, is_quiet, next, stream, until},
        *,
    };
    use crate::audio::pulse::{FULL, Kind};

    fn fake() -> Fake {
        let fake = Fake::default();
        {
            let mut computer = fake.computer();
            computer.outputs = vec![device(1, "speakers"), device(2, "headphones")];
            computer.output = "speakers".into();
            computer.playing = vec![stream(3, 1, "player")];
        }
        fake
    }

    fn start(fake: &Fake) -> (Backend, Receiver<ProgramChange>) {
        let (on_change, told) = heard();
        (Backend::with(fake.start(), on_change), told)
    }

    fn programs(told: &Receiver<ProgramChange>) -> Vec<Program> {
        match next(told) {
            ProgramChange::Programs(programs) => programs,
            ProgramChange::Access(_) => panic!("nobody has to allow anything"),
        }
    }

    fn wish(gain: f32, output: Option<&str>) -> Wish {
        Wish { id: "player".into(), gain, muted: false, output: output.map(DeviceId::new) }
    }

    fn volume(program: &Program) -> f32 {
        program.level.unwrap().volume.unwrap()
    }

    #[test]
    fn a_program_gets_its_level_and_its_device() {
        let fake = fake();
        let (mixer, told) = start(&fake);
        let all = programs(&told);
        assert_eq!((all.len(), &*all[0].id, all[0].plays), (1, "player", true));
        assert_eq!((volume(&all[0]), all[0].output.clone()), (1.0, None));
        mixer.set(vec![wish(1.5, Some("headphones"))]);
        let all = programs(&told);
        assert_eq!(
            (volume(&all[0]), all[0].output.clone()),
            (1.5, Some(DeviceId::new("headphones")))
        );
        {
            let computer = fake.computer();
            let stream = &computer.playing[0];
            assert_eq!((&stream.volumes[..], stream.device), (&[FULL + FULL / 2][..], 2));
        }
        // What is as it should be is not changed again.
        until(|| is_quiet(&told));
        let before = fake.computer().commands.len();
        mixer.set(vec![wish(1.5, Some("headphones"))]);
        programs(&told);
        assert_eq!(fake.computer().commands.len(), before + 1, "only a look");
        mixer.set(Vec::new());
        until(|| {
            let computer = fake.computer();
            (computer.playing[0].volumes[0], computer.playing[0].device) == (FULL, 1)
        });
    }

    #[test]
    fn a_new_start_brings_the_device_back() {
        let fake = fake();
        let (mixer, told) = start(&fake);
        mixer.set(vec![wish(1.0, Some("headphones"))]);
        until(|| fake.computer().playing[0].device == 2);
        fake.edit(Kind::Playing, |computer| computer.playing.clear());
        while !programs(&told).is_empty() {}
        fake.edit(Kind::Playing, |computer| computer.playing.push(stream(8, 1, "player")));
        until(|| fake.computer().playing[0].device == 2);
        // The user moves it in the settings of the desktop, and that is how it stays.
        until(|| is_quiet(&told));
        fake.edit(Kind::Playing, |computer| computer.playing[0].device = 1);
        assert_eq!(programs(&told)[0].output, None);
        assert!(is_quiet(&told));
        assert_eq!(fake.computer().playing[0].device, 1);
    }

    #[test]
    fn a_program_can_be_gone_already() {
        let fake = fake();
        let (mixer, told) = start(&fake);
        assert_eq!(programs(&told).len(), 1);
        // Nobody has heard of it yet.
        fake.computer().playing.clear();
        mixer.set(vec![wish(0.5, Some("headphones"))]);
        while !programs(&told).is_empty() {}
        assert!(is_quiet(&told));
    }

    #[test]
    fn several_sounds_are_one_program() {
        let fake = fake();
        {
            let mut computer = fake.computer();
            computer.playing[0].paused = true;
            computer.playing.push(Stream { volumes: vec![FULL / 4], ..stream(4, 2, "player") });
            computer.playing.push(Stream { paused: true, ..stream(5, 1, "game") });
            computer.recording.push(stream(3, 7, "player"));
        }
        let (_mixer, told) = start(&fake);
        let all = programs(&told);
        assert_eq!(all.len(), 2);
        assert_eq!((&*all[0].id, all[0].plays), ("game", false));
        assert_eq!((&*all[1].id, all[1].plays, all[1].listens), ("player", true, true));
        // The one that is heard counts.
        assert_eq!(
            (volume(&all[1]), all[1].output.clone()),
            (0.25, Some(DeviceId::new("headphones")))
        );
    }

    #[test]
    fn some_servers_count_from_the_level_of_the_output() {
        let fake = fake();
        {
            let mut computer = fake.computer();
            computer.outputs[0].flat = true;
            computer.playing[0].volumes = vec![FULL / 4];
        }
        let (mixer, told) = start(&fake);
        assert_eq!(volume(&programs(&told)[0]), 0.5);
        mixer.set(vec![wish(1.0, None)]);
        assert_eq!(volume(&programs(&told)[0]), 1.0);
        assert_eq!(fake.computer().playing[0].volumes, [FULL / 2]);
    }
}
