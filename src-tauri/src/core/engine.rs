// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Opening, creating, backing up, checking and cleaning a repository.

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Instant;

use rustic_core::repofile::SnapshotFile;
use rustic_core::{
    BackupOptions, CheckOptions, ConfigOptions, Credentials, KeyOptions, LocalSource,
    LocalSourceFilterOptions, LocalSourceSaveOptions, OpenStatus, ParentOptions, PruneOptions,
    ReadSubsetOption, Repository, RepositoryBackends, RepositoryOptions, SnapshotGroupCriterion,
    SnapshotOptions,
};
use serde::{Deserialize, Serialize};

use super::place::same_or_inside;
use super::control::{Bars, Control, Meter};
use super::exclude;
use super::fault::{Fault, FaultKind, Res, contain};
use super::guard::{Access, Guard};
use super::model::{BackupReport, IssueKind, Outcome, Plan, SnapInfo, Target};
use super::source::{HonestSource, IssueLog};
use super::target::{self, Volume};
use super::unusual;

pub type Repo = Repository<OpenStatus>;
pub type FullRepo = Repository<rustic_core::IndexedFullStatus>;

/// Everything one job shares with the outside world.
#[derive(Debug, Clone)]
pub struct Job {
    pub control: Arc<Control>,
    pub meter: Arc<Meter>,
    pub issues: Arc<IssueLog>,
}

impl Job {
    pub fn new() -> Self {
        Self { control: Control::new(), meter: Meter::new(), issues: IssueLog::new() }
    }

    fn bars(&self) -> Bars {
        Bars { meter: self.meter.clone(), issues: self.issues.clone() }
    }

    pub fn check_cancel(&self) -> Res<()> {
        if self.control.checkpoint() { Ok(()) } else { Err(Fault::cancelled()) }
    }
}

impl Default for Job {
    fn default() -> Self {
        Self::new()
    }
}

/// How to reach a repository.
#[derive(Clone)]
pub struct Reach<'a> {
    pub target: &'a Target,
    pub secret: Option<&'a str>,
    pub password: &'a str,
    pub volumes: &'a [Volume],
    /// Speeds up remote repositories. Contents stay encrypted.
    pub cache_dir: Option<&'a Path>,
}

fn unopened(reach: &Reach<'_>, job: &Job, access: Access, create: bool) -> Res<Repository<()>> {
    let opened = target::open(reach.target, reach.secret, reach.volumes, create)?;
    let guard = Guard::new(opened.backend, job.control.clone(), access, opened.local);
    let mut opts = RepositoryOptions::default();
    match reach.cache_dir {
        Some(dir) if reach.target.is_remote() => opts.cache_dir = Some(dir.to_owned()),
        _ => opts.no_cache = true,
    }
    let backends = RepositoryBackends::new(Arc::new(guard), None);
    Ok(Repository::new_with_progress(&opts, &backends, job.bars())?)
}

/// Is there already a repository here?
pub fn exists(reach: &Reach<'_>) -> Res<bool> {
    contain(|| {
        let repo = unopened(reach, &Job::new(), Access::Read, true)?;
        Ok(repo.config_id()?.is_some())
    })
}

/// Creates a repository and proves the password opens it before returning.
pub fn init(reach: &Reach<'_>) -> Res<String> {
    contain(|| {
        let job = Job::new();
        let repo = unopened(reach, &job, Access::Append, true)?;
        if repo.config_id()?.is_some() {
            return Err(Fault::new(
                FaultKind::Refused,
                "There is already a backup at this location.",
                "Open it with its password instead, or choose another folder.",
            ));
        }
        repo.init(&Credentials::password(reach.password), &KeyOptions::default(), &ConfigOptions::default())?;
        repo_id(reach)
    })
}

pub fn repo_id(reach: &Reach<'_>) -> Res<String> {
    let repo = open(reach, &Job::new(), Access::Read, None)?;
    Ok(repo.config().id.to_hex().as_str().to_owned())
}

/// Opens a repository. With `expect` set, refuses any other repository.
pub fn open(reach: &Reach<'_>, job: &Job, access: Access, expect: Option<&str>) -> Res<Repo> {
    contain(|| {
        let repo = unopened(reach, job, access, false)?.open(&Credentials::password(reach.password))?;
        if let Some(want) = expect
            && repo.config().id.to_hex().as_str() != want
        {
            return Err(Fault::new(
                FaultKind::NotSame,
                "The backup at this location is a different one from the one set up here.",
                "Check that the right drive or folder is connected. Holdfast won't write to it until this is sorted out.",
            ));
        }
        Ok(repo)
    })
}

fn millis(z: &rustic_core::jiff::Zoned) -> i64 {
    z.timestamp().as_millisecond()
}

fn snap_info(s: &SnapshotFile, tag: &str) -> SnapInfo {
    let sum = s.summary.clone().unwrap_or_default();
    SnapInfo {
        id: s.id.to_hex().as_str().to_owned(),
        time: millis(&s.time),
        host: s.hostname.clone(),
        name: s.label.clone(),
        paths: s.paths.iter().cloned().collect(),
        files: sum.total_files_processed,
        bytes: sum.total_bytes_processed,
        new: sum.files_new,
        changed: sum.files_changed,
        removed: 0,
        added_bytes: sum.data_added_packed,
        missed: sum.error_count,
        own: s.tags.contains(tag),
    }
}

fn unmodified(s: &SnapshotFile) -> u64 {
    s.summary.as_ref().map_or(0, |x| x.files_unmodified)
}

/// All snapshots, oldest first.
pub fn snapshots<S: rustic_core::Open>(repo: &Repository<S>, tag: &str) -> Res<Vec<SnapInfo>> {
    contain(|| {
        let mut files = repo.get_all_snapshots()?;
        files.sort_by_key(|s| millis(&s.time));
        let mut out = Vec::with_capacity(files.len());
        let mut before: Option<u64> = None;
        for f in &files {
            let mut info = snap_info(f, tag);
            if info.own {
                info.removed = before.map_or(0, |b| b.saturating_sub(unmodified(f) + info.changed));
                before = Some(info.files);
            }
            out.push(info);
        }
        Ok(out)
    })
}

/// Drops folders that sit inside another chosen folder, which rustic would
/// otherwise store twice.
pub fn tidy_sources(sources: &[String]) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = sources.iter().map(|s| PathBuf::from(s.trim())).collect();
    all.sort();
    all.dedup();
    let keep: Vec<PathBuf> = all
        .iter()
        .filter(|p| !all.iter().any(|q| q != *p && same_or_inside(p, q)))
        .cloned()
        .collect();
    keep
}

pub fn backup(repo: Repo, plan: &Plan, repo_dir: Option<&Path>, job: &Job, history: &[SnapInfo]) -> Res<BackupReport> {
    backup_at(repo, plan, repo_dir, job, history, None)
}

/// `when` backdates the snapshot. Only the built-in sample uses it.
pub fn backup_at(
    repo: Repo,
    plan: &Plan,
    repo_dir: Option<&Path>,
    job: &Job,
    history: &[SnapInfo],
    when: Option<rustic_core::jiff::Zoned>,
) -> Res<BackupReport> {
    contain(|| {
        let started = Instant::now();
        let (present, absent): (Vec<_>, Vec<_>) =
            tidy_sources(&plan.sources).into_iter().partition(|p| std::fs::symlink_metadata(p).is_ok());
        if present.is_empty() {
            return Err(Fault::new(
                FaultKind::NotFound,
                "None of the chosen folders could be found, so nothing was backed up.",
                "Check whether they were moved, or choose the folders again in this backup's settings.",
            ));
        }
        for p in absent {
            job.issues.add(
                &p.display().to_string(),
                IssueKind::MissingSource,
                "This folder wasn't there when the backup ran.",
            );
        }

        let mut globs = exclude::globs(&plan.excludes)?;
        // Damaged files a rescue moved out of the way.
        globs.push(exclude::named(super::rescue::ASIDE));
        if let Some(dir) = repo_dir {
            // A backup must never swallow itself.
            globs.push(exclude::literal(dir));
        }
        let excludes = rustic_core::Excludes::default().iglobs(globs);
        let inner = LocalSource::new(
            LocalSourceSaveOptions::default(),
            &excludes,
            &LocalSourceFilterOptions::default(),
            &present,
        )?;
        let source = HonestSource::new(
            inner,
            job.control.clone(),
            job.meter.clone(),
            job.issues.clone(),
            plan.excludes.skip_online_only,
        );

        job.meter.begin("Reading the backup's index", 0);
        let repo = repo.to_indexed_ids()?;
        let group = SnapshotGroupCriterion::from_str("host,tags")
            .map_err(|e| Fault::internal(e.to_string()))?;
        let opts = BackupOptions::default().parent_opts(ParentOptions::default().group_by(group));
        let snap = SnapshotOptions::default()
            .label(plan.name.clone())
            .time(when)
            .add_tags(&plan.tag())?
            .to_snapshot()?;
        let result = repo.archive(&opts, &source, snap, &present);
        let snap = match result {
            Ok(s) => s,
            Err(_) if job.control.is_cancelled() => return Err(Fault::cancelled()),
            Err(e) => return Err(e.into()),
        };

        let totals = job.issues.totals();
        let before = history.iter().rev().find(|s| s.own).map(|s| s.files);
        let mut info = snap_info(&snap, &plan.tag());
        info.removed = before.map_or(0, |b| b.saturating_sub(unmodified(&snap) + info.changed + totals.missed));
        info.missed = totals.missed;
        let unusual = snap
            .summary
            .as_ref()
            .and_then(|s| unusual::assess(&info, before, s.data_added_files, s.data_added_files_packed));
        Ok(BackupReport {
            outcome: if totals.missed == 0 { Outcome::Complete } else { Outcome::Partial },
            snapshot: info,
            issues: totals.listed,
            missed_total: totals.missed,
            notes_total: totals.notes,
            online_skipped: source.online_skipped(),
            unusual,
            seconds: started.elapsed().as_secs_f64(),
        })
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckReport {
    pub sound: bool,
    /// Damage to folder records ends the check, so there may be more.
    pub stopped_early: bool,
    pub problems: Vec<String>,
    pub problems_total: usize,
    /// Harmless leftovers, such as data from an interrupted backup.
    pub leftovers: usize,
    pub read_data: bool,
    pub percent_read: u8,
    pub seconds: f64,
}

/// The library's errors carry help text and backtraces. Keeps what they say.
fn plain_finding(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut lines = text.lines().map(str::trim);
    while let Some(l) = lines.next() {
        if l == "Message:"
            && let Some(m) = lines.next()
        {
            out.push(m);
        }
    }
    if out.is_empty() { text.lines().next().unwrap_or_default().to_owned() } else { out.join(". ") }
}

/// Checks structure, and with `percent` above zero also reads stored data back.
pub fn check(repo: &Repo, job: &Job, percent: u8) -> Res<CheckReport> {
    contain(|| {
        let started = Instant::now();
        let read = percent > 0;
        let subset = if percent >= 100 {
            ReadSubsetOption::All
        } else {
            ReadSubsetOption::Percentage(f64::from(percent))
        };
        let found = repo.check(CheckOptions::default().read_data(read).read_data_subset(subset));
        // Cancelling makes reads fail, which would look like damage.
        job.check_cancel()?;
        let found = found?;
        let (mut problems, mut leftovers, mut stopped_early) = (Vec::new(), 0, false);
        for (level, finding) in &found.0 {
            if format!("{level:?}") == "Error" {
                let text = finding.to_string();
                stopped_early |= text.starts_with("error checking trees");
                problems.push(plain_finding(&text));
            } else {
                leftovers += 1;
            }
        }
        let problems_total = problems.len();
        problems.truncate(200);
        Ok(CheckReport {
            sound: problems_total == 0,
            stopped_early,
            problems,
            problems_total,
            leftovers,
            read_data: read,
            percent_read: percent.min(100),
            seconds: started.elapsed().as_secs_f64(),
        })
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CleanEstimate {
    pub freed_bytes: u64,
    pub stored_bytes: u64,
}

fn snapshot_ids(ids: &[String]) -> Res<Vec<rustic_core::repofile::SnapshotId>> {
    ids.iter()
        .map(|i| {
            i.parse().map_err(|_| Fault::new(FaultKind::Invalid, "That snapshot doesn't exist.", "Refresh and try again."))
        })
        .collect()
}

/// How long marked data stays before a later clean-up may delete it.
pub const KEEP_MARKED_HOURS: i64 = 23;

/// What a clean-up may use for a while. Freeing space first writes a compact
/// copy of what stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    /// Bytes free at the backup location.
    Free(u64),
    /// Online storage grows as needed.
    Plenty,
    Unknown,
}

fn prune_options(keep_hours: i64, room: Room) -> PruneOptions {
    // Two steps: data is first only marked, then removed on a later clean-up
    // at least 23 hours after. Another computer backing up to the same place in
    // between can't lose anything.
    let mut opts = PruneOptions::default();
    opts.keep_marked = rustic_core::jiff::Span::new().hours(keep_hours);
    // rustic's own cap, 10% of everything, leaves most of the space behind.
    opts.max_repack = match room {
        Room::Free(b) => format!("{}B", b / 2).parse().unwrap_or(opts.max_repack),
        Room::Plenty => rustic_core::LimitOption::Unlimited,
        Room::Unknown => opts.max_repack,
    };
    opts
}

pub fn estimate_clean(repo: &Repo, remove: &[String], room: Room) -> Res<CleanEstimate> {
    contain(|| {
        let opts = prune_options(KEEP_MARKED_HOURS, room).ignore_snaps(snapshot_ids(remove)?);
        let plan = repo.prune_plan(&opts)?;
        let size = plan.stats.size_sum();
        Ok(CleanEstimate {
            freed_bytes: size.remove + size.repackrm,
            stored_bytes: size.used + size.unused,
        })
    })
}

/// Removes exactly these snapshots and marks data nothing else needs.
///
/// `known` is every snapshot Holdfast has on record. If one can't be seen, the
/// listing can't be trusted and nothing is removed.
pub fn clean(repo: &Repo, job: &Job, tag: &str, remove: &[String], known: &[String], room: Room) -> Res<CleanEstimate> {
    contain(|| {
        let visible = snapshots(repo, tag)?;
        let unseen = known.iter().filter(|k| !visible.iter().any(|v| &v.id == *k)).count();
        if unseen > 0 {
            return Err(Fault::new(
                FaultKind::Refused,
                format!("{unseen} snapshot(s) Holdfast has on record can't be seen right now, so nothing was removed."),
                "Reconnect the backup location and refresh the history. If you removed them yourself with another program, confirm that under Keep rules.",
            ));
        }
        for id in remove {
            match visible.iter().find(|v| &v.id == id) {
                Some(v) if v.own => {}
                _ => {
                    return Err(Fault::new(
                        FaultKind::Refused,
                        "The list includes a snapshot this backup didn't make, so nothing was removed.",
                        "Refresh the preview and try again.",
                    ));
                }
            }
        }
        if !remove.is_empty() && visible.iter().filter(|v| v.own).count() <= remove.len() {
            return Err(Fault::new(
                FaultKind::Refused,
                "That would remove every snapshot, so nothing was removed.",
                "Change the keep rules so at least one snapshot stays.",
            ));
        }
        job.check_cancel()?;
        // Work out the plan first: if the repository is damaged this fails
        // before anything has been deleted.
        let estimate = estimate_clean(repo, remove, room)?;
        if !remove.is_empty() {
            repo.delete_snapshots(&snapshot_ids(remove)?)?;
        }
        prune(repo, KEEP_MARKED_HOURS, room)?;
        Ok(estimate)
    })
}

/// Deletes data marked at least `keep_hours` ago and marks what is unused now.
pub fn prune(repo: &Repo, keep_hours: i64, room: Room) -> Res<()> {
    contain(|| {
        let opts = prune_options(keep_hours, room);
        let plan = repo.prune_plan(&opts)?;
        repo.prune(&opts, plan)?;
        Ok(())
    })
}
