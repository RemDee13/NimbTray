//! MPRIS: every player of a Linux desktop has a name on the bus of the session, tells its state and
//! takes commands there. One thread hears the signals, and another one asks the players, so that a
//! player that hangs stops nothing else.

use std::{
    collections::HashMap,
    fs,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use nimb_core::support::Support;
use zbus::{
    blocking::{Connection, MessageIterator, connection::Builder},
    message::Type,
    zvariant::{ObjectPath, OwnedValue},
};

use crate::{
    Command, MediaError, MediaState,
    mpris::{Info, PLAYER, PREFIX, Picture, ROOT, Values, file_of, get},
    publish::Publisher,
    state::{Artwork, Progress},
};

const PATH: &str = "/org/mpris/MediaPlayer2";
const BUS: &str = "org.freedesktop.DBus";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// They repeat what other players say.
const ECHOES: [&str; 2] = ["playerctld", "plasma-browser-integration"];
/// A player can hang, or be held back.
const PATIENCE: Duration = Duration::from_secs(2);
/// Larger images are ignored.
const MAX_ARTWORK: u64 = 16 * 1024 * 1024;

pub fn support() -> Support {
    Support::Full
}

enum Message {
    /// A player has come, gone or changed its owner.
    Life {
        name: String,
        owner: String,
    },
    Changed {
        owner: String,
    },
    Sought {
        owner: String,
        position: i64,
    },
    Command(Command),
    Stop,
}

#[derive(Default)]
struct Shared {
    /// A player is known right now.
    active: AtomicBool,
    failure: Mutex<Option<String>>,
}

pub struct Service {
    shared: Arc<Shared>,
    messages: Sender<Message>,
    /// Closing it ends the thread that hears the signals.
    connection: Connection,
    threads: Vec<JoinHandle<()>>,
}

impl Service {
    pub fn start(
        on_change: impl Fn(Option<MediaState>) + Send + 'static,
    ) -> Result<Self, MediaError> {
        let connect = || Builder::session()?.method_timeout(PATIENCE).build();
        let connection = connect().map_err(|error| {
            MediaError::Unavailable(format!("There is no session to ask for players: {error}"))
        })?;
        let shared = Arc::new(Shared::default());
        let (messages, inbox) = mpsc::channel();
        // Before the rules, so that nothing is missed.
        let signals = MessageIterator::from(&connection);
        let hear = thread::Builder::new().name("nimb-media-signals".into()).spawn({
            let messages = messages.clone();
            move || hear(signals, &messages)
        })?;
        let work = thread::Builder::new().name("nimb-media".into()).spawn({
            let (shared, connection) = (shared.clone(), connection.clone());
            move || {
                let mut publisher = Publisher::new(on_change);
                if let Err(error) = run(&shared, connection, &inbox, &mut publisher) {
                    let reason = format!("The players cannot be followed: {error}");
                    *shared.failure.lock().unwrap_or_else(PoisonError::into_inner) = Some(reason);
                    shared.active.store(false, Ordering::Release);
                    publisher.give_up();
                }
            }
        })?;
        Ok(Self { shared, messages, connection, threads: vec![hear, work] })
    }

    pub fn send(&self, command: Command) -> Result<(), MediaError> {
        if let Support::Unavailable(reason) = self.support() {
            return Err(MediaError::Unavailable(reason));
        }
        if !self.shared.active.load(Ordering::Acquire) {
            return Err(MediaError::NothingPlaying);
        }
        self.messages.send(Message::Command(command)).map_err(|_| MediaError::NothingPlaying)
    }

    pub fn support(&self) -> Support {
        let failure = self.shared.failure.lock().unwrap_or_else(PoisonError::into_inner);
        failure.clone().map_or(Support::Full, Support::Unavailable)
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // Errors mean that it has already ended.
        let _ = self.messages.send(Message::Stop);
        let _ = self.connection.clone().close();
        for thread in self.threads.drain(..) {
            // The callback itself may drop the service. A thread cannot wait for itself.
            if thread.thread().id() != thread::current().id() {
                let _ = thread.join();
            }
        }
    }
}

fn hear(signals: MessageIterator, messages: &Sender<Message>) {
    for signal in signals {
        let Ok(signal) = signal else { break };
        if signal.message_type() != Type::Signal {
            continue;
        }
        let (head, body) = (signal.header(), signal.body());
        let member = head.member().map(|member| member.as_str().to_owned());
        let owner = || head.sender().map(|sender| sender.as_str().to_owned()).unwrap_or_default();
        let message = match member.as_deref() {
            Some("NameOwnerChanged") => body
                .deserialize::<(String, String, String)>()
                .ok()
                .map(|(name, _, owner)| Message::Life { name, owner }),
            Some("PropertiesChanged") => Some(Message::Changed { owner: owner() }),
            Some("Seeked") => body
                .deserialize::<i64>()
                .ok()
                .map(|position| Message::Sought { owner: owner(), position }),
            _ => None,
        };
        if message.is_some_and(|message| messages.send(message).is_err()) {
            break;
        }
    }
    // Without signals nothing would be right any more.
    let _ = messages.send(Message::Stop);
}

fn run<F: Fn(Option<MediaState>)>(
    shared: &Shared,
    connection: Connection,
    inbox: &Receiver<Message>,
    publisher: &mut Publisher<F>,
) -> zbus::Result<()> {
    for rule in [
        format!("type='signal',sender='{BUS}',member='NameOwnerChanged',arg0namespace='{ROOT}'"),
        format!("type='signal',path='{PATH}',interface='{PROPERTIES}'"),
        format!("type='signal',path='{PATH}',interface='{PLAYER}',member='Seeked'"),
    ] {
        connection.call_method(Some(BUS), "/", Some(BUS), "AddMatch", &rule)?;
    }
    let names = connection.call_method(Some(BUS), "/", Some(BUS), "ListNames", &())?;
    let names: Vec<String> = names.body().deserialize()?;
    let mut players = Players { connection, all: Vec::new(), turns: 0, picture: None };
    for name in names {
        let bus = players.connection.clone();
        let owner = bus.call_method(Some(BUS), "/", Some(BUS), "GetNameOwner", &name);
        if let Some(owner) = owner.ok().and_then(|owner| owner.body().deserialize().ok()) {
            players.come(name, owner);
        }
    }
    loop {
        shared.active.store(players.chosen().is_some(), Ordering::Release);
        publisher.publish(players.state());
        let Ok(first) = inbox.recv() else { return Ok(()) };
        // One change raises several signals. Taking all of them gives one update.
        let mut changed = Vec::new();
        for message in std::iter::once(first).chain(inbox.try_iter()) {
            match message {
                Message::Stop => return Ok(()),
                Message::Life { name, owner } => {
                    players.all.retain(|player| player.name != name);
                    if !owner.is_empty() {
                        players.come(name, owner);
                    }
                }
                Message::Changed { owner } if changed.contains(&owner) => {}
                Message::Changed { owner } => changed.push(owner),
                Message::Sought { owner, position } => players.sought(&owner, position),
                Message::Command(command) => players.execute(command),
            }
        }
        for owner in changed {
            players.look(&owner);
        }
    }
}

struct Players {
    connection: Connection,
    all: Vec<Player>,
    /// Counts up, so that the player that has begun last is known.
    turns: u64,
    /// The last one that was read, with its address.
    picture: Option<(String, Option<Artwork>)>,
}

struct Player {
    name: String,
    owner: String,
    /// The name of its `.desktop` file, or what it calls itself.
    app: String,
    info: Info,
    progress: Progress,
    /// When it has begun to play.
    turn: u64,
}

impl Players {
    fn come(&mut self, name: String, owner: String) {
        let Some(short) = name.strip_prefix(PREFIX) else { return };
        let is_echo = ECHOES.iter().any(|echo| short.split('.').next() == Some(echo));
        // A player may have been found by its name already.
        if is_echo || self.all.iter().any(|player| player.name == name) {
            return;
        }
        let about = self.ask(&name, ROOT).unwrap_or_default();
        let text = |key: &str| get::<&str>(&about, key).filter(|text| !text.is_empty());
        let app = text("DesktopEntry").or_else(|| text("Identity")).unwrap_or(short).to_owned();
        let player = Player {
            name,
            owner: owner.clone(),
            app,
            info: Info::default(),
            progress: Progress::default(),
            turn: 0,
        };
        self.all.push(player);
        self.look(&owner);
    }

    fn ask(&self, service: &str, interface: &str) -> zbus::Result<Values> {
        let answer = self.connection.call_method(
            Some(service),
            PATH,
            Some(PROPERTIES),
            "GetAll",
            &interface,
        )?;
        answer.body().deserialize::<HashMap<String, OwnedValue>>()
    }

    /// Reads a player again. Some tell in the signal only that something has changed.
    fn look(&mut self, owner: &str) {
        let Some(at) = self.all.iter().position(|player| player.owner == owner) else { return };
        let Ok(values) = self.ask(&self.all[at].name, PLAYER) else { return };
        let (info, now) = (Info::read(&values), Instant::now());
        self.turns += 1;
        let player = &mut self.all[at];
        if info.playing && !player.info.playing {
            player.turn = self.turns;
        }
        player.progress.report(info.position, now);
        player.info = info;
    }

    fn sought(&mut self, owner: &str, position: i64) {
        if let Some(player) = self.all.iter_mut().find(|player| player.owner == owner) {
            let position = u64::try_from(position).unwrap_or_default();
            player.progress.report(Some(Duration::from_micros(position)), Instant::now());
        }
    }

    /// The one that plays, otherwise the one that has played last.
    fn chosen(&self) -> Option<&Player> {
        let with_track = self.all.iter().filter(|player| player.info.is_something());
        with_track.max_by_key(|player| (player.info.playing, player.turn))
    }

    fn state(&mut self) -> Option<MediaState> {
        let address = self.chosen()?.info.picture.clone();
        let artwork = address.and_then(|address| self.picture(address));
        let player = self.chosen()?;
        let (info, now) = (&player.info, Instant::now());
        let rate = if info.playing { info.rate } else { 0.0 };
        Some(MediaState {
            title: info.title.clone(),
            artist: info.artist.clone(),
            album: info.album.clone(),
            artwork,
            playing: info.playing,
            position: player.progress.position(rate, info.duration, now),
            duration: info.duration,
            source_app: player.app.clone(),
            updated_at: now,
            rate,
        })
    }

    fn picture(&mut self, address: String) -> Option<Artwork> {
        if let Some((known, picture)) = &self.picture
            && *known == address
        {
            return picture.clone();
        }
        let picture = match file_of(&address) {
            Some(Picture::File(path)) => {
                let fits = fs::metadata(&path).is_ok_and(|file| file.len() <= MAX_ARTWORK);
                fits.then(|| fs::read(&path).ok()).flatten()
            }
            // On the internet. See docs/linux.md.
            None => None,
        };
        let picture = picture.and_then(|data| Artwork::new(data.into(), None));
        // A player may write the file a moment after it has told its address.
        if picture.is_some() {
            self.picture = Some((address, picture.clone()));
        }
        picture
    }

    /// The player may have quit a moment ago. The next signal will tell.
    fn execute(&self, command: Command) {
        let Some(player) = self.chosen() else { return };
        let tell = |what: &str| {
            let _ = self.connection.call_method(Some(&*player.name), PATH, Some(PLAYER), what, &());
        };
        match command {
            Command::PlayPause => tell("PlayPause"),
            Command::Next => tell("Next"),
            Command::Previous => tell("Previous"),
            Command::Seek(position) => self.seek(player, position),
        }
    }

    fn seek(&self, player: &Player, position: Duration) {
        let micros = |time: Duration| i64::try_from(time.as_micros()).unwrap_or(i64::MAX);
        let service = Some(&*player.name);
        let track = player.info.track.as_deref().and_then(|track| ObjectPath::try_from(track).ok());
        let _ = match track {
            Some(track) => self.connection.call_method(
                service,
                PATH,
                Some(PLAYER),
                "SetPosition",
                &(track, micros(position)),
            ),
            // Without the name of the track a player only takes the distance.
            None => {
                let rate = if player.info.playing { player.info.rate } else { 0.0 };
                let now = player.progress.position(rate, player.info.duration, Instant::now());
                let way = micros(position).saturating_sub(micros(now.unwrap_or_default()));
                self.connection.call_method(service, PATH, Some(PLAYER), "Seek", &way)
            }
        };
    }
}
