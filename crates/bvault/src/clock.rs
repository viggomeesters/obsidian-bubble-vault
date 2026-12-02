//! `--at` and the clock. The core converts a source time to the profile's
//! zone (`activity.timezone`); this module only asks the operating system
//! for the current instant and, for the local zone, the local wall clock.

use bubble_vault_core::Profile;
use bubble_vault_core::date::DateTime;
use bubble_vault_core::zone::{self, SourceTime, Stamp, Zone};

use crate::{Flags, now};

/// The time of `--at` (or now) as a wall clock in the profile's zone, with
/// whether the time of day is known (`--at unknown` or a bare date).
pub(crate) fn stamp(flags: &Flags, profile: &Profile) -> Result<Stamp, String> {
    let zone = profile.zone();
    let source = match flags.get("at") {
        Some(text) => SourceTime::parse(text).map_err(|e| e.to_string())?,
        None => {
            return Ok(Stamp {
                at: current(&zone)?,
                known: true,
            });
        }
    };
    let today = match source {
        SourceTime::Unknown(None) => Some(current(&zone)?.date),
        _ => None,
    };
    let local: &dyn Fn(i64) -> Option<DateTime> = &local_at;
    zone::resolve(source, &zone, Some(local), today).map_err(|e| e.to_string())
}

/// Like [`stamp`] for commands that need a known time of day.
pub(crate) fn at(flags: &Flags, profile: &Profile) -> Result<DateTime, String> {
    let stamp = stamp(flags, profile)?;
    if !stamp.known {
        return Err("this command needs a time of day; --at unknown is for bubble".into());
    }
    Ok(stamp.at)
}

/// Now, as a wall clock in `zone`.
fn current(zone: &Zone) -> Result<DateTime, String> {
    if *zone == Zone::Local {
        return now();
    }
    let utc = now_utc()?;
    zone::wall_at(zone, utc).ok_or_else(|| "internal: zone without offset".into())
}

#[cfg(not(unix))]
fn now_utc() -> Result<i64, String> {
    Err("no clock on this platform yet; pass --at".into())
}

/// Minutes since 1970-01-01T00:00Z.
#[cfg(unix)]
fn now_utc() -> Result<i64, String> {
    let output = std::process::Command::new("date")
        .arg("+%s")
        .output()
        .map_err(|e| format!("could not read the clock ({e}); pass --at"))?;
    let seconds: i64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .map_err(|_| "could not read the clock; pass --at".to_string())?;
    Ok(seconds.div_euclid(60))
}

#[cfg(not(unix))]
fn local_at(_utc: i64) -> Option<DateTime> {
    None
}

/// The local wall clock at an instant: BSD `date -r <s>`, else GNU
/// `date -d @<s>`.
#[cfg(unix)]
fn local_at(utc: i64) -> Option<DateTime> {
    let seconds = (utc * 60).to_string();
    let at = format!("@{seconds}");
    [["-r", seconds.as_str()], ["-d", at.as_str()]]
        .iter()
        .find_map(|args| {
            let output = std::process::Command::new("date")
                .args(args)
                .arg("+%Y-%m-%dT%H:%M")
                .output()
                .ok()?;
            if !output.status.success() {
                return None;
            }
            DateTime::parse(String::from_utf8_lossy(&output.stdout).trim()).ok()
        })
}
