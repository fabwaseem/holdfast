// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Which snapshots to keep. Always shown before anything is removed.

use rustic_core::jiff::{Timestamp, tz::TimeZone};
use serde::Serialize;

use super::model::{KeepRules, SnapInfo};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    pub id: String,
    pub time: i64,
    pub keep: bool,
    pub reasons: Vec<&'static str>,
}

/// Verdicts for this plan's own snapshots, newest first. Snapshots made by
/// other computers or programs are never considered.
pub fn preview(snaps: &[SnapInfo], rules: KeepRules, tz: &TimeZone) -> Vec<Verdict> {
    let mut own: Vec<&SnapInfo> = snaps.iter().filter(|s| s.own).collect();
    own.sort_by_key(|s| std::cmp::Reverse(s.time));

    // Only complete snapshots protect themselves by the rules' last resort.
    let last_complete = own.iter().position(|s| s.missed == 0);
    let mut last_bucket = [None::<(i32, i32)>; 4];
    let mut left = [rules.daily, rules.weekly, rules.monthly, rules.yearly];
    const NAMES: [&str; 4] = ["daily", "weekly", "monthly", "yearly"];

    own.iter()
        .enumerate()
        .map(|(i, s)| {
            let mut reasons = Vec::new();
            if i == 0 {
                reasons.push("newest");
            }
            if last_complete == Some(i) {
                reasons.push("lastComplete");
            }
            if i < usize::from(rules.last) {
                reasons.push("last");
            }
            if let Ok(t) = Timestamp::from_millisecond(s.time) {
                let z = t.to_zoned(tz.clone());
                let week = z.date().iso_week_date();
                let buckets = [
                    (i32::from(z.year()), i32::from(z.day_of_year())),
                    (i32::from(week.year()), i32::from(week.week())),
                    (i32::from(z.year()), i32::from(z.month())),
                    (i32::from(z.year()), 0),
                ];
                for k in 0..4 {
                    // The newest snapshot of each period stands for it.
                    if last_bucket[k] != Some(buckets[k]) {
                        last_bucket[k] = Some(buckets[k]);
                        if left[k] > 0 {
                            left[k] -= 1;
                            reasons.push(NAMES[k]);
                        }
                    }
                }
            } else {
                reasons.push("unreadableDate");
            }
            Verdict { id: s.id.clone(), time: s.time, keep: !reasons.is_empty(), reasons }
        })
        .collect()
}

pub fn to_remove(verdicts: &[Verdict]) -> Vec<String> {
    verdicts.iter().filter(|v| !v.keep).map(|v| v.id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;

    fn snap(day: i64, hour: i64, missed: u64, own: bool) -> SnapInfo {
        SnapInfo {
            id: format!("{day}-{hour}"), time: 1_790_000_000_000 / DAY * DAY + day * DAY + hour * 3_600_000,
            host: String::new(), name: String::new(), paths: vec![], files: 1, bytes: 1, new: 0,
            changed: 0, removed: 0, added_bytes: 0, missed, own,
        }
    }
    fn rules(last: u16, daily: u16, weekly: u16, monthly: u16, yearly: u16) -> KeepRules {
        KeepRules { last, daily, weekly, monthly, yearly }
    }

    #[test]
    fn keeps_the_newest_of_each_day() {
        let s: Vec<_> = (0..5).flat_map(|d| [snap(d, 9, 0, true), snap(d, 17, 0, true)]).collect();
        let v = preview(&s, rules(0, 3, 0, 0, 0), &TimeZone::UTC);
        let kept: Vec<_> = v.iter().filter(|v| v.keep).map(|v| v.id.as_str()).collect();
        assert_eq!(kept, ["4-17", "3-17", "2-17"]);
    }

    #[test]
    fn rules_of_zero_still_keep_the_newest_and_the_last_complete() {
        let s = [snap(0, 9, 0, true), snap(1, 9, 0, true), snap(2, 9, 4, true), snap(3, 9, 1, true)];
        let v = preview(&s, rules(0, 0, 0, 0, 0), &TimeZone::UTC);
        assert_eq!(to_remove(&v), ["2-9", "0-9"]);
    }

    #[test]
    fn other_peoples_snapshots_are_never_listed() {
        let s = [snap(0, 9, 0, false), snap(1, 9, 0, true)];
        assert_eq!(preview(&s, rules(0, 0, 0, 0, 0), &TimeZone::UTC).len(), 1);
    }

    #[test]
    fn long_history_thins_out() {
        let s: Vec<_> = (0..800).map(|d| snap(d, 12, 0, true)).collect();
        let v = preview(&s, KeepRules::default(), &TimeZone::UTC);
        let kept = v.iter().filter(|v| v.keep).count();
        assert!((25..=40).contains(&kept), "{kept}");
    }
}
