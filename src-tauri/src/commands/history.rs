// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Running jobs and looking through history.

use rustic_core::jiff::tz::TimeZone;
use serde::Serialize;

use super::{Svc, off};
use crate::core::browse::{self, Entry, Found, Version};
use crate::core::compare::{self, Changes, FileDiff};
use crate::core::engine::{self, CleanEstimate, Job};
use crate::core::fault::{Fault, FaultKind, Res};
use crate::core::guard::Access;
use crate::core::model::{KeepRules, SnapInfo};
use crate::core::restore::RestoreRequest;
use crate::core::retention::{self, Verdict};
use crate::db::Run;
use crate::core::rescue;
use crate::core::sound::Health;
use crate::core::trial;
use crate::kit;
use crate::service::{RescueJob, RestoreJob, Work, now};

#[tauri::command]
pub async fn run_backup(svc: Svc<'_>, id: String) -> Res<u64> {
    off(&svc, move |s| {
        if s.db.plan(&id)?.0.sources.is_empty() {
            return Err(Fault::new(FaultKind::Invalid, "This backup was opened for restoring only.", "Add folders under Setup to start backing up to it."));
        }
        s.submit(&id, Work::Backup, "asked")
    })
    .await
}

#[tauri::command]
pub async fn run_trial(svc: Svc<'_>, id: String, all: bool) -> Res<u64> {
    off(&svc, move |s| s.submit(&id, Work::Trial(all), "asked")).await
}

#[tauri::command]
pub async fn run_check(svc: Svc<'_>, id: String, percent: u8) -> Res<u64> {
    off(&svc, move |s| s.submit(&id, Work::Check(percent.min(100)), "asked")).await
}

#[tauri::command]
pub async fn run_restore(svc: Svc<'_>, id: String, request: RestoreRequest) -> Res<u64> {
    off(&svc, move |s| {
        if let Some(d) = &request.destination {
            super::absolute(&d.to_string_lossy())?;
        }
        s.submit(&id, Work::Restore(Box::new(RestoreJob(request))), "asked")
    })
    .await
}

#[tauri::command]
pub fn cancel_job(svc: Svc<'_>, job: u64) {
    svc.cancel(job);
}

#[tauri::command]
pub fn pause_job(svc: Svc<'_>, job: u64, on: bool) {
    svc.pause(job, on);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    snapshots: Vec<SnapInfo>,
    /// On record but not at the backup location when last looked.
    missing: usize,
}

#[tauri::command]
pub async fn history(svc: Svc<'_>, id: String) -> Res<History> {
    off(&svc, move |s| {
        let (snapshots, missing) = s.db.snapshots(&id)?;
        Ok(History { snapshots, missing })
    })
    .await
}

#[tauri::command]
pub async fn refresh_history(svc: Svc<'_>, id: String) -> Res<()> {
    off(&svc, move |s| s.refresh(&id)).await
}

/// The user says they removed those snapshots themselves.
#[tauri::command]
pub async fn accept_missing(svc: Svc<'_>, id: String) -> Res<()> {
    off(&svc, move |s| {
        s.refresh(&id)?;
        s.db.forget_missing(&id)?;
        s.changed(Some(&id));
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn log_entries(svc: Svc<'_>, id: String, before: Option<i64>) -> Res<Vec<Run>> {
    off(&svc, move |s| s.db.runs(&id, 100, before)).await
}

#[tauri::command]
pub async fn log_issues(svc: Svc<'_>, run: i64) -> Res<serde_json::Value> {
    off(&svc, move |s| s.db.run_issues(run)).await
}

#[tauri::command]
pub async fn starting_folder(svc: Svc<'_>, id: String, snapshot: String) -> Res<Vec<String>> {
    off(&svc, move |s| browse::starting_path(&*s.session(&id)?, &snapshot)).await
}

#[tauri::command]
pub async fn list_folder(svc: Svc<'_>, id: String, snapshot: String, path: Vec<String>) -> Res<Vec<Entry>> {
    off(&svc, move |s| browse::list(&*s.session(&id)?, &snapshot, &path)).await
}

#[derive(Default)]
pub struct Searching(parking_lot::Mutex<Option<Job>>);

/// Searches every snapshot. A new search stops the one before.
#[tauri::command]
pub async fn search_files(svc: Svc<'_>, running: tauri::State<'_, Searching>, id: String, query: String) -> Res<Found> {
    let job = Job::new();
    if let Some(old) = running.0.lock().replace(job.clone()) {
        old.control.cancel();
    }
    off(&svc, move |s| browse::search(&*s.session(&id)?, &job, &s.timeline(&id)?, &query)).await
}

/// Files that disappeared, for someone who doesn't know what to search for.
#[tauri::command]
pub async fn lost_files(svc: Svc<'_>, running: tauri::State<'_, Searching>, id: String) -> Res<Found> {
    let job = Job::new();
    if let Some(old) = running.0.lock().replace(job.clone()) {
        old.control.cancel();
    }
    off(&svc, move |s| {
        let still = |p: &[String]| trial::original_of(p).is_some_and(|p| std::fs::symlink_metadata(p).is_ok());
        browse::lost(&*s.session(&id)?, &job, &s.same_line(&id)?, &still)
    })
    .await
}

/// A page about how well the backup is tested, to print or hand over.
#[tauri::command]
pub async fn proof_report(svc: Svc<'_>, id: String) -> Res<String> {
    off(&svc, move |s| {
        let (plan, state) = s.db.plan(&id)?;
        let since = now() - 30 * 86_400_000;
        let runs: Vec<Run> = s.db.runs(&id, 2000, None)?.into_iter().filter(|r| r.started >= since).collect();
        let snaps = s.db.snapshots(&id)?.0;
        Ok(kit::proof_page(&plan, &state, &s.place(&plan.target), &runs, snaps.last(), now()))
    })
    .await
}

#[tauri::command]
pub async fn run_look(svc: Svc<'_>, id: String) -> Res<u64> {
    off(&svc, move |s| s.submit(&id, Work::Look, "asked")).await
}

/// Damaged files, as last found.
#[tauri::command]
pub async fn damage_report(svc: Svc<'_>, id: String) -> Res<Option<rescue::Report>> {
    off(&svc, move |s| s.db.damage(&id)).await
}

/// Someone knows these files and calls them fine.
#[tauri::command]
pub async fn dismiss_damage(svc: Svc<'_>, id: String, paths: Vec<Vec<String>>) -> Res<()> {
    off(&svc, move |s| {
        let Some(mut report) = s.db.damage(&id)? else { return Ok(()) };
        let (gone, stay): (Vec<_>, Vec<_>) = report.items.into_iter().partition(|h| paths.contains(&h.path));
        let keys: Vec<_> = gone.iter().map(|h| (rescue::dismissal(h), Health::Fine)).collect();
        s.db.save_judged(&id, &keys)?;
        report.total = report.total.saturating_sub(gone.len() as u64);
        report.items = stay;
        s.db.save_damage(&id, &report)?;
        s.changed(Some(&id));
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn run_rescue(svc: Svc<'_>, id: String, request: rescue::RescueRequest) -> Res<u64> {
    off(&svc, move |s| {
        if let Some(d) = &request.destination {
            super::absolute(&d.to_string_lossy())?;
        }
        if request.picks.is_empty() {
            return Err(Fault::new(FaultKind::Invalid, "No files are chosen.", "Tick the files to bring back."));
        }
        s.submit(&id, Work::Rescue(Box::new(RescueJob(request))), "asked")
    })
    .await
}

#[tauri::command]
pub async fn file_versions(svc: Svc<'_>, id: String, path: Vec<String>) -> Res<Vec<Version>> {
    off(&svc, move |s| browse::versions(&*s.session(&id)?, &Job::new(), &s.timeline(&id)?, &path)).await
}

#[tauri::command]
pub async fn compare_snapshots(svc: Svc<'_>, id: String, older: String, newer: String) -> Res<Changes> {
    off(&svc, move |s| compare::snapshots(&*s.session(&id)?, &Job::new(), &older, &newer)).await
}

#[tauri::command]
pub async fn compare_file(svc: Svc<'_>, id: String, path: Vec<String>, older: String, newer: String) -> Res<FileDiff> {
    off(&svc, move |s| compare::file(&*s.session(&id)?, &path, &older, &newer)).await
}

#[tauri::command]
pub async fn preview_keep(svc: Svc<'_>, id: String, rules: KeepRules) -> Res<Vec<Verdict>> {
    off(&svc, move |s| Ok(retention::preview(&s.db.snapshots(&id)?.0, rules, &TimeZone::system()))).await
}

/// Slower than the preview: reads the repository's index.
#[tauri::command]
pub async fn estimate_clean(svc: Svc<'_>, id: String, rules: KeepRules) -> Res<CleanEstimate> {
    off(&svc, move |s| {
        let (plan, _) = s.db.plan(&id)?;
        let remove = retention::to_remove(&retention::preview(&s.db.snapshots(&id)?.0, rules, &TimeZone::system()));
        s.with_reach(&plan, |r| engine::estimate_clean(&engine::open(r, &Job::new(), Access::Read, Some(&plan.repo_id))?, &remove, s.room(&plan)))
    })
    .await
}

/// Removes snapshots after the user has confirmed the exact list they saw.
#[tauri::command]
pub async fn clean_up(svc: Svc<'_>, id: String, rules: KeepRules, confirmed: Vec<String>) -> Res<u64> {
    off(&svc, move |s| {
        let (snaps, missing) = s.db.snapshots(&id)?;
        if missing > 0 {
            return Err(Fault::new(FaultKind::Refused, "Some snapshots on record can't be seen right now.", "Refresh the history first."));
        }
        let mut now = retention::to_remove(&retention::preview(&snaps, rules, &TimeZone::system()));
        let mut seen = confirmed;
        now.sort();
        seen.sort();
        if now != seen || now.is_empty() {
            return Err(Fault::new(FaultKind::Refused, "The list changed since you looked at it, so nothing was removed.", "Check the preview again."));
        }
        s.submit(&id, Work::Clean(now), "asked")
    })
    .await
}

#[tauri::command]
pub async fn accept_unusual(svc: Svc<'_>, id: String) -> Res<()> {
    off(&svc, move |s| {
        s.db.change_state(&id, |st| {
            st.unusual = None;
            st.alarm = None;
        })?;
        s.changed(Some(&id));
        Ok(())
    })
    .await
}
