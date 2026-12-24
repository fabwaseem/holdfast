// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! A made-up backup to look around in. Files and history are generated inside
//! Holdfast's own data folder.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use rustic_core::jiff::{ToSpan, Zoned};

use crate::core::engine::{self, Job};
use crate::core::fault::Res;
use crate::core::guard::Access;
use crate::core::model::*;
use crate::db::PlanState;
use crate::secrets::Kind;
use crate::service::{Service, now};

const PASSWORD: &str = "sample-only-not-secret";

fn put(root: &Path, name: &str, text: impl AsRef<[u8]>) -> Res<()> {
    let p = root.join(name);
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    fs::write(p, text)?;
    Ok(())
}

fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x.to_le_bytes()[0]
        })
        .collect()
}

/// Enough of a picture file to be taken for one.
fn picture(seed: u64, len: usize) -> Vec<u8> {
    let mut b = noise(seed, len);
    b[..12].copy_from_slice(b"\xFF\xD8\xFF\xE0\0\x10JFIF\0\x01");
    b[len - 2..].copy_from_slice(b"\xFF\xD9");
    b
}

fn day_zero(root: &Path) -> Res<()> {
    for (i, n) in ["Gas and electricity", "Water", "Council tax", "House insurance", "Car insurance"].iter().enumerate() {
        put(root, &format!("Letters/{n}.txt"), format!("{n}\n\nReference {}\nPaid by direct debit.\n", 40_213 + i * 77))?;
    }
    put(root, "Recipes/Lentil soup.txt", "Lentil soup\n\n250 g red lentils\n1 onion\n2 carrots\n1 litre stock\n\nSimmer for 25 minutes.\n")?;
    put(root, "Recipes/Flatbread.txt", "Flatbread\n\n300 g flour\n1 tsp salt\n180 ml water\n\nRest for 30 minutes, then fry in a dry pan.\n")?;
    put(root, "Family/Phone numbers.csv", "Name,Number\nSurgery,01632 960112\nSchool office,01632 960148\n")?;
    for i in 1..=8 {
        put(root, &format!("Photos/2026-09 Coast walk/IMG_{:04}.jpg", 1200 + i), picture(i, 60_000 + usize::try_from(i).unwrap_or(0) * 9_000))?;
    }
    Ok(())
}

/// About three months of history with a holiday gap and one locked file.
pub fn create(svc: &Arc<Service>) -> Res<String> {
    let id = format!("sample{:x}", now());
    let home = svc.data_dir.join("sample").join(&id);
    let src = home.join("Sample documents");
    day_zero(&src)?;
    let mut plan = Plan {
        id: id.clone(),
        name: "Sample documents".into(),
        sources: vec![src.display().to_string()],
        target: Target::Drive { path: home.join("Sample backup").display().to_string(), volume_serial: None, volume_label: None },
        schedule: Schedule { every: Every::Manual, at_minute: 780, weekday: 1, on_connect: false, catch_up: true },
        excludes: Excludes::default(),
        keep: KeepRules { last: 5, daily: 7, weekly: 6, monthly: 6, yearly: 2 },
        trial_every_days: 7,
        pause_on_battery: false,
        pause_on_metered: false,
        created: now(),
        repo_id: String::new(),
    };
    svc.secrets.set(&id, Kind::Password, PASSWORD)?;
    plan.repo_id = svc.with_reach(&plan, engine::init)?;

    let today = Zoned::now();
    let mut history: Vec<SnapInfo> = Vec::new();
    let mut last = None;
    for back in (0..92_i64).rev() {
        let step = u64::try_from(91 - back).unwrap_or_default();
        // Nobody was home for twelve days.
        if (38..50).contains(&back) || (back > 14 && step % 3 != 0) {
            continue;
        }
        put(&src, "Diary.txt", (0..=step).map(|d| format!("Day {}. {}\n", d + 1, ["Rain.", "Fixed the gate.", "Wrote to the bank.", "Long walk."][usize::try_from(d % 4).unwrap_or(0)])).collect::<String>())?;
        match step {
            18 => put(&src, "Recipes/Lentil soup.txt", "Lentil soup\n\n300 g red lentils\n1 onion\n2 carrots\n1 tsp cumin\n1 litre stock\n\nSimmer for 25 minutes. Add lemon at the end.\n")?,
            21..=33 => put(&src, &format!("Photos/2026-10 Garden/IMG_{:04}.jpg", 1300 + step), picture(step, 110_000))?,
            // Two quiet accidents: a letter emptied by a crash, and a picture
            // whose copying was cut short.
            81 => put(&src, "Letters/House insurance.txt", [0; 61])?,
            87 => {
                let mut b = picture(3, 87_000);
                b[31_000..].fill(0);
                put(&src, "Photos/2026-09 Coast walk/IMG_1203.jpg", b)?;
            }
            60 => fs::remove_file(src.join("Letters/Water.txt"))?,
            70..=84 => put(&src, &format!("Photos/2026-12 Winter market/IMG_{:04}.jpg", 1400 + step), picture(step, 130_000))?,
            _ => {}
        }
        let when = today.checked_sub(back.days()).ok().filter(|_| back > 0);
        let job = Job::new();
        // One evening the diary was open in another program.
        let lock = (step == 80).then(|| exclusive(&src.join("Family/Phone numbers.csv"))).transpose()?;
        let report = svc.with_reach(&plan, |r| {
            let repo = engine::open(r, &job, Access::Append, None)?;
            engine::backup_at(repo, &plan, None, &job, &history, when)
        })?;
        drop(lock);
        history.push(report.snapshot.clone());
        svc.db.sync_snapshots(&id, &history, Some(&report.snapshot))?;
        last = Some(report);
    }
    let state = PlanState {
        last_good: Some(now()),
        last_attempt: Some(now()),
        last_outcome: last.as_ref().map(|r| r.outcome),
        password_checked: Some(now()),
        sample: true,
        ..Default::default()
    };
    svc.db.add_plan(&plan, &state)?;
    for s in history.iter().rev().take(40).rev() {
        let run = svc.db.start_run(&id, "backup", "onTime", s.time)?;
        let outcome = if s.missed == 0 { Outcome::Complete } else { Outcome::Partial };
        let issues: Vec<Issue> = (s.missed > 0)
            .then(|| Issue { path: src.join("Family").join("Phone numbers.csv").display().to_string(), kind: IssueKind::Locked, detail: "Open in another program.".into() })
            .into_iter()
            .collect();
        let summary = serde_json::json!({ "snapshot": s, "outcome": outcome, "missedTotal": s.missed, "notesTotal": 0, "onlineSkipped": 0, "unusual": null, "seconds": 2.1 });
        svc.db.finish_run(run, s.time + 2100, outcome, &summary, &issues)?;
    }
    svc.submit(&id, crate::service::Work::Look, "automatic")?;
    svc.submit(&id, crate::service::Work::Trial(false), "automatic")?;
    svc.changed(Some(&id));
    Ok(id)
}

#[cfg(windows)]
fn exclusive(p: &Path) -> Res<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // Changing the file first, or the unchanged copy is reused unread.
    fs::write(p, "Name,Number\nSurgery,01632 960112\nSchool office,01632 960148\nPlumber,01632 960177\n")?;
    Ok(fs::OpenOptions::new().read(true).write(true).share_mode(0).open(p)?)
}

#[cfg(not(windows))]
fn exclusive(p: &Path) -> Res<fs::File> {
    Ok(fs::File::open(p)?)
}
