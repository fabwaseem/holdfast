// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Runs jobs, keeps the schedule and answers the interface.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use rustic_core::jiff::{Timestamp, tz::TimeZone};
use serde::Serialize;
use serde_json::json;

use crate::core::place;
use crate::core::control::{MeterReading, PauseReason};
use crate::core::engine::{self, FullRepo, Job, Reach};
use crate::core::fault::{Fault, FaultKind, Res};
use crate::core::guard::Access;
use crate::core::health::{self, Concern, Facts, Health, Level};
use crate::core::model::{Outcome, Plan, SnapInfo, Target};
use crate::core::rescue::{self, RescueRequest};
use crate::core::restore::{self, RestoreRequest};
use crate::core::schedule::{self, Past, Reason};
use crate::core::target::{self, Volume};
use crate::core::trial;
use crate::db::{Db, PlanState};
use crate::platform::{Platform, Power};
use crate::secrets::{Kind, Secrets};
use crate::watch::Tripwire;

pub fn now() -> i64 {
    Timestamp::now().as_millisecond()
}

const DAY: i64 = 86_400_000;
const TICK: Duration = Duration::from_secs(15);
/// An open repository index is dropped after this long without use.
const SESSION_IDLE: Duration = Duration::from_secs(180);

#[derive(Debug, Clone, PartialEq)]
pub enum Work {
    Backup,
    /// True to test every file, not just a share.
    Trial(bool),
    /// Percentage of stored data to read back.
    Check(u8),
    Clean(Vec<String>),
    Restore(Box<RestoreJob>),
    /// Look for damaged files among the originals.
    Look,
    Rescue(Box<RescueJob>),
}

#[derive(Debug, Clone)]
pub struct RestoreJob(pub RestoreRequest);

impl PartialEq for RestoreJob {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

#[derive(Debug, Clone)]
pub struct RescueJob(pub RescueRequest);

impl PartialEq for RescueJob {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

impl Work {
    fn name(&self) -> &'static str {
        match self {
            Self::Backup => "backup",
            Self::Trial(_) => "trial",
            Self::Check(_) => "check",
            Self::Clean(_) => "clean",
            Self::Restore(_) => "restore",
            Self::Look => "look",
            Self::Rescue(_) => "rescue",
        }
    }
}

struct Active {
    plan: String,
    work: Work,
    reason: String,
    job: Job,
    running: bool,
    since: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveView {
    pub id: u64,
    pub plan_id: String,
    pub kind: &'static str,
    pub reason: String,
    pub running: bool,
    pub paused: Option<PauseReason>,
    pub stopping: bool,
    pub since: i64,
    pub meter: MeterReading,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Event {
    /// Current jobs, several times a second while there are any.
    Jobs { jobs: Vec<ActiveView> },
    /// Something stored changed; ask again.
    Changed { plan_id: Option<String> },
    /// A job ended, with its log entry.
    Finished { plan_id: String, kind: String, run: i64, outcome: Outcome },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanView {
    pub plan: Plan,
    pub state: PlanState,
    pub health: Health,
    pub next_run: Option<i64>,
    pub target_here: Option<bool>,
    pub place: String,
    /// Set while a due backup is being held back.
    pub held_by: Option<PauseReason>,
}

struct Session {
    repo: Arc<FullRepo>,
    used: Instant,
}

type Listener = Box<dyn Fn(Event) -> bool + Send>;

pub struct Service {
    pub db: Db,
    pub secrets: Secrets,
    pub data_dir: PathBuf,
    platform: Box<dyn Platform>,
    active: Mutex<HashMap<u64, Active>>,
    next_id: AtomicU64,
    /// One job at a time writes to repositories or reads them in bulk.
    heavy: Mutex<()>,
    sessions: Mutex<HashMap<String, Session>>,
    listeners: Mutex<Vec<Listener>>,
    presence: Mutex<HashMap<String, Option<bool>>>,
    /// What the last tick saw, to notice a change.
    shown: Mutex<HashMap<String, (Health, Option<PauseReason>)>>,
    volumes: Mutex<Vec<Volume>>,
    power: Mutex<Power>,
    ticking: AtomicBool,
    watchers: Mutex<Vec<Box<dyn Fn() + Send>>>,
    tripwire: Tripwire,
}

impl Service {
    pub fn start(data_dir: PathBuf, platform: Box<dyn Platform>, test: bool) -> Res<Arc<Self>> {
        std::fs::create_dir_all(&data_dir)?;
        let db = Db::open(&data_dir.join("holdfast.db"))?;
        let secrets = Secrets::new(test);
        for id in db.purge_deleted()? {
            secrets.forget(&id);
        }
        for (plan, kind, started) in db.close_unfinished(now())? {
            if kind == "backup" {
                db.change_state(&plan, |s| {
                    s.failures += 1;
                    s.last_attempt = Some(started);
                    s.last_outcome = Some(Outcome::Failed);
                })?;
            }
        }
        // Samples from a restore test that was cut short.
        let _ = std::fs::remove_dir_all(data_dir.join("trial"));
        let volumes = platform.volumes();
        let power = platform.power();
        Ok(Arc::new(Self {
            db,
            secrets,
            data_dir,
            platform,
            active: Mutex::default(),
            next_id: AtomicU64::new(1),
            heavy: Mutex::new(()),
            sessions: Mutex::default(),
            listeners: Mutex::default(),
            presence: Mutex::default(),
            shown: Mutex::default(),
            volumes: Mutex::new(volumes),
            power: Mutex::new(power),
            ticking: AtomicBool::new(true),
            watchers: Mutex::default(),
            tripwire: Tripwire::default(),
        }))
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.data_dir.join("cache")
    }

    pub fn volumes(&self) -> Vec<Volume> {
        let v = self.platform.volumes();
        v.clone_into(&mut self.volumes.lock());
        v
    }

    // ---- events ----

    pub fn listen(&self, f: Listener) {
        self.listeners.lock().push(f);
    }

    pub fn emit(&self, e: &Event) {
        self.listeners.lock().retain(|l| l(e.clone()));
        if !matches!(e, Event::Jobs { .. }) {
            self.tell_watchers();
        }
    }

    /// Called whenever a backup's health may have changed.
    pub fn on_change(&self, f: Box<dyn Fn() + Send>) {
        self.watchers.lock().push(f);
    }

    fn tell_watchers(&self) {
        for f in self.watchers.lock().iter() {
            f();
        }
    }

    pub fn changed(&self, plan: Option<&str>) {
        self.emit(&Event::Changed { plan_id: plan.map(ToOwned::to_owned) });
    }

    // ---- views ----

    pub fn views(&self) -> Res<Vec<PlanView>> {
        self.db.plans()?.into_iter().map(|(p, s)| Ok(self.view(p, s))).collect()
    }

    fn view(&self, plan: Plan, state: PlanState) -> PlanView {
        let here = self.presence.lock().get(&plan.id).copied().flatten();
        let facts = Facts {
            now: now(),
            created: plan.created,
            last_good: state.last_good,
            last_outcome: state.last_outcome.filter(|o| *o == Outcome::Partial),
            failures: state.failures,
            damaged: state.damaged,
            trial_failed: state.trial_failed,
            last_trial: state.last_trial,
            trial_every_days: plan.trial_every_days,
            unusual: state.unusual.is_some(),
            alarm: state.alarm.is_some(),
            files_damaged: state.harm.as_ref().is_some_and(|h| h.damaged > 0),
            target_here: here,
        };
        let mut health = health::judge(&facts, &plan.schedule);
        if plan.sources.is_empty() {
            // Opened only to restore from, so being old or untested is fine.
            health.concerns.retain(|c| matches!(c, Concern::Damaged | Concern::TrialFailed | Concern::TargetAway));
            health.level = match health.concerns.first() {
                Some(Concern::TargetAway) => Level::Waiting,
                Some(_) => Level::Trouble,
                None => Level::Good,
            };
        }
        PlanView {
            health,
            next_run: schedule::next_slot(&plan.schedule, now(), &TimeZone::system()),
            target_here: here,
            place: self.place(&plan.target),
            held_by: self.held(&plan).filter(|_| self.due(&plan, &state, false).is_some()),
            plan,
            state,
        }
    }

    /// The target as it is right now, with today's drive letter.
    pub fn place(&self, t: &Target) -> String {
        if let Target::Drive { path, volume_serial, .. } = t
            && let Some(p) = target::resolve(path, *volume_serial, &self.volumes.lock())
        {
            return p.display().to_string();
        }
        t.describe()
    }

    fn held(&self, plan: &Plan) -> Option<PauseReason> {
        let p = *self.power.lock();
        if plan.pause_on_battery && p.on_battery {
            Some(PauseReason::Battery)
        } else if plan.pause_on_metered && p.metered && plan.target.uses_network() {
            Some(PauseReason::Metered)
        } else {
            None
        }
    }

    fn due(&self, plan: &Plan, state: &PlanState, connected: bool) -> Option<Reason> {
        let past = Past {
            created: plan.created,
            last_good: state.last_good,
            last_attempt: state.last_attempt,
            failures: state.failures,
        };
        schedule::due(&plan.schedule, &past, now(), &TimeZone::system(), connected)
    }

    // ---- repositories ----

    pub fn with_reach<T>(&self, plan: &Plan, f: impl FnOnce(&Reach<'_>) -> Res<T>) -> Res<T> {
        let password = self.secrets.password(&plan.id)?;
        let secret = self.secrets.get(&plan.id, Kind::Service)?;
        let (volumes, cache) = (self.volumes(), self.cache_dir());
        f(&Reach { target: &plan.target, secret: secret.as_deref(), password: &password, volumes: &volumes, cache_dir: Some(&cache) })
    }

    /// An opened repository for browsing, kept for a few minutes.
    pub fn session(&self, plan_id: &str) -> Res<Arc<FullRepo>> {
        if let Some(s) = self.sessions.lock().get_mut(plan_id) {
            s.used = Instant::now();
            return Ok(s.repo.clone());
        }
        let (plan, _) = self.db.plan(plan_id)?;
        let repo = self.with_reach(&plan, |r| engine::open(r, &Job::new(), Access::Read, Some(&plan.repo_id)))?;
        let repo = Arc::new(crate::core::fault::contain(|| Ok(repo.to_indexed()?))?);
        self.sessions.lock().insert(plan_id.to_owned(), Session { repo: repo.clone(), used: Instant::now() });
        Ok(repo)
    }

    pub fn drop_session(&self, plan_id: &str) {
        self.sessions.lock().remove(plan_id);
    }

    fn repo_dir(&self, plan: &Plan) -> Option<PathBuf> {
        match &plan.target {
            Target::Drive { path, volume_serial, .. } => target::resolve(path, *volume_serial, &self.volumes.lock()),
            Target::Network { path } => Some(PathBuf::from(path)),
            _ => None,
        }
    }

    /// Space a clean-up may use at the backup location.
    pub fn room(&self, plan: &Plan) -> engine::Room {
        match &plan.target {
            Target::S3 { .. } => engine::Room::Plenty,
            Target::Drive { .. } => self
                .repo_dir(plan)
                .and_then(|d| {
                    place::volume_of(&d, &self.volumes()).cloned()
                })
                .map_or(engine::Room::Unknown, |v| engine::Room::Free(v.free)),
            _ => engine::Room::Unknown,
        }
    }

    /// Reads the snapshot list again.
    pub fn refresh(&self, plan_id: &str) -> Res<()> {
        let (plan, _) = self.db.plan(plan_id)?;
        let snaps = self.with_reach(&plan, |r| {
            engine::snapshots(&engine::open(r, &Job::new(), Access::Read, Some(&plan.repo_id))?, &plan.tag())
        })?;
        self.db.sync_snapshots(plan_id, &snaps, None)?;
        self.drop_session(plan_id);
        self.changed(Some(plan_id));
        Ok(())
    }

    pub fn timeline(&self, plan_id: &str) -> Res<Vec<(String, i64)>> {
        Ok(self.db.snapshots(plan_id)?.0.into_iter().map(|s| (s.id, s.time)).collect())
    }

    // ---- jobs ----

    pub fn jobs(&self) -> Vec<ActiveView> {
        let mut v: Vec<ActiveView> = self
            .active
            .lock()
            .iter()
            .map(|(id, a)| ActiveView {
                id: *id,
                plan_id: a.plan.clone(),
                kind: a.work.name(),
                reason: a.reason.clone(),
                running: a.running,
                paused: a.job.control.paused_by(),
                stopping: a.job.control.is_cancelled(),
                since: a.since,
                meter: a.job.meter.read(),
            })
            .collect();
        v.sort_by_key(|a| a.id);
        v
    }

    fn emit_jobs(&self) {
        self.emit(&Event::Jobs { jobs: self.jobs() });
    }

    pub fn cancel(&self, id: u64) {
        if let Some(a) = self.active.lock().get(&id) {
            a.job.control.cancel();
        }
        self.emit_jobs();
    }

    pub fn pause(&self, id: u64, on: bool) {
        if let Some(a) = self.active.lock().get(&id) {
            a.job.control.set_paused(PauseReason::User, on);
            if !on {
                // Pressing resume means now, battery or not.
                a.job.control.set_paused(PauseReason::Battery, false);
                a.job.control.set_paused(PauseReason::Metered, false);
            }
        }
        self.emit_jobs();
    }

    pub fn is_busy(&self, plan: &str) -> bool {
        self.active.lock().values().any(|a| a.plan == plan)
    }

    /// Queues work. Asking twice for the same thing gives the first job.
    pub fn submit(self: &Arc<Self>, plan: &str, work: Work, reason: &str) -> Res<u64> {
        self.db.plan(plan)?;
        let id;
        {
            let mut active = self.active.lock();
            if let Some((id, _)) = active.iter().find(|(_, a)| a.plan == plan && a.work == work && !a.job.control.is_cancelled()) {
                return Ok(*id);
            }
            id = self.next_id.fetch_add(1, Ordering::Relaxed);
            active.insert(id, Active { plan: plan.into(), work: work.clone(), reason: reason.into(), job: Job::new(), running: false, since: now() });
        }
        self.emit_jobs();
        let me = self.clone();
        let spawned = std::thread::Builder::new().name(format!("job-{id}")).spawn(move || me.run(id, &work));
        if let Err(e) = spawned {
            self.active.lock().remove(&id);
            return Err(Fault::internal(e.to_string()));
        }
        Ok(id)
    }

    fn run(self: &Arc<Self>, id: u64, work: &Work) {
        // Restores don't wait behind a long backup.
        let _turn = (!matches!(work, Work::Restore(_) | Work::Rescue(_))).then(|| self.heavy.lock());
        let Some((plan_id, reason, job)) = self.active.lock().get_mut(&id).map(|a| {
            a.running = true;
            a.since = now();
            (a.plan.clone(), a.reason.clone(), a.job.clone())
        }) else {
            return;
        };
        self.emit_jobs();
        if let Err(f) = self.record(&plan_id, work, &reason, &job) {
            tracing::error!(kind = work.name(), detail = ?f.detail, "couldn't record a job: {f}");
        }
        self.active.lock().remove(&id);
        self.emit_jobs();
        self.changed(Some(&plan_id));
    }

    fn record(self: &Arc<Self>, plan_id: &str, work: &Work, reason: &str, job: &Job) -> Res<()> {
        if job.control.is_cancelled() {
            return Ok(());
        }
        let (plan, _) = self.db.plan(plan_id)?;
        let started = now();
        let run = self.db.start_run(plan_id, work.name(), reason, started)?;
        tracing::info!(run, kind = work.name(), reason, "job started");
        let result = match work {
            Work::Backup => self.do_backup(&plan, job, started, reason),
            Work::Look => self.do_look(&plan, job, None),
            Work::Rescue(r) => self.do_rescue(&plan, job, &r.0),
            Work::Trial(all) => self.do_trial(&plan, job, *all),
            Work::Check(p) => self.do_check(&plan, job, *p),
            Work::Clean(ids) => self.do_clean(&plan, job, ids),
            Work::Restore(r) => self.do_restore(&plan, job, &r.0),
        };
        let outcome = match &result {
            Ok((o, _, _)) => *o,
            Err(f) if f.is_cancelled() => Outcome::Cancelled,
            Err(_) => Outcome::Failed,
        };
        match result {
            Ok((o, summary, issues)) => self.db.finish_run(run, now(), o, &summary, &issues)?,
            Err(f) => {
                tracing::warn!(run, detail = ?f.detail, "job ended: {f}");
                if *work == Work::Backup {
                    self.db.change_state(plan_id, |s| {
                        s.last_attempt = Some(started);
                        if !f.is_cancelled() {
                            s.last_error = Some((&f).into());
                            // An unplugged drive is waited for, not a failure.
                            if f.kind != FaultKind::TargetMissing {
                                s.failures += 1;
                            }
                            s.damaged |= f.kind == FaultKind::Damaged;
                        }
                    })?;
                }
                self.db.finish_run(run, now(), outcome, &json!({ "error": f }), &job.issues.totals().listed)?;
            }
        }
        tracing::info!(run, ?outcome, "job finished");
        self.emit(&Event::Finished { plan_id: plan_id.into(), kind: work.name().into(), run, outcome });
        if *work == Work::Backup && matches!(outcome, Outcome::Complete | Outcome::Partial) {
            self.follow_up(plan_id)?;
        }
        if let Work::Rescue(r) = work
            && r.0.destination.is_none()
            && matches!(outcome, Outcome::Complete | Outcome::Partial)
        {
            // What was put back belongs in the backup too.
            if self.is_here(&plan) != Some(false) {
                self.submit(plan_id, Work::Backup, "rescue")?;
            } else {
                self.submit(plan_id, Work::Look, "automatic")?;
            }
        }
        Ok(())
    }

    /// Restore tests and the second half of a clean-up ride on the back of a
    /// successful backup, when the drive is certain to be there.
    fn follow_up(self: &Arc<Self>, plan_id: &str) -> Res<()> {
        let (plan, state) = self.db.plan(plan_id)?;
        let mut every = i64::from(plan.trial_every_days) * DAY;
        // Until every file had its turn, a share is tested each day. Not where
        // reading back may cost money.
        if every > DAY && !plan.target.is_remote() && state.proof.as_ref().is_some_and(|p| p.within_reach > 0) {
            every = DAY;
        }
        if every > 0 && state.last_trial.is_none_or(|t| now() - t > every) {
            self.submit(plan_id, Work::Trial(false), "automatic")?;
        }
        if state.cleanup_due.is_some_and(|t| now() > t) && state.unusual.is_none() && state.alarm.is_none() && !state.damaged {
            self.submit(plan_id, Work::Clean(Vec::new()), "automatic")?;
        }
        Ok(())
    }

    fn do_backup(&self, plan: &Plan, job: &Job, started: i64, reason: &str) -> JobResult {
        let history: Vec<SnapInfo> = self.db.snapshots(&plan.id)?.0;
        let repo = self.with_reach(plan, |r| engine::open(r, job, Access::Append, Some(&plan.repo_id)))?;
        let mut report = engine::backup(repo, plan, self.repo_dir(plan).as_deref(), job, &history)?;
        self.drop_session(&plan.id);
        if reason == "rescue" {
            // Holdfast changed these files itself.
            report.unusual = None;
        }
        let seen = self.with_reach(plan, |r| engine::snapshots(&engine::open(r, &Job::new(), Access::Read, None)?, &plan.tag()))?;
        if !seen.iter().any(|s| s.id == report.snapshot.id) {
            return Err(Fault::new(
                FaultKind::Damaged,
                "The backup finished, but its snapshot isn't at the backup location.",
                "The drive may be failing or was removed too early. Run the backup again.",
            ));
        }
        self.db.sync_snapshots(&plan.id, &seen, Some(&report.snapshot))?;
        let state = self.db.change_state(&plan.id, |s| {
            s.last_good = Some(started);
            s.last_attempt = Some(started);
            s.last_outcome = Some(report.outcome);
            s.failures = 0;
            s.last_error = None;
            if report.unusual.is_some() {
                s.unusual.clone_from(&report.unusual);
            }
        })?;
        self.leave_note(plan);
        let moved = report.snapshot.new + report.snapshot.changed + report.snapshot.removed;
        if (moved > 0 || state.proof.is_none())
            && let Err(f) = self.recount(plan, job)
        {
            tracing::warn!(detail = ?f.detail, "couldn't count tested files: {f}");
        }
        // After a scramble the backup is done already, so this can only help.
        if let Err(f) = self.do_look(plan, job, Some(Duration::from_secs(60))) {
            tracing::warn!(detail = ?f.detail, "couldn't look for damaged files: {f}");
        }
        let mut summary = serde_json::to_value(&report)?;
        if let Some(o) = summary.as_object_mut() {
            o.remove("issues");
        }
        Ok((report.outcome, summary, report.issues))
    }

    /// Works out how much of the newest snapshot has been tested.
    fn recount(&self, plan: &Plan, job: &Job) -> Res<()> {
        let Some(newest) = self.own_timeline(&plan.id)?.pop() else { return Ok(()) };
        job.meter.begin("Counting files that were tested", 0);
        let proof = trial::count(&*self.session(&plan.id)?, job, &newest, &self.db.proven(&plan.id)?)?;
        self.db.change_state(&plan.id, |s| s.proof = Some(proof))?;
        Ok(())
    }

    /// Snapshots this backup made, oldest first.
    fn own_timeline(&self, id: &str) -> Res<Vec<(String, i64)>> {
        Ok(self.db.snapshots(id)?.0.into_iter().filter(|s| s.own).map(|s| (s.id, s.time)).collect())
    }

    /// Snapshots that show the same folders over time. A repository can hold
    /// other computers' as well, and comparing those would find nonsense.
    pub fn same_line(&self, id: &str) -> Res<Vec<(String, i64)>> {
        let all = self.db.snapshots(id)?.0;
        let Some(last) = all.last().cloned() else { return Ok(Vec::new()) };
        Ok(all
            .into_iter()
            .filter(|s| if last.own { s.own } else { s.host == last.host && s.paths == last.paths })
            .map(|s| (s.id, s.time))
            .collect())
    }

    /// Puts instructions next to the backed-up data, for whoever holds the
    /// drive one day without this computer. Never a reason for a backup to fail.
    fn leave_note(&self, plan: &Plan) {
        let Some(dir) = self.repo_dir(plan).filter(|d| d.join("config").is_file()) else { return };
        let (note, text) = (dir.join(crate::kit::NOTE_NAME), crate::kit::NOTE);
        if std::fs::read(&note).is_ok_and(|old| old == text.as_bytes()) {
            return;
        }
        if let Err(e) = std::fs::write(&note, text) {
            tracing::warn!("couldn't write the instructions beside the backup: {e}");
        }
    }

    /// Free space where temporary copies go.
    fn temp_room(&self) -> u64 {
        place::volume_of(&self.data_dir, &self.volumes()).map_or(4 << 30, |v| v.free)
    }

    fn do_trial(&self, plan: &Plan, job: &Job, all: bool) -> JobResult {
        let repo = self.session(&plan.id)?;
        let dir = self.data_dir.join("trial");
        // A backup opened only for restoring made none of its snapshots here.
        let snaps = self.same_line(&plan.id)?;
        let limit = if all {
            trial::ALL
        } else if plan.target.is_remote() {
            trial::FRUGAL
        } else {
            trial::QUIET
        };
        let at = now();
        let save = |r: &[(trial::Key, bool)]| self.db.save_proven(&plan.id, r, at);
        let report = trial::run(
            &repo,
            job,
            trial::Trial { snaps: &snaps, known: self.db.proven(&plan.id)?, limit, room: self.temp_room(), work_dir: &dir, save: &save },
            at,
        );
        let _ = std::fs::remove_dir_all(&dir);
        if report.as_ref().is_err_and(Fault::is_cancelled)
            && let Err(f) = self.recount(plan, &Job::new())
        {
            tracing::warn!("couldn't count tested files: {f}");
        }
        let report = report?;
        self.db.change_state(&plan.id, |s| {
            s.last_trial = Some(now());
            s.trial_failed = !report.passed;
            s.proof.clone_from(&report.proof);
        })?;
        let outcome = if report.passed { Outcome::Complete } else { Outcome::Failed };
        Ok((outcome, serde_json::to_value(&report)?, Vec::new()))
    }

    fn do_check(&self, plan: &Plan, job: &Job, percent: u8) -> JobResult {
        let repo = self.with_reach(plan, |r| engine::open(r, job, Access::Read, Some(&plan.repo_id)))?;
        let report = engine::check(&repo, job, percent)?;
        self.db.change_state(&plan.id, |s| {
            s.last_check = Some(now());
            if !report.sound {
                s.damaged = true;
            } else if percent >= 100 {
                // Only reading everything can clear an earlier finding.
                s.damaged = false;
                s.trial_failed = false;
            }
        })?;
        let outcome = if report.sound { Outcome::Complete } else { Outcome::Failed };
        Ok((outcome, serde_json::to_value(&report)?, Vec::new()))
    }

    fn do_clean(&self, plan: &Plan, job: &Job, ids: &[String]) -> JobResult {
        let (_, state) = self.db.plan(&plan.id)?;
        if state.unusual.is_some() || state.alarm.is_some() || state.damaged {
            return Err(Fault::new(
                FaultKind::Refused,
                "Clean-up is on hold while this backup has an open warning.",
                "Look at the warning on the Log page first. Old snapshots may be what you need.",
            ));
        }
        self.drop_session(&plan.id);
        let known = self.db.known_ids(&plan.id)?;
        let repo = self.with_reach(plan, |r| engine::open(r, job, Access::Clean, Some(&plan.repo_id)))?;
        let est = engine::clean(&repo, job, &plan.tag(), ids, &known, self.room(plan))?;
        self.db.forget_snapshots(&plan.id, ids)?;
        self.db.change_state(&plan.id, |s| s.cleanup_due = (!ids.is_empty()).then(|| now() + DAY + DAY / 24))?;
        Ok((Outcome::Complete, json!({ "removed": ids.len(), "estimate": est }), Vec::new()))
    }

    fn do_restore(&self, plan: &Plan, job: &Job, req: &RestoreRequest) -> JobResult {
        let repo = self.session(&plan.id)?;
        let mut report = restore::restore(&repo, job, req)?;
        let issues = std::mem::take(&mut report.issues);
        let mut v = serde_json::to_value(&report)?;
        if let Some(o) = v.as_object_mut() {
            o.remove("issues");
        }
        Ok((report.outcome, v, issues))
    }

    fn do_look(&self, plan: &Plan, job: &Job, limit: Option<Duration>) -> JobResult {
        let repo = self.session(&plan.id)?;
        let snaps = self.same_line(&plan.id)?;
        let on_this_pc = plan.sources.iter().any(|s| Path::new(s).exists());
        if limit.is_some() && !on_this_pc {
            return Ok((Outcome::Complete, json!({}), Vec::new()));
        }
        let save = |r: &[(trial::Key, crate::core::sound::Health)]| self.db.save_judged(&plan.id, r);
        let look = rescue::Look { snaps: &snaps, judged: self.db.judged(&plan.id)?, on_this_pc, limit: limit.unwrap_or(Duration::MAX), save: &save };
        let report = rescue::survey(&repo, job, look, now())?;
        let harm = self.db.save_damage(&plan.id, &report)?;
        let outcome = if harm.damaged == 0 { Outcome::Complete } else { Outcome::Partial };
        Ok((outcome, json!({ "harm": harm, "left": report.left }), Vec::new()))
    }

    fn do_rescue(&self, plan: &Plan, job: &Job, req: &RescueRequest) -> JobResult {
        let repo = self.session(&plan.id)?;
        let stamp = Timestamp::now().to_zoned(TimeZone::system()).strftime("%Y-%m-%d %H.%M.%S").to_string();
        let sources = engine::tidy_sources(&plan.sources);
        let (mut report, aside) = rescue::rescue(&repo, job, &sources, req, &stamp)?;
        let issues = std::mem::take(&mut report.issues);
        let mut v = serde_json::to_value(&report)?;
        if let Some(o) = v.as_object_mut() {
            o.remove("issues");
            o.insert("aside".into(), json!(aside));
        }
        Ok((report.outcome, v, issues))
    }

    /// Folders worth listening to, which are those on drives that stay put.
    fn listened(&self, plan: &Plan) -> Vec<PathBuf> {
        let volumes = self.volumes.lock();
        engine::tidy_sources(&plan.sources)
            .into_iter()
            .filter(|s| s.is_dir() && place::volume_of(s, &volumes).is_some_and(|v| !v.removable && !v.network))
            .collect()
    }

    fn check_tripwire(self: &Arc<Self>, plan: &Plan) -> Res<()> {
        let Some(alarm) = self.tripwire.check(&plan.id, now()) else { return Ok(()) };
        tracing::warn!(changed = alarm.changed, scrambled = alarm.scrambled, "files are being scrambled");
        self.db.change_state(&plan.id, |s| s.alarm = Some(alarm))?;
        self.changed(Some(&plan.id));
        self.submit(&plan.id, Work::Look, "automatic")?;
        Ok(())
    }

    // ---- schedule ----

    pub fn stop(&self) {
        self.ticking.store(false, Ordering::Relaxed);
        for a in self.active.lock().values() {
            a.job.control.cancel();
        }
    }

    pub fn wait_idle(&self, limit: Duration) {
        let end = Instant::now() + limit;
        while !self.active.lock().is_empty() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn spawn_loops(self: &Arc<Self>) -> Res<()> {
        let me = self.clone();
        std::thread::Builder::new().name("schedule".into()).spawn(move || {
            while me.ticking.load(Ordering::Relaxed) {
                if let Err(f) = me.tick() {
                    tracing::error!(detail = ?f.detail, "schedule: {f}");
                }
                std::thread::sleep(TICK);
            }
        })?;
        let me = self.clone();
        std::thread::Builder::new().name("progress".into()).spawn(move || {
            while me.ticking.load(Ordering::Relaxed) {
                let busy = !me.active.lock().is_empty();
                if busy && !me.listeners.lock().is_empty() {
                    me.emit_jobs();
                }
                std::thread::sleep(Duration::from_millis(if busy { 200 } else { 400 }));
            }
        })?;
        Ok(())
    }

    fn is_here(&self, plan: &Plan) -> Option<bool> {
        match &plan.target {
            Target::Drive { .. } => Some(self.repo_dir(plan).is_some_and(|d| d.is_dir())),
            Target::Network { path } => Some(Path::new(path).is_dir()),
            _ => None,
        }
    }

    pub fn tick(self: &Arc<Self>) -> Res<()> {
        self.volumes();
        *self.power.lock() = self.platform.power();
        self.sessions.lock().retain(|_, s| s.used.elapsed() < SESSION_IDLE);
        let plans = self.db.plans()?;
        let listening = crate::commands::app::settings(&self.db).watch;
        self.tripwire.keep_only(&plans.iter().filter(|(_, s)| listening && !s.sample).map(|(p, _)| p.id.clone()).collect::<Vec<_>>());
        for (plan, state) in plans {
            if listening && !state.sample {
                self.tripwire.listen(&plan.id, &self.listened(&plan));
                self.check_tripwire(&plan)?;
            }
            let here = self.is_here(&plan);
            let before = self.presence.lock().insert(plan.id.clone(), here);
            if before != Some(here) {
                self.changed(Some(&plan.id));
            }
            let held = self.held(&plan);
            for a in self.active.lock().values().filter(|a| a.plan == plan.id && a.reason != "asked") {
                a.job.control.set_paused(PauseReason::Battery, held == Some(PauseReason::Battery));
                a.job.control.set_paused(PauseReason::Metered, held == Some(PauseReason::Metered));
            }
            if here == Some(false) || held.is_some() || self.is_busy(&plan.id) {
                continue;
            }
            // Present at start-up counts as connected: the drive may have been
            // plugged in while the computer was off.
            let connected = here == Some(true) && before.flatten() != Some(true);
            if let Some(reason) = self.due(&plan, &state, connected) {
                let reason = serde_json::to_value(reason)?.as_str().unwrap_or("onTime").to_owned();
                self.submit(&plan.id, Work::Backup, &reason)?;
            }
        }
        // Being overdue, or held back on battery, comes with time alone.
        for v in self.views()? {
            let state = (v.health, v.held_by);
            let before = self.shown.lock().insert(v.plan.id.clone(), state.clone());
            if before != Some(state) {
                self.changed(Some(&v.plan.id));
            }
        }
        Ok(())
    }
}

type JobResult = Res<(Outcome, serde_json::Value, Vec<crate::core::model::Issue>)>;
