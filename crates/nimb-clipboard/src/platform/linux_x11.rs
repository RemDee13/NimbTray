//! The clipboard of X11, which programs hand over through properties of their windows. Everything
//! about it is in chapter 2 of the Inter-Client Communication Conventions Manual.

use super::{
    linux_data::Part,
    system::{Clipboard, Parts, Patience},
};
use crate::{Error, Result};
use std::{
    collections::{HashMap, VecDeque},
    os::fd::{AsFd, BorrowedFd},
    sync::Arc,
};
use x11rb::{
    CURRENT_TIME, NONE,
    connection::{Connection, RequestConnection},
    errors::{ConnectError, ConnectionError, ReplyError, ReplyOrIdError},
    protocol::{
        Event,
        res::{self, ClientIdMask, ClientIdSpec},
        xfixes::{self, SelectionEventMask},
        xproto::{
            Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt, CreateWindowAux, EventMask,
            PropMode, Property, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent,
            SelectionRequestEvent, Window, WindowClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

/// Anything larger is handed over in pieces of this size.
const PIECE: usize = 256 * 1024;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        INCR,
        NIMBTRAY_CONTENTS,
        TARGETS,
        TIMESTAMP,
    }
}

/// What this program has copied.
struct Own {
    parts: Parts,
    targets: Vec<Atom>,
    since: u32,
}

/// Somebody who gets a large part in pieces. Each time the property is deleted the next one is due.
struct Outgoing {
    to: Window,
    property: Atom,
    target: Atom,
    data: Arc<[u8]>,
    sent: usize,
}

pub struct Desk {
    connection: RustConnection,
    selection: Atom,
    atoms: Atoms,
    root: Window,
    /// Belongs to this program while it owns the clipboard.
    window: Window,
    /// Others put there what they have copied.
    inbox: Window,
    /// Whose window has the clipboard.
    owner: Window,
    own: Option<Own>,
    /// Copies that [`Clipboard::work`] has not told of yet.
    changes: usize,
    outgoing: Vec<Outgoing>,
    /// Came while something else was waited for.
    waiting: VecDeque<Event>,
    names: HashMap<Atom, String>,
}

impl From<ConnectError> for Error {
    fn from(_: ConnectError) -> Self {
        Self::Platform("connecting to X11")
    }
}

impl From<ConnectionError> for Error {
    fn from(_: ConnectionError) -> Self {
        Self::Platform("the connection to X11")
    }
}

impl From<ReplyError> for Error {
    fn from(_: ReplyError) -> Self {
        Self::Platform("a question to X11")
    }
}

impl From<ReplyOrIdError> for Error {
    fn from(_: ReplyOrIdError) -> Self {
        Self::Platform("a question to X11")
    }
}

/// These hand on what programs of Wayland have copied, and know which one it was, but do not tell.
const BETWEEN: [&str; 4] = ["gnome-shell", "mutter", "kwin_wayland", "Xwayland"];

/// A window that nobody sees. X11 knows programs by their windows.
fn new_window(connection: &RustConnection, root: Window) -> Result<Window> {
    let window = connection.generate_id()?;
    let events = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    let class = WindowClass::INPUT_ONLY;
    connection.create_window(0, window, root, -1, -1, 1, 1, 0, class, 0, &events)?;
    Ok(window)
}

impl Desk {
    /// `name` is that of the selection.
    pub fn open(name: &str) -> Result<Self> {
        let (connection, screen) = x11rb::connect(None)?;
        let root = connection.setup().roots[screen].root;
        let atoms = Atoms::new(&connection)?.reply()?;
        let selection = connection.intern_atom(false, name.as_bytes())?.reply()?.atom;
        let (window, inbox) = (new_window(&connection, root)?, new_window(&connection, root)?);
        xfixes::query_version(&connection, 5, 0)?.reply()?;
        let changes = SelectionEventMask::SET_SELECTION_OWNER
            | SelectionEventMask::SELECTION_WINDOW_DESTROY
            | SelectionEventMask::SELECTION_CLIENT_CLOSE;
        xfixes::select_selection_input(&connection, window, selection, changes)?.check()?;
        let owner = connection.get_selection_owner(selection)?.reply()?.owner;
        Ok(Self {
            connection,
            selection,
            atoms,
            root,
            window,
            inbox,
            owner,
            own: None,
            changes: 0,
            outgoing: Vec::new(),
            waiting: VecDeque::new(),
            names: HashMap::new(),
        })
    }

    fn handle(&mut self, event: Event) -> Result<()> {
        match event {
            Event::XfixesSelectionNotify(event) if event.selection == self.selection => {
                self.owner = event.owner;
                match &mut self.own {
                    Some(own) if event.owner == self.window => own.since = event.timestamp,
                    own => *own = None,
                }
                self.changes += 1;
            }
            Event::SelectionRequest(event) => self.answer(&event)?,
            Event::PropertyNotify(event) if event.state == Property::DELETE => {
                let is_it = |one: &Outgoing| one.to == event.window && one.property == event.atom;
                if let Some(at) = self.outgoing.iter().position(is_it) {
                    self.send_piece(at)?;
                }
            }
            // The window of somebody who was getting pieces is gone.
            Event::Error(error) => self.outgoing.retain(|one| one.to != error.bad_value),
            _ => {}
        }
        Ok(())
    }

    /// Hands over what this program has copied.
    fn answer(&mut self, request: &SelectionRequestEvent) -> Result<()> {
        // Programs from the time before this rule leave the property out.
        let property = if request.property == NONE { request.target } else { request.property };
        let is_done = request.selection == self.selection
            && self.hand_over(request.requestor, request.target, property)?;
        let notice = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor: request.requestor,
            selection: request.selection,
            target: request.target,
            property: if is_done { property } else { NONE },
        };
        self.connection.send_event(false, request.requestor, EventMask::NO_EVENT, notice)?;
        Ok(())
    }

    fn hand_over(&mut self, to: Window, target: Atom, property: Atom) -> Result<bool> {
        let Some(own) = &self.own else { return Ok(false) };
        let (connection, atoms, replace) = (&self.connection, &self.atoms, PropMode::REPLACE);
        if target == atoms.TARGETS {
            let mut all = vec![atoms.TARGETS, atoms.TIMESTAMP];
            all.extend(&own.targets);
            connection.change_property32(replace, to, property, AtomEnum::ATOM, &all)?;
            return Ok(true);
        }
        if target == atoms.TIMESTAMP {
            connection.change_property32(replace, to, property, AtomEnum::INTEGER, &[own.since])?;
            return Ok(true);
        }
        let Some(at) = own.targets.iter().position(|known| *known == target) else {
            return Ok(false);
        };
        let data = own.parts[at].data.clone();
        if data.len() <= self.piece() {
            connection.change_property8(replace, to, property, target, &data)?;
            return Ok(true);
        }
        let events = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        connection.change_window_attributes(to, &events)?;
        let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
        connection.change_property32(replace, to, property, atoms.INCR, &[size])?;
        self.outgoing.retain(|one| (one.to, one.property) != (to, property));
        self.outgoing.push(Outgoing { to, property, target, data, sent: 0 });
        Ok(true)
    }

    /// An empty piece is the end.
    fn send_piece(&mut self, at: usize) -> Result<()> {
        let most = self.piece();
        let Outgoing { to, property, target, data, sent } = &mut self.outgoing[at];
        let end = data.len().min(*sent + most);
        let piece = &data[*sent..end];
        self.connection.change_property8(PropMode::REPLACE, *to, *property, *target, piece)?;
        let is_over = piece.is_empty();
        *sent = end;
        if is_over {
            let to = *to;
            self.outgoing.swap_remove(at);
            if self.outgoing.iter().all(|one| one.to != to) {
                let nothing = ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT);
                self.connection.change_window_attributes(to, &nothing)?;
            }
        }
        Ok(())
    }

    /// The largest piece that fits into one request, with its beginning.
    fn piece(&self) -> usize {
        PIECE.min(self.connection.maximum_request_bytes().saturating_sub(64))
    }

    /// The next event of this kind. Everything else waits.
    fn wait_for(&mut self, patience: &Patience, is_it: impl Fn(&Event) -> bool) -> Option<Event> {
        self.connection.flush().ok()?;
        loop {
            while let Some(event) = self.connection.poll_for_event().ok()? {
                if is_it(&event) {
                    return Some(event);
                }
                self.waiting.push_back(event);
            }
            if !patience.wait(self.file()) {
                return None;
            }
        }
    }

    /// Takes what is in the inbox. `None` if it is too much.
    fn collect(&self, most: usize) -> Option<(Atom, Vec<u8>)> {
        let (inbox, property) = (self.inbox, self.atoms.NIMBTRAY_CONTENTS);
        let words = u32::try_from(most / 4 + 1).unwrap_or(u32::MAX);
        let request = self.connection.get_property(true, inbox, property, AtomEnum::ANY, 0, words);
        let found = request.ok()?.reply().ok()?;
        (found.bytes_after == 0 && found.value.len() <= most).then_some((found.type_, found.value))
    }

    /// Like [`Self::receive`]. What comes too late goes into a window that is gone.
    fn receive_anew(&mut self, target: Atom, most: usize, patience: &Patience) -> Option<Vec<u8>> {
        let data = self.receive(target, most, patience);
        if data.is_none() {
            self.connection.destroy_window(self.inbox).ok()?;
            self.inbox = new_window(&self.connection, self.root).ok()?;
        }
        data
    }

    /// What the owner hands over in this form. Empty if it does not have it.
    fn receive(&mut self, target: Atom, most: usize, patience: &Patience) -> Option<Vec<u8>> {
        let (inbox, property, selection) =
            (self.inbox, self.atoms.NIMBTRAY_CONTENTS, self.selection);
        let connection = &self.connection;
        connection.convert_selection(inbox, selection, target, property, CURRENT_TIME).ok()?;
        let answer = self.wait_for(patience, |event| {
            matches!(event, Event::SelectionNotify(event)
                if event.requestor == inbox && event.target == target)
        })?;
        if !matches!(answer, Event::SelectionNotify(event) if event.property == property) {
            return Some(Vec::new());
        }
        // Everything that was told about the inbox until now is about this first answer.
        let (kind, first) = self.collect(most)?;
        if kind != self.atoms.INCR {
            return Some(first);
        }
        let mut data = Vec::new();
        loop {
            self.wait_for(patience, |event| {
                matches!(event, Event::PropertyNotify(event)
                    if event.window == inbox
                        && event.atom == property
                        && event.state == Property::NEW_VALUE)
            })?;
            let (_, piece) = self.collect(most - data.len())?;
            if piece.is_empty() {
                return Some(data);
            }
            data.extend(piece);
        }
    }
}

impl Clipboard for Desk {
    fn file(&self) -> BorrowedFd<'_> {
        self.connection.stream().as_fd()
    }

    fn work(&mut self) -> Result<usize> {
        loop {
            while let Some(event) = self.waiting.pop_front() {
                self.handle(event)?;
            }
            self.connection.flush()?;
            // Nothing may stay inside of the connection, because the file tells only of the rest.
            match self.connection.poll_for_event()? {
                Some(event) => self.waiting.push_back(event),
                None => return Ok(std::mem::take(&mut self.changes)),
            }
        }
    }

    fn names(&mut self, patience: &Patience) -> Option<Vec<String>> {
        /// Nobody has so many forms.
        const MOST: usize = 64 * 1024;

        if self.owner == NONE {
            return Some(Vec::new());
        }
        let targets = self.receive_anew(self.atoms.TARGETS, MOST, patience)?;
        let (targets, _) = targets.as_chunks::<4>();
        let targets: Vec<Atom> = targets.iter().map(|bytes| Atom::from_ne_bytes(*bytes)).collect();
        // All questions first, so that the answers come together.
        let questions: Vec<_> = targets
            .iter()
            .filter(|atom| **atom != NONE && !self.names.contains_key(atom))
            .map(|atom| (*atom, self.connection.get_atom_name(*atom)))
            .collect();
        for (atom, question) in questions {
            if let Ok(answer) = question.ok()?.reply() {
                self.names.insert(atom, String::from_utf8_lossy(&answer.name).into_owned());
            }
        }
        Some(targets.iter().filter_map(|atom| self.names.get(atom).cloned()).collect())
    }

    fn read(&mut self, name: &str, most: usize, patience: &Patience) -> Option<Vec<u8>> {
        let target = self.connection.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom;
        self.receive_anew(target, most, patience)
    }

    fn own(&self) -> Option<Parts> {
        self.own.as_ref().map(|own| own.parts.clone())
    }

    fn offer(&mut self, parts: Parts) -> Result<()> {
        let questions: std::result::Result<Vec<_>, _> = parts
            .iter()
            .map(|part| self.connection.intern_atom(false, part.name.as_bytes()))
            .collect();
        let targets: std::result::Result<Vec<Atom>, ReplyError> =
            questions?.into_iter().map(|question| Ok(question.reply()?.atom)).collect();
        let own = Own { parts, targets: targets?, since: CURRENT_TIME };
        self.connection.set_selection_owner(self.window, self.selection, CURRENT_TIME)?;
        let owner = self.connection.get_selection_owner(self.selection)?.reply()?.owner;
        // The notice about it is here by now. What came before it belongs to the copy before.
        while let Some(event) = self.connection.poll_for_event()? {
            self.waiting.push_back(event);
        }
        let is_ours = |event: &Event| {
            matches!(event, Event::XfixesSelectionNotify(event)
                if event.selection == self.selection && event.owner == self.window)
        };
        let before = self.waiting.iter().rposition(is_ours).unwrap_or(0);
        for event in self.waiting.drain(..before).collect::<Vec<_>>() {
            self.handle(event)?;
        }
        if owner != self.window {
            return Err(Error::Platform("SetSelectionOwner"));
        }
        self.own = Some(own);
        Ok(())
    }

    fn source(&mut self) -> Option<String> {
        let wanted = ClientIdSpec { client: self.owner, mask: ClientIdMask::LOCAL_CLIENT_PID };
        let answer = res::query_client_ids(&self.connection, &[wanted]).ok()?.reply().ok()?;
        let process = *answer.ids.first()?.value.first()?;
        let path = std::fs::read_link(format!("/proc/{process}/exe")).ok()?;
        let name = path.file_name()?.to_str()?;
        // An update has put a new file there.
        let name = name.strip_suffix(" (deleted)").unwrap_or(name);
        (!BETWEEN.contains(&name)).then(|| name.to_owned())
    }
}
