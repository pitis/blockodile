//! Times as the CLI reads and writes them: ISO 8601, this Mac's zone where none is named.

use crate::js::re;
use std::time::{SystemTime, UNIX_EPOCH};

fn local(seconds: i64) -> libc::tm {
    let seconds = libc::time_t::from(seconds);
    // SAFETY: a zeroed `tm` is a valid one, and `localtime_r` only writes to it.
    unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&raw const seconds, &raw mut t);
        t
    }
}

/// Milliseconds since 1970.
pub fn now_millis() -> i64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

/// This Mac's time, with its offset: the window shows it as written.
pub fn now() -> String {
    let millis = now_millis();
    let t = local(millis.div_euclid(1000));
    let offset = t.tm_gmtoff / 60;
    format!(
        "{}T{}.{:03}{}{:02}:{:02}",
        day_of(&t),
        clock_of(&t),
        millis.rem_euclid(1000),
        if offset < 0 { '-' } else { '+' },
        offset.abs() / 60,
        offset.abs() % 60,
    )
}

fn day_of(t: &libc::tm) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday
    )
}

fn clock_of(t: &libc::tm) -> String {
    format!("{:02}:{:02}:{:02}", t.tm_hour, t.tm_min, t.tm_sec)
}

/// The day here at `millis`: `2026-12-27`.
pub fn day(millis: i64) -> String {
    day_of(&local(millis.div_euclid(1000)))
}

/// The time of day now: `16:05:09`.
pub fn clock() -> String {
    clock_of(&local(now_millis().div_euclid(1000)))
}

/// Milliseconds since 1970 of an ISO 8601 date, or date and time. None when it isn't one.
pub fn parse(text: &str) -> Option<i64> {
    let m = re!(
        r"^(\d{4})-(\d\d)-(\d\d)(?:T(\d\d):(\d\d)(?::(\d\d)(?:[.,](\d{1,9}))?)?(?:(Z)|([+-])(\d\d)(?::?(\d\d))?)?)?$"
    )
    .exec(text)?;
    let n = |i: usize| m.text(i).parse::<i32>().unwrap_or(0);
    let (year, month, date, hour, minute, second) = (n(1), n(2), n(3), n(4), n(5), n(6));
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if !(1..=days).contains(&date) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    // SAFETY: a zeroed `tm` is a valid one, and both only read it and tidy it.
    let seconds = unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        t.tm_year = year - 1900;
        t.tm_mon = month - 1;
        t.tm_mday = date;
        t.tm_hour = hour;
        t.tm_min = minute;
        t.tm_sec = second;
        t.tm_isdst = -1;
        if m.get(8).is_some() || m.get(9).is_some() {
            let offset = (n(10) * 60 + n(11)) * if m.text(9) == "-" { -60 } else { 60 };
            libc::timegm(&raw mut t) - libc::time_t::from(offset)
        } else {
            libc::mktime(&raw mut t)
        }
    };
    let millis: i64 = format!("{:0<3}", m.text(7)).get(..3)?.parse().ok()?;
    Some(seconds * 1000 + millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read() {
        assert_eq!(parse("1970-01-02T00:00:01.5Z"), Some(86_401_500));
        assert_eq!(
            parse("2026-12-27T16:00:00+02:00"),
            parse("2026-12-27T14:00:00Z")
        );
        assert_eq!(
            parse("2026-12-27T11:30:00-0230"),
            parse("2026-12-27T14:00:00Z")
        );
        for bad in [
            "",
            "2026-13-01",
            "2026-02-29",
            "yesterday",
            "2026-12-27T25:00:00Z",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        let day_here = parse("2026-12-27").map(day);
        assert_eq!(day_here.as_deref(), Some("2026-12-27"));
        assert!(parse(&now()).is_some_and(|t| (now_millis() - t).abs() < 1000));
    }
}
