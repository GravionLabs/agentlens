//! The time zone dates and days are read in. The model keeps UTC instants; a zone only decides which
//! instant a date is and which day an instant belongs to (ADR 0014).

use jiff::{Timestamp, tz::TimeZone};

/// The warning when the zone of the system cannot be read.
pub const SYSTEM_WARNING: &str = "cannot read the time zone of the system: UTC is used";

/// A resolved zone, and what to tell the user about it.
#[derive(Debug, Clone)]
pub struct Zone {
    pub tz: TimeZone,
    pub warning: Option<String>,
}

/// The zone of the IANA name `name`, or the zone of the system if there is none (or a blank one).
/// `label` (`tz`, `--tz`) starts the error for an unknown name.
pub fn resolve(name: Option<&str>, label: &str) -> Result<Zone, String> {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok(from_system(TimeZone::try_system().ok()));
    };
    TimeZone::get(name)
        .ok()
        .filter(|tz| !tz.is_unknown())
        .map(|tz| Zone { tz, warning: None })
        .ok_or_else(|| {
            format!("{label}: unknown time zone `{name}`: use an IANA name like Europe/Zurich")
        })
}

fn from_system(detected: Option<TimeZone>) -> Zone {
    match detected.filter(|tz| !tz.is_unknown()) {
        Some(tz) => Zone { tz, warning: None },
        None => Zone {
            tz: TimeZone::UTC,
            warning: Some(SYSTEM_WARNING.to_owned()),
        },
    }
}

/// The IANA names the time zone database of the system knows, sorted; empty if it cannot be read.
pub fn names() -> Vec<String> {
    let mut names: Vec<String> = jiff::tz::db()
        .available()
        .map(|name| name.to_string())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// The calendar day (`YYYY-MM-DD`) of `at` in `tz`.
pub fn day(at: Timestamp, tz: &TimeZone) -> String {
    at.to_zoned(tz.clone()).date().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn a_name_gives_that_zone_without_a_warning() {
        let zone = resolve(Some(" Europe/Zurich "), "tz").unwrap();
        assert_eq!(zone.tz.iana_name(), Some("Europe/Zurich"));
        assert_eq!(zone.warning, None);
    }

    #[test]
    fn an_unknown_name_is_an_error_with_the_label() {
        for bad in ["Mars/Olympus", "Etc/Unknown"] {
            let err = resolve(Some(bad), "--tz").unwrap_err();
            assert!(err.starts_with("--tz: unknown time zone"), "{err}");
        }
    }

    #[test]
    fn an_unreadable_system_zone_is_utc_with_a_warning() {
        for detected in [None, Some(TimeZone::unknown())] {
            let zone = from_system(detected);
            assert_eq!(zone.tz, TimeZone::UTC);
            assert_eq!(zone.warning.as_deref(), Some(SYSTEM_WARNING));
        }
    }

    #[test]
    fn every_listed_name_resolves() {
        let names = names();
        assert!(names.iter().any(|n| n == "Europe/Zurich"));
        for name in &names {
            if name != "Etc/Unknown" {
                assert!(resolve(Some(name), "tz").is_ok(), "{name}");
            }
        }
    }

    #[test]
    fn a_day_is_the_day_of_the_zone() {
        let zurich = TimeZone::get("Europe/Zurich").unwrap();
        assert_eq!(day(at("2026-09-30T22:30:00Z"), &zurich), "2026-10-01");
        assert_eq!(
            day(at("2026-09-30T22:30:00Z"), &TimeZone::UTC),
            "2026-09-30"
        );
    }
}
