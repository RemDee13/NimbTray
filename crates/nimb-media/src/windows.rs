//! System Media Transport Controls. Windows raises events on its own threads. They only leave a
//! note for one worker thread, which sleeps until then and does all the calls.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use nimb_core::support::Support;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::core::{Error, HRESULT, Result, RuntimeType};
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

use crate::publish::Publisher;
use crate::state::Progress;
use crate::timeline::Timeline;
use crate::{Artwork, Command, MediaError, MediaState};

/// The answer can come from the player's own process, which may hang.
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

/// A player can appear before it knows its track, and not every one tells about it later.
const LOOKS: u32 = 3;
const LOOK_PAUSE: Duration = Duration::from_secs(2);

/// Larger images are ignored.
const MAX_ARTWORK: u32 = 16 * 1024 * 1024;

/// The Win32 code for "the wait timed out".
const ERROR_TIMEOUT: u32 = 1460;

pub fn support() -> Support {
    Support::Full
}

enum Message {
    SessionChanged,
    PropertiesChanged,
    /// Playback status or rate.
    PlaybackChanged,
    TimelineChanged,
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
    thread: Option<JoinHandle<()>>,
}

impl Service {
    pub fn start(
        on_change: impl Fn(Option<MediaState>) + Send + 'static,
    ) -> std::result::Result<Self, MediaError> {
        let shared = Arc::new(Shared::default());
        let (messages, inbox) = mpsc::channel();
        let thread = thread::Builder::new().name("nimb-media".into()).spawn({
            let shared = shared.clone();
            let messages = messages.clone();
            move || {
                let mut publisher = Publisher::new(on_change);
                if let Err(error) = run(&shared, messages, &inbox, &mut publisher) {
                    let reason = format!("Windows media controls failed: {}", error.message());
                    *shared.failure.lock().unwrap_or_else(PoisonError::into_inner) = Some(reason);
                    shared.active.store(false, Ordering::Release);
                    publisher.give_up();
                }
            }
        })?;
        Ok(Self { shared, messages, thread: Some(thread) })
    }

    pub fn send(&self, command: Command) -> std::result::Result<(), MediaError> {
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
        // An error means the worker has already ended.
        let _ = self.messages.send(Message::Stop);
        if let Some(thread) = self.thread.take()
            // The callback itself may drop the service. A thread cannot wait for itself.
            && thread.thread().id() != thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

fn run<F: Fn(Option<MediaState>)>(
    shared: &Shared,
    messages: Sender<Message>,
    inbox: &Receiver<Message>,
    publisher: &mut Publisher<F>,
) -> Result<()> {
    let manager = wait(&Manager::RequestAsync()?)?;
    let _subscription = ManagerSubscription::new(&manager, &messages)?;
    let mut player = Player::current(&manager, &messages);
    let mut looks = LOOKS;

    loop {
        shared.active.store(player.is_some(), Ordering::Release);
        publisher.publish(player.as_mut().and_then(Player::state));

        let nameless = player.as_ref().is_some_and(|player| player.track.is_none());
        let first = if nameless && looks > 0 {
            inbox.recv_timeout(LOOK_PAUSE)
        } else {
            inbox.recv().map_err(RecvTimeoutError::from)
        };
        let mut session_changed = false;
        let mut look = false;
        let first = match first {
            Ok(first) => Some(first),
            Err(RecvTimeoutError::Timeout) => {
                looks -= 1;
                look = true;
                None
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        // One change raises several events. Taking all of them gives one update.
        for message in first.into_iter().chain(inbox.try_iter()) {
            match message {
                Message::Stop => return Ok(()),
                Message::SessionChanged => session_changed = true,
                Message::PropertiesChanged => look = true,
                Message::PlaybackChanged => look |= nameless,
                Message::TimelineChanged => {}
                Message::Command(command) => {
                    if let Some(player) = &player {
                        // The player may have quit a moment ago. The next event will tell.
                        let _ = player.execute(command);
                    }
                }
            }
        }
        if session_changed {
            player = Player::current(&manager, &messages);
            looks = LOOKS;
        } else if look && let Some(player) = &mut player {
            player.track = Track::read(&player.subscription.session);
        }
    }
}

struct ManagerSubscription {
    manager: Manager,
    token: i64,
}

impl ManagerSubscription {
    fn new(manager: &Manager, messages: &Sender<Message>) -> Result<Self> {
        let messages = messages.clone();
        let token = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = messages.send(Message::SessionChanged);
            Ok(())
        }))?;
        Ok(Self { manager: manager.clone(), token })
    }
}

impl Drop for ManagerSubscription {
    fn drop(&mut self) {
        let _ = self.manager.RemoveCurrentSessionChanged(self.token);
    }
}

/// Event handlers of one session. A handler that was not added has no token.
struct SessionSubscription {
    session: Session,
    properties: Option<i64>,
    playback: Option<i64>,
    timeline: Option<i64>,
}

impl SessionSubscription {
    fn new(session: Session, messages: &Sender<Message>) -> Self {
        let properties = messages.clone();
        let playback = messages.clone();
        let timeline = messages.clone();
        Self {
            properties: session
                .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = properties.send(Message::PropertiesChanged);
                    Ok(())
                }))
                .ok(),
            playback: session
                .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = playback.send(Message::PlaybackChanged);
                    Ok(())
                }))
                .ok(),
            timeline: session
                .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = timeline.send(Message::TimelineChanged);
                    Ok(())
                }))
                .ok(),
            session,
        }
    }
}

impl Drop for SessionSubscription {
    fn drop(&mut self) {
        if let Some(token) = self.properties {
            let _ = self.session.RemoveMediaPropertiesChanged(token);
        }
        if let Some(token) = self.playback {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
        if let Some(token) = self.timeline {
            let _ = self.session.RemoveTimelinePropertiesChanged(token);
        }
    }
}

struct Player {
    subscription: SessionSubscription,
    source_app: String,
    track: Option<Track>,
    timeline: Option<Timeline>,
    rate: f64,
    progress: Progress,
}

impl Player {
    /// `None` when there is no session, which Windows reports as an error.
    fn current(manager: &Manager, messages: &Sender<Message>) -> Option<Self> {
        let session = manager.GetCurrentSession().ok()?;
        let source_app =
            session.SourceAppUserModelId().map(|id| id.to_string_lossy()).unwrap_or_default();
        // Subscribe before reading, so a change in between is not lost.
        let subscription = SessionSubscription::new(session, messages);
        let track = Track::read(&subscription.session);
        Some(Self {
            subscription,
            source_app,
            track,
            timeline: None,
            rate: 0.0,
            progress: Progress::default(),
        })
    }

    fn state(&mut self) -> Option<MediaState> {
        let (wall, now) = (SystemTime::now(), Instant::now());
        let old_rate = self.rate;
        let playing = self.read_playback();

        let timeline = read_timeline(&self.subscription.session).ok();
        let duration = timeline.and_then(|timeline| timeline.duration());
        if timeline != self.timeline {
            let position = timeline.and_then(|timeline| timeline.position(wall, self.rate));
            self.progress.report(position, now);
            self.timeline = timeline;
        } else if self.rate != old_rate {
            self.progress.change_rate(old_rate, duration, now);
        }

        let track = self.track.as_ref()?;
        Some(MediaState {
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            artwork: track.artwork.clone(),
            playing,
            position: self.progress.position(self.rate, duration, now),
            duration,
            source_app: self.source_app.clone(),
            updated_at: now,
            rate: self.rate,
        })
    }

    /// Updates the rate and returns whether the player is playing.
    fn read_playback(&mut self) -> bool {
        let info = self.subscription.session.GetPlaybackInfo();
        let playing = info
            .as_ref()
            .is_ok_and(|info| info.PlaybackStatus().is_ok_and(|status| status == Status::Playing));
        self.rate = if playing {
            // Many players leave the rate empty.
            info.and_then(|info| info.PlaybackRate()?.Value())
                .ok()
                .filter(|rate| *rate > 0.0)
                .unwrap_or(1.0)
        } else {
            0.0
        };
        playing
    }

    /// Starts the command and does not wait. The result arrives as an event.
    fn execute(&self, command: Command) -> Result<()> {
        let session = &self.subscription.session;
        match command {
            Command::PlayPause => session.TryTogglePlayPauseAsync()?,
            Command::Next => session.TrySkipNextAsync()?,
            Command::Previous => session.TrySkipPreviousAsync()?,
            Command::Seek(position) => {
                let target = read_timeline(session)?.seek_target(position);
                session.TryChangePlaybackPositionAsync(target)?
            }
        };
        Ok(())
    }
}

fn read_timeline(session: &Session) -> Result<Timeline> {
    let timeline = session.GetTimelineProperties()?;
    Ok(Timeline {
        start: timeline.StartTime()?.Duration,
        end: timeline.EndTime()?.Duration,
        position: timeline.Position()?.Duration,
        updated: timeline.LastUpdatedTime()?.UniversalTime,
    })
}

struct Track {
    title: String,
    artist: String,
    album: String,
    artwork: Option<Artwork>,
}

impl Track {
    /// `None` when the player has no title to show or does not answer.
    fn read(session: &Session) -> Option<Self> {
        let properties = wait(&session.TryGetMediaPropertiesAsync().ok()?).ok()?;
        let title = properties.Title().ok()?.to_string_lossy();
        if title.is_empty() {
            return None;
        }
        Some(Self {
            title,
            artist: properties.Artist().map(|text| text.to_string_lossy()).unwrap_or_default(),
            album: properties.AlbumTitle().map(|text| text.to_string_lossy()).unwrap_or_default(),
            // Missing artwork is reported as an error.
            artwork: read_artwork(&properties).ok().flatten(),
        })
    }
}

fn read_artwork(properties: &Properties) -> Result<Option<Artwork>> {
    let stream = wait(&properties.Thumbnail()?.OpenReadAsync()?)?;
    let Some(size) = u32::try_from(stream.Size()?).ok().filter(|size| *size <= MAX_ARTWORK) else {
        return Ok(None);
    };
    let reader = DataReader::CreateDataReader(&stream)?;
    let loaded = wait(&reader.LoadAsync(size)?)?;
    let mut data = vec![0; loaded as usize];
    reader.ReadBytes(&mut data)?;
    let mime = stream.ContentType().map(|mime| mime.to_string_lossy()).unwrap_or_default();
    Ok(Artwork::new(data.into(), Some(&mime)))
}

/// Blocks the worker until an asynchronous call answers or the time is up.
fn wait<T: RuntimeType + 'static>(operation: &IAsyncOperation<T>) -> Result<T> {
    let (sender, receiver) = mpsc::channel();
    operation.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
        // The receiver is gone if the answer came too late.
        let _ = sender.send(());
        Ok(())
    }))?;
    if receiver.recv_timeout(REPLY_TIMEOUT).is_err() {
        let _ = operation.Cancel();
        return Err(Error::from_hresult(HRESULT::from_win32(ERROR_TIMEOUT)));
    }
    operation.GetResults()
}
