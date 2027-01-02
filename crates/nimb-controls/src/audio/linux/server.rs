//! One connection to the sound server for everything here that has to do with sound. It is open
//! while somebody needs it, and its thread sleeps until the server says something. Only while there
//! is no server it looks for one, less and less often.

use std::{
    collections::{HashMap, HashSet},
    env, fs,
    io::{self, ErrorKind, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak},
    thread::{self, JoinHandle},
    time::Duration,
};

use crate::{
    Error, Result,
    audio::pulse::{
        self, About, Answer, Command, Defaults, Device, FULL, Kind, Messages, NONE, Request,
        Stream, Told, VERSION,
    },
};

/// A server that does not read must not hang the app with it.
const PATIENCE: Duration = Duration::from_secs(1);
/// Between two attempts to find a server. Each pause is twice as long as the one before.
const PAUSES: [Duration; 2] = [Duration::from_millis(250), Duration::from_secs(60)];
/// No sound here is longer.
const LONGEST_SOUND: Duration = Duration::from_secs(5);
/// A server takes one piece of sound at a time.
const PIECE: usize = 32 * 1024;
const COOKIE: usize = 256;
const NOBODY: &str = "There is no sound server";

/// Everything that the server has told.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
    pub playing: Vec<Stream>,
    pub recording: Vec<Stream>,
    clients: HashMap<u32, About>,
    defaults: Defaults,
}

impl Snapshot {
    /// The outputs, or the microphones.
    pub fn devices(&self, inputs: bool) -> &[Device] {
        if inputs { &self.inputs } else { &self.outputs }
    }

    /// The one that the system uses.
    pub fn default(&self, inputs: bool) -> Option<&Device> {
        let name = if inputs { &self.defaults.input } else { &self.defaults.output };
        self.devices(inputs).iter().find(|device| Some(&device.name) == name.as_ref())
    }

    /// What a program says about itself. A stream can know it better than the whole program.
    pub fn about<'a>(&'a self, stream: &'a Stream, name: &str) -> Option<&'a str> {
        let client = || self.clients.get(&stream.client?)?.get(name);
        stream.about.get(name).or_else(client).map(String::as_str)
    }

    fn take(&mut self, kind: Kind, bytes: &[u8]) -> Option<()> {
        match kind {
            Kind::Outputs => self.outputs = pulse::outputs(bytes)?,
            Kind::Inputs => self.inputs = pulse::inputs(bytes)?,
            Kind::Playing => self.playing = pulse::playing(bytes)?,
            Kind::Recording => self.recording = pulse::recording(bytes)?,
            Kind::Clients => self.clients = pulse::clients(bytes)?,
            Kind::Defaults => self.defaults = pulse::defaults(bytes)?,
        }
        Some(())
    }
}

/// Hears every change on the thread of the connection. It asks for the state by itself, when nobody
/// else can change anything for it, or it would see what was true before that.
type Listener = dyn Fn(&Line) + Send + Sync;

/// What an answer is for.
enum Asked {
    Entrance,
    List(Kind),
    Change(Kind),
    Sound(Vec<u8>),
    /// The sound of this channel has been played to its end.
    Silence(u32),
    Nothing,
}

#[derive(Default)]
struct State {
    /// Only for writing. The thread reads from another handle of it.
    socket: Option<UnixStream>,
    tag: u32,
    asked: HashMap<u32, Asked>,
    /// The answer to come is older than a change, so it is thrown away and asked for again.
    outdated: HashSet<Kind>,
    now: Arc<Snapshot>,
    /// Something has come since the listeners were told.
    news: bool,
    /// Numbers are not used again.
    last: usize,
    listeners: Vec<(usize, Arc<Listener>)>,
    sounds: usize,
    /// The server has answered everything at least once.
    met: bool,
    /// The first attempt to reach a server is over, well or badly.
    tried: bool,
    ended: bool,
}

/// What every thread can do with the connection.
#[derive(Default)]
pub struct Line {
    state: Mutex<State>,
    woken: Condvar,
}

impl State {
    /// Sends nothing while there is no server.
    fn send(&mut self, command: Command, asked: Asked, more: impl FnOnce(Request) -> Request) {
        let Some(socket) = &mut self.socket else { return };
        self.tag = self.tag.wrapping_add(1);
        let bytes = more(Request::new(command, self.tag)).finish();
        if socket.write_all(&bytes).is_ok() {
            self.asked.insert(self.tag, asked);
        } else {
            self.hang_up();
        }
    }

    /// The thread finds out and begins anew.
    fn hang_up(&mut self) {
        if let Some(socket) = self.socket.take() {
            // An error means that the other side was faster.
            let _ = socket.shutdown(Shutdown::Both);
        }
    }

    fn is_asked(&self, kind: Kind) -> bool {
        self.asked.values().any(|asked| matches!(asked, Asked::List(known) if *known == kind))
    }

    /// Never twice at once, however much changes.
    fn look(&mut self, kind: Kind) {
        if self.is_asked(kind) {
            self.outdated.insert(kind);
        } else {
            self.send(kind.command(), Asked::List(kind), |request| request);
        }
    }

    /// Nobody waits for the server to see what was changed here.
    fn change(
        &mut self,
        kind: Kind,
        command: Command,
        here: impl FnOnce(&mut Snapshot),
        more: impl FnOnce(Request) -> Request,
    ) -> Result<()> {
        if self.socket.is_none() {
            return Err(Error::unavailable(NOBODY));
        }
        here(Arc::make_mut(&mut self.now));
        if self.is_asked(kind) {
            self.outdated.insert(kind);
        }
        self.send(command, Asked::Change(kind), more);
        Ok(())
    }

    fn enter(&mut self) {
        let process = std::process::id().to_string();
        let about = [
            ("application.name", "NimbTray"),
            ("application.id", "nimbtray"),
            ("application.icon_name", "nimbtray"),
            ("application.process.id", &*process),
        ];
        self.send(Command::Introduce, Asked::Nothing, |request| request.about(&about));
        // Listen first, read second, so that no change is lost in between.
        self.send(Command::Subscribe, Asked::Nothing, |request| request.number(Kind::EVENTS));
        for kind in Kind::ALL {
            self.look(kind);
        }
    }

    fn hear(&mut self, told: Told) -> io::Result<()> {
        match told {
            Told::Changed(kind) => self.look(kind),
            Told::Answer(tag, bytes) => match self.asked.remove(&tag) {
                Some(Asked::Entrance) => {
                    // The upper half says how both could share memory.
                    let version = Answer(&bytes).number().unwrap_or_default() & 0xFFFF;
                    if version < VERSION {
                        return Err(io::Error::other(format!("version {version} is too old")));
                    }
                    self.enter();
                }
                Some(Asked::List(kind)) => {
                    if self.outdated.remove(&kind) {
                        self.look(kind);
                    } else {
                        let known = Arc::make_mut(&mut self.now).take(kind, &bytes);
                        known.ok_or_else(|| io::Error::other(format!("strange {kind:?}")))?;
                        self.news = true;
                    }
                }
                Some(Asked::Sound(sound)) => match Answer(&bytes).number() {
                    Some(channel) => self.play(channel, &sound),
                    None => self.sounds = self.sounds.saturating_sub(1),
                },
                Some(Asked::Silence(channel)) => {
                    self.sounds = self.sounds.saturating_sub(1);
                    self.send(Command::EndPlay, Asked::Nothing, |request| request.number(channel));
                }
                Some(Asked::Change(_) | Asked::Nothing) | None => {}
            },
            Told::Refused(tag, code) => match self.asked.remove(&tag) {
                Some(Asked::Entrance) => {
                    return Err(io::Error::other(format!("nobody lets us in, code {code}")));
                }
                Some(Asked::Change(kind)) => {
                    nimb_core::log_error!("the sound server refuses a change, code {code}");
                    self.look(kind);
                }
                Some(Asked::List(kind)) => {
                    self.outdated.remove(&kind);
                    self.news = true;
                }
                Some(Asked::Sound(_) | Asked::Silence(_)) => {
                    nimb_core::log_error!("the sound server does not play, code {code}");
                    self.sounds = self.sounds.saturating_sub(1);
                }
                Some(Asked::Nothing) | None => {}
            },
            Told::Other => {}
        }
        Ok(())
    }

    fn play(&mut self, channel: u32, sound: &[u8]) {
        for piece in sound.chunks(PIECE) {
            let Some(socket) = &mut self.socket else { return };
            if socket.write_all(&pulse::sound(channel, piece)).is_err() {
                self.hang_up();
                return;
            }
        }
        self.send(Command::Drain, Asked::Silence(channel), |request| request.number(channel));
    }

    /// Half of the lists would make a program or a device disappear for a moment.
    fn is_settled(&self) -> bool {
        let waits = |asked: &Asked| matches!(asked, Asked::Entrance | Asked::List(_));
        !self.asked.values().any(waits)
    }
}

impl Line {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn now(&self) -> Arc<Snapshot> {
        self.lock().now.clone()
    }

    pub fn set_volumes(&self, inputs: bool, index: u32, volumes: &[u32]) -> Result<()> {
        let (kind, command) = if inputs {
            (Kind::Inputs, Command::SetInputVolume)
        } else {
            (Kind::Outputs, Command::SetOutputVolume)
        };
        self.lock().change(
            kind,
            command,
            |now| now.edit(inputs, index, |device| device.volumes = volumes.to_vec()),
            |request| request.number(index).text(None).volumes(volumes),
        )
    }

    pub fn set_muted(&self, inputs: bool, index: u32, muted: bool) -> Result<()> {
        let (kind, command) = if inputs {
            (Kind::Inputs, Command::SetInputMute)
        } else {
            (Kind::Outputs, Command::SetOutputMute)
        };
        self.lock().change(
            kind,
            command,
            |now| now.edit(inputs, index, |device| device.muted = muted),
            |request| request.number(index).text(None).yes(muted),
        )
    }

    pub fn set_default(&self, inputs: bool, name: &str) -> Result<()> {
        let command = if inputs { Command::SetDefaultInput } else { Command::SetDefaultOutput };
        let here = |now: &mut Snapshot| {
            let defaults = &mut now.defaults;
            let place = if inputs { &mut defaults.input } else { &mut defaults.output };
            *place = Some(name.to_owned());
        };
        self.lock().change(Kind::Defaults, command, here, |request| request.text(Some(name)))
    }

    pub fn set_program_volumes(&self, index: u32, volumes: &[u32]) -> Result<()> {
        self.lock().change(
            Kind::Playing,
            Command::SetPlayingVolume,
            |now| now.edit_playing(index, |stream| stream.volumes = volumes.to_vec()),
            |request| request.number(index).volumes(volumes),
        )
    }

    pub fn set_program_muted(&self, index: u32, muted: bool) -> Result<()> {
        self.lock().change(
            Kind::Playing,
            Command::SetPlayingMute,
            |now| now.edit_playing(index, |stream| stream.muted = muted),
            |request| request.number(index).yes(muted),
        )
    }

    pub fn move_program(&self, index: u32, device: u32) -> Result<()> {
        self.lock().change(
            Kind::Playing,
            Command::MovePlaying,
            |now| now.edit_playing(index, |stream| stream.device = device),
            |request| request.number(index).number(device).text(None),
        )
    }

    /// Tells the listeners once more, also if nothing has changed.
    pub fn wake(&self) {
        self.lock().look(Kind::Defaults);
    }

    fn tell(&self) {
        let listeners = {
            let mut state = self.lock();
            if !state.news || !state.is_settled() {
                return;
            }
            state.news = false;
            state.met = state.socket.is_some();
            state.tried = true;
            self.woken.notify_all();
            state.listeners.clone()
        };
        for (_, listener) in listeners {
            listener(self);
        }
    }

    fn talk(&self, socket: UnixStream) -> io::Result<()> {
        socket.set_write_timeout(Some(PATIENCE))?;
        let mut reader = socket.try_clone()?;
        {
            let mut state = self.lock();
            if state.ended {
                return Ok(());
            }
            state.socket = Some(socket);
            let cookie = cookie();
            state.send(Command::Auth, Asked::Entrance, |request| {
                request.number(VERSION).bytes(&cookie)
            });
        }
        let mut messages = Messages::default();
        let mut buffer = vec![0; 16 * 1024];
        loop {
            let length = match reader.read(&mut buffer) {
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                length => length?,
            };
            if length == 0 {
                return Ok(());
            }
            messages.add(&buffer[..length]);
            let strange = |_| io::Error::other("this is no sound server");
            while let Some(told) = messages.next().map_err(strange)? {
                self.lock().hear(told)?;
            }
            self.woken.notify_all();
            self.tell();
        }
    }

    fn run(&self, connect: impl Fn() -> io::Result<UnixStream>) {
        let mut pause = PAUSES[0];
        loop {
            let found = connect().and_then(|socket| self.talk(socket));
            let mut state = self.lock();
            let had_one = std::mem::take(&mut state.met);
            if state.ended {
                return;
            }
            if let Err(error) = found
                && error.kind() != ErrorKind::NotFound
                && pause == PAUSES[0]
            {
                nimb_core::log_error!("cannot talk to the sound server: {error}");
            }
            state.hang_up();
            state.asked.clear();
            state.outdated.clear();
            state.now = Arc::default();
            state.sounds = 0;
            state.news = had_one;
            state.tried = true;
            self.woken.notify_all();
            drop(state);
            self.tell();
            pause = if had_one { PAUSES[0] } else { (pause * 2).min(PAUSES[1]) };
            let state = self.lock();
            let waits = |state: &mut State| !state.ended;
            let (state, _) = self
                .woken
                .wait_timeout_while(state, pause, waits)
                .unwrap_or_else(PoisonError::into_inner);
            if state.ended {
                return;
            }
        }
    }
}

impl Snapshot {
    fn edit(&mut self, inputs: bool, index: u32, edit: impl FnOnce(&mut Device)) {
        let devices = if inputs { &mut self.inputs } else { &mut self.outputs };
        devices.iter_mut().find(|device| device.index == index).map(edit);
    }

    fn edit_playing(&mut self, index: u32, edit: impl FnOnce(&mut Stream)) {
        self.playing.iter_mut().find(|stream| stream.index == index).map(edit);
    }
}

/// Ends the connection when nobody needs it any more.
pub struct Server {
    line: Arc<Line>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// The same one for everybody. Waits for the first answers, which takes a few milliseconds.
    pub fn get() -> Arc<Self> {
        static KNOWN: Mutex<Weak<Server>> = Mutex::new(Weak::new());

        let server = {
            let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
            let server = known.upgrade().unwrap_or_else(|| Arc::new(Self::start(connect)));
            *known = Arc::downgrade(&server);
            server
        };
        server.wait(PATIENCE, |state| !state.tried);
        server
    }

    pub fn start(connect: impl Fn() -> io::Result<UnixStream> + Send + 'static) -> Self {
        let line = Arc::new(Line::default());
        let own = line.clone();
        let thread = thread::Builder::new().name("sound".into()).spawn(move || own.run(connect));
        if let Err(error) = &thread {
            nimb_core::log_error!("cannot follow the sound: {error}");
            line.lock().tried = true;
        }
        Self { line, thread: thread.ok() }
    }

    pub fn line(&self) -> &Line {
        &self.line
    }

    pub fn now(&self) -> Arc<Snapshot> {
        self.line.now()
    }

    fn wait(&self, longest: Duration, waits: impl Fn(&State) -> bool) {
        // Nobody else would do it.
        if self.is_current_thread() {
            return;
        }
        let state = self.line.lock();
        let waits = |state: &mut State| waits(state);
        let (mut state, _) = self
            .line
            .woken
            .wait_timeout_while(state, longest, waits)
            .unwrap_or_else(PoisonError::into_inner);
        // One that is so slow is not waited for a second time.
        state.tried = true;
    }

    fn is_current_thread(&self) -> bool {
        self.thread.as_ref().is_some_and(|own| own.thread().id() == thread::current().id())
    }

    /// Plays whole numbers of 16 bits, one channel, and waits for the end. The level is the one that
    /// the user has chosen for the sounds of the system.
    pub fn play(&self, rate: u32, name: &str, sound: Vec<u8>) -> Result<()> {
        /// The server decides.
        const USUAL: u32 = u32::MAX;
        /// The sound begins after so many bytes.
        const BEGINS: u32 = 4096;

        {
            let mut state = self.line.lock();
            if state.socket.is_none() {
                return Err(Error::unavailable(NOBODY));
            }
            state.sounds += 1;
            let about = [("media.name", name), ("media.role", "event")];
            state.send(Command::Play, Asked::Sound(sound), |request| {
                let lengths = request.plain_sound(rate).number(NONE).text(None).number(USUAL);
                let lengths = lengths.yes(false).number(USUAL).number(BEGINS).number(USUAL);
                let plain = lengths.number(0).volumes(&[FULL]);
                // Seven things that only matter with more than one channel, whether it is silent,
                // and whether it is in a hurry.
                let plain = (0..9).fold(plain, |request, _| request.yes(false)).about(&about);
                // The level above means nothing, and neither do six more wishes.
                (0..7).fold(plain, |request, _| request.yes(false))
            });
        }
        self.wait(LONGEST_SOUND, |state| state.sounds > 0);
        Ok(())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        {
            let mut state = self.line.lock();
            state.ended = true;
            state.hang_up();
        }
        self.line.woken.notify_all();
        // A callback may drop the last handle. The thread then ends by itself.
        if !self.is_current_thread()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

/// Hears about changes while it lives.
pub struct Listening {
    server: Arc<Server>,
    number: usize,
}

impl Listening {
    /// The listener is called soon for the first time, and then after every change.
    pub fn new(server: Arc<Server>, listener: impl Fn(&Line) + Send + Sync + 'static) -> Self {
        let number = {
            let mut state = server.line.lock();
            state.last += 1;
            let number = state.last;
            state.listeners.push((number, Arc::new(listener)));
            number
        };
        server.line.wake();
        Self { server, number }
    }

    pub fn server(&self) -> &Server {
        &self.server
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        let mut state = self.server.line.lock();
        let place = state.listeners.iter().position(|(number, _)| *number == self.number);
        let gone = place.map(|place| state.listeners.swap_remove(place));
        drop(state);
        // It may own a handle of its own.
        drop(gone);
    }
}

/// Whether there is a place where a server could be.
pub fn is_possible() -> bool {
    address().is_some()
}

fn connect() -> io::Result<UnixStream> {
    UnixStream::connect(address().ok_or(ErrorKind::NotFound)?)
}

fn address() -> Option<PathBuf> {
    let named = env::var("PULSE_SERVER").ok().filter(|named| !named.trim().is_empty());
    if let Some(named) = named {
        return address_of(&named);
    }
    let own = env::var_os("PULSE_RUNTIME_PATH").map(PathBuf::from);
    let usual = || Some(PathBuf::from(env::var_os("XDG_RUNTIME_DIR")?).join("pulse"));
    Some(own.or_else(usual)?.join("native"))
}

/// The first one on this computer, out of `{computer}unix:/path tcp:server`.
fn address_of(named: &str) -> Option<PathBuf> {
    named.split_whitespace().find_map(|one| {
        let one = one.split_once('}').map_or(one, |(_, one)| one);
        let path = one.strip_prefix("unix:").unwrap_or(one);
        path.starts_with('/').then(|| PathBuf::from(path))
    })
}

/// A secret that proves who we are. A server on the same computer knows that without it.
fn cookie() -> Vec<u8> {
    let home = || env::var_os("HOME").map(PathBuf::from);
    let settings = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let places = [
        env::var_os("PULSE_COOKIE").map(PathBuf::from),
        settings
            .or_else(|| Some(home()?.join(".config")))
            .map(|folder| folder.join("pulse/cookie")),
        home().map(|home| home.join(".pulse-cookie")),
    ];
    let cookies = places.into_iter().flatten().filter_map(|path| fs::read(path).ok());
    cookies.into_iter().find(|cookie| cookie.len() == COOKIE).unwrap_or_else(|| vec![0; COOKIE])
}

#[cfg(test)]
mod tests {
    use super::{
        super::fake::{Fake, device, next, until},
        *,
    };

    fn fake() -> Fake {
        let fake = Fake::default();
        {
            let mut computer = fake.computer();
            computer.outputs = vec![device(1, "speakers"), device(2, "television")];
            computer.output = "speakers".into();
        }
        fake
    }

    #[test]
    fn it_asks_only_for_what_has_changed() {
        let fake = fake();
        let server = fake.start();
        let count = || fake.computer().commands.len();
        // Who we are, what we want to hear about, and six lists.
        assert_eq!(count(), 9);
        fake.edit(Kind::Outputs, |computer| computer.outputs[0].muted = true);
        until(|| server.now().outputs[0].muted);
        assert_eq!(count(), 10);
    }

    #[test]
    fn a_server_that_starts_again_is_found() {
        let fake = fake();
        let server = fake.start();
        let (sender, told) = std::sync::mpsc::channel();
        let sender = Mutex::new(sender);
        let listening = Listening::new(server.clone(), move |line| {
            let _ = sender.lock().unwrap().send(line.now().outputs.len());
        });
        assert_eq!(next(&told), 2);
        fake.computer().outputs.pop();
        fake.stop();
        assert_eq!((next(&told), next(&told)), (0, 1));
        drop(listening);
        fake.edit(Kind::Outputs, |computer| computer.outputs.clear());
        until(|| server.now().outputs.is_empty());
        assert!(told.try_recv().is_err());
        // Ends its thread, or this test would not end.
        drop(server);
    }

    #[test]
    fn without_a_server_nothing_can_be_changed() {
        let server = Server::start(|| Err(ErrorKind::NotFound.into()));
        server.wait(PATIENCE, |state| !state.tried);
        assert!(server.now().outputs.is_empty());
        assert!(matches!(server.line().set_default(false, "one"), Err(Error::Unavailable(_))));
        assert!(matches!(server.play(8_000, "Bell", vec![0; 8]), Err(Error::Unavailable(_))));
    }

    #[test]
    fn a_sound_is_played_to_its_end() {
        let fake = fake();
        let server = fake.start();
        server.play(8_000, "Bell", vec![0; PIECE + 1]).unwrap();
        until(|| fake.computer().commands.last() == Some(&(Command::EndPlay as u32)));
        assert_eq!(fake.computer().sound, 2);
    }

    #[test]
    fn a_server_has_an_address() {
        let of = |named: &str| address_of(named).map(|path| path.display().to_string());
        let usual = Some("/run/user/1000/pulse/native".to_owned());
        assert_eq!(of("unix:/run/user/1000/pulse/native"), usual);
        assert_eq!(of("{0a1b}unix:/run/user/1000/pulse/native"), usual);
        assert_eq!(of("tcp:music.local /run/user/1000/pulse/native"), usual);
        assert_eq!(of("tcp:music.local:4713"), None);
    }
}
