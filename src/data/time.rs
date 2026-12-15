//! Explicit calendar timestamps; see RFC 3339 §5.6 for the input shape.
use super::{DataResult, Error, ErrorKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeAxis {
    Seconds,
    UtcUnixSeconds,
}

impl TimeAxis {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Seconds => "numeric_seconds",
            Self::UtcUnixSeconds => "utc_unix_seconds",
        }
    }
}

/// Convert a strict subset of RFC 3339 to f64 Unix seconds. The offset is
/// mandatory; accept uppercase T/Z and fractions of one to six digits.
/// Reject leap seconds instead of collapsing them onto a neighboring instant.
pub fn parse_timestamp(text: &str) -> DataResult<f64> {
    utc_seconds(text).ok_or_else(|| Error::new(ErrorKind::Timestamp, None, None))
}

fn digits(s: &[u8]) -> Option<i64> {
    if s.is_empty() {
        return None;
    }
    s.iter().try_fold(0_i64, |n, &b| {
        b.is_ascii_digit().then(|| n * 10 + i64::from(b - b'0'))
    })
}

fn days_before(year: i64) -> i64 {
    let n = year - 1;
    n * 365 + n / 4 - n / 100 + n / 400
}

fn leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub(super) fn utc_seconds(text: &str) -> Option<f64> {
    let b = text.as_bytes();
    if !(20..=32).contains(&b.len())
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let year = digits(&b[..4])?;
    let month = digits(&b[5..7])?;
    let day = digits(&b[8..10])?;
    let hour = digits(&b[11..13])?;
    let minute = digits(&b[14..16])?;
    let sec = digits(&b[17..19])?;
    if year == 0 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || sec > 59 {
        return None;
    }
    let month = (month - 1) as usize;
    let lengths = [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1..=lengths[month]).contains(&day) {
        return None;
    }
    let tail = &b[19..];
    let (fraction, offset) = if let Some(prefix) = tail.strip_suffix(b"Z") {
        (prefix, 0)
    } else {
        let cut = tail.len().checked_sub(6)?;
        let suffix = &tail[cut..];
        if suffix[3] != b':' {
            return None;
        }
        let sign = match suffix[0] {
            b'+' => 1,
            b'-' => -1,
            _ => return None,
        };
        let hours = digits(&suffix[1..3])?;
        let minutes = digits(&suffix[4..6])?;
        if hours > 23 || minutes > 59 {
            return None;
        }
        (&tail[..cut], sign * (3600 * hours + 60 * minutes))
    };
    let fraction = if fraction.is_empty() {
        0.
    } else {
        let d = fraction.strip_prefix(b".")?;
        if !(1..=6).contains(&d.len()) {
            return None;
        }
        digits(d)? as f64 / 10_f64.powi(d.len() as i32)
    };
    let days =
        days_before(year) - days_before(1970) + lengths[..month].iter().sum::<i64>() + day - 1;
    let unix = days * 86_400 + hour * 3600 + minute * 60 + sec - offset;
    Some(unix as f64 + fraction)
}
