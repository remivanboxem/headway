//! Clock times and durations.
//!
//! Railways think in clock times ("the 07:42 to Kestrel Bay") and in
//! durations ("4 minutes late"). We keep them as two separate types so the
//! compiler stops us from mixing them up, for example adding two clock times.
//! Both are stored as whole seconds.

use std::fmt;
use std::ops::{Add, AddAssign, Sub};

/// A time of day, in seconds since midnight.
///
/// Values past 24:00 are allowed, so a train that leaves at 23:50 and
/// arrives 20 minutes later simply arrives at "24:10".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time(u32);

impl Time {
    /// Midnight at the start of the simulated day.
    pub const MIDNIGHT: Time = Time(0);

    /// Builds a time from hours and minutes, for example `Time::hm(7, 42)`.
    pub const fn hm(hours: u32, minutes: u32) -> Time {
        Time(hours * 3600 + minutes * 60)
    }

    /// Builds a time from a raw number of seconds since midnight.
    pub const fn from_secs(secs: u32) -> Time {
        Time(secs)
    }

    /// Seconds since midnight.
    pub const fn secs(self) -> u32 {
        self.0
    }

    /// Parses `"HH:MM"` or `"HH:MM:SS"`. Returns `None` for anything else.
    pub fn parse(text: &str) -> Option<Time> {
        let mut parts = text.trim().split(':');
        let hours: u32 = parts.next()?.parse().ok()?;
        let minutes: u32 = parts.next()?.parse().ok()?;
        let seconds: u32 = match parts.next() {
            Some(s) => s.parse().ok()?,
            None => 0,
        };
        if parts.next().is_some() || minutes >= 60 || seconds >= 60 {
            return None;
        }
        Some(Time(hours * 3600 + minutes * 60 + seconds))
    }

    /// How many seconds `self` is after `earlier`. Negative if it is before.
    ///
    /// This is how lateness is measured: `actual.seconds_after(scheduled)`.
    pub fn seconds_after(self, earlier: Time) -> i64 {
        i64::from(self.0) - i64::from(earlier.0)
    }

    /// Moves the time back by `d`, stopping at midnight instead of going negative.
    pub fn saturating_sub(self, d: Duration) -> Time {
        Time(self.0.saturating_sub(d.0))
    }
}

impl fmt::Display for Time {
    /// Shows `07:42`, or `07:42:30` when there are leftover seconds.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (h, m, s) = (self.0 / 3600, (self.0 / 60) % 60, self.0 % 60);
        if s == 0 {
            write!(f, "{h:02}:{m:02}")
        } else {
            write!(f, "{h:02}:{m:02}:{s:02}")
        }
    }
}

/// A length of time, in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Duration(u32);

impl Duration {
    pub const ZERO: Duration = Duration(0);

    pub const fn secs(secs: u32) -> Duration {
        Duration(secs)
    }

    pub const fn mins(minutes: u32) -> Duration {
        Duration(minutes * 60)
    }

    /// Minutes and seconds, for example `Duration::min_sec(4, 30)`.
    pub const fn min_sec(minutes: u32, seconds: u32) -> Duration {
        Duration(minutes * 60 + seconds)
    }

    pub const fn as_secs(self) -> u32 {
        self.0
    }

    /// Adds `percent` percent, then rounds up to a whole minute.
    ///
    /// Timetables add a margin on top of the fastest possible running time
    /// and publish whole minutes. This one function does both.
    pub fn padded_to_minute(self, percent: u32) -> Duration {
        let padded = self.0 * (100 + percent);
        let secs = padded.div_ceil(100);
        Duration(secs.div_ceil(60) * 60)
    }
}

impl fmt::Display for Duration {
    /// Shows `4 min`, `4 min 30 s` or `30 s`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (m, s) = (self.0 / 60, self.0 % 60);
        match (m, s) {
            (0, s) => write!(f, "{s} s"),
            (m, 0) => write!(f, "{m} min"),
            (m, s) => write!(f, "{m} min {s} s"),
        }
    }
}

impl Add<Duration> for Time {
    type Output = Time;
    fn add(self, d: Duration) -> Time {
        Time(self.0 + d.0)
    }
}

impl AddAssign<Duration> for Time {
    fn add_assign(&mut self, d: Duration) {
        self.0 += d.0;
    }
}

impl Add for Duration {
    type Output = Duration;
    fn add(self, other: Duration) -> Duration {
        Duration(self.0 + other.0)
    }
}

/// `later - earlier` gives the time between them. Saturates at zero.
impl Sub for Time {
    type Output = Duration;
    fn sub(self, earlier: Time) -> Duration {
        Duration(self.0.saturating_sub(earlier.0))
    }
}

/// Formats a lateness in seconds the way a departure board would:
/// `on time`, `+2 min`, `+4 min 30 s` or `1 min early`.
pub fn format_lateness(seconds: i64) -> String {
    match seconds {
        0 => "on time".to_string(),
        s if s > 0 => format!("+{}", Duration::secs(s as u32)),
        s => format!("{} early", Duration::secs((-s) as u32)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prints_times() {
        assert_eq!(Time::parse("07:42"), Some(Time::hm(7, 42)));
        assert_eq!(
            Time::parse("07:42:30"),
            Some(Time::hm(7, 42) + Duration::secs(30))
        );
        assert_eq!(Time::parse("7:60"), None);
        assert_eq!(Time::parse("nonsense"), None);
        assert_eq!(Time::hm(7, 5).to_string(), "07:05");
        assert_eq!((Time::hm(23, 50) + Duration::mins(20)).to_string(), "24:10");
    }

    #[test]
    fn pads_running_times_to_whole_minutes() {
        // 4 min 30 s with no margin rounds up to 5 minutes.
        assert_eq!(
            Duration::min_sec(4, 30).padded_to_minute(0),
            Duration::mins(5)
        );
        // 10 minutes plus 15 % is 11.5 minutes, published as 12.
        assert_eq!(Duration::mins(10).padded_to_minute(15), Duration::mins(12));
        assert_eq!(Duration::mins(10).padded_to_minute(0), Duration::mins(10));
    }

    #[test]
    fn measures_lateness() {
        let scheduled = Time::hm(8, 0);
        assert_eq!((Time::hm(8, 3)).seconds_after(scheduled), 180);
        assert_eq!(format_lateness(150), "+2 min 30 s");
        assert_eq!(format_lateness(-60), "1 min early");
    }
}
