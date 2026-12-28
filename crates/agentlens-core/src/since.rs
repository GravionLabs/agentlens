//! The "since" part of a session filter: a relative duration or a point in time.

use jiff::{Span, Timestamp, tz::TimeZone};

/// `30d`, `12h`, `4w` (relative to `now`), a date (`2026-10-01`, midnight in `tz`)
/// or an RFC 3339 instant. Days and weeks count back on the calendar of `tz`, so they land on the
/// same clock time across a change to or from summer time; hours are elapsed hours.
pub fn parse_since(text: &str, now: Timestamp, tz: &TimeZone) -> Result<Timestamp, String> {
    let text = text.trim();
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, unit) = text.split_at(split);
    if !digits.is_empty() && matches!(unit, "h" | "d" | "w") {
        let n: i64 = digits
            .parse()
            .map_err(|_| "invalid number in the period".to_owned())?;
        let span = match unit {
            "h" => Span::new().hours(n),
            "d" => Span::new().days(n),
            _ => Span::new().weeks(n),
        };
        let zoned = now
            .to_zoned(tz.clone())
            .checked_sub(span)
            .map_err(|_| "the period is out of range".to_owned())?;
        return Ok(zoned.timestamp());
    }
    // Instants first: the date parser also takes one with an offset and drops its time.
    if let Ok(ts) = text.parse::<Timestamp>() {
        return Ok(ts);
    }
    if let Ok(date) = text.parse::<jiff::civil::Date>() {
        // Where summer time skips midnight, this is the first instant of the date.
        let zoned = date.to_zoned(tz.clone()).map_err(|e| e.to_string())?;
        return Ok(zoned.timestamp());
    }
    Err(format!(
        "cannot parse `{text}`: use a duration like 30d or a date like 2026-10-01"
    ))
}

/// The period `[since, until)` from the texts of the two bounds, each in the forms of [`parse_since`]
/// and counted from the same `now`. A blank text is no bound. `names` are the labels the errors carry
/// (`since` and `until`, or `--since` and `--until` for a command line).
pub fn parse_window(
    since: Option<&str>,
    until: Option<&str>,
    now: Timestamp,
    tz: &TimeZone,
    names: (&str, &str),
) -> Result<(Option<Timestamp>, Option<Timestamp>), String> {
    let bound = |text: Option<&str>, name: &str| match text.map(str::trim).filter(|s| !s.is_empty())
    {
        Some(s) => parse_since(s, now, tz)
            .map(Some)
            .map_err(|e| format!("{name}: {e}")),
        None => Ok(None),
    };
    let since_at = bound(since, names.0)?;
    let until_at = bound(until, names.1)?;
    if let (Some(s), Some(u)) = (since_at, until_at)
        && u <= s
    {
        return Err(format!(
            "{} ({u}) must be later than {} ({s})",
            names.1, names.0
        ));
    }
    Ok((since_at, until_at))
}

/// The comparison window of a trend from `SINCE..UNTIL`, each bound in the forms of [`parse_since`]
/// and counted from the same `now`. `name` is the label the errors carry (`against`, `--against`).
pub fn parse_against(
    text: &str,
    now: Timestamp,
    tz: &TimeZone,
    name: &str,
) -> Result<(Timestamp, Timestamp), String> {
    let (since, until) = text.split_once("..").ok_or_else(|| {
        format!("{name}: expected SINCE..UNTIL, for example 2026-09-01..2026-10-01")
    })?;
    let (since, until) = parse_window(Some(since), Some(until), now, tz, (name, name))?;
    match (since, until) {
        (Some(s), Some(u)) => Ok((s, u)),
        _ => Err(format!(
            "{name}: both SINCE and UNTIL are needed in SINCE..UNTIL"
        )),
    }
}

/// The start of a period of `days` days that ends at `until`, or now: the default window of the
/// unused view when no `since` is given.
pub fn window_start(
    days: u32,
    until: Option<Timestamp>,
    now: Timestamp,
    tz: &TimeZone,
) -> Result<Timestamp, String> {
    parse_since(&format!("{days}d"), until.unwrap_or(now), tz)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Timestamp {
        "2026-10-10T12:00:00Z".parse().unwrap()
    }

    #[test]
    fn against_takes_two_bounds() {
        let (s, u) =
            parse_against("2026-09-01..2026-10-01", now(), &TimeZone::UTC, "against").unwrap();
        assert_eq!(s.to_string(), "2026-09-01T00:00:00Z");
        assert_eq!(u.to_string(), "2026-10-01T00:00:00Z");
        let (s, u) = parse_against("60d..30d", now(), &TimeZone::UTC, "against").unwrap();
        assert!(s < u);
    }

    #[test]
    fn a_malformed_against_is_an_error_with_its_name() {
        for bad in [
            "",
            "2026-09-01",
            "..2026-10-01",
            "2026-09-01..",
            "x..y",
            "30d..60d",
        ] {
            let err = parse_against(bad, now(), &TimeZone::UTC, "--against").unwrap_err();
            assert!(err.starts_with("--against"), "{bad}: {err}");
        }
    }

    #[test]
    fn durations_dates_and_instants() {
        assert_eq!(
            parse_since("30d", now(), &TimeZone::UTC)
                .unwrap()
                .to_string(),
            "2026-09-10T12:00:00Z"
        );
        assert_eq!(
            parse_since("12h", now(), &TimeZone::UTC)
                .unwrap()
                .to_string(),
            "2026-10-10T00:00:00Z"
        );
        assert_eq!(
            parse_since("2026-10-01", now(), &TimeZone::UTC)
                .unwrap()
                .to_string(),
            "2026-10-01T00:00:00Z"
        );
        assert_eq!(
            parse_since("2026-10-01T08:30:00Z", now(), &TimeZone::UTC)
                .unwrap()
                .to_string(),
            "2026-10-01T08:30:00Z"
        );
    }

    #[test]
    fn garbage_is_rejected_with_a_hint() {
        assert!(
            parse_since("soon", now(), &TimeZone::UTC)
                .unwrap_err()
                .contains("30d")
        );
        assert!(parse_since("d", now(), &TimeZone::UTC).is_err());
    }

    #[test]
    fn a_window_has_two_bounds_that_must_be_ordered() {
        let w = parse_window(
            Some("2d"),
            Some("1d"),
            now(),
            &TimeZone::UTC,
            ("since", "until"),
        )
        .unwrap();
        assert_eq!(
            (w.0.unwrap().to_string(), w.1.unwrap().to_string()),
            ("2026-10-08T12:00:00Z".into(), "2026-10-09T12:00:00Z".into())
        );
        assert_eq!(
            parse_window(None, Some(" "), now(), &TimeZone::UTC, ("since", "until")).unwrap(),
            (None, None)
        );
        let err = parse_window(
            Some("2026-10-02"),
            Some("2026-10-01"),
            now(),
            &TimeZone::UTC,
            ("--since", "--until"),
        )
        .unwrap_err();
        assert!(
            err.starts_with("--until (") && err.contains("--since"),
            "{err}"
        );
    }

    #[test]
    fn a_window_error_names_the_bound() {
        let err = parse_window(
            Some("soon"),
            None,
            now(),
            &TimeZone::UTC,
            ("--since", "--until"),
        )
        .unwrap_err();
        assert!(err.starts_with("--since: cannot parse"), "{err}");
        let err = parse_window(
            None,
            Some("soon"),
            now(),
            &TimeZone::UTC,
            ("since", "until"),
        )
        .unwrap_err();
        assert!(err.starts_with("until: cannot parse"), "{err}");
    }

    #[test]
    fn the_default_window_ends_at_until_or_now() {
        let until: Timestamp = "2026-01-20T00:00:00Z".parse().unwrap();
        assert_eq!(
            window_start(30, Some(until), now(), &TimeZone::UTC)
                .unwrap()
                .to_string(),
            "2025-12-21T00:00:00Z"
        );
        assert_eq!(
            window_start(30, None, now(), &TimeZone::UTC)
                .unwrap()
                .to_string(),
            "2026-09-10T12:00:00Z"
        );
    }

    fn zone(name: &str) -> TimeZone {
        TimeZone::get(name).unwrap()
    }

    fn at(text: &str, now: &str, tz: &str) -> String {
        parse_since(text, now.parse().unwrap(), &zone(tz))
            .unwrap()
            .to_string()
    }

    #[test]
    fn a_date_is_midnight_of_the_zone_and_an_instant_stays() {
        let now = "2026-10-10T12:00:00Z";
        assert_eq!(
            at("2026-10-01", now, "Europe/Zurich"),
            "2026-09-30T22:00:00Z"
        );
        assert_eq!(
            at("2026-10-01", now, "America/New_York"),
            "2026-10-01T04:00:00Z"
        );
        assert_eq!(
            at("2026-10-01T00:00:00Z", now, "Europe/Zurich"),
            "2026-10-01T00:00:00Z"
        );
        assert_eq!(
            at("2026-10-01T00:00:00+05:00", now, "Europe/Zurich"),
            "2026-09-30T19:00:00Z"
        );
    }

    #[test]
    fn until_and_against_read_dates_in_the_zone() {
        let tz = zone("Europe/Zurich");
        let (_, until) =
            parse_window(None, Some("2026-10-01"), now(), &tz, ("since", "until")).unwrap();
        assert_eq!(until.unwrap().to_string(), "2026-09-30T22:00:00Z");
        let (s, u) = parse_against("2026-09-01..2026-10-01", now(), &tz, "against").unwrap();
        assert_eq!(
            (s.to_string(), u.to_string()),
            ("2026-08-31T22:00:00Z".into(), "2026-09-30T22:00:00Z".into())
        );
    }

    #[test]
    fn a_day_has_23_or_25_hours_at_a_change_of_summer_time() {
        let tz = zone("Europe/Zurich");
        for (day, next, hours) in [
            ("2026-03-29", "2026-03-30", 23),
            ("2026-10-25", "2026-10-26", 25),
        ] {
            let (s, u) =
                parse_window(Some(day), Some(next), now(), &tz, ("since", "until")).unwrap();
            assert_eq!(
                u.unwrap().as_second() - s.unwrap().as_second(),
                hours * 3600,
                "{day}"
            );
        }
    }

    #[test]
    fn days_keep_the_clock_time_across_summer_time_and_hours_are_elapsed() {
        // 12:00 in Zurich is 11:00Z in winter and 10:00Z in summer.
        let summer = "2026-04-01T10:00:00Z";
        assert_eq!(at("7d", summer, "Europe/Zurich"), "2026-03-25T11:00:00Z");
        assert_eq!(at("1w", summer, "Europe/Zurich"), "2026-03-25T11:00:00Z");
        assert_eq!(at("168h", summer, "Europe/Zurich"), "2026-03-25T10:00:00Z");
    }

    #[test]
    fn a_skipped_midnight_is_the_first_instant_of_the_date() {
        // Santiago goes from 24:00 straight to 01:00 on 2026-09-06 (UTC-4 to UTC-3).
        assert_eq!(
            at("2026-09-06", "2026-10-10T12:00:00Z", "America/Santiago"),
            "2026-09-06T04:00:00Z"
        );
    }
}
