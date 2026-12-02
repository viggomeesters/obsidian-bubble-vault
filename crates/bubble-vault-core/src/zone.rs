//! Source times and time zones for bubble footers.
//!
//! A bubble records when its source said something happened. That time can
//! be a local wall-clock time, an instant with a UTC offset, or explicitly
//! unknown. The profile's `activity.timezone` decides which wall clock the
//! day header and the footer show; both always come from the same zone.
//!
//! The core reads no clock and no time-zone database. A zone is `UTC`, a
//! fixed offset such as `+01:00`, or a POSIX TZ rule such as
//! `CET-1CEST,M3.5.0,M10.5.0/3`, which carries its own daylight-saving
//! rule. The empty default means "the local time of the device that
//! writes": the caller resolves an instant to local time itself.

use std::fmt;

use crate::date::{Date, DateTime, Time};

/// The literal that marks a source time as unknown.
pub const UNKNOWN: &str = "unknown";

/// The footer text for an unknown time.
pub const UNKNOWN_TIME: &str = "—";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneError(pub String);

impl fmt::Display for ZoneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ZoneError {}

/// What a caller says about a bubble's time, as parsed from `--at`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceTime {
    /// `YYYY-MM-DDTHH:MM` without offset: already a wall-clock time in the
    /// profile's zone.
    Wall(DateTime),
    /// A time with an offset or `Z`: one instant, shown in the profile's
    /// zone. `wall` is the time as written, `offset` its UTC offset in
    /// minutes.
    Instant { wall: DateTime, offset: i32 },
    /// `unknown`, or a bare `YYYY-MM-DD` (the day is known, the time is
    /// not). The footer shows `—`; nothing fills in a guessed time.
    Unknown(Option<Date>),
}

impl SourceTime {
    /// Parse `unknown`, `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM[:SS]` or the same
    /// followed by `Z` or `±HH:MM` (also `±HHMM` and `±HH`).
    pub fn parse(text: &str) -> Result<Self, ZoneError> {
        let text = text.trim();
        let bad = || {
            ZoneError(format!(
                "invalid date or time {text:?}: use YYYY-MM-DDTHH:MM, optionally with Z or an offset such as +01:00, a date YYYY-MM-DD for an unknown time of day, or `unknown`"
            ))
        };
        if text.eq_ignore_ascii_case(UNKNOWN) {
            return Ok(Self::Unknown(None));
        }
        if !text.contains('T') {
            return Date::parse(text)
                .map(|d| Self::Unknown(Some(d)))
                .map_err(|_| bad());
        }
        let (date, time) = text.split_once('T').ok_or_else(bad)?;
        let date = Date::parse(date).map_err(|_| bad())?;
        // HH:MM, then optional :SS and fraction, then the offset.
        let hm = time.get(..5).ok_or_else(bad)?;
        let (h, m) = hm.split_once(':').ok_or_else(bad)?;
        if h.len() != 2 || m.len() != 2 || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        let time_of_day = Time::new(h.parse().map_err(|_| bad())?, m.parse().map_err(|_| bad())?)
            .map_err(|_| bad())?;
        let mut rest = &time[5..];
        if let Some(sec) = rest.strip_prefix(':') {
            let digits = sec.bytes().take_while(u8::is_ascii_digit).count();
            if digits != 2 {
                return Err(bad());
            }
            rest = &sec[2..];
            if let Some(frac) = rest.strip_prefix('.') {
                let digits = frac.bytes().take_while(u8::is_ascii_digit).count();
                if digits == 0 {
                    return Err(bad());
                }
                rest = &frac[digits..];
            }
        }
        let wall = DateTime {
            date,
            time: time_of_day,
        };
        if rest.is_empty() {
            return Ok(Self::Wall(wall));
        }
        let offset = parse_offset(rest).ok_or_else(bad)?;
        Ok(Self::Instant { wall, offset })
    }
}

/// `Z`, `±HH:MM`, `±HHMM` or `±HH` as minutes east of UTC.
fn parse_offset(text: &str) -> Option<i32> {
    if text.eq_ignore_ascii_case("z") {
        return Some(0);
    }
    let (sign, digits) = match text.as_bytes().first()? {
        b'+' => (1, &text[1..]),
        b'-' => (-1, &text[1..]),
        _ => return None,
    };
    if !digits.is_ascii() {
        return None;
    }
    let (h, m) = match digits.len() {
        2 => (digits, "00"),
        4 => (&digits[..2], &digits[2..]),
        5 if digits.as_bytes()[2] == b':' => (&digits[..2], &digits[3..]),
        _ => return None,
    };
    if !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (h, m): (i32, i32) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 23 && m <= 59).then_some(sign * (h * 60 + m))
}

/// The zone the day header and the footer are written in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Zone {
    /// The local time of the device that writes (the default).
    Local,
    /// A fixed offset in minutes east of UTC (`UTC` is 0).
    Fixed(i32),
    /// A POSIX TZ rule with daylight-saving time.
    Rule(Rule),
}

/// A POSIX TZ rule: standard offset, daylight offset and the two switches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// Minutes east of UTC outside daylight-saving time.
    std: i32,
    /// Minutes east of UTC during daylight-saving time.
    dst: i32,
    start: Switch,
    end: Switch,
}

/// `Mm.w.d/time`: weekday `d` (0 = Sunday) of week `w` (5 = last) of
/// month `m`, at `time` seconds of local time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Switch {
    month: u32,
    week: u32,
    weekday: u32,
    seconds: i64,
}

impl Zone {
    /// Parse `activity.timezone`: `""` or `local`, `UTC`/`Z`, `±HH:MM`, or
    /// a POSIX TZ rule such as `CET-1CEST,M3.5.0,M10.5.0/3`.
    pub fn parse(text: &str) -> Result<Self, ZoneError> {
        let text = text.trim();
        if text.is_empty() || text.eq_ignore_ascii_case("local") {
            return Ok(Self::Local);
        }
        if text.eq_ignore_ascii_case("utc") || text.eq_ignore_ascii_case("z") {
            return Ok(Self::Fixed(0));
        }
        if let Some(offset) = parse_offset(text) {
            return Ok(Self::Fixed(offset));
        }
        parse_posix(text).ok_or_else(|| {
            let hint = if text.contains('/') {
                " (time-zone names need a database the engine does not carry; write the POSIX rule, e.g. \"CET-1CEST,M3.5.0,M10.5.0/3\")"
            } else {
                ""
            };
            ZoneError(format!(
                "activity.timezone = {text:?}: use \"\" (local), \"UTC\", an offset such as \"+01:00\" or a POSIX TZ rule{hint}"
            ))
        })
    }

    /// The offset in minutes east of UTC at the instant `utc` (minutes
    /// since 1970-01-01T00:00Z), or `None` for the local zone.
    pub fn offset_at(&self, utc: i64) -> Option<i32> {
        match self {
            Self::Local => None,
            Self::Fixed(offset) => Some(*offset),
            Self::Rule(rule) => Some(rule.offset_at(utc)),
        }
    }
}

impl Rule {
    fn offset_at(&self, utc: i64) -> i32 {
        let utc_seconds = utc * 60;
        // The switch year: the calendar year in standard time.
        let year = from_minutes(utc + i64::from(self.std)).date.year;
        // A switch happens at a local time: the start in standard time, the
        // end in daylight time.
        let start = self.start.at(year) - i64::from(self.std) * 60;
        let end = self.end.at(year) - i64::from(self.dst) * 60;
        let in_dst = if start < end {
            utc_seconds >= start && utc_seconds < end
        } else {
            // Southern hemisphere: daylight time spans the new year.
            utc_seconds >= start || utc_seconds < end
        };
        if in_dst { self.dst } else { self.std }
    }
}

impl Switch {
    /// Seconds since the epoch of this switch in `year`, as if local time
    /// were UTC.
    fn at(&self, year: i32) -> i64 {
        let first = days_from_civil(year, self.month, 1);
        // 1970-01-01 was a Thursday (4 with Sunday = 0).
        let first_weekday = (first + 4).rem_euclid(7) as u32;
        let mut day = 1 + (self.weekday + 7 - first_weekday) % 7 + (self.week - 1) * 7;
        let last = days_in_month(year, self.month);
        while day > last {
            day -= 7;
        }
        (first + i64::from(day) - 1) * 86_400 + self.seconds
    }
}

/// Parse `std offset [dst [offset] ,start[/time],end[/time]]`.
fn parse_posix(text: &str) -> Option<Zone> {
    let mut rest = text;
    skip_name(&mut rest)?;
    let std_west = take_posix_offset(&mut rest)?;
    let std = -std_west / 60;
    if rest.is_empty() {
        return Some(Zone::Fixed(std as i32));
    }
    skip_name(&mut rest)?;
    let dst = if rest.starts_with(',') {
        std + 60
    } else {
        -take_posix_offset(&mut rest)? / 60
    };
    let rest = rest.strip_prefix(',')?;
    let (start, end) = rest.split_once(',')?;
    Some(Zone::Rule(Rule {
        std: std as i32,
        dst: dst as i32,
        start: parse_switch(start)?,
        end: parse_switch(end)?,
    }))
}

/// A zone abbreviation: three or more letters, or `<…>` quoted.
fn skip_name(rest: &mut &str) -> Option<()> {
    if let Some(quoted) = rest.strip_prefix('<') {
        let close = quoted.find('>')?;
        if close < 3 {
            return None;
        }
        *rest = &quoted[close + 1..];
        return Some(());
    }
    let len = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
    if len < 3 {
        return None;
    }
    *rest = &rest[len..];
    Some(())
}

/// `[+-]hh[:mm[:ss]]` in seconds, POSIX sign (positive is west of UTC).
fn take_posix_offset(rest: &mut &str) -> Option<i64> {
    let (sign, body) = match rest.as_bytes().first()? {
        b'+' => (1, &rest[1..]),
        b'-' => (-1, &rest[1..]),
        _ => (1, *rest),
    };
    let len = body
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b':')
        .count();
    if len == 0 {
        return None;
    }
    let seconds = hms(&body[..len], 24)?;
    *rest = &body[len..];
    Some(sign * seconds)
}

/// `hh[:mm[:ss]]` as seconds, with hours up to `max_hours`.
fn hms(text: &str, max_hours: i64) -> Option<i64> {
    let mut parts = text.split(':');
    let h: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next().map_or(Some(0), |p| p.parse().ok())?;
    let s: i64 = parts.next().map_or(Some(0), |p| p.parse().ok())?;
    if parts.next().is_some() || h > max_hours || m > 59 || s > 59 {
        return None;
    }
    Some(h * 3600 + m * 60 + s)
}

/// `Mm.w.d[/time]`; only the month form, which every current rule uses.
fn parse_switch(text: &str) -> Option<Switch> {
    let (date, time) = match text.split_once('/') {
        Some((d, t)) => (d, Some(t)),
        None => (text, None),
    };
    let mut parts = date.strip_prefix('M')?.split('.');
    let month: u32 = parts.next()?.parse().ok()?;
    let week: u32 = parts.next()?.parse().ok()?;
    let weekday: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some()
        || !(1..=12).contains(&month)
        || !(1..=5).contains(&week)
        || weekday > 6
    {
        return None;
    }
    let seconds = match time {
        None => 2 * 3600,
        Some(t) => match t.strip_prefix('-') {
            Some(t) => -hms(t, 167)?,
            None => hms(t.strip_prefix('+').unwrap_or(t), 167)?,
        },
    };
    Some(Switch {
        month,
        week,
        weekday,
        seconds,
    })
}

/// The resolved time of a bubble: the wall clock in the profile's zone, and
/// whether the time of day is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub at: DateTime,
    pub known: bool,
}

/// Turn a source time into the wall clock of `zone`.
///
/// `local` resolves an instant (minutes since 1970-01-01T00:00Z) to the
/// writer's local time for [`Zone::Local`]; without it, an instant keeps
/// the wall clock it was written in. `today` is the date (in `zone`) used
/// for an unknown time without a date.
pub fn resolve(
    source: SourceTime,
    zone: &Zone,
    local: Option<&dyn Fn(i64) -> Option<DateTime>>,
    today: Option<Date>,
) -> Result<Stamp, ZoneError> {
    match source {
        SourceTime::Wall(at) => Ok(Stamp { at, known: true }),
        SourceTime::Instant { wall, offset } => {
            let utc = to_minutes(wall) - i64::from(offset);
            let at = match zone.offset_at(utc) {
                Some(zone_offset) => from_minutes(utc + i64::from(zone_offset)),
                None => match local {
                    Some(local) => local(utc).ok_or_else(|| {
                        ZoneError("could not convert the time to local time".into())
                    })?,
                    None => wall,
                },
            };
            Ok(Stamp { at, known: true })
        }
        SourceTime::Unknown(date) => {
            let date = date.or(today).ok_or_else(|| {
                ZoneError("an unknown time needs the date it is recorded on".into())
            })?;
            Ok(Stamp {
                at: DateTime {
                    date,
                    time: Time { hour: 0, minute: 0 },
                },
                known: false,
            })
        }
    }
}

/// The wall clock of `zone` at the instant `utc`, or `None` for the local
/// zone (the caller asks its own clock).
pub fn wall_at(zone: &Zone, utc: i64) -> Option<DateTime> {
    zone.offset_at(utc)
        .map(|offset| from_minutes(utc + i64::from(offset)))
}

/// Minutes since 1970-01-01T00:00 for a wall-clock time read as UTC.
pub fn to_minutes(at: DateTime) -> i64 {
    days_from_civil(at.date.year, at.date.month, at.date.day) * 1440
        + i64::from(at.time.hour) * 60
        + i64::from(at.time.minute)
}

/// The inverse of [`to_minutes`].
pub fn from_minutes(minutes: i64) -> DateTime {
    let days = minutes.div_euclid(1440);
    let rest = minutes.rem_euclid(1440);
    let (year, month, day) = civil_from_days(days);
    DateTime {
        date: Date { year, month, day },
        time: Time {
            hour: (rest / 60) as u32,
            minute: (rest % 60) as u32,
        },
    }
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
    (year, month, day)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CET: &str = "CET-1CEST,M3.5.0,M10.5.0/3";

    fn dt(text: &str) -> DateTime {
        DateTime::parse(text).unwrap()
    }

    fn stamp(at: &str, zone: &str) -> Stamp {
        resolve(
            SourceTime::parse(at).unwrap(),
            &Zone::parse(zone).unwrap(),
            None,
            None,
        )
        .unwrap()
    }

    #[test]
    fn parses_every_source_form() {
        assert_eq!(
            SourceTime::parse("2026-12-02T14:05").unwrap(),
            SourceTime::Wall(dt("2026-12-02T14:05"))
        );
        assert_eq!(
            SourceTime::parse("2026-12-02T14:05:31.250+01:00").unwrap(),
            SourceTime::Instant {
                wall: dt("2026-12-02T14:05"),
                offset: 60
            }
        );
        assert_eq!(
            SourceTime::parse("2026-12-02T13:05Z").unwrap(),
            SourceTime::Instant {
                wall: dt("2026-12-02T13:05"),
                offset: 0
            }
        );
        assert_eq!(
            SourceTime::parse("2026-12-02T09:05-0500").unwrap(),
            SourceTime::Instant {
                wall: dt("2026-12-02T09:05"),
                offset: -300
            }
        );
        assert_eq!(
            SourceTime::parse("unknown").unwrap(),
            SourceTime::Unknown(None)
        );
        assert_eq!(
            SourceTime::parse("2026-12-02").unwrap(),
            SourceTime::Unknown(Some(Date::new(2026, 12, 2).unwrap()))
        );
        for bad in [
            "",
            "2026-12-02 14:05",
            "2026-12-02T24:00",
            "2026-12-02T14:05+1",
            "2026-12-02T14:05+1é1",
            "2026-12-02T14:05+é",
            "2026-12-02T14:05+01:é",
            "2026-12-0é",
            "2026-12-02T14:05:3",
            "2026-12-02T14:05 CET",
            "soon",
        ] {
            assert!(SourceTime::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn known_time_in_a_fixed_zone() {
        let s = stamp("2026-12-02T13:05Z", "+01:00");
        assert_eq!(s.at, dt("2026-12-02T14:05"));
        assert!(s.known);
        // A time without an offset is already in the profile's zone.
        assert_eq!(stamp("2026-12-02T14:05", "UTC").at, dt("2026-12-02T14:05"));
    }

    #[test]
    fn day_rolls_over_with_the_zone() {
        // 23:30 UTC is already the next day in Amsterdam.
        assert_eq!(stamp("2026-12-31T23:30Z", CET).at, dt("2027-01-01T00:30"));
        // And 00:30 in Tokyo is still the day before in UTC.
        assert_eq!(
            stamp("2026-03-01T00:30+09:00", "UTC").at,
            dt("2026-02-28T15:30")
        );
        assert_eq!(
            stamp("2024-03-01T00:30+09:00", "UTC").at,
            dt("2024-02-29T15:30")
        );
    }

    #[test]
    fn posix_rule_follows_daylight_saving() {
        // Summer: UTC+2.
        assert_eq!(stamp("2026-07-01T12:00Z", CET).at, dt("2026-07-01T14:00"));
        // Winter: UTC+1.
        assert_eq!(stamp("2026-12-02T12:00Z", CET).at, dt("2026-12-02T13:00"));
        // The switches in 2026: 29 March 01:00 UTC and 25 October 01:00 UTC.
        assert_eq!(stamp("2026-03-29T00:59Z", CET).at, dt("2026-03-29T01:59"));
        assert_eq!(stamp("2026-03-29T01:00Z", CET).at, dt("2026-03-29T03:00"));
        assert_eq!(stamp("2026-10-25T00:59Z", CET).at, dt("2026-10-25T02:59"));
        assert_eq!(stamp("2026-10-25T01:00Z", CET).at, dt("2026-10-25T02:00"));
        // Southern hemisphere: daylight time over the new year.
        let syd = "AEST-10AEDT,M10.1.0,M4.1.0/3";
        assert_eq!(stamp("2026-01-15T00:00Z", syd).at, dt("2026-01-15T11:00"));
        assert_eq!(stamp("2026-07-15T00:00Z", syd).at, dt("2026-07-15T10:00"));
        // US Eastern, with a time of the source in another zone.
        let ny = "EST5EDT,M3.2.0,M11.1.0";
        assert_eq!(
            stamp("2026-12-02T14:05+01:00", ny).at,
            dt("2026-12-02T08:05")
        );
    }

    #[test]
    fn local_zone_uses_the_callers_clock() {
        let source = SourceTime::parse("2026-12-02T13:05Z").unwrap();
        // Without a resolver the time keeps its own wall clock.
        let plain = resolve(source, &Zone::Local, None, None).unwrap();
        assert_eq!(plain.at, dt("2026-12-02T13:05"));
        let plus_three = |utc: i64| Some(from_minutes(utc + 180));
        let local = resolve(source, &Zone::Local, Some(&plus_three), None).unwrap();
        assert_eq!(local.at, dt("2026-12-02T16:05"));
    }

    #[test]
    fn unknown_time_keeps_its_date_and_is_not_filled_in() {
        let today = Date::new(2026, 12, 2).unwrap();
        let s = resolve(SourceTime::Unknown(None), &Zone::Local, None, Some(today)).unwrap();
        assert_eq!(s.at.date, today);
        assert!(!s.known);
        let dated = resolve(
            SourceTime::parse("2026-11-30").unwrap(),
            &Zone::Local,
            None,
            Some(today),
        )
        .unwrap();
        assert_eq!(dated.at.date.to_string(), "2026-11-30");
        assert!(!dated.known);
        assert!(resolve(SourceTime::Unknown(None), &Zone::Local, None, None).is_err());
    }

    #[test]
    fn zone_parse_accepts_and_rejects() {
        assert_eq!(Zone::parse("").unwrap(), Zone::Local);
        assert_eq!(Zone::parse("UTC").unwrap(), Zone::Fixed(0));
        assert_eq!(Zone::parse("-03:30").unwrap(), Zone::Fixed(-210));
        assert_eq!(Zone::parse("JST-9").unwrap(), Zone::Fixed(540));
        assert!(matches!(Zone::parse(CET).unwrap(), Zone::Rule(_)));
        assert!(matches!(
            Zone::parse("<+0330>-3:30<+0430>,M3.4.0/0,M9.4.0/0").unwrap(),
            Zone::Rule(_)
        ));
        let named = Zone::parse("Region/City").unwrap_err();
        assert!(named.0.contains("POSIX"), "{named}");
        assert!(Zone::parse("CET-1CEST,J60,M10.5.0").is_err());
        assert!(Zone::parse("nonsense!").is_err());
        // Non-ASCII input is refused, never sliced inside a character.
        for bad in [
            "+1é1",
            "+é",
            "+01:é",
            "é",
            "CET-1é",
            "CET-1CEST,M3.5.é",
            "<é>-1",
            "UTC+1é",
            "CET-1CEST,M3.5.0/é,M10.5.0",
            "CET-1CEST,M3.5.0,M10.5.0/3é",
        ] {
            assert!(Zone::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn minutes_round_trip() {
        for text in ["1970-01-01T00:00", "2000-02-29T23:59", "2026-12-02T14:05"] {
            assert_eq!(from_minutes(to_minutes(dt(text))), dt(text));
        }
        assert_eq!(to_minutes(dt("1970-01-02T00:00")), 1440);
        assert_eq!(from_minutes(-1), dt("1969-12-31T23:59"));
    }
}
