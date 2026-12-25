//! Percent steps of the WMI brightness classes. Separate from the system calls,
//! so that the tests run on every system.

/// The supported step closest to `level`. `steps` may be empty if the driver
/// does not list them.
pub(super) fn to_percent(level: f32, steps: &[u8]) -> u8 {
    let percent = (level.clamp(0.0, 1.0) * 100.0).round() as u8;
    steps.iter().copied().min_by_key(|step| step.abs_diff(percent)).unwrap_or(percent)
}

pub(super) fn from_percent(percent: u8) -> f32 {
    f32::from(percent.min(100)) / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_the_nearest_supported_step() {
        let steps = [0, 10, 20, 50, 100];
        assert_eq!(to_percent(0.0, &steps), 0);
        assert_eq!(to_percent(0.16, &steps), 20);
        assert_eq!(to_percent(0.7, &steps), 50);
        assert_eq!(to_percent(1.0, &steps), 100);
    }

    #[test]
    fn works_without_a_list_of_steps() {
        assert_eq!(to_percent(0.426, &[]), 43);
        assert_eq!(to_percent(7.0, &[]), 100);
    }

    #[test]
    fn percent_round_trips() {
        for percent in 0..=100 {
            assert_eq!(to_percent(from_percent(percent), &[]), percent);
        }
        assert_eq!(from_percent(180), 1.0);
    }
}
