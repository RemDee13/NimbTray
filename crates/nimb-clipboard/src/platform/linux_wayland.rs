//! The clipboard of Wayland for programs without a window in front. Two protocols say the same: the
//! newer one is part of Wayland, and the older one came from Sway.

use super::{
    linux_data::Part,
    system::{Clipboard, Parts, Patience},
};
use crate::{Error, Result};
use std::{
    fs::File,
    io::{self, Read, Write},
    mem::take,
    os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd},
    sync::Arc,
    thread,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    backend::WaylandError,
    event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat::WlSeat},
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::{self, ExtDataControlManagerV1},
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::{self, ZwlrDataControlManagerV1},
    zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1},
    zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
};

/// So much goes into a pipe at once, whether somebody reads it or not.
const PIPE: usize = 64 * 1024;

enum Control {
    Ext(ExtDataControlManagerV1, ExtDataControlDeviceV1),
    Wlr(ZwlrDataControlManagerV1, ZwlrDataControlDeviceV1),
}

/// What somebody has copied.
#[derive(Debug, Clone, PartialEq)]
enum Offer {
    Ext(ExtDataControlOfferV1),
    Wlr(ZwlrDataControlOfferV1),
}

impl Offer {
    fn receive(&self, name: &str, file: BorrowedFd) {
        match self {
            Self::Ext(offer) => offer.receive(name.to_owned(), file),
            Self::Wlr(offer) => offer.receive(name.to_owned(), file),
        }
    }

    fn destroy(&self) {
        match self {
            Self::Ext(offer) => offer.destroy(),
            Self::Wlr(offer) => offer.destroy(),
        }
    }
}

/// What this program has copied.
#[derive(Debug, Clone, PartialEq)]
enum Source {
    Ext(ExtDataControlSourceV1),
    Wlr(ZwlrDataControlSourceV1),
}

impl Source {
    fn destroy(&self) {
        match self {
            Self::Ext(source) => source.destroy(),
            Self::Wlr(source) => source.destroy(),
        }
    }
}

#[derive(Default)]
struct State {
    /// What was announced, with its forms. What of it is the clipboard is told after that.
    announced: Vec<(Offer, Vec<String>)>,
    current: Option<(Offer, Vec<String>)>,
    own: Option<(Source, Parts)>,
    changes: usize,
    /// The seat is gone, or another program of this sort does not want to share.
    is_over: bool,
}

impl State {
    fn select(&mut self, chosen: Option<Offer>) {
        let chosen = chosen.and_then(|offer| self.take(&offer));
        if let Some((before, _)) = std::mem::replace(&mut self.current, chosen) {
            before.destroy();
        }
        self.changes += 1;
    }

    /// Words that are only marked with the mouse are a clipboard of their own.
    fn forget(&mut self, offer: Option<Offer>) {
        if let Some((offer, _)) = offer.and_then(|offer| self.take(&offer)) {
            offer.destroy();
        }
    }

    fn take(&mut self, offer: &Offer) -> Option<(Offer, Vec<String>)> {
        let at = self.announced.iter().position(|(known, _)| known == offer)?;
        Some(self.announced.swap_remove(at))
    }

    fn name(&mut self, offer: &Offer, name: String) {
        if let Some((_, names)) = self.announced.iter_mut().find(|(known, _)| known == offer) {
            names.push(name);
        }
    }

    fn send(&self, source: &Source, name: &str, file: OwnedFd) {
        let own = self.own.as_ref().filter(|(own, _)| own == source);
        let part = own.and_then(|(_, parts)| parts.iter().find(|part| part.name == name));
        // Without an answer the file is closed, and the other one reads nothing.
        if let Some(part) = part {
            hand_over(part, file);
        }
    }

    fn cancel(&mut self, source: &Source) {
        self.own.take_if(|(own, _)| own == source);
        source.destroy();
    }
}

/// Nobody knows how fast the other one reads, so a large part gets a thread for it.
fn hand_over(part: &Part, file: OwnedFd) {
    // SAFETY: plain system calls. The file is open, and the flag says that writing may wait.
    unsafe {
        let flags = libc::fcntl(file.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK);
    }
    let (data, mut file) = (Arc::clone(&part.data), File::from(file));
    let is_small = data.len() <= PIPE;
    // Fails when the other one does not want all of it.
    let mut write = move || _ = file.write_all(&data);
    if is_small {
        write();
    } else {
        // Without a thread the other one reads nothing.
        let _ = thread::Builder::new().name("hand over a copy".into()).spawn(write);
    }
}

macro_rules! data_control {
    (
        $kind:ident:
        $manager_events:ident $manager:ident,
        $device_events:ident $device:ident,
        $source_events:ident $source:ident,
        $offer_events:ident $offer:ident
    ) => {
        impl Dispatch<$manager, ()> for State {
            fn event(
                _: &mut Self,
                _: &$manager,
                _: $manager_events::Event,
                (): &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }

        impl Dispatch<$device, ()> for State {
            fn event(
                state: &mut Self,
                _: &$device,
                event: $device_events::Event,
                (): &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $device_events::Event::DataOffer { id } => {
                        state.announced.push((Offer::$kind(id), Vec::new()));
                    }
                    $device_events::Event::Selection { id } => state.select(id.map(Offer::$kind)),
                    $device_events::Event::PrimarySelection { id } => {
                        state.forget(id.map(Offer::$kind));
                    }
                    $device_events::Event::Finished => state.is_over = true,
                    _ => {}
                }
            }

            event_created_child!(State, $device, [
                $device_events::EVT_DATA_OFFER_OPCODE => ($offer, ()),
            ]);
        }

        impl Dispatch<$offer, ()> for State {
            fn event(
                state: &mut Self,
                offer: &$offer,
                event: $offer_events::Event,
                (): &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                if let $offer_events::Event::Offer { mime_type } = event {
                    state.name(&Offer::$kind(offer.clone()), mime_type);
                }
            }
        }

        impl Dispatch<$source, ()> for State {
            fn event(
                state: &mut Self,
                source: &$source,
                event: $source_events::Event,
                (): &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                let source = Source::$kind(source.clone());
                match event {
                    $source_events::Event::Send { mime_type, fd } => {
                        state.send(&source, &mime_type, fd);
                    }
                    $source_events::Event::Cancelled => state.cancel(&source),
                    _ => {}
                }
            }
        }
    };
}

data_control!(
    Ext:
    ext_data_control_manager_v1 ExtDataControlManagerV1,
    ext_data_control_device_v1 ExtDataControlDeviceV1,
    ext_data_control_source_v1 ExtDataControlSourceV1,
    ext_data_control_offer_v1 ExtDataControlOfferV1
);

data_control!(
    Wlr:
    zwlr_data_control_manager_v1 ZwlrDataControlManagerV1,
    zwlr_data_control_device_v1 ZwlrDataControlDeviceV1,
    zwlr_data_control_source_v1 ZwlrDataControlSourceV1,
    zwlr_data_control_offer_v1 ZwlrDataControlOfferV1
);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wayland_client::protocol::wl_seat::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

pub struct Desk {
    connection: Connection,
    queue: EventQueue<State>,
    control: Control,
    state: State,
}

const LOST: Error = Error::Platform("the connection to Wayland");

impl Desk {
    /// Fails where the compositor does not show the clipboard to programs like this one.
    pub fn open() -> Result<Self> {
        const MISSING: Error = Error::Unsupported("data control on Wayland");

        let connection = Connection::connect_to_env().map_err(|_| LOST)?;
        let (globals, mut queue) = registry_queue_init::<State>(&connection).map_err(|_| LOST)?;
        let handle = queue.handle();
        let seat: WlSeat = globals.bind(&handle, 1..=1, ()).map_err(|_| MISSING)?;
        let newer = globals.bind::<ExtDataControlManagerV1, _, _>(&handle, 1..=1, ());
        let control = if let Ok(manager) = newer {
            let device = manager.get_data_device(&seat, &handle, ());
            Control::Ext(manager, device)
        } else {
            let older = globals.bind::<ZwlrDataControlManagerV1, _, _>(&handle, 1..=2, ());
            let manager = older.map_err(|_| MISSING)?;
            let device = manager.get_data_device(&seat, &handle, ());
            Control::Wlr(manager, device)
        };
        let mut state = State::default();
        // What is copied now is told first, and is not a change.
        queue.roundtrip(&mut state).map_err(|_| LOST)?;
        state.changes = 0;
        Ok(Self { connection, queue, control, state })
    }
}

impl Clipboard for Desk {
    fn file(&self) -> BorrowedFd<'_> {
        self.connection.as_fd()
    }

    fn work(&mut self) -> Result<usize> {
        loop {
            self.queue.dispatch_pending(&mut self.state).map_err(|_| LOST)?;
            self.connection.flush().map_err(|_| LOST)?;
            if self.state.is_over {
                return Err(LOST);
            }
            // Something has arrived meanwhile, if there is nothing to prepare.
            let Some(ready) = self.queue.prepare_read() else { continue };
            match ready.read() {
                Ok(0) => return Ok(take(&mut self.state.changes)),
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {
                    return Ok(take(&mut self.state.changes));
                }
                Err(_) => return Err(LOST),
            }
        }
    }

    fn names(&mut self, _: &Patience) -> Option<Vec<String>> {
        Some(self.state.current.as_ref().map(|(_, names)| names.clone()).unwrap_or_default())
    }

    fn read(&mut self, name: &str, most: usize, patience: &Patience) -> Option<Vec<u8>> {
        let (offer, _) = self.state.current.as_ref()?;
        let (mut reader, writer) = io::pipe().ok()?;
        offer.receive(name, writer.as_fd());
        self.connection.flush().ok()?;
        // Otherwise the end would never come.
        drop(writer);
        let mut data = Vec::new();
        let mut piece = vec![0; PIPE];
        loop {
            if !patience.wait(reader.as_fd()) {
                return None;
            }
            match reader.read(&mut piece).ok()? {
                0 => return Some(data),
                length if data.len() + length > most => return None,
                length => data.extend_from_slice(&piece[..length]),
            }
        }
    }

    fn own(&self) -> Option<Parts> {
        self.state.own.as_ref().map(|(_, parts)| parts.clone())
    }

    fn offer(&mut self, parts: Parts) -> Result<()> {
        let handle = self.queue.handle();
        let names = parts.iter().map(|part| part.name.clone());
        let source = match &self.control {
            Control::Ext(manager, device) => {
                let source = manager.create_data_source(&handle, ());
                names.for_each(|name| source.offer(name));
                device.set_selection(Some(&source));
                Source::Ext(source)
            }
            Control::Wlr(manager, device) => {
                let source = manager.create_data_source(&handle, ());
                names.for_each(|name| source.offer(name));
                device.set_selection(Some(&source));
                Source::Wlr(source)
            }
        };
        // The one before is cancelled by this, and destroyed then.
        self.state.own = Some((source, parts));
        self.queue.roundtrip(&mut self.state).map_err(|_| LOST)?;
        Ok(())
    }

    /// The compositor does not tell it.
    fn source(&mut self) -> Option<String> {
        None
    }
}
