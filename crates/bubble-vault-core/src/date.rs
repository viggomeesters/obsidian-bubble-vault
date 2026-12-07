//! Minimal calendar helpers. Callers pass the local date and time in; the
//! core never reads a clock.

use std::fmt;

use crate::profile::Locale;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Time {
    pub hour: u32,
    pub minute: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub date: Date,
    pub time: Time,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DateError(pub String);

impl fmt::Display for DateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid date or time: {}", self.0)
    }
}

impl std::error::Error for DateError {}

impl Date {
    pub fn new(year: i32, month: u32, day: u32) -> Result<Self, DateError> {
        if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
            return Err(DateError(format!("{year:04}-{month:02}-{day:02}")));
        }
        Ok(Self { year, month, day })
    }

    /// Parse `YYYY-MM-DD`.
    pub fn parse(text: &str) -> Result<Self, DateError> {
        let bad = || DateError(text.to_string());
        let mut parts = text.split('-');
        let (Some(y), Some(m), Some(d), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(bad());
        };
        if y.len() != 4 || m.len() != 2 || d.len() != 2 {
            return Err(bad());
        }
        Self::new(
            y.parse().map_err(|_| bad())?,
            m.parse().map_err(|_| bad())?,
            d.parse().map_err(|_| bad())?,
        )
    }

    /// Days from `self` to `later`; negative when `later` comes first.
    pub fn days_until(&self, later: Date) -> i64 {
        later.day_number() - self.day_number()
    }

    /// Days since 1970-01-01 (proleptic Gregorian).
    fn day_number(&self) -> i64 {
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// The date for a day number of [`Self::day_number`] (Hinnant's
    /// civil-from-days).
    fn from_day_number(n: i64) -> Self {
        let z = n + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
        let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
        Self { year, month, day }
    }

    /// The date `n` days later (earlier for a negative `n`).
    pub fn add_days(&self, n: i64) -> Self {
        Self::from_day_number(self.day_number() + n)
    }

    /// Monday to Friday.
    pub fn is_workday(&self) -> bool {
        self.weekday() < 5
    }

    /// The date `n` workdays later: Saturday and Sunday are skipped, so
    /// three workdays after a Friday is the Wednesday. `0` gives the date
    /// itself, or the next workday when it falls in a weekend.
    pub fn add_workdays(&self, n: u32) -> Self {
        let mut d = *self;
        if n == 0 {
            while !d.is_workday() {
                d = d.add_days(1);
            }
        }
        for _ in 0..n {
            d = d.add_days(1);
            while !d.is_workday() {
                d = d.add_days(1);
            }
        }
        d
    }

    /// The first Monday after this date; a Monday gives the next one.
    pub fn next_monday(&self) -> Self {
        self.add_days(7 - i64::from(self.weekday()))
    }

    /// `YYYYMMDD`, used for event package names.
    pub fn compact(&self) -> String {
        format!("{:04}{:02}{:02}", self.year, self.month, self.day)
    }

    /// 0 = Monday … 6 = Sunday.
    pub fn weekday(&self) -> u32 {
        // Sakamoto's method, shifted so Monday is 0.
        const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let y = if self.month < 3 {
            self.year - 1
        } else {
            self.year
        };
        let sunday_based =
            (y + y / 4 - y / 100 + y / 400 + T[(self.month - 1) as usize] + self.day as i32)
                .rem_euclid(7);
        ((sunday_based + 6) % 7) as u32
    }

    /// The month of a `YYYY-MM` text as people write it, e.g. "oktober 2026"
    /// (nl) or "October 2026" (en); `None` for any other text.
    pub fn month_year(text: &str, locale: Locale) -> Option<String> {
        let (y, m) = text.trim().split_once('-')?;
        if y.len() != 4 || m.len() != 2 || !(y.bytes().chain(m.bytes())).all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let long = Self::new(y.parse().ok()?, m.parse().ok()?, 1)
            .ok()?
            .long(locale);
        // "<weekday> 1 <month> <year>": keep the last two words.
        let words: Vec<&str> = long.split(' ').collect();
        Some(words[words.len() - 2..].join(" "))
    }

    /// Long, human date for day headers, e.g. "Wednesday 2 December 2026".
    pub fn long(&self, locale: Locale) -> String {
        let (days, months): (&[&str; 7], &[&str; 12]) = match locale {
            Locale::En => (
                &[
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday",
                    "Sunday",
                ],
                &[
                    "January",
                    "February",
                    "March",
                    "April",
                    "May",
                    "June",
                    "July",
                    "August",
                    "September",
                    "October",
                    "November",
                    "December",
                ],
            ),
            Locale::Nl => (
                &[
                    "Maandag",
                    "Dinsdag",
                    "Woensdag",
                    "Donderdag",
                    "Vrijdag",
                    "Zaterdag",
                    "Zondag",
                ],
                &[
                    "januari",
                    "februari",
                    "maart",
                    "april",
                    "mei",
                    "juni",
                    "juli",
                    "augustus",
                    "september",
                    "oktober",
                    "november",
                    "december",
                ],
            ),
        };
        format!(
            "{} {} {} {}",
            days[self.weekday() as usize],
            self.day,
            months[(self.month - 1) as usize],
            self.year
        )
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl Time {
    pub fn new(hour: u32, minute: u32) -> Result<Self, DateError> {
        if hour > 23 || minute > 59 {
            return Err(DateError(format!("{hour:02}:{minute:02}")));
        }
        Ok(Self { hour, minute })
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}

impl DateTime {
    /// Parse `YYYY-MM-DDTHH:MM` (seconds and offset, if present, are ignored).
    pub fn parse(text: &str) -> Result<Self, DateError> {
        let bad = || DateError(text.to_string());
        let (date, time) = text.split_once('T').ok_or_else(bad)?;
        let hm = time.get(..5).ok_or_else(bad)?;
        let (h, m) = hm.split_once(':').ok_or_else(bad)?;
        if h.len() != 2 || m.len() != 2 {
            return Err(bad());
        }
        Ok(Self {
            date: Date::parse(date)?,
            time: Time::new(h.parse().map_err(|_| bad())?, m.parse().map_err(|_| bad())?)?,
        })
    }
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

    #[test]
    fn month_year_reads_as_people_write_it() {
        assert_eq!(
            Date::month_year("2026-10", Locale::Nl).as_deref(),
            Some("oktober 2026")
        );
        assert_eq!(
            Date::month_year(" 2026-01 ", Locale::En).as_deref(),
            Some("January 2026")
        );
        for other in ["2026-13", "2026-1", "26-10", "2026-10-01", "Sales", ""] {
            assert_eq!(Date::month_year(other, Locale::Nl), None, "{other}");
        }
    }

    #[test]
    fn weekday_matches_known_dates() {
        assert_eq!(Date::new(2026, 12, 2).unwrap().weekday(), 2); // Wednesday
        assert_eq!(Date::new(2026, 11, 9).unwrap().weekday(), 0); // Monday
        assert_eq!(Date::new(2000, 1, 1).unwrap().weekday(), 5); // Saturday
        assert_eq!(Date::new(2024, 2, 29).unwrap().weekday(), 3); // Thursday
    }

    #[test]
    fn long_dates_in_both_locales() {
        let d = Date::new(2026, 11, 9).unwrap();
        assert_eq!(d.long(Locale::En), "Monday 9 November 2026");
        assert_eq!(d.long(Locale::Nl), "Maandag 9 november 2026");
    }

    #[test]
    fn parse_rejects_invalid_dates() {
        assert!(Date::parse("2026-02-29").is_err());
        assert!(Date::parse("2026-13-01").is_err());
        assert!(Date::parse("2026-1-01").is_err());
        assert_eq!(Date::parse("2024-02-29").unwrap().compact(), "20240229");
    }

    #[test]
    fn parse_date_time() {
        let dt = DateTime::parse("2026-12-02T14:05:31+01:00").unwrap();
        assert_eq!(dt.date.to_string(), "2026-12-02");
        assert_eq!(dt.time.to_string(), "14:05");
        assert!(DateTime::parse("2026-12-02 14:05").is_err());
        assert!(DateTime::parse("2026-12-02T24:00").is_err());
    }

    #[test]
    fn day_arithmetic_round_trips() {
        let d = |t: &str| Date::parse(t).unwrap();
        assert_eq!(d("2026-12-31").add_days(1), d("2027-01-01"));
        assert_eq!(d("2028-02-28").add_days(1), d("2028-02-29"));
        assert_eq!(d("2026-03-01").add_days(-1), d("2026-02-28"));
        assert_eq!(d("1970-01-01").add_days(0), d("1970-01-01"));
        for n in -800..800 {
            let x = d("2026-12-07").add_days(n);
            assert_eq!(d("2026-12-07").days_until(x), n);
        }
    }

    #[test]
    fn workdays_skip_the_weekend() {
        let d = |t: &str| Date::parse(t).unwrap();
        // 2026-12-04 is a Friday.
        assert_eq!(d("2026-12-04").add_workdays(3), d("2026-12-09"));
        assert_eq!(d("2026-12-07").add_workdays(3), d("2026-12-10"));
        assert_eq!(d("2026-12-04").add_workdays(1), d("2026-12-07"));
        assert_eq!(d("2026-12-05").add_workdays(0), d("2026-12-07"));
        // From a weekend the weekend does not count: Sunday + 1 is Monday.
        assert_eq!(d("2026-12-06").add_workdays(1), d("2026-12-07"));
        assert_eq!(d("2026-12-05").add_workdays(3), d("2026-12-09"));
        assert_eq!(d("2026-12-07").next_monday(), d("2026-12-14"));
        assert_eq!(d("2026-12-06").next_monday(), d("2026-12-07"));
        assert_eq!(d("2026-12-04").next_monday(), d("2026-12-07"));
    }
}
