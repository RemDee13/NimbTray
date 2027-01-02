//! A sound server for the tests. It speaks the same language, and it does what it is asked.

use std::{
    collections::HashMap,
    io::{ErrorKind, Read, Write},
    os::unix::net::UnixStream,
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

use super::server::Server;
use crate::audio::pulse::{
    About, Answer, Command, Device, FULL, Kind, Messages, NONE, Request, Stream,
    other_side::{self, Asked},
};

/// Only what never comes takes so long. A busy computer can stand still for some seconds.
const WAIT: Duration = Duration::from_secs(20);
/// What a server answers about something that is not there.
const GONE: u32 = 5;

#[derive(Default)]
pub struct Computer {
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
    pub playing: Vec<Stream>,
    pub recording: Vec<Stream>,
    pub clients: HashMap<u32, About>,
    pub output: String,
    pub input: String,
    /// Every command that has come.
    pub commands: Vec<u32>,
    /// How much sound was played.
    pub sound: usize,
    lines: Vec<UnixStream>,
}

#[derive(Clone, Default)]
pub struct Fake(Arc<Mutex<Computer>>);

pub fn device(index: u32, name: &str) -> Device {
    let volumes = vec![FULL / 2; 2];
    Device { index, name: name.into(), title: name.to_uppercase(), volumes, ..Device::default() }
}

/// A program is known by the name of its file.
pub fn stream(index: u32, device: u32, program: &str) -> Stream {
    let about = About::from([("application.process.binary".to_owned(), program.to_owned())]);
    Stream { index, device, volumes: vec![FULL], about, ..Stream::default() }
}

/// Returns whether it is there. It can end while somebody still wants to change it.
fn change<T>(all: &mut [T], is_it: impl Fn(&T) -> bool, change: impl FnOnce(&mut T)) -> bool {
    all.iter_mut().find(|one| is_it(one)).map(change).is_some()
}

impl Fake {
    pub fn computer(&self) -> MutexGuard<'_, Computer> {
        self.0.lock().unwrap()
    }

    pub fn start(&self) -> Arc<Server> {
        let fake = self.clone();
        let server = Arc::new(Server::start(move || {
            let (ours, theirs) = UnixStream::pair()?;
            let fake = fake.clone();
            fake.computer().lines.push(theirs.try_clone()?);
            thread::spawn(move || fake.serve(theirs));
            Ok(ours)
        }));
        until(|| server.now().default(false).is_some());
        server
    }

    /// Changes something without being asked, as another program does.
    pub fn edit(&self, kind: Kind, edit: impl FnOnce(&mut Computer)) {
        let mut computer = self.computer();
        edit(&mut computer);
        computer.tell(kind);
    }

    /// All connections end, as when the server starts again.
    pub fn stop(&self) {
        for line in self.computer().lines.drain(..) {
            let _ = line.shutdown(std::net::Shutdown::Both);
        }
    }

    fn serve(&self, mut line: UnixStream) {
        let (mut messages, mut buffer) = (Messages::default(), [0; 4096]);
        loop {
            match line.read(&mut buffer) {
                Ok(length) if length > 0 => messages.add(&buffer[..length]),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                _ => return,
            }
            while let Some(asked) = other_side::next(&mut messages) {
                let mut computer = self.computer();
                match asked {
                    Some(asked) => computer.answer(&mut line, &asked),
                    None => computer.sound += 1,
                }
            }
        }
    }
}

impl Computer {
    fn tell(&mut self, kind: Kind) {
        let number = match kind {
            Kind::Outputs => 0,
            Kind::Inputs => 1,
            Kind::Playing => 2,
            Kind::Recording => 3,
            Kind::Clients => 5,
            Kind::Defaults => 7,
        };
        let event = Request::new(Command::Event, NONE).number(0x10 | number).number(0).finish();
        self.lines.retain_mut(|line| line.write_all(&event).is_ok());
    }

    fn answer(&mut self, line: &mut UnixStream, (command, tag, rest): &Asked) {
        let is = |one: Command| one as u32 == *command;
        let mut asked = Answer(rest);
        let mut all = Request::new(Command::Reply, *tag);
        let mut changed = None;
        self.commands.push(*command);
        if is(Command::Auth) {
            all = all.number(0x8000_0023);
        } else if is(Command::Outputs) {
            all = self.outputs.iter().fold(all, |all, one| all.device(one, 99, &[], ""));
        } else if is(Command::Inputs) {
            all = self.inputs.iter().fold(all, |all, one| all.device(one, NONE, &[], ""));
            // One that repeats an output is there as well.
            all = all.device(&device(99, "monitor"), 1, &[], "");
        } else if is(Command::Playing) {
            all = self.playing.iter().fold(all, Request::playing);
        } else if is(Command::Recording) {
            all = self.recording.iter().fold(all, Request::recording);
        } else if is(Command::Clients) {
            all = self.clients.iter().fold(all, |all, (index, about)| {
                all.number(*index).text(None).number(NONE).text(None).values(about)
            });
        } else if is(Command::Defaults) {
            all = all.text(None).text(None).text(None).text(None).form();
            all = all.text(Some(&self.output)).text(Some(&self.input)).number(0);
        } else if is(Command::SetDefaultOutput) {
            self.output = asked.said().unwrap();
            changed = Some(Kind::Defaults);
        } else if is(Command::SetDefaultInput) {
            self.input = asked.said().unwrap();
            changed = Some(Kind::Defaults);
        } else if is(Command::Play) {
            all = all.number(5);
        } else if let Some(index) = asked.number() {
            let mut found = true;
            let of_device = |one: &Device| one.index == index;
            let of_stream = |one: &Stream| one.index == index;
            if is(Command::SetOutputVolume) || is(Command::SetInputVolume) {
                let inputs = is(Command::SetInputVolume);
                assert_eq!(asked.said(), None);
                let devices = if inputs { &mut self.inputs } else { &mut self.outputs };
                found = change(devices, of_device, |one| one.volumes = asked.levels());
                changed = Some(if inputs { Kind::Inputs } else { Kind::Outputs });
            } else if is(Command::SetOutputMute) || is(Command::SetInputMute) {
                let inputs = is(Command::SetInputMute);
                assert_eq!(asked.said(), None);
                let devices = if inputs { &mut self.inputs } else { &mut self.outputs };
                found = change(devices, of_device, |one| one.muted = asked.is_true());
                changed = Some(if inputs { Kind::Inputs } else { Kind::Outputs });
            } else if is(Command::SetPlayingVolume) {
                found = change(&mut self.playing, of_stream, |one| one.volumes = asked.levels());
                changed = Some(Kind::Playing);
            } else if is(Command::SetPlayingMute) {
                found = change(&mut self.playing, of_stream, |one| one.muted = asked.is_true());
                changed = Some(Kind::Playing);
            } else if is(Command::MovePlaying) {
                let device = asked.number().unwrap();
                found = change(&mut self.playing, of_stream, |one| one.device = device);
                changed = Some(Kind::Playing);
            }
            if !found {
                (all, changed) = (Request::new(Command::Error, *tag).number(GONE), None);
            }
        }
        let _ = line.write_all(&all.finish());
        if let Some(kind) = changed {
            self.tell(kind);
        }
    }
}

#[track_caller]
pub fn until(is_so: impl Fn() -> bool) {
    let end = Instant::now() + WAIT;
    while !is_so() {
        assert!(Instant::now() < end, "it does not happen");
        thread::sleep(Duration::from_millis(2));
    }
}

/// A callback, and what it has got.
pub fn heard<T: Send + 'static>() -> (crate::Callback<T>, Receiver<T>) {
    let (sender, receiver) = mpsc::channel();
    let sender = Mutex::new(sender);
    (Box::new(move |value| drop(sender.lock().unwrap().send(value))), receiver)
}

#[track_caller]
pub fn next<T>(receiver: &Receiver<T>) -> T {
    receiver.recv_timeout(WAIT).unwrap()
}

/// Nothing more comes.
pub fn is_quiet<T>(receiver: &Receiver<T>) -> bool {
    receiver.recv_timeout(Duration::from_millis(80)).is_err()
}
