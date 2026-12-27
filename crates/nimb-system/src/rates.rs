//! Turns pairs of counters into CPU use and network speed. No OS calls.

use std::time::Duration;

use crate::{CpuUse, NetworkRate};

/// Counters further apart than this are not compared, and the sample counts as a first one.
/// An average over a sleep or over the time a page was hidden says nothing about now.
pub const MAX_INTERVAL: Duration = Duration::from_secs(15);

/// Time one core has spent in each state since boot, in any unit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Ticks {
    pub user: u64,
    pub system: u64,
    pub nice: u64,
    pub idle: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CpuTicks {
    /// Set when the system reports a total of its own. Otherwise the cores are added up.
    pub total: Option<Ticks>,
    pub cores: Vec<Ticks>,
}

/// Bytes moved by one network interface since it appeared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Link {
    pub id: u64,
    pub received: u64,
    pub sent: u64,
}

/// Counters read at one moment.
#[derive(Debug, Clone, Default)]
pub(crate) struct Reading {
    /// From any fixed point. The clock must keep running while the machine sleeps.
    pub at: Duration,
    pub cpu: Option<CpuTicks>,
    pub links: Option<Vec<Link>>,
}

pub(crate) struct Rates {
    tick_bits: u32,
    before: Option<Reading>,
}

impl Rates {
    /// `tick_bits` is the width of the system's CPU counters, which decides where they wrap.
    pub fn new(tick_bits: u32) -> Self {
        Self { tick_bits, before: None }
    }

    /// Compares a reading with the previous one and keeps it for the next call.
    pub fn update(&mut self, now: Reading) -> (Option<CpuUse>, Option<NetworkRate>) {
        let rates = self.before.as_ref().and_then(|before| {
            let elapsed = now.at.checked_sub(before.at)?;
            if elapsed.is_zero() || elapsed > MAX_INTERVAL {
                return None;
            }
            let cpu = before.cpu.as_ref().zip(now.cpu.as_ref());
            let links = before.links.as_ref().zip(now.links.as_ref());
            Some((
                cpu.and_then(|(before, now)| cpu_use(before, now, self.tick_bits)),
                links.map(|(before, now)| network_rate(before, now, elapsed)),
            ))
        });
        self.before = Some(now);
        rates.unwrap_or_default()
    }
}

/// How far a counter of the given width moved. A wrap is followed. `None` means it went
/// backwards, which shows up as a jump of more than half the range.
fn growth(before: u64, now: u64, bits: u32) -> Option<u64> {
    let range = u64::MAX >> (64 - bits);
    let moved = now.wrapping_sub(before) & range;
    (moved <= range / 2).then_some(moved)
}

/// Busy and total time between two readings of one core.
fn busy_and_total(before: Ticks, now: Ticks, bits: u32) -> (u64, u64) {
    // A counter that steps back by a tick or two did not move in any way that matters.
    let moved = |before, now| growth(before, now, bits).unwrap_or(0);
    let busy = moved(before.user, now.user)
        + moved(before.system, now.system)
        + moved(before.nice, now.nice);
    (busy, busy + moved(before.idle, now.idle))
}

fn cpu_use(before: &CpuTicks, now: &CpuTicks, bits: u32) -> Option<CpuUse> {
    if before.cores.len() != now.cores.len() {
        return None;
    }
    let mut busy_sum = 0;
    let mut total_sum = 0;
    let cores = before
        .cores
        .iter()
        .zip(&now.cores)
        .map(|(&before, &now)| {
            let (busy, total) = busy_and_total(before, now, bits);
            busy_sum += busy;
            total_sum += total;
            // A parked core may not count at all.
            share(busy, total).unwrap_or(0.0)
        })
        .collect();
    let (busy, total) = match (before.total, now.total) {
        (Some(before), Some(now)) => busy_and_total(before, now, bits),
        _ => (busy_sum, total_sum),
    };
    Some(CpuUse { total: share(busy, total)?, cores })
}

fn share(busy: u64, total: u64) -> Option<f32> {
    (total > 0).then_some((busy as f64 / total as f64) as f32)
}

/// Adds up the interfaces present in both readings. A new interface starts to count from the next
/// reading, because its counters may cover any amount of time. The same goes for one whose
/// counters went back, which means it was reset.
fn network_rate(before: &[Link], now: &[Link], elapsed: Duration) -> NetworkRate {
    let mut received = 0;
    let mut sent = 0;
    for link in now {
        let Some(old) = before.iter().find(|old| old.id == link.id) else { continue };
        let moved = growth(old.received, link.received, 64).zip(growth(old.sent, link.sent, 64));
        if let Some((link_received, link_sent)) = moved {
            received += link_received;
            sent += link_sent;
        }
    }
    let seconds = elapsed.as_secs_f64();
    NetworkRate { received: received as f64 / seconds, sent: sent as f64 / seconds }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn ticks([user, system, idle, nice]: [u64; 4]) -> Ticks {
        Ticks { user, system, nice, idle }
    }

    fn cpu(cores: &[[u64; 4]]) -> CpuTicks {
        CpuTicks { total: None, cores: cores.iter().copied().map(ticks).collect() }
    }

    fn link(id: u64, received: u64, sent: u64) -> Link {
        Link { id, received, sent }
    }

    fn at(at: Duration, cores: &[[u64; 4]], links: &[Link]) -> Reading {
        Reading { at, cpu: Some(cpu(cores)), links: Some(links.to_vec()) }
    }

    fn close(value: f64, expected: f64) -> bool {
        (value - expected).abs() < expected.abs() * 1e-4 + 1e-6
    }

    /// Two readings of an Apple M2 under a compiler load, taken about a second apart.
    fn recorded() -> (Reading, Reading) {
        let before = at(
            Duration::from_nanos(519_677_956_919_708),
            &[
                [9437469, 7403152, 21309043, 0],
                [9095986, 6696131, 22382373, 0],
                [8536705, 6079266, 23592357, 0],
                [8045697, 5583746, 24612364, 0],
                [4533125, 3713403, 30012944, 0],
                [3786656, 2658016, 31857491, 0],
                [3021046, 1970379, 33343329, 0],
                [2680873, 1630060, 34042821, 0],
            ],
            &[link(6, 0, 0), link(11, 33_924_534_076, 7_834_211_775)],
        );
        let now = at(
            Duration::from_nanos(519_678_962_000_208),
            &[
                [9437501, 7403220, 21309043, 0],
                [9096022, 6696195, 22382373, 0],
                [8536745, 6079327, 23592357, 0],
                [8045740, 5583803, 24612364, 0],
                [4533173, 3713454, 30012945, 0],
                [3786704, 2658068, 31857492, 0],
                [3021094, 1970431, 33343330, 0],
                [2680921, 1630112, 34042822, 0],
            ],
            &[link(6, 0, 0), link(11, 33_924_558_349, 7_834_311_329)],
        );
        (before, now)
    }

    #[test]
    fn recorded_counters_give_the_expected_rates() {
        let (before, now) = recorded();
        let mut rates = Rates::new(32);
        assert_eq!(rates.update(before), (None, None));
        let (cpu, network) = rates.update(now);

        // 800 busy ticks out of 804: the first four cores were never idle.
        let cpu = cpu.expect("CPU use");
        assert!(close(cpu.total.into(), 800.0 / 804.0), "{}", cpu.total);
        assert_eq!(cpu.cores[..4], [1.0; 4]);
        assert!(close(cpu.cores[5].into(), 100.0 / 101.0), "{}", cpu.cores[5]);

        // 24,273 and 99,554 bytes in 1.00508 s.
        let network = network.expect("network rate");
        assert!(close(network.received, 24_150.304), "{}", network.received);
        assert!(close(network.sent, 99_050.773), "{}", network.sent);
    }

    #[test]
    fn follows_a_32_bit_wrap() {
        let top = u64::from(u32::MAX);
        let before = cpu(&[[top - 9, 100, top - 29, 0]]);
        let now = cpu(&[[10, 120, 30, 0]]);
        // 20 user, 20 system and 60 idle ticks.
        let result = cpu_use(&before, &now, 32).expect("CPU use");
        assert!(close(result.total.into(), 0.4), "{}", result.total);
    }

    #[test]
    fn follows_a_64_bit_wrap() {
        assert_eq!(growth(u64::MAX - 4, 5, 64), Some(10));
        assert_eq!(growth(u64::from(u32::MAX), u64::from(u32::MAX) + 10, 64), Some(10));
    }

    #[test]
    fn a_step_back_is_not_a_wrap() {
        assert_eq!(growth(100, 98, 32), None);
        assert_eq!(growth(100, 98, 64), None);
        let result = cpu_use(&cpu(&[[100, 0, 100, 0]]), &cpu(&[[150, 0, 98, 0]]), 32);
        assert_eq!(result.map(|cpu| cpu.total), Some(1.0));
    }

    #[test]
    fn a_core_that_did_not_count_is_idle() {
        let before = cpu(&[[10, 10, 10, 0], [10, 10, 10, 0]]);
        let now = cpu(&[[60, 10, 60, 0], [10, 10, 10, 0]]);
        let result = cpu_use(&before, &now, 32).expect("CPU use");
        assert_eq!(result, CpuUse { total: 0.5, cores: vec![0.5, 0.0] });
    }

    #[test]
    fn no_ticks_means_no_value() {
        let same = cpu(&[[10, 10, 10, 0]]);
        assert_eq!(cpu_use(&same, &same, 32), None);
    }

    #[test]
    fn a_changed_core_count_starts_again() {
        let before = cpu(&[[10, 10, 10, 0]]);
        let now = cpu(&[[20, 20, 20, 0], [20, 20, 20, 0]]);
        assert_eq!(cpu_use(&before, &now, 32), None);
    }

    #[test]
    fn the_systems_own_total_wins() {
        let before = CpuTicks { total: Some(ticks([0, 0, 0, 0])), cores: vec![] };
        let now = CpuTicks { total: Some(ticks([10, 15, 75, 0])), cores: vec![] };
        let result = cpu_use(&before, &now, 64).expect("CPU use");
        assert_eq!(result, CpuUse { total: 0.25, cores: vec![] });
    }

    #[test]
    fn interfaces_may_appear_and_vanish() {
        let before = [link(1, 1_000, 100), link(2, 5_000, 500)];
        let now = [link(1, 1_500, 150), link(3, 9_000_000, 9_000_000)];
        let rate = network_rate(&before, &now, SECOND);
        assert_eq!(rate, NetworkRate { received: 500.0, sent: 50.0 });

        let back = [link(1, 1_500, 150), link(2, 5_100, 510), link(3, 9_000_100, 9_000_010)];
        let rate = network_rate(&now, &back, SECOND);
        assert_eq!(rate, NetworkRate { received: 100.0, sent: 10.0 });
    }

    #[test]
    fn a_reset_interface_is_skipped_once() {
        let before = [link(1, 1_000_000, 1_000_000), link(2, 0, 0)];
        let reset = [link(1, 40, 1_000_020), link(2, 7, 8)];
        let rate = network_rate(&before, &reset, SECOND);
        assert_eq!(rate, NetworkRate { received: 7.0, sent: 8.0 });

        let next = [link(1, 140, 1_000_030), link(2, 7, 8)];
        let rate = network_rate(&reset, &next, SECOND);
        assert_eq!(rate, NetworkRate { received: 100.0, sent: 10.0 });
    }

    #[test]
    fn a_long_pause_or_sleep_counts_as_a_first_sample() {
        let mut rates = Rates::new(32);
        let first = at(SECOND, &[[0, 0, 0, 0]], &[link(1, 0, 0)]);
        rates.update(first);
        let woke = SECOND + MAX_INTERVAL + Duration::from_millis(1);
        let late = at(woke, &[[50, 0, 50, 0]], &[link(1, 1_000, 1_000)]);
        assert_eq!(rates.update(late), (None, None));

        let next = at(woke + SECOND, &[[75, 0, 125, 0]], &[link(1, 1_200, 1_010)]);
        let (cpu, network) = rates.update(next);
        assert_eq!(cpu.map(|cpu| cpu.total), Some(0.25));
        assert_eq!(network, Some(NetworkRate { received: 200.0, sent: 10.0 }));
    }

    #[test]
    fn time_that_stands_still_or_runs_back_gives_no_rates() {
        let mut rates = Rates::new(32);
        rates.update(at(2 * SECOND, &[[0, 0, 0, 0]], &[link(1, 0, 0)]));
        let same = at(2 * SECOND, &[[1, 1, 1, 0]], &[link(1, 1, 1)]);
        assert_eq!(rates.update(same), (None, None));
        let earlier = at(SECOND, &[[2, 2, 2, 0]], &[link(1, 2, 2)]);
        assert_eq!(rates.update(earlier), (None, None));
    }

    #[test]
    fn a_failed_reading_only_affects_its_group() {
        let mut rates = Rates::new(32);
        rates.update(Reading { at: SECOND, cpu: None, links: Some(vec![link(1, 0, 0)]) });
        let now = at(2 * SECOND, &[[1, 1, 2, 0]], &[link(1, 10, 20)]);
        let expected = NetworkRate { received: 10.0, sent: 20.0 };
        assert_eq!(rates.update(now), (None, Some(expected)));
    }
}
