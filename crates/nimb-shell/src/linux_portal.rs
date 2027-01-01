//! Questions to the portal that the user answers, and the keys of the desktops that give them out
//! over it.

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

use nimb_core::shortcut::Shortcut;
use slint::{Timer, TimerMode};
use zbus::{
    Message,
    blocking::{Connection, MessageIterator},
    message::Type,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

use super::{
    linux_desk::{self, PORTAL, PORTAL_PATH, inner},
    linux_keys::{self, Known},
};
use crate::KeyAnswer;

pub const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";

pub type Options = HashMap<&'static str, Value<'static>>;
pub type Results = HashMap<String, OwnedValue>;

/// The user has agreed.
pub const AGREED: u32 = 0;
/// The user does not want it. Everything else is a failure.
pub const REFUSED: u32 = 1;

/// Keys often change together.
const SETTLES: Duration = Duration::from_millis(300);

pub fn failure(why: &str) -> zbus::Error {
    zbus::Error::Failure(why.into())
}

/// A name that nobody else has, for a question or a session.
pub fn token() -> Value<'static> {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    format!("nimbtray{}", NUMBER.fetch_add(1, Ordering::Relaxed)).into()
}

/// Asks with `send` and waits for the answer. The user may take a long time, so this does not
/// belong on the thread of the interface.
pub fn ask(
    send: impl FnOnce(&Connection, Options) -> zbus::Result<Message>,
) -> zbus::Result<(u32, Results)> {
    let connection = linux_desk::session().ok_or_else(|| failure("there is no bus"))?;
    linux_desk::listen_once("type='signal',interface='org.freedesktop.portal.Request'")?;
    // Before the question, so that the answer is not missed.
    let messages = MessageIterator::from(connection);
    let options = Options::from([("handle_token", token())]);
    let question: OwnedObjectPath = send(connection, options)?.body().deserialize()?;
    for message in messages {
        let message = message?;
        let (header, body) = (message.header(), message.body());
        let Some(member) = header.member().filter(|_| message.message_type() == Type::Signal)
        else {
            continue;
        };
        match member.as_str() {
            "Response" if header.path().is_some_and(|path| *path == *question) => {
                return body.deserialize();
            }
            "NameOwnerChanged" => {
                let (name, _, owner): (String, String, String) = body.deserialize()?;
                if name == PORTAL && owner.is_empty() {
                    return Err(failure("the portal has ended"));
                }
            }
            _ => {}
        }
    }
    Err(failure("the connection has ended"))
}

/// Begins a session of this kind, such as [`SHORTCUTS`].
pub fn begin(interface: &str) -> zbus::Result<OwnedObjectPath> {
    let (how, results) = ask(|connection, mut options| {
        options.insert("session_handle_token", token());
        connection.call_method(
            Some(PORTAL),
            PORTAL_PATH,
            Some(interface),
            "CreateSession",
            &options,
        )
    })?;
    let session = results.get("session_handle").map(|value| inner(value));
    match session {
        Some(Value::Str(path)) if how == AGREED => Ok(ObjectPath::try_from(path.as_str())?.into()),
        Some(Value::ObjectPath(path)) if how == AGREED => Ok(path.to_owned().into()),
        _ => Err(failure("the portal begins no session")),
    }
}

pub fn end(session: &OwnedObjectPath) {
    if let Some(connection) = linux_desk::session() {
        let interface = Some("org.freedesktop.portal.Session");
        // It may have ended by itself.
        let _ = connection.call_method(Some(PORTAL), session.as_str(), interface, "Close", &());
    }
}

/// Keys as the portal knows them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted {
    /// New keys are a new question, so they belong to the name.
    id: String,
    text: String,
    trigger: String,
}

impl Wanted {
    fn new(known: &Known) -> Option<Self> {
        let purpose = known.purpose.as_ref()?;
        let (text, trigger) = (purpose.text.clone(), trigger(&known.keys));
        Some(Self { id: id(known)?, text, trigger })
    }
}

fn id(known: &Known) -> Option<String> {
    Some(format!("{}-{}", known.purpose.as_ref()?.id, known.keys))
}

fn trigger(keys: &Shortcut) -> String {
    let held = [
        (keys.control, "CTRL+"),
        (keys.option, "ALT+"),
        (keys.shift, "SHIFT+"),
        (keys.command, "LOGO+"),
    ];
    let held: String = held.iter().filter(|(on, _)| *on).map(|(_, name)| *name).collect();
    held + &keys.key.symbol()
}

/// The newest question. Older ones that still wait for their turn are not asked any more.
static LATEST: AtomicU32 = AtomicU32::new(0);
/// The session with the keys. One question at a time.
static SESSION: Mutex<Option<OwnedObjectPath>> = Mutex::new(None);

type Answers = Vec<(String, KeyAnswer)>;

thread_local! {
    static SETTLING: Timer = Timer::default();
    /// What was asked last, and the answers.
    static ASKED: RefCell<(Vec<Wanted>, Answers)> = const { RefCell::new((Vec::new(), Vec::new())) };
}

/// Somebody wants other keys than before.
pub fn keys_changed() {
    SETTLING.with(|timer| timer.start(TimerMode::SingleShot, SETTLES, ask_for_keys));
}

/// The portal is new and knows nothing of the keys. From any thread.
pub fn again() {
    // Fails only when the event loop has ended.
    let _ = slint::invoke_from_event_loop(|| {
        ASKED.take();
        keys_changed();
    });
}

fn ask_for_keys() {
    if !linux_keys::by_portal() || !linux_desk::has_shortcuts() {
        return;
    }
    let wanted: Vec<_> = linux_keys::with_all(|all| all.iter().filter_map(Wanted::new).collect());
    if ASKED.with_borrow(|(asked, _)| *asked == wanted) {
        // The same keys can have a new number.
        return tell_answers();
    }
    let before = ASKED.replace((wanted.clone(), Vec::new())).1;
    let latest = LATEST.fetch_add(1, Ordering::Relaxed) + 1;
    let work = move || {
        let mut session = SESSION.lock().unwrap_or_else(PoisonError::into_inner);
        if LATEST.load(Ordering::Relaxed) != latest {
            return;
        }
        if let Some(before) = session.take() {
            end(&before);
        }
        if wanted.is_empty() {
            return;
        }
        let answers = bind(&wanted, &mut session).unwrap_or_else(|error| {
            nimb_core::log_error!("the desktop does not take the keys: {error}");
            wanted.iter().map(|wanted| (wanted.id.clone(), KeyAnswer::Taken)).collect()
        });
        let answers = only_new_refused(&before, answers);
        drop(session);
        let _ = slint::invoke_from_event_loop(move || {
            if LATEST.load(Ordering::Relaxed) == latest {
                ASKED.with_borrow_mut(|(_, all)| *all = answers);
                tell_answers();
            }
        });
    };
    if let Err(error) = thread::Builder::new().name("keys".into()).spawn(work) {
        nimb_core::log_error!("cannot ask for the keys: {error}");
    }
}

fn tell_answers() {
    let answers: Vec<_> = ASKED.with_borrow(|(_, answers)| {
        linux_keys::with_all(|all| {
            let found = all.iter().filter_map(|known| {
                let id = id(known)?;
                let (_, answer) = answers.iter().find(|(asked, _)| *asked == id)?;
                Some((known.number, *answer))
            });
            found.collect()
        })
    });
    if !answers.is_empty() {
        linux_keys::answered(&answers);
    }
}

fn bind(wanted: &[Wanted], session: &mut Option<OwnedObjectPath>) -> zbus::Result<Answers> {
    linux_desk::listen_once(&format!("type='signal',interface='{SHORTCUTS}'"))?;
    let session = session.insert(begin(SHORTCUTS)?);
    let (how, results) = ask(|connection, options| {
        let all: Vec<(&str, HashMap<&str, Value<'_>>)> = wanted
            .iter()
            .map(|wanted| {
                let about = HashMap::from([
                    ("description", wanted.text.as_str().into()),
                    ("preferred_trigger", wanted.trigger.as_str().into()),
                ]);
                (wanted.id.as_str(), about)
            })
            .collect();
        let about = (&*session, all, "", options);
        connection.call_method(Some(PORTAL), PORTAL_PATH, Some(SHORTCUTS), "BindShortcuts", &about)
    })?;
    let given = results.get("shortcuts").map(|value| with_keys(value)).unwrap_or_default();
    let answer = |wanted: &Wanted| {
        let answer = match how {
            REFUSED => KeyAnswer::Refused,
            _ if given.contains(&wanted.id) => KeyAnswer::Held,
            _ => KeyAnswer::Taken,
        };
        (wanted.id.clone(), answer)
    };
    Ok(wanted.iter().map(answer).collect())
}

/// The question is about all keys. Whoever says no to it means the new ones, and the others come
/// back with the next question.
fn only_new_refused(before: &[(String, KeyAnswer)], mut answers: Answers) -> Answers {
    let was_held =
        |id: &str| before.iter().any(|(asked, answer)| asked == id && *answer == KeyAnswer::Held);
    if answers.iter().any(|(id, _)| !was_held(id)) {
        for (id, answer) in &mut answers {
            if *answer == KeyAnswer::Refused && was_held(id) {
                *answer = KeyAnswer::Waits;
            }
        }
    }
    answers
}

/// Those that have got keys, maybe others than the wanted ones.
fn with_keys(value: &Value<'_>) -> Vec<String> {
    let Value::Array(all) = inner(value) else { return Vec::new() };
    let with_keys = |one: &Value<'_>| {
        let Value::Structure(one) = inner(one) else { return None };
        let [Value::Str(id), Value::Dict(about)] = one.fields() else { return None };
        let has_keys = about.iter().any(|(name, value)| {
            matches!((name, inner(value)), (Value::Str(name), Value::Str(keys))
                if name.as_str() == "trigger_description" && !keys.is_empty())
        });
        has_keys.then(|| id.to_string())
    };
    all.iter().filter_map(with_keys).collect()
}

thread_local! {
    static DOWN: RefCell<Down> = RefCell::default();
}

/// The keys that are held now, each with the number of its press.
#[derive(Default)]
struct Down {
    presses: u32,
    keys: Vec<(u32, u32)>,
}

impl Down {
    /// `None` if it is held already.
    fn press(&mut self, key: u32) -> Option<u32> {
        if self.keys.iter().any(|(held, _)| *held == key) {
            return None;
        }
        self.presses = self.presses.wrapping_add(1);
        self.keys.push((key, self.presses));
        Some(self.presses)
    }

    /// Whether it was held, by this press if there is one.
    fn let_go(&mut self, key: u32, press: Option<u32>) -> bool {
        let is_it = |held: &(u32, u32)| held.0 == key && press.is_none_or(|press| held.1 == press);
        let at = self.keys.iter().position(is_it);
        at.map(|at| self.keys.remove(at)).is_some()
    }
}

fn act_once(key: u32, press: Option<u32>) {
    if DOWN.with_borrow_mut(|down| down.let_go(key, press)) {
        linux_keys::pressed(key);
    }
}

/// Somebody has pressed keys that the portal knows, or has let them go.
///
/// Everything happens when they are let go. GNOME keeps that from all windows, and one that got the
/// keyboard before would write the letter again and again.
pub fn told(message: &Message, is_down: bool) -> Option<()> {
    /// If nobody says that they are let go.
    const PATIENCE: Duration = Duration::from_secs(1);

    let body = message.body();
    let (_, name, _, _): (OwnedObjectPath, String, u64, Results) = body.deserialize().ok()?;
    let _ = slint::invoke_from_event_loop(move || {
        let key = linux_keys::with_all(|all| {
            let is_it = |known: &&Known| id(known).as_ref() == Some(&name);
            all.iter().find(is_it).map(|known| known.number)
        });
        let Some(key) = key else { return };
        if !is_down {
            act_once(key, None);
        } else if let Some(press) = DOWN.with_borrow_mut(|down| down.press(key)) {
            Timer::single_shot(PATIENCE, move || act_once(key, Some(press)));
        }
    });
    Some(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_written_for_the_portal() {
        assert_eq!(trigger(&"ctrl+alt+Space".parse().unwrap()), "CTRL+ALT+space");
        assert_eq!(trigger(&"shift+cmd+PageUp".parse().unwrap()), "SHIFT+LOGO+Page_Up");
    }

    #[test]
    fn every_press_counts_once() {
        let mut down = Down::default();
        let first = down.press(7);
        assert!(first.is_some());
        assert_eq!(down.press(7), None, "the keyboard repeats it");
        let other = down.press(8);
        assert!(down.let_go(7, None));
        assert!(!down.let_go(7, first), "it has happened already");
        let second = down.press(7);
        assert!(!down.let_go(7, first), "the patience for an earlier press");
        assert!(down.let_go(7, second));
        assert!(!down.let_go(7, None));
        assert!(down.let_go(8, other));
    }

    #[test]
    fn a_no_is_about_the_new_keys() {
        use KeyAnswer::{Held, Refused, Waits};
        let all = |answers: &[(&str, KeyAnswer)]| -> Answers {
            answers.iter().map(|(id, answer)| ((*id).to_owned(), *answer)).collect()
        };
        let before = all(&[("panel", Held), ("timer", Refused)]);
        let now = all(&[("panel", Refused), ("note", Refused)]);
        assert_eq!(only_new_refused(&before, now), all(&[("panel", Waits), ("note", Refused)]));
        let now = all(&[("panel", Refused)]);
        assert_eq!(only_new_refused(&before, now.clone()), now);
    }

    #[test]
    fn only_those_with_keys_are_held() {
        let one = |id: &str, name: &str, keys: &str| {
            let about = HashMap::from([(name.to_owned(), Value::from(keys.to_owned()))]);
            (id.to_owned(), about)
        };
        let all = vec![
            one("panel", "trigger_description", "Ctrl+A"),
            one("timer", "trigger_description", ""),
            one("note", "description", "New note"),
        ];
        assert_eq!(with_keys(&Value::from(all)), ["panel"]);
        assert!(with_keys(&Value::from("panel")).is_empty());
    }
}
