//! Measures the speed of the internet with the tool that macOS brings along.
//!
//! It fills the line in both directions at once and asks for answers meanwhile. Its live numbers
//! come through a terminal of its own, and what it has found in the end comes as a file.

mod line;
#[cfg(target_os = "macos")]
mod tool;

use nimb_core::speed::Reading;
#[cfg(any(target_os = "macos", test))]
use nimb_core::speed::{jitter, middle};

pub use line::{Line, LineWatch};
#[cfg(target_os = "macos")]
pub use tool::SpeedTest;

/// This system can measure it.
pub const TESTS: bool = cfg!(target_os = "macos");

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    Done(Reading),
    /// The user wanted it, or it has taken as much as it was allowed to.
    Stopped,
    /// The other side did not answer.
    Failed,
}

/// What is known so far. The numbers grow during the first seconds.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Progress {
    /// Megabits per second.
    pub down: Option<f64>,
    pub up: Option<f64>,
    /// Milliseconds.
    pub loaded: Option<f64>,
    /// Bytes, with those of other programs until the end.
    pub spent: u64,
    pub end: Option<End>,
}

#[cfg(not(target_os = "macos"))]
pub struct SpeedTest;

#[cfg(not(target_os = "macos"))]
impl SpeedTest {
    pub fn start(
        _seconds: u32,
        _most: u64,
        _news: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub fn look(&self) -> Progress {
        Progress::default()
    }

    pub fn stop(&self) {}
}

/// `Downlink: 151.692 Mbps, 657 RPM - Uplink: 53.043 Mbps, 657 RPM`
#[cfg(any(target_os = "macos", test))]
fn read_live(line: &str) -> Option<Progress> {
    let (_, line) = line.split_once("Downlink: ")?;
    let (down, up) = line.split_once("Uplink: ")?;
    let speed = |part: &str| {
        let mut words = part.split([' ', ',']);
        let number: f64 = words.next()?.parse().ok()?;
        let unit = match words.next()? {
            "bps" => 1e-6,
            "Kbps" | "kbps" => 1e-3,
            "Mbps" => 1.0,
            "Gbps" => 1e3,
            _ => return None,
        };
        // Nothing has come through yet.
        Some(Some(number * unit).filter(|speed| *speed > 0.0))
    };
    let rounds = down.split_once(", ").and_then(|(_, rest)| rest.split(' ').next()?.parse().ok());
    Some(Progress {
        down: speed(down)?,
        up: speed(up)?,
        loaded: rounds.and_then(round_time),
        ..Progress::default()
    })
}

/// The tool counts how often a minute is enough for an answer.
#[cfg(any(target_os = "macos", test))]
fn round_time(rounds: f64) -> Option<f64> {
    (rounds > 0.0).then_some(60_000.0 / rounds)
}

/// The numbers and the bytes that they have cost.
#[cfg(any(target_os = "macos", test))]
fn read_result(text: &str) -> Option<(Reading, u64)> {
    let result: serde_json::Value = serde_json::from_str(text).ok()?;
    let number = |name: &str| result.get(name)?.as_f64().filter(|number| *number > 0.0);
    let answers: Vec<f64> = result
        .get("il_h2_req_resp")
        .and_then(|answers| Some(answers.as_array()?.iter().filter_map(|answer| answer.as_f64())))
        .into_iter()
        .flatten()
        .collect();
    let reading = Reading {
        down: number("dl_throughput")? / 1e6,
        up: number("ul_throughput")? / 1e6,
        idle: number("base_rtt").or_else(|| middle(&answers)),
        loaded: number("responsiveness").and_then(round_time),
        jitter: jitter(&answers),
        loss: None,
    };
    let bytes = |name| number(name).unwrap_or_default() as u64;
    Some((reading, bytes("dl_bytes_transferred") + bytes("ul_bytes_transferred")))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn live_numbers_are_read() {
        let first = "\u{1b}[2K\rDownlink: 0.000 Mbps, 0 RPM - Uplink: 0.000 Mbps, 0 RPM";
        assert_eq!(read_live(first), Some(Progress::default()));
        let later = "\u{1b}[2K\rDownlink: 186.078 Mbps, 600 RPM - Uplink: 1.5 Gbps, 600 RPM";
        let later = read_live(later).unwrap();
        assert_eq!(
            (later.down, later.up, later.loaded),
            (Some(186.078), Some(1500.0), Some(100.0))
        );
        assert_eq!(read_live("==== SUMMARY ===="), None);
        assert_eq!(read_live("Downlink: soon - Uplink: soon"), None);
    }

    #[test]
    fn the_result_is_read() {
        let text = r#"{ "base_rtt": 48.5, "dl_throughput": 255618048, "ul_throughput": 100562552,
            "dl_bytes_transferred": 93104317, "ul_bytes_transferred": 35192831,
            "responsiveness": 500.0, "il_h2_req_resp": [43.0, 45.0, 42.0], "other": {} }"#;
        let (reading, spent) = read_result(text).unwrap();
        assert_eq!((reading.down.round(), reading.up.round()), (256.0, 101.0));
        assert_eq!((reading.idle, reading.loaded), (Some(48.5), Some(120.0)));
        assert_eq!((reading.jitter, reading.loss), (Some(2.5), None));
        assert_eq!(spent, 128_297_148);
        assert_eq!(read_result(r#"{ "error_code": -1004 }"#), None);
        assert_eq!(read_result(""), None);
    }
}
