//! The clock text.

use std::fmt::Write;

use chrono::{DateTime, Local, TimeZone};

/// The format that replaces a format chrono cannot render.
const FALLBACK: &str = "%H:%M";

/// Formats the local time with `format`.
pub(crate) fn now(format: &str) -> String {
    format_time(&Local::now(), format)
}

/// Formats `time` with `format`. An invalid format falls back to `%H:%M`.
pub(crate) fn format_time<Tz: TimeZone>(time: &DateTime<Tz>, format: &str) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let mut text = String::new();
    if write!(text, "{}", time.format(format)).is_ok() {
        return text;
    }
    text.clear();
    let _ = write!(text, "{}", time.format(FALLBACK));
    text
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("%H:%M", "07:05")]
    #[case("%I:%M %p", "07:05 AM")]
    #[case("%a %d %b", "Thu 24 Dec")]
    #[case("%Q", "07:05")]
    fn formats(#[case] format: &str, #[case] expected: &str) {
        let time = Utc.with_ymd_and_hms(2026, 12, 24, 7, 5, 9).unwrap();
        assert_eq!(format_time(&time, format), expected);
    }
}
