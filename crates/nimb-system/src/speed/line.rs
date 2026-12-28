//! Which line leads to the internet, as the system tells it.

use nimb_core::speed::Network;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub network: Network,
    /// The name of its interface, such as `en0`.
    pub name: String,
    pub vpn: bool,
    /// The system says that traffic is dear, or that it should be saved.
    pub metered: bool,
}

/// One way out, in the order in which the system prefers them.
#[cfg(any(target_os = "macos", test))]
struct Way {
    name: String,
    wifi: bool,
    cable: bool,
}

#[cfg(any(target_os = "macos", test))]
fn line(ways: Vec<Way>, dear: bool, saving: bool) -> Line {
    const TUNNELS: [&str; 3] = ["utun", "ipsec", "ppp"];
    let is_tunnel = |way: &Way| TUNNELS.iter().any(|start| way.name.starts_with(start));
    let vpn = ways.first().is_some_and(is_tunnel);
    let way = ways.into_iter().find(|way| !is_tunnel(way));
    let network = match &way {
        // Only what a phone shares is dear, by Wi-Fi as well as by cable.
        _ if dear => Network::Phone,
        Some(way) if way.wifi => Network::Wifi,
        Some(way) if way.cable => Network::Cable,
        _ => Network::Other,
    };
    let name = way.map(|way| way.name).unwrap_or_default();
    Line { network, name, vpn, metered: dear || saving }
}

#[cfg(target_os = "macos")]
pub use macos::LineWatch;

#[cfg(not(target_os = "macos"))]
pub struct LineWatch;

#[cfg(not(target_os = "macos"))]
impl LineWatch {
    pub fn new(_changed: impl Fn(Option<Line>) + 'static) -> Option<Self> {
        None
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{
        cell::RefCell,
        ffi::{CStr, c_char, c_int, c_void},
        ptr::NonNull,
    };

    use block2::{Block, RcBlock};
    use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};

    use super::{Line, Way, line};

    /// All of them are objects of the Network library.
    type Object = NonNull<c_void>;

    const SATISFIED: c_int = 1;
    const WIFI: c_int = 1;
    const CABLE: c_int = 3;

    #[link(name = "Network", kind = "framework")]
    unsafe extern "C" {
        fn nw_path_monitor_create() -> Option<Object>;
        fn nw_path_monitor_set_queue(monitor: Object, queue: &DispatchQueue);
        fn nw_path_monitor_set_update_handler(monitor: Object, handler: &Block<dyn Fn(Object)>);
        fn nw_path_monitor_start(monitor: Object);
        fn nw_path_monitor_cancel(monitor: Object);
        fn nw_path_get_status(path: Object) -> c_int;
        fn nw_path_is_expensive(path: Object) -> bool;
        fn nw_path_is_constrained(path: Object) -> bool;
        fn nw_path_enumerate_interfaces(path: Object, each: &Block<dyn Fn(Object) -> u8>);
        fn nw_interface_get_type(interface: Object) -> c_int;
        fn nw_interface_get_name(interface: Object) -> *const c_char;
        fn nw_release(object: Object);
    }

    /// Tells about the line while this lives.
    pub struct LineWatch {
        monitor: Object,
        _queue: DispatchRetained<DispatchQueue>,
    }

    impl LineWatch {
        /// `changed` is called on another thread, once soon and then after every change. `None`
        /// means that there is no way out.
        pub fn new(changed: impl Fn(Option<Line>) + Send + 'static) -> Option<Self> {
            let queue = DispatchQueue::new("nimbtray.line", DispatchQueueAttr::SERIAL);
            let handler: RcBlock<dyn Fn(Object)> = RcBlock::new(move |path| changed(read(path)));
            // SAFETY: the monitor is ours until it is released in `drop`. It keeps the queue and
            // the block, which is called only on that queue and needs nothing from this thread.
            unsafe {
                let monitor = nw_path_monitor_create()?;
                nw_path_monitor_set_queue(monitor, &queue);
                nw_path_monitor_set_update_handler(monitor, &handler);
                nw_path_monitor_start(monitor);
                Some(Self { monitor, _queue: queue })
            }
        }
    }

    impl Drop for LineWatch {
        fn drop(&mut self) {
            // SAFETY: the monitor was created here and is not used any more.
            unsafe {
                nw_path_monitor_cancel(self.monitor);
                nw_release(self.monitor);
            }
        }
    }

    fn read(path: Object) -> Option<Line> {
        // SAFETY: the system passes a path that lives during the call.
        if unsafe { nw_path_get_status(path) } != SATISFIED {
            return None;
        }
        let ways = RefCell::new(Vec::new());
        let list: *const RefCell<Vec<Way>> = &raw const ways;
        let each: RcBlock<dyn Fn(Object) -> u8> = RcBlock::new(move |interface| {
            // SAFETY: the block is called only before `nw_path_enumerate_interfaces` returns, so
            // the list and the interface live. The name belongs to the interface and ends with 0.
            unsafe {
                let kind = nw_interface_get_type(interface);
                let name = CStr::from_ptr(nw_interface_get_name(interface));
                let name = name.to_string_lossy().into_owned();
                (*list).borrow_mut().push(Way { name, wifi: kind == WIFI, cable: kind == CABLE });
            }
            // As a `bool` of C: go on.
            1
        });
        // SAFETY: the path lives during the call, and the block does too.
        let (dear, saving) = unsafe {
            nw_path_enumerate_interfaces(path, &each);
            (nw_path_is_expensive(path), nw_path_is_constrained(path))
        };
        Some(line(ways.take(), dear, saving))
    }

    #[cfg(test)]
    mod tests {
        use std::{sync::mpsc, time::Duration};

        use super::*;

        #[test]
        fn the_system_tells_about_the_line_at_once() {
            let (sender, receiver) = mpsc::channel();
            let watch = LineWatch::new(move |line| {
                let _ = sender.send(line);
            });
            assert!(watch.is_some());
            let told = receiver.recv_timeout(Duration::from_secs(5));
            println!("{told:?}");
            assert!(told.is_ok(), "with or without a network");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn way(name: &str) -> Way {
        Way { name: name.into(), wifi: name == "en0", cable: name == "en5" }
    }

    #[test]
    fn the_first_way_counts() {
        let plain = line(vec![way("en0"), way("en5")], false, false);
        let wanted =
            Line { network: Network::Wifi, name: "en0".into(), vpn: false, metered: false };
        assert_eq!(plain, wanted);
        assert_eq!(line(vec![way("en5")], false, true).network, Network::Cable);
        assert!(line(vec![way("en5")], false, true).metered);
        assert_eq!(line(vec![way("en0")], true, false).network, Network::Phone);
        assert_eq!(line(Vec::new(), false, false).network, Network::Other);
    }

    #[test]
    fn a_tunnel_is_told_with_the_line_below_it() {
        let through = line(vec![way("utun4"), way("en0")], false, false);
        assert_eq!(
            (through.network, through.name.as_str(), through.vpn),
            (Network::Wifi, "en0", true)
        );
        // A tunnel that is not the first one does not carry everything.
        assert!(!line(vec![way("en0"), way("utun4")], false, false).vpn);
    }
}
