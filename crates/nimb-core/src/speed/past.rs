//! The tests that were made before.

use serde::{Deserialize, Serialize};

use super::Reading;

/// The kind of the line. Its name would need the permission for the location, and is not kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Network {
    Wifi,
    Cable,
    /// Shared by a phone.
    Phone,
    #[default]
    Other,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Record {
    /// Seconds since 1970.
    pub at: u64,
    pub network: Network,
    pub vpn: bool,
    #[serde(flatten)]
    pub reading: Reading,
    /// Bytes.
    pub spent: u64,
}

/// How much a test needs in a network.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Pace {
    network: Network,
    /// Bytes per second.
    bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Past {
    /// The user has seen how much a test takes.
    pub known: bool,
    #[serde(rename = "pace")]
    paces: Vec<Pace>,
    /// The newest one first.
    #[serde(rename = "test")]
    pub records: Vec<Record>,
}

impl Past {
    pub fn add(&mut self, record: Record, most: usize) {
        self.records.insert(0, record);
        self.records.truncate(most);
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.records.len() {
            self.records.remove(index);
        }
    }

    /// Also of a test that was stopped, because it says how long the next one may be.
    pub fn learn(&mut self, network: Network, spent: u64, seconds: f64) {
        let bytes = (spent as f64 / seconds.max(1.0)) as u64;
        if bytes > 0 {
            self.paces.retain(|pace| pace.network != network);
            self.paces.push(Pace { network, bytes });
        }
    }

    /// Bytes per second.
    pub fn pace(&self, network: Network) -> Option<u64> {
        self.paces.iter().find(|pace| pace.network == network).map(|pace| pace.bytes)
    }

    pub fn parse(text: &str) -> Option<Self> {
        toml::from_str(text).ok()
    }

    pub fn text(&self) -> String {
        toml::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn record(at: u64) -> Record {
        let reading = Reading { down: 24.5, up: 3.0, idle: Some(96.0), ..Reading::default() };
        Record { at, network: Network::Phone, vpn: true, reading, spent: 41_000_000 }
    }

    #[test]
    fn the_past_comes_back_from_its_file() {
        let mut past = Past { known: true, ..Past::default() };
        past.add(record(1), 2);
        past.add(record(2), 2);
        past.add(record(3), 2);
        past.learn(Network::Wifi, 100, 2.0);
        past.learn(Network::Wifi, 300, 3.0);
        past.learn(Network::Phone, 0, 3.0);
        assert_eq!((past.pace(Network::Wifi), past.pace(Network::Phone)), (Some(100), None));
        assert_eq!(past.records.iter().map(|record| record.at).collect::<Vec<_>>(), [3, 2]);
        assert_eq!(Past::parse(&past.text()).unwrap(), past);
        past.remove(5);
        past.remove(0);
        assert_eq!(past.records.len(), 1);
        past.add(record(4), 0);
        assert!(past.records.is_empty(), "nothing is to be kept");
        assert_eq!(Past::parse(&past.text()).unwrap(), past);
    }

    #[test]
    fn a_broken_file_is_no_past() {
        assert_eq!(Past::parse("test = 5"), None);
        assert_eq!(Past::parse(""), Some(Past::default()));
    }
}
