//! Dates and times in the zone of the user.

use std::cell::Cell;
use std::time::{SystemTime, UNIX_EPOCH};

ferroui_base::ferro_thread_local! {
    static OFFSET: Cell<i64> = const { Cell::new(0) };
    static SKEW: Cell<i64> = const { Cell::new(0) };
}

/// Sets the offset of the local time from UTC in seconds. The host calls it at start.
pub fn set_utc_offset(seconds: i64) {
    OFFSET.with(|offset| offset.set(seconds));
}

/// Sets the difference between the clock of the server and this one in seconds.
pub fn set_server_skew(seconds: i64) {
    SKEW.with(|skew| skew.set(seconds));
}

/// The time of the server in seconds since 1970.
pub fn now() -> i64 {
    let local = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    local + SKEW.with(Cell::get)
}

pub(crate) const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// A point of time in parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    /// Days since 1970 in local time.
    pub days: i64,
}

pub fn local(unix: i64) -> LocalTime {
    utc(unix + OFFSET.with(Cell::get))
}

/// The same in the time of Greenwich, which statistics are counted in.
pub fn utc(seconds: i64) -> LocalTime {
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (year, month, day) = civil(days);
    LocalTime { year, month, day, hour: (rest / 3600) as u32, minute: (rest / 60 % 60) as u32, days }
}

/// The day of the week of a number of days since 1970.
pub fn day_of_week(days: i64) -> &'static str {
    DAYS[(days + 3).rem_euclid(7) as usize]
}

/// A day of statistics, such as `Jan 2`.
pub fn day_name(unix: i64) -> String {
    let day = utc(unix);
    format!("{} {}", &MONTHS[day.month as usize - 1][..3], day.day)
}

/// The time of a local date, for what is scheduled.
pub fn from_local(year: i64, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    days_from_civil(year, month, day) * 86_400 + hour as i64 * 3600 + minute as i64 * 60 - OFFSET.with(Cell::get)
}

/// The date of a number of days since 1970 (the proleptic Gregorian calendar).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (month as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

pub fn clock(unix: i64) -> String {
    let time = local(unix);
    format!("{:02}:{:02}", time.hour, time.minute)
}

/// The time in the chat list: the clock today, the day this week, otherwise the date.
pub fn list_time(unix: i64, now: i64) -> String {
    if unix <= 0 {
        return String::new();
    }
    let (time, today) = (local(unix), local(now));
    match today.days - time.days {
        ..=0 => clock(unix),
        1 => "Yesterday".into(),
        2..=6 => DAYS[(time.days + 3).rem_euclid(7) as usize][..3].into(),
        _ if time.year == today.year => format!("{} {}", &MONTHS[time.month as usize - 1][..3], time.day),
        _ => format!("{:02}.{:02}.{}", time.day, time.month, time.year % 100),
    }
}

/// The separator between the days of a conversation.
pub fn day_title(unix: i64, now: i64) -> String {
    let (time, today) = (local(unix), local(now));
    let month = MONTHS[time.month as usize - 1];
    match today.days - time.days {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ if time.year == today.year => format!("{month} {}", time.day),
        _ => format!("{month} {}, {}", time.day, time.year),
    }
}

pub fn same_day(a: i64, b: i64) -> bool {
    local(a).days == local(b).days
}

/// A full date with the time.
pub fn full(unix: i64) -> String {
    let time = local(unix);
    format!("{} {} {} at {}", time.day, MONTHS[time.month as usize - 1], time.year, clock(unix))
}

/// A date with the time in the shortest form that is clear today.
pub fn short(unix: i64, now: i64) -> String {
    let (time, today) = (local(unix), local(now));
    match today.days - time.days {
        0 => clock(unix),
        1 => format!("yesterday at {}", clock(unix)),
        -1 => format!("tomorrow at {}", clock(unix)),
        _ if time.year == today.year => {
            format!("{} {} at {}", &MONTHS[time.month as usize - 1][..3], time.day, clock(unix))
        }
        _ => format!("{:02}.{:02}.{}", time.day, time.month, time.year),
    }
}

pub fn last_seen(was_online: i64, now: i64) -> String {
    let ago = now - was_online;
    if ago < 60 {
        "last seen just now".into()
    } else if ago < 3600 {
        let minutes = ago / 60;
        format!("last seen {minutes} minute{} ago", if minutes == 1 { "" } else { "s" })
    } else if same_day(was_online, now) {
        format!("last seen at {}", clock(was_online))
    } else {
        format!("last seen {}", short(was_online, now))
    }
}

/// The length of a recording.
pub fn duration(seconds: f64) -> String {
    let seconds = seconds.max(0.0).round() as i64;
    if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

/// The size of a file.
pub fn file_size(bytes: i64) -> String {
    let bytes = bytes.max(0) as f64;
    if bytes >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} GB", bytes / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024.0 * 1024.0 {
        format!("{:.1} MB", bytes / (1024.0 * 1024.0))
    } else if bytes >= 1024.0 {
        format!("{:.0} KB", bytes / 1024.0)
    } else {
        format!("{bytes:.0} B")
    }
}

/// A count as it is shown in little space.
pub fn compact_count(count: i32) -> String {
    let value = count as f64;
    let short = |value: f64, unit: &str| {
        let text = format!("{value:.1}");
        format!("{}{unit}", text.strip_suffix(".0").unwrap_or(&text))
    };
    if value >= 1_000_000.0 {
        short(value / 1_000_000.0, "M")
    } else if value >= 10_000.0 {
        short((value / 1000.0).floor(), "K")
    } else if value >= 1000.0 {
        short(value / 1000.0, "K")
    } else {
        count.to_string()
    }
}

/// A count with its digits in groups.
pub fn grouped(count: i32) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 && ch != '-' {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-31 23:30:00 UTC, a Thursday.
    const NOW: i64 = 1_798_759_800;

    #[test]
    fn dates_are_those_of_the_calendar() {
        set_utc_offset(0);
        let time = local(NOW);
        assert_eq!((2026, 12, 31, 23, 30), (time.year, time.month, time.day, time.hour, time.minute));
        assert_eq!(NOW, from_local(2026, 12, 31, 23, 30));
        let leap = local(from_local(2024, 2, 29, 12, 0));
        assert_eq!((2024, 2, 29), (leap.year, leap.month, leap.day));
    }

    #[test]
    fn the_local_zone_moves_the_day() {
        set_utc_offset(3600);
        assert_eq!("00:30", clock(NOW));
        assert_eq!("January 1, 2027", day_title(NOW, NOW + 400 * 86_400));
        assert_eq!(NOW, from_local(2027, 1, 1, 0, 30));
        set_utc_offset(0);
    }

    #[test]
    fn the_list_shows_the_shortest_time() {
        set_utc_offset(0);
        assert_eq!("23:30", list_time(NOW, NOW));
        assert_eq!("Yesterday", list_time(NOW - 86_400, NOW));
        assert_eq!("Mon", list_time(NOW - 3 * 86_400, NOW));
        assert_eq!("Dec 1", list_time(NOW - 30 * 86_400, NOW));
        assert_eq!("16.07.25", list_time(from_local(2025, 7, 16, 9, 0), NOW));
        assert_eq!("", list_time(0, NOW));
    }

    #[test]
    fn last_seen_reads_naturally() {
        set_utc_offset(0);
        assert_eq!("last seen just now", last_seen(NOW - 5, NOW));
        assert_eq!("last seen 1 minute ago", last_seen(NOW - 70, NOW));
        assert_eq!("last seen at 20:30", last_seen(NOW - 3 * 3600, NOW));
        assert_eq!("last seen yesterday at 23:30", last_seen(NOW - 86_400, NOW));
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!("999", compact_count(999));
        assert_eq!("1.2K", compact_count(1234));
        assert_eq!("15K", compact_count(15_900));
        assert_eq!("2M", compact_count(2_000_000));
        assert_eq!("12 480", grouped(12_480));
        assert_eq!("1:05", duration(65.2));
        assert_eq!("1:01:01", duration(3661.0));
        assert_eq!("4.0 MB", file_size(4 * 1024 * 1024));
    }
}
