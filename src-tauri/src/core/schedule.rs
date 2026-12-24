// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! When the next backup is due. Pure functions of time, so every edge can be
//! tested.

use rustic_core::jiff::{Timestamp, ToSpan, Zoned, civil::Weekday, tz::TimeZone};
use serde::Serialize;

use super::model::{Every, Schedule};

const HOUR: i64 = 3_600_000;
/// A backup this late counts as missed rather than on time.
const GRACE: i64 = 20 * 60_000;

#[derive(Debug, Clone, Default)]
pub struct Past {
    pub created: i64,
    /// Start of the last run that produced a snapshot.
    pub last_good: Option<i64>,
    pub last_attempt: Option<i64>,
    pub failures: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    First,
    OnTime,
    CatchUp,
    Retry,
    Connected,
}

fn zoned(ms: i64, tz: &TimeZone) -> Option<Zoned> {
    Timestamp::from_millisecond(ms).ok().map(|t| t.to_zoned(tz.clone()))
}

fn weekday(n: i8) -> Weekday {
    Weekday::from_monday_one_offset(n).unwrap_or(Weekday::Monday)
}

/// The planned time on a given day. Handles clock changes through jiff.
fn slot_on(day: &Zoned, minute: u16) -> Option<Zoned> {
    let minute = minute.min(1439);
    #[allow(clippy::cast_possible_truncation)]
    let (h, m) = ((minute / 60) as i8, (minute % 60) as i8);
    day.date().at(h, m, 0, 0).to_zoned(day.time_zone().clone()).ok()
}

/// Latest planned time at or before `now`.
pub fn last_slot(s: &Schedule, now: i64, tz: &TimeZone) -> Option<i64> {
    let z = zoned(now, tz)?;
    match s.every {
        Every::Manual => None,
        Every::Hour => Some(now - now.rem_euclid(HOUR)),
        Every::Day | Every::Week => (0..=8).find_map(|back| {
            let day = z.checked_sub(back.days()).ok()?;
            if s.every == Every::Week && day.weekday() != weekday(s.weekday) {
                return None;
            }
            let t = slot_on(&day, s.at_minute)?.timestamp().as_millisecond();
            (t <= now).then_some(t)
        }),
    }
}

/// Next planned time after `now`.
pub fn next_slot(s: &Schedule, now: i64, tz: &TimeZone) -> Option<i64> {
    let z = zoned(now, tz)?;
    match s.every {
        Every::Manual => None,
        Every::Hour => Some(now - now.rem_euclid(HOUR) + HOUR),
        Every::Day | Every::Week => (0..=8).find_map(|ahead| {
            let day = z.checked_add(ahead.days()).ok()?;
            if s.every == Every::Week && day.weekday() != weekday(s.weekday) {
                return None;
            }
            let t = slot_on(&day, s.at_minute)?.timestamp().as_millisecond();
            (t > now).then_some(t)
        }),
    }
}

/// Wait after the n-th failure in a row: 5 minutes, doubling to 6 hours.
pub fn backoff(failures: u32) -> i64 {
    ((5 * 60_000_i64) << failures.saturating_sub(1).min(7)).min(6 * HOUR)
}

/// Should a backup start now?
pub fn due(s: &Schedule, past: &Past, now: i64, tz: &TimeZone, just_connected: bool) -> Option<Reason> {
    if past.failures > 0
        && let Some(at) = past.last_attempt
        && at <= now
    {
        // A failed backup on any schedule is worth another try.
        let again = now - at >= backoff(past.failures);
        return (s.every != Every::Manual && again).then_some(Reason::Retry);
    }
    if just_connected && s.on_connect && past.last_good.is_none_or(|t| now - t > HOUR / 2) {
        return Some(Reason::Connected);
    }
    let slot = last_slot(s, now, tz)?;
    // Someone who stopped the last one doesn't want it straight back.
    if past.last_attempt.is_some_and(|t| t >= slot && t <= now) {
        return None;
    }
    // Clock set back: a "last backup" in the future must not stop backups.
    let last = past.last_good.filter(|t| *t <= now + HOUR);
    let Some(last) = last else {
        return Some(Reason::First);
    };
    if last >= slot {
        return None;
    }
    if now - slot <= GRACE {
        Some(Reason::OnTime)
    } else {
        s.catch_up.then_some(Reason::CatchUp)
    }
}

/// How old the last good backup may get before it is worth a warning.
pub fn patience(s: &Schedule) -> Option<i64> {
    match s.every {
        Every::Manual if s.on_connect => Some(14 * 24 * HOUR),
        Every::Manual => None,
        Every::Hour => Some(24 * HOUR),
        Every::Day => Some(3 * 24 * HOUR),
        Every::Week => Some(15 * 24 * HOUR),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> i64 {
        s.parse::<Zoned>().unwrap().timestamp().as_millisecond()
    }
    fn berlin() -> TimeZone {
        TimeZone::get("Europe/Berlin").unwrap()
    }
    fn sched(every: Every, at_minute: u16) -> Schedule {
        Schedule { every, at_minute, weekday: 3, on_connect: false, catch_up: true }
    }
    fn good(t: i64) -> Past {
        Past { created: 0, last_good: Some(t), last_attempt: Some(t), failures: 0 }
    }

    #[test]
    fn daily_runs_once_per_day() {
        let s = sched(Every::Day, 13 * 60);
        let yesterday = at("2026-12-23T13:00:05+01:00[Europe/Berlin]");
        let noon = at("2026-12-24T12:00:00+01:00[Europe/Berlin]");
        let one = at("2026-12-24T13:00:10+01:00[Europe/Berlin]");
        assert_eq!(due(&s, &good(yesterday), noon, &berlin(), false), None);
        assert_eq!(due(&s, &good(yesterday), one, &berlin(), false), Some(Reason::OnTime));
        assert_eq!(due(&s, &good(one), one + HOUR, &berlin(), false), None);
    }

    #[test]
    fn a_missed_run_is_caught_up_only_if_wanted() {
        let mut s = sched(Every::Day, 13 * 60);
        let past = good(at("2026-12-20T13:00:00+01:00[Europe/Berlin]"));
        let now = at("2026-12-24T09:00:00+01:00[Europe/Berlin]");
        assert_eq!(due(&s, &past, now, &berlin(), false), Some(Reason::CatchUp));
        s.catch_up = false;
        assert_eq!(due(&s, &past, now, &berlin(), false), None);
    }

    #[test]
    fn weekly_lands_on_its_day() {
        let s = sched(Every::Week, 60);
        let next = next_slot(&s, at("2026-12-24T09:00:00+01:00[Europe/Berlin]"), &berlin()).unwrap();
        assert_eq!(next, at("2026-12-30T01:00:00+01:00[Europe/Berlin]"));
    }

    #[test]
    fn a_time_skipped_by_summer_time_still_happens() {
        // 02:30 doesn't exist on 29 March 2026 in Berlin.
        let s = sched(Every::Day, 150);
        let past = good(at("2026-03-28T02:30:00+01:00[Europe/Berlin]"));
        let now = at("2026-03-29T03:35:00+02:00[Europe/Berlin]");
        assert!(due(&s, &past, now, &berlin(), false).is_some());
    }

    #[test]
    fn failures_back_off_and_then_retry() {
        let s = sched(Every::Day, 0);
        let mut p = Past { created: 0, last_good: Some(0), last_attempt: Some(1_000_000), failures: 1 };
        assert_eq!(due(&s, &p, 1_000_000 + 60_000, &berlin(), false), None);
        assert_eq!(due(&s, &p, 1_000_000 + 300_000, &berlin(), false), Some(Reason::Retry));
        p.failures = 30;
        assert_eq!(backoff(p.failures), 6 * HOUR);
    }

    #[test]
    fn a_clock_set_back_does_not_stop_backups() {
        let s = sched(Every::Day, 0);
        let now = at("2026-12-24T09:00:00+01:00[Europe/Berlin]");
        assert!(due(&s, &good(now + 400 * 24 * HOUR), now, &berlin(), false).is_some());
    }

    #[test]
    fn plugging_in_a_drive_runs_even_a_manual_plan() {
        let mut s = sched(Every::Manual, 0);
        s.on_connect = true;
        let p = good(0);
        assert_eq!(due(&s, &p, 10 * HOUR, &berlin(), true), Some(Reason::Connected));
        assert_eq!(due(&s, &p, 10 * HOUR, &berlin(), false), None);
    }
}
