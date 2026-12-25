//! The few things about time and threads that the standard library does not know.

/// Seconds to add to a moment to get what the clock on the wall shows.
#[cfg(unix)]
pub fn offset(at: u32) -> i64 {
    let time = libc::time_t::from(at);
    let mut parts = std::mem::MaybeUninit::<libc::tm>::zeroed();
    // SAFETY: both pointers are valid for the call, and `tm` may consist of zeros.
    let done = unsafe { libc::localtime_r(&time, parts.as_mut_ptr()) };
    if done.is_null() {
        return 0;
    }
    // SAFETY: zeroed above and filled by the successful call.
    unsafe { parts.assume_init() }.tm_gmtoff
}

/// The offset of today, also for older moments.
#[cfg(windows)]
pub fn offset(_at: u32) -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    /// Results of the call, as the documentation names them.
    const STANDARD: u32 = 1;
    const DAYLIGHT: u32 = 2;

    let mut zone = TIME_ZONE_INFORMATION::default();
    // SAFETY: the pointer is valid for the call.
    let season = unsafe { GetTimeZoneInformation(&mut zone) };
    let extra = match season {
        STANDARD => zone.StandardBias,
        DAYLIGHT => zone.DaylightBias,
        _ => 0,
    };
    -60 * i64::from(zone.Bias + extra)
}

/// Lets everything else on the computer go first.
pub fn step_back() {
    #[cfg(target_vendor = "apple")]
    // SAFETY: changes only the calling thread.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
    #[cfg(target_os = "linux")]
    // SAFETY: on Linux 0 means the calling thread.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
        };
        // SAFETY: the handle always means the calling thread. A refusal changes nothing.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
    }
}

/// Year, month and day of a number of days since 1970.
pub fn date(days: i64) -> (i64, u8, u8) {
    // Years are counted from March, which puts the leap day last.
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month as u8, day as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_of_known_days() {
        assert_eq!(date(0), (1970, 1, 1));
        assert_eq!(date(19_782), (2024, 2, 29));
        assert_eq!(date(19_783), (2024, 3, 1));
        assert_eq!(date(20_813), (2026, 12, 26));
    }

    #[test]
    fn the_offset_is_a_real_time_zone() {
        assert!(offset(1_798_000_000).abs() <= 14 * 3600);
    }
}
