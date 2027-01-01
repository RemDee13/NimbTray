//! The services of a Linux desktop: short questions to them, and a thread that waits for what they
//! tell.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    thread::{self, JoinHandle},
    time::Duration,
};

use zbus::{
    Message,
    blocking::{Connection, MessageIterator, connection::Builder},
    message::Type,
    zvariant::{self, OwnedValue, Value},
};

use crate::{Error, Result};

/// A service that hangs must not hang the app with it.
const PATIENCE: Duration = Duration::from_secs(2);
const BUS: &str = "org.freedesktop.DBus";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// The properties of an object by their names.
pub(crate) type Values = HashMap<String, OwnedValue>;

impl From<zbus::Error> for Error {
    fn from(error: zbus::Error) -> Self {
        Self::Unavailable(error.to_string())
    }
}

pub(crate) fn connect_system() -> Result<Connection> {
    Ok(Builder::system()?.method_timeout(PATIENCE).build()?)
}

pub(crate) fn connect_session() -> Result<Connection> {
    Ok(Builder::session()?.method_timeout(PATIENCE).build()?)
}

/// The connection for questions to the services of the computer. It stays open.
pub(crate) fn system() -> Result<Connection> {
    static SYSTEM: Mutex<Option<Connection>> = Mutex::new(None);

    let mut system = SYSTEM.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(connection) = system.as_ref().filter(|connection| !connection.is_closed()) {
        return Ok(connection.clone());
    }
    Ok(system.insert(connect_system()?).clone())
}

pub(crate) fn values(
    connection: &Connection,
    service: &str,
    path: &str,
    interface: &str,
) -> Result<Values> {
    let answer =
        connection.call_method(Some(service), path, Some(PROPERTIES), "GetAll", &interface)?;
    Ok(answer.body().deserialize()?)
}

pub(crate) fn get<'a, T>(values: &'a Values, name: &str) -> Option<T>
where
    T: TryFrom<&'a Value<'a>>,
    T::Error: Into<zvariant::Error>,
{
    values.get(name)?.downcast_ref().ok()
}

/// Whether the service runs now.
pub(crate) fn is_there(connection: &Connection, service: &str) -> bool {
    let answer = connection.call_method(Some(BUS), "/", Some(BUS), "NameHasOwner", &service);
    answer.is_ok_and(|answer| answer.body().deserialize().unwrap_or(false))
}

/// Calls back for every signal that fits one of the rules, until it is dropped.
pub(crate) struct Watch {
    connection: Option<Connection>,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    /// The connection belongs to this alone, because closing it is what ends the thread.
    pub(crate) fn new(
        connection: Connection,
        rules: &[String],
        told: impl Fn(&Message) + Send + 'static,
    ) -> Result<Self> {
        // Before the rules, so that nothing is missed.
        let messages = MessageIterator::from(&connection);
        for rule in rules {
            connection.call_method(Some(BUS), "/", Some(BUS), "AddMatch", rule)?;
        }
        let work = move || {
            for message in messages {
                let Ok(message) = message else { break };
                if message.message_type() == Type::Signal {
                    told(&message);
                }
            }
        };
        let thread = thread::Builder::new().name("desktop signals".into()).spawn(work);
        let thread = thread.map_err(|error| Error::Os {
            call: "thread::spawn",
            code: error.raw_os_error().unwrap_or_default(),
        })?;
        Ok(Self { connection: Some(connection), thread: Some(thread) })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(connection) = self.connection.take() {
            // An error means that it was closed from the other side.
            let _ = connection.close();
        }
        if let Some(thread) = self.thread.take()
            // A callback may drop its own handle. The thread then ends by itself.
            && thread.thread().id() != thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

/// The rule for changes of the properties of an object.
pub(crate) fn changes_of(service: &str, path: &str) -> String {
    format!(
        "type='signal',sender='{service}',path='{path}',interface='{PROPERTIES}',\
         member='PropertiesChanged'"
    )
}

/// The rule for the start and the end of a service.
pub(crate) fn life_of(service: &str) -> String {
    format!("type='signal',sender='{BUS}',member='NameOwnerChanged',arg0='{service}'")
}
