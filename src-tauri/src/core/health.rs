// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! One honest sentence about each backup.

use serde::Serialize;

use super::model::{Outcome, Schedule};
use super::schedule::patience;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Good,
    Waiting,
    Attention,
    Trouble,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Concern {
    /// Files are being scrambled at this moment.
    Alarm,
    Damaged,
    TrialFailed,
    NeverRan,
    Failed,
    Overdue,
    Unusual,
    /// Originals that no longer hold what their names say.
    FilesDamaged,
    Incomplete,
    TrialOverdue,
    TargetAway,
}

#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub now: i64,
    pub created: i64,
    pub last_good: Option<i64>,
    pub last_outcome: Option<Outcome>,
    pub failures: u32,
    pub damaged: bool,
    pub trial_failed: bool,
    pub last_trial: Option<i64>,
    pub trial_every_days: u32,
    pub unusual: bool,
    pub alarm: bool,
    pub files_damaged: bool,
    pub target_here: Option<bool>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub level: Level,
    /// Most serious first.
    pub concerns: Vec<Concern>,
}

const DAY: i64 = 86_400_000;

pub fn judge(f: &Facts, s: &Schedule) -> Health {
    let mut c = Vec::new();
    let mut level = Level::Good;
    let mut raise = |concern, l: Level| {
        c.push(concern);
        level = level.max(l);
    };
    if f.alarm {
        raise(Concern::Alarm, Level::Trouble);
    }
    if f.damaged {
        raise(Concern::Damaged, Level::Trouble);
    }
    if f.trial_failed {
        raise(Concern::TrialFailed, Level::Trouble);
    }
    if f.failures > 0 {
        // One failure may be a loose cable. Three in a row is a problem.
        raise(Concern::Failed, if f.failures >= 3 || f.last_good.is_none() { Level::Trouble } else { Level::Attention });
    }
    match f.last_good {
        None => raise(Concern::NeverRan, Level::Attention),
        Some(t) => {
            if let Some(p) = patience(s)
                && f.now - t > p
            {
                raise(Concern::Overdue, if f.now - t > 3 * p { Level::Trouble } else { Level::Attention });
            }
        }
    }
    if f.unusual {
        raise(Concern::Unusual, Level::Attention);
    }
    if f.files_damaged {
        raise(Concern::FilesDamaged, Level::Attention);
    }
    if f.last_outcome == Some(Outcome::Partial) {
        raise(Concern::Incomplete, Level::Attention);
    }
    if f.trial_every_days > 0
        && f.last_good.is_some()
        && f.now - f.last_trial.unwrap_or(f.created) > (i64::from(f.trial_every_days) * 2 + 7) * DAY
    {
        raise(Concern::TrialOverdue, Level::Attention);
    }
    if f.target_here == Some(false) {
        raise(Concern::TargetAway, Level::Waiting);
    }
    Health { level, concerns: c }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::Every;

    fn daily() -> Schedule {
        Schedule { every: Every::Day, at_minute: 0, weekday: 1, on_connect: false, catch_up: true }
    }
    fn fine() -> Facts {
        Facts { now: 100 * DAY, last_good: Some(100 * DAY - 1000), last_outcome: Some(Outcome::Complete), last_trial: Some(99 * DAY), trial_every_days: 7, ..Default::default() }
    }

    #[test]
    fn good_means_good() {
        assert_eq!(judge(&fine(), &daily()), Health { level: Level::Good, concerns: vec![] });
    }

    #[test]
    fn a_partial_backup_is_never_good() {
        let h = judge(&Facts { last_outcome: Some(Outcome::Partial), ..fine() }, &daily());
        assert_eq!((h.level, h.concerns[0]), (Level::Attention, Concern::Incomplete));
    }

    #[test]
    fn damage_outranks_everything() {
        let h = judge(&Facts { damaged: true, last_outcome: Some(Outcome::Partial), ..fine() }, &daily());
        assert_eq!((h.level, h.concerns[0]), (Level::Trouble, Concern::Damaged));
    }

    #[test]
    fn an_unplugged_drive_is_calm_until_the_backup_is_old() {
        let h = judge(&Facts { target_here: Some(false), ..fine() }, &daily());
        assert_eq!(h.level, Level::Waiting);
        let h = judge(&Facts { target_here: Some(false), last_good: Some(90 * DAY), ..fine() }, &daily());
        assert_eq!(h.level, Level::Trouble);
    }
}
