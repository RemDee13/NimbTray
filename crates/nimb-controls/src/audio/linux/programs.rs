//! The sound of single programs. The server has a level and a device for each of them and
//! remembers both, so here nobody touches the sound.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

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
    places: HashMap<u32, Place>,
}

/// Where a sound plays.
#[derive(Clone, Copy)]
struct Place {
    device: u32,
    /// Nobody has chosen it. When the output of everything changes, the server sends such a sound
    /// after it a moment later, and until then it has not stayed behind on purpose.
    follows: bool,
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

impl State {
    /// What each program plays now.
    fn streams<'a>(&mut self, now: &'a Snapshot) -> Vec<(App, &'a Stream)> {
        self.apps.keep(&now.playing);
        let app = |stream| Some((self.apps.of(now, stream)?, stream));
        now.playing.iter().filter_map(app).collect()
    }

    /// Finds out which sounds go along with the output of everything. Returns those that have just
    /// done that, and the output that they have left.
    fn learn_places(&mut self, now: &Snapshot) -> HashMap<u32, u32> {
        let usual = now.default(false).map(|output| output.index);
        let before = std::mem::take(&mut self.places);
        let mut left = HashMap::new();
        for stream in &now.playing {
            let is_usual = Some(stream.device) == usual;
            let old = before.get(&stream.index);
            let follows = match old {
                Some(old) if old.device == stream.device => old.follows || is_usual,
                _ => is_usual,
            };
            if let Some(old) = old.filter(|old| old.follows && old.device != stream.device)
                && is_usual
            {
                left.insert(stream.index, old.device);
            }
            self.places.insert(stream.index, Place { device: stream.device, follows });
        }
        left
    }

    /// The device of a program, if somebody has chosen it. That can be the one of the system too.
    fn output_of(&self, now: &Snapshot, id: &str, stream: &Stream) -> Option<DeviceId> {
        now.default(false)?;
        let output = now.outputs.iter().find(|output| output.index == stream.device)?;
        let follows = self.places.get(&stream.index).is_some_and(|place| place.follows);
        (!follows || self.is_wished(id, &output.name)).then(|| DeviceId::new(&*output.name))
    }

    fn is_wished(&self, id: &str, output: &str) -> bool {
        let is_it = |wanted: &DeviceId| wanted.as_str() == output;
        self.wishes.iter().any(|wish| wish.id == id && wish.output.as_ref().is_some_and(is_it))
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
            let output = self.output_of(now, &app.id, stream);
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
        let left = self.learn_places(&now);
        let mut programs = self.programs(&now);
        if self.follow_wishes(line, &now, &programs, &left) {
            let now = line.now();
            self.learn_places(&now);
            programs = self.programs(&now);
        }
        if self.told.as_ref() == Some(&programs) {
            return None;
        }
        self.told = Some(programs.clone());
        Some(programs)
    }

    /// The server does not always give a program its device back when it starts, and it sends one
    /// away that plays where everything did, although it was chosen for the program. Returns whether
    /// one had to be sent there.
    fn follow_wishes(
        &mut self,
        line: &Line,
        now: &Snapshot,
        programs: &[Program],
        left: &HashMap<u32, u32>,
    ) -> bool {
        let sent_away: Vec<(String, DeviceId)> = self
            .streams(now)
            .into_iter()
            .filter_map(|(app, stream)| {
                let device = left.get(&stream.index)?;
                let output = now.outputs.iter().find(|output| output.index == *device)?;
                Some((app.id, DeviceId::new(&*output.name)))
            })
            .collect();
        let told = self.told.as_deref().unwrap_or_default();
        let is_new = |id: &str| !told.iter().any(|program| program.id == id);
        let is_sent_away = |wish: &Wish| {
            sent_away
                .iter()
                .any(|(id, output)| *id == wish.id && Some(output) == wish.output.as_ref())
        };
        let is_lost = |wish: &&Wish| {
            let other = |one: &Program| one.id == wish.id && one.output != wish.output;
            wish.output.is_some()
                && (is_new(&wish.id) || is_sent_away(wish))
                && programs.iter().any(other)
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
    use crate::audio::pulse::{Command, FULL, Kind};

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
    fn a_program_goes_along_with_everything() {
        let fake = fake();
        let (mixer, told) = start(&fake);
        assert_eq!(programs(&told)[0].output, None);
        let before = fake.computer().commands.len();
        let has_looked = |times: usize| fake.computer().commands.len() == before + times;
        // The server sends it there a moment later.
        fake.edit(Kind::Defaults, |computer| computer.output = "headphones".into());
        until(|| has_looked(1));
        assert!(is_quiet(&told), "it does not stay behind because somebody wants it");
        fake.edit(Kind::Playing, |computer| computer.playing[0].device = 2);
        until(|| has_looked(2));
        assert!(is_quiet(&told));
        assert!(has_looked(2), "nothing was changed");
        // Somebody brings it back in the settings of the desktop.
        fake.edit(Kind::Playing, |computer| computer.playing[0].device = 1);
        assert_eq!(programs(&told)[0].output, Some(DeviceId::new("speakers")));
        drop(mixer);
    }

    #[test]
    fn a_chosen_device_is_kept_when_everything_goes_elsewhere() {
        let fake = fake();
        let (mixer, told) = start(&fake);
        assert_eq!(programs(&told)[0].output, None);
        // It plays there already, and now because of the user.
        let speakers = Some(DeviceId::new("speakers"));
        mixer.set(vec![wish(1.0, Some("speakers"))]);
        assert_eq!(programs(&told)[0].output, speakers);
        fake.edit(Kind::Defaults, |computer| computer.output = "headphones".into());
        fake.edit(Kind::Playing, |computer| computer.playing[0].device = 2);
        let moves = Command::MovePlaying as u32;
        until(|| fake.computer().commands.contains(&moves));
        until(|| fake.computer().playing[0].device == 1);
        assert!(is_quiet(&told), "for the user it has been there all the time");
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
