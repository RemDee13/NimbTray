//! Temperatures from the system management controller (SMC).
//!
//! IOKit itself is public, but the `AppleSMC` service, its messages and its sensor names are not
//! documented. Everything here is therefore looked up at run time, and any failure only means
//! that a temperature is missing.
//!
//! The HID sensor service was measured as an alternative. It takes about 1 ms per sensor, five
//! times longer, and on an M2 its names do not tell the CPU from the GPU.

use std::ffi::{CStr, c_char, c_void};
use std::mem::size_of;

use crate::Temperatures;

type IoObject = libc::mach_port_t;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: IoObject, matching: *mut c_void) -> IoObject;
    fn IOServiceOpen(
        service: IoObject,
        task: libc::mach_port_t,
        kind: u32,
        connection: *mut IoObject,
    ) -> libc::kern_return_t;
    fn IOServiceClose(connection: IoObject) -> libc::kern_return_t;
    fn IOObjectRelease(object: IoObject) -> libc::kern_return_t;
    fn IOConnectCallStructMethod(
        connection: IoObject,
        selector: u32,
        input: *const c_void,
        input_size: usize,
        output: *mut c_void,
        output_size: *mut usize,
    ) -> libc::kern_return_t;
}

const SERVICE: &CStr = c"AppleSMC";
const SELECTOR: u32 = 2;
const READ_VALUE: u8 = 5;
const KEY_AT_INDEX: u8 = 8;
const KEY_INFO: u8 = 9;

/// Four ASCII characters, such as `Tp01`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key(u32);

impl Key {
    const fn new(name: &[u8; 4]) -> Self {
        Self(u32::from_be_bytes(*name))
    }

    fn starts_with(self, prefix: [u8; 2]) -> bool {
        self.0.to_be_bytes().starts_with(&prefix)
    }
}

const KEY_COUNT: Key = Key::new(b"#KEY");
/// The hottest of all CPU sensors, kept up to date by the controller. On an M2 it equals the
/// maximum of the 26 separate sensors.
const CPU_HOTTEST: Key = Key::new(b"TCMz");
/// Sensors of the performance cores and of the GPU.
const CPU_PREFIX: [u8; 2] = *b"Tp";
const GPU_PREFIX: [u8; 2] = *b"Tg";
/// A little-endian `f32`, used by Apple Silicon. Intel Macs use other types and sensor names.
const FLOAT: u32 = u32::from_be_bytes(*b"flt ");

/// Each read takes about 0.2 ms, so only the hottest sensors are followed. Work moves between CPU
/// cores, while the hottest points of the three GPU groups of an M2 stay within 2 degrees.
const CPU_FOLLOWED: usize = 2;
const GPU_FOLLOWED: usize = 1;
/// More sensors than any known chip has. Limits the work if the key table is not as expected.
const MOST_SENSORS: u32 = 64;

/// The message that goes both ways.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Message {
    key: u32,
    version: [u8; 8],
    limits: [u32; 4],
    value_size: u32,
    value_type: u32,
    attributes: [u8; 4],
    result: u8,
    status: u8,
    command: u8,
    padding: u8,
    index: u32,
    value: [u8; 32],
}

const _: () = assert!(size_of::<Message>() == 80);

struct Controller {
    connection: IoObject,
}

impl Controller {
    fn open() -> Option<Self> {
        // SAFETY: the name ends with a zero byte. The dictionary is consumed by the next call.
        let service = unsafe {
            let matching = IOServiceMatching(SERVICE.as_ptr());
            if matching.is_null() {
                return None;
            }
            IOServiceGetMatchingService(0, matching)
        };
        if service == 0 {
            return None;
        }
        let mut connection = 0;
        // SAFETY: the service is valid until released here, and `connection` is a live variable.
        let status = unsafe {
            let status = IOServiceOpen(service, super::mach_task_self_, 0, &mut connection);
            IOObjectRelease(service);
            status
        };
        (status == libc::KERN_SUCCESS && connection != 0).then_some(Self { connection })
    }

    fn call(&self, request: Message) -> Option<Message> {
        let mut reply = Message::default();
        let mut reply_size = size_of::<Message>();
        // SAFETY: both structs are live and their sizes are passed along.
        let status = unsafe {
            IOConnectCallStructMethod(
                self.connection,
                SELECTOR,
                (&raw const request).cast(),
                size_of::<Message>(),
                (&raw mut reply).cast(),
                &mut reply_size,
            )
        };
        let complete = reply_size == size_of::<Message>();
        (status == libc::KERN_SUCCESS && complete && reply.result == 0).then_some(reply)
    }

    fn value(&self, key: Key, value_size: u32) -> Option<[u8; 4]> {
        let request = Message { key: key.0, value_size, command: READ_VALUE, ..Message::default() };
        self.call(request)?.value.first_chunk().copied()
    }

    fn key_at(&self, index: u32) -> Option<Key> {
        let request = Message { index, command: KEY_AT_INDEX, ..Message::default() };
        self.call(request).map(|reply| Key(reply.key))
    }

    fn is_float(&self, key: Key) -> bool {
        let request = Message { key: key.0, command: KEY_INFO, ..Message::default() };
        self.call(request).is_some_and(|info| info.value_type == FLOAT && info.value_size == 4)
    }

    fn temperature(&self, key: Key) -> Option<f32> {
        self.value(key, 4).map(f32::from_le_bytes).filter(|&degrees| is_plausible(degrees))
    }

    /// The hottest sensors with the given prefix, as measured right now.
    fn hottest(&self, prefix: [u8; 2], followed: usize) -> Vec<Key> {
        let Some(count) = self.value(KEY_COUNT, 4).map(u32::from_be_bytes) else {
            return Vec::new();
        };
        let measured = keys_with_prefix(count, prefix, |index| self.key_at(index))
            .into_iter()
            .filter(|&key| self.is_float(key))
            .filter_map(|key| Some((key, self.temperature(key)?)))
            .collect();
        hottest(measured, followed)
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        // SAFETY: the connection was opened by us and is not used after this.
        unsafe { IOServiceClose(self.connection) };
    }
}

/// The sensors worth reading, chosen once.
pub(super) struct Sensors {
    controller: Controller,
    cpu: Vec<Key>,
    gpu: Vec<Key>,
}

impl Sensors {
    pub fn open() -> Option<Self> {
        let controller = Controller::open()?;
        let cpu = if controller.is_float(CPU_HOTTEST) {
            vec![CPU_HOTTEST]
        } else {
            controller.hottest(CPU_PREFIX, CPU_FOLLOWED)
        };
        let gpu = controller.hottest(GPU_PREFIX, GPU_FOLLOWED);
        (!cpu.is_empty() || !gpu.is_empty()).then_some(Self { controller, cpu, gpu })
    }

    pub fn has_cpu(&self) -> bool {
        !self.cpu.is_empty()
    }

    pub fn has_gpu(&self) -> bool {
        !self.gpu.is_empty()
    }

    pub fn read(&self) -> Temperatures {
        Temperatures { cpu: self.cpu(), gpu: self.highest(&self.gpu) }
    }

    pub fn cpu(&self) -> Option<f32> {
        self.highest(&self.cpu)
    }

    fn highest(&self, keys: &[Key]) -> Option<f32> {
        keys.iter().filter_map(|&key| self.controller.temperature(key)).reduce(f32::max)
    }
}

/// A sensor without power reports zero, a missing one reports nonsense.
fn is_plausible(degrees: f32) -> bool {
    degrees > 0.0 && degrees < 150.0
}

/// Finds a run of keys in the controller's table, which is sorted by name. This takes about a
/// dozen lookups instead of almost two thousand.
fn keys_with_prefix(
    count: u32,
    [first, second]: [u8; 2],
    key_at: impl Fn(u32) -> Option<Key>,
) -> Vec<Key> {
    let start = Key::new(&[first, second, 0, 0]);
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = low + (high - low) / 2;
        match key_at(middle) {
            Some(key) if key < start => low = middle + 1,
            Some(_) => high = middle,
            None => return Vec::new(),
        }
    }
    (low..count.min(low.saturating_add(MOST_SENSORS)))
        .map_while(&key_at)
        .take_while(|key| key.starts_with([first, second]))
        .collect()
}

fn hottest(mut measured: Vec<(Key, f32)>, followed: usize) -> Vec<Key> {
    measured.sort_by(|(_, a), (_, b)| b.total_cmp(a));
    measured.into_iter().take(followed).map(|(key, _)| key).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(names: &[&[u8; 4]]) -> Vec<Key> {
        names.iter().map(|name| Key::new(name)).collect()
    }

    fn find(table: &[Key], prefix: &[u8; 2]) -> Vec<Key> {
        let key_at = |index: u32| table.get(index as usize).copied();
        keys_with_prefix(table.len() as u32, *prefix, key_at)
    }

    #[test]
    fn finds_a_run_of_keys() {
        let table = keys(&[b"#KEY", b"TCMz", b"Te04", b"Tg0e", b"Tg0f", b"Tp00", b"Tp01", b"Tp0A"]);
        assert_eq!(find(&table, b"Tg"), keys(&[b"Tg0e", b"Tg0f"]));
        assert_eq!(find(&table, b"Tp"), keys(&[b"Tp00", b"Tp01", b"Tp0A"]));
        assert_eq!(find(&table, b"#K"), keys(&[b"#KEY"]));
        assert_eq!(find(&table, b"Tf"), []);
        assert_eq!(find(&table, b"Zz"), []);
        assert_eq!(find(&[], b"Tg"), []);
    }

    #[test]
    fn a_failing_or_endless_table_is_survived() {
        assert_eq!(keys_with_prefix(1_000, *b"Tg", |_| None), []);
        let same = keys_with_prefix(u32::MAX, *b"Tg", |_| Some(Key::new(b"Tg00")));
        assert_eq!(same.len(), MOST_SENSORS as usize);
    }

    #[test]
    fn keeps_the_hottest_sensors() {
        // Recorded on an M2.
        let measured = [
            (b"Tg0e", 57.6),
            (b"Tg0f", 62.2),
            (b"Tg0m", 59.0),
            (b"Tg0n", 63.6),
            (b"Tg0q", 58.7),
            (b"Tg0r", 63.3),
        ];
        let measured = measured.map(|(name, degrees)| (Key::new(name), degrees)).to_vec();
        assert_eq!(hottest(measured.clone(), 1), keys(&[b"Tg0n"]));
        assert_eq!(hottest(measured.clone(), 2), keys(&[b"Tg0n", b"Tg0r"]));
        assert_eq!(hottest(measured, 9).len(), 6);
        assert_eq!(hottest(Vec::new(), 1), []);
    }

    #[test]
    fn nonsense_is_not_a_temperature() {
        assert!(is_plausible(45.5));
        for degrees in [0.0, -1.5, 200.0, f32::NAN, f32::INFINITY] {
            assert!(!is_plausible(degrees), "{degrees}");
        }
    }

    #[test]
    fn an_unknown_key_is_none() {
        // There may be no controller, for example in a virtual machine.
        if let Some(controller) = Controller::open() {
            assert_eq!(controller.temperature(Key::new(b"~~~~")), None);
            assert!(!controller.is_float(Key::new(b"~~~~")));
        }
    }
}
