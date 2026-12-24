// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Notices when far more files changed than people normally change in a day.
//! Ransomware rewrites or renames nearly everything, and so do a few innocent
//! things, so this raises a question and pauses clean-up. It never blocks a
//! backup.

use super::model::{SnapInfo, Unusual};

const MIN_FILES: u64 = 20;
const SHARE: f64 = 0.4;

pub fn assess(now: &SnapInfo, before: Option<u64>, added: u64, added_packed: u64) -> Option<Unusual> {
    let before = before.filter(|b| *b >= MIN_FILES)?;
    let touched = now.changed + now.removed;
    #[allow(clippy::cast_precision_loss)]
    let share = touched as f64 / before as f64;
    if share < SHARE {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let percent = (share * 100.0).round().min(100.0) as u8;
    #[allow(clippy::cast_precision_loss)]
    let looks_scrambled = added > 64 * 1024 && added_packed as f64 > added as f64 * 0.98;
    Some(Unusual { changed: now.changed, removed: now.removed, before, percent, looks_scrambled })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(changed: u64, removed: u64) -> SnapInfo {
        SnapInfo {
            id: String::new(), time: 0, host: String::new(), name: String::new(), paths: vec![],
            files: 0, bytes: 0, new: 0, changed, removed, added_bytes: 0, missed: 0, own: true,
        }
    }

    #[test]
    fn ordinary_days_and_first_backups_are_quiet() {
        assert_eq!(assess(&snap(30, 5), Some(1000), 0, 0), None);
        assert_eq!(assess(&snap(1000, 0), None, 0, 0), None);
        assert_eq!(assess(&snap(5, 0), Some(6), 0, 0), None);
    }

    #[test]
    fn renaming_everything_counts_as_removed_and_is_caught() {
        let u = assess(&snap(0, 990), Some(1000), 1_000_000, 1_000_100).unwrap();
        assert_eq!(u.percent, 99);
        assert!(u.looks_scrambled);
    }
}
