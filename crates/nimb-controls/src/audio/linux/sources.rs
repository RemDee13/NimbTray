//! Who plays and who listens.

use std::sync::{Mutex, PoisonError};

use nimb_core::support::Support;

use super::{
    apps::{Apps, processes_of},
    server::{Listening, Server, Snapshot},
};
use crate::{
    Callback, Result,
    audio::{SoundUser, Source},
};

pub(in crate::audio) fn support() -> Support {
    super::support()
}

pub(in crate::audio) fn users() -> Vec<SoundUser> {
    users_in(&Server::get().now())
}

fn users_in(now: &Snapshot) -> Vec<SoundUser> {
    let mut users: Vec<SoundUser> = Vec::new();
    let of = |streams| move |plays| (streams, plays);
    for (streams, plays) in [of(&now.playing)(true), of(&now.recording)(false)] {
        for stream in streams.iter().filter(|stream| !stream.paused) {
            // Whoever shows how loud the music is does not listen to anybody.
            if !plays && !now.inputs.iter().any(|input| input.index == stream.device) {
                continue;
            }
            for process in processes_of(now, stream) {
                match users.iter_mut().find(|user| user.process == process) {
                    Some(user) => {
                        user.plays |= plays;
                        user.listens |= !plays;
                    }
                    None => users.push(SoundUser { process, plays, listens: !plays }),
                }
            }
        }
    }
    users
}

pub(in crate::audio) struct Backend(#[allow(dead_code, reason = "ends with it")] Listening);

#[derive(Default)]
struct State {
    apps: Apps,
    /// The latest one last.
    playing: Vec<Source>,
}

impl State {
    /// Returns whether it is different now.
    fn follow(&mut self, now: &Snapshot) -> bool {
        self.apps.keep(&now.playing);
        let mut found = Vec::new();
        for stream in now.playing.iter().filter(|stream| !stream.paused) {
            // A browser names every song and video to the desktop.
            if let Some(app) = self.apps.of(now, stream).filter(|app| !app.browses) {
                found.push(Source { app: app.path, id: app.id });
            }
        }
        let before = self.playing.clone();
        self.playing.retain(|source| found.contains(source));
        for source in found {
            if !self.playing.contains(&source) {
                self.playing.push(source);
            }
        }
        self.playing != before
    }
}

impl Backend {
    pub(in crate::audio) fn new(on_change: Callback<Vec<Source>>) -> Result<Self> {
        let state = Mutex::new(State::default());
        Ok(Self(Listening::new(Server::get(), move |line| {
            let playing = {
                let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
                state.follow(&line.now()).then(|| state.playing.clone())
            };
            if let Some(playing) = playing {
                on_change(playing);
            }
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::fake::{Fake, device, stream, until},
        *,
    };
    use crate::audio::pulse::About;

    #[test]
    fn the_latest_one_is_the_last() {
        let fake = Fake::default();
        {
            let mut computer = fake.computer();
            computer.outputs = vec![device(1, "speakers")];
            computer.output = "speakers".into();
            computer.playing = vec![stream(3, 1, "player"), stream(4, 1, "game")];
            computer.playing[1].paused = true;
            let event = ("media.role".to_owned(), "event".to_owned());
            computer.playing.push(stream(5, 1, "messenger"));
            computer.playing[2].about.extend([event]);
        }
        let server = fake.start();
        let mut state = State::default();
        let names = |state: &State| {
            state.playing.iter().map(|source| source.id.clone()).collect::<Vec<_>>()
        };
        assert!(state.follow(&server.now()));
        assert_eq!(names(&state), ["player"]);
        assert!(!state.follow(&server.now()));
        let mut now = (*server.now()).clone();
        now.playing.reverse();
        now.playing[1].paused = false;
        assert!(state.follow(&now));
        assert_eq!(names(&state), ["player", "game"]);
        now.playing.pop();
        assert!(state.follow(&now));
        assert_eq!(names(&state), ["game"]);
    }

    #[test]
    fn a_process_plays_and_listens() {
        let fake = Fake::default();
        // The name of its file is not known, so nobody looks whether the number is right.
        let mine = |index, device| {
            let about = ("application.process.id".to_owned(), "42".to_owned());
            let about = About::from([about]);
            crate::audio::pulse::Stream { client: Some(6), about, ..stream(index, device, "") }
        };
        {
            let mut computer = fake.computer();
            computer.outputs = vec![device(1, "speakers")];
            computer.output = "speakers".into();
            computer.inputs = vec![device(7, "webcam")];
            computer.recording = vec![mine(3, 99)];
        }
        let server = fake.start();
        assert_eq!(users_in(&server.now()), [], "this one only hears what the speakers play");
        fake.edit(crate::audio::pulse::Kind::Recording, |computer| {
            computer.recording.push(mine(4, 7));
        });
        until(|| server.now().recording.len() == 2);
        let user = SoundUser { process: 42, plays: false, listens: true };
        assert_eq!(users_in(&server.now()), [user]);
        fake.edit(crate::audio::pulse::Kind::Playing, |computer| {
            computer.playing.push(mine(5, 1));
        });
        until(|| server.now().playing.len() == 1);
        assert_eq!(users_in(&server.now()), [SoundUser { plays: true, ..user }]);
    }
}
