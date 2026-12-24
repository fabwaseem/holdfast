// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Holdfast's own records. Backups never depend on this file: with only the
//! repository and its password everything can be restored.

use std::path::Path;

use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::core::fault::Fault;
use crate::core::model::{Alarm, Harm, Outcome, Plan, Proof, SnapInfo, Unusual};
use crate::core::rescue::{Judged, Report};
use crate::core::sound::Health;
use crate::core::trial::{Key, Proven};

const MIGRATIONS: &[&str] = &[
    "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
     CREATE TABLE plans (
        id TEXT PRIMARY KEY, plan TEXT NOT NULL, state TEXT NOT NULL,
        position INTEGER NOT NULL, deleted_at INTEGER);
     CREATE TABLE runs (
        id INTEGER PRIMARY KEY AUTOINCREMENT, plan_id TEXT NOT NULL, kind TEXT NOT NULL,
        reason TEXT NOT NULL, started INTEGER NOT NULL, finished INTEGER, outcome TEXT,
        summary TEXT NOT NULL DEFAULT '{}', issues TEXT NOT NULL DEFAULT '[]');
     CREATE INDEX runs_by_plan ON runs (plan_id, started DESC);
     CREATE TABLE snapshots (
        plan_id TEXT NOT NULL, id TEXT NOT NULL, time INTEGER NOT NULL,
        info TEXT NOT NULL, missing INTEGER NOT NULL DEFAULT 0, exact INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (plan_id, id)) WITHOUT ROWID;",
    // Contents that were restored and found right, and when. Contents that
    // were looked at for damage, and what was found.
    "CREATE TABLE proven (
        plan_id TEXT NOT NULL, key BLOB NOT NULL, at INTEGER NOT NULL,
        PRIMARY KEY (plan_id, key)) WITHOUT ROWID;
     CREATE TABLE judged (
        plan_id TEXT NOT NULL, key BLOB NOT NULL, health INTEGER NOT NULL,
        PRIMARY KEY (plan_id, key)) WITHOUT ROWID;",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanState {
    pub last_good: Option<i64>,
    pub last_attempt: Option<i64>,
    pub last_outcome: Option<Outcome>,
    pub failures: u32,
    pub last_error: Option<StoredFault>,
    pub damaged: bool,
    pub trial_failed: bool,
    pub last_trial: Option<i64>,
    pub last_check: Option<i64>,
    pub unusual: Option<Unusual>,
    /// Second half of a confirmed clean-up: data already marked is removed.
    pub cleanup_due: Option<i64>,
    pub password_checked: Option<i64>,
    pub sample: bool,
    pub proof: Option<Proof>,
    pub alarm: Option<Alarm>,
    pub harm: Option<Harm>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredFault {
    pub message: String,
    pub next: String,
}

impl From<&Fault> for StoredFault {
    fn from(f: &Fault) -> Self {
        Self { message: f.message.clone(), next: f.next.clone() }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: i64,
    pub plan_id: String,
    pub kind: String,
    pub reason: String,
    pub started: i64,
    pub finished: Option<i64>,
    pub outcome: Option<Outcome>,
    pub summary: serde_json::Value,
}

pub struct Db {
    conn: Mutex<Connection>,
}

type Out<T> = Result<T, Fault>;

impl From<rusqlite::Error> for Fault {
    fn from(e: rusqlite::Error) -> Self {
        Self::internal(format!("records: {e}"))
    }
}
impl From<serde_json::Error> for Fault {
    fn from(e: serde_json::Error) -> Self {
        Self::internal(format!("records: {e}"))
    }
}

impl Db {
    pub fn open(path: &Path) -> Out<Self> {
        Self::prepare(Connection::open(path)?)
    }

    fn prepare(mut conn: Connection) -> Out<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let have: usize = conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?.try_into().unwrap_or(0);
        if have > MIGRATIONS.len() {
            return Err(Fault::new(
                crate::core::fault::FaultKind::Refused,
                "These records were made by a newer version of Holdfast.",
                "Install the latest version.",
            ));
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(have) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", i64::try_from(i + 1).unwrap_or_default())?;
            tx.commit()?;
        }
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn setting(&self, key: &str) -> Out<Option<String>> {
        Ok(self.conn.lock().query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Out<()> {
        self.conn.lock().execute(
            "INSERT INTO settings VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2",
            [key, value],
        )?;
        Ok(())
    }

    pub fn plans(&self) -> Out<Vec<(Plan, PlanState)>> {
        let conn = self.conn.lock();
        let mut q = conn.prepare("SELECT plan, state FROM plans WHERE deleted_at IS NULL ORDER BY position")?;
        let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (p, s) = row?;
            out.push((serde_json::from_str(&p)?, serde_json::from_str(&s)?));
        }
        Ok(out)
    }

    pub fn plan(&self, id: &str) -> Out<(Plan, PlanState)> {
        let row: Option<(String, String)> = self
            .conn
            .lock()
            .query_row("SELECT plan, state FROM plans WHERE id = ?1 AND deleted_at IS NULL", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let (p, s) = row.ok_or_else(|| {
            Fault::new(crate::core::fault::FaultKind::NotFound, "That backup no longer exists.", "Choose another one in the list.")
        })?;
        Ok((serde_json::from_str(&p)?, serde_json::from_str(&s)?))
    }

    pub fn add_plan(&self, plan: &Plan, state: &PlanState) -> Out<()> {
        self.conn.lock().execute(
            "INSERT INTO plans (id, plan, state, position) VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(position), 0) + 1 FROM plans))",
            params![plan.id, serde_json::to_string(plan)?, serde_json::to_string(state)?],
        )?;
        Ok(())
    }

    pub fn save_plan(&self, plan: &Plan) -> Out<()> {
        self.conn.lock().execute("UPDATE plans SET plan = ?2 WHERE id = ?1", params![plan.id, serde_json::to_string(plan)?])?;
        Ok(())
    }

    /// Reads, changes and writes state in one step, so two jobs can't lose
    /// each other's changes.
    pub fn change_state(&self, id: &str, f: impl FnOnce(&mut PlanState)) -> Out<PlanState> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let raw: String = tx.query_row("SELECT state FROM plans WHERE id = ?1", [id], |r| r.get(0))?;
        let mut state: PlanState = serde_json::from_str(&raw)?;
        f(&mut state);
        tx.execute("UPDATE plans SET state = ?2 WHERE id = ?1", params![id, serde_json::to_string(&state)?])?;
        tx.commit()?;
        Ok(state)
    }

    pub fn delete_plan(&self, id: &str, at: Option<i64>) -> Out<()> {
        self.conn.lock().execute("UPDATE plans SET deleted_at = ?2 WHERE id = ?1", params![id, at])?;
        Ok(())
    }

    /// Forgets plans deleted before this start. Returns their ids so stored
    /// passwords can be removed as well.
    pub fn purge_deleted(&self) -> Out<Vec<String>> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let ids: Vec<String> = {
            let mut q = tx.prepare("SELECT id FROM plans WHERE deleted_at IS NOT NULL")?;
            q.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        for id in &ids {
            for t in ["DELETE FROM runs WHERE plan_id = ?1", "DELETE FROM snapshots WHERE plan_id = ?1", "DELETE FROM proven WHERE plan_id = ?1", "DELETE FROM judged WHERE plan_id = ?1", "DELETE FROM settings WHERE key = 'damage:' || ?1", "DELETE FROM plans WHERE id = ?1"] {
                tx.execute(t, [id])?;
            }
        }
        tx.commit()?;
        Ok(ids)
    }

    pub fn start_run(&self, plan: &str, kind: &str, reason: &str, now: i64) -> Out<i64> {
        let conn = self.conn.lock();
        conn.execute("INSERT INTO runs (plan_id, kind, reason, started) VALUES (?1, ?2, ?3, ?4)", params![plan, kind, reason, now])?;
        Ok(conn.last_insert_rowid())
    }

    pub fn finish_run(&self, id: i64, now: i64, outcome: Outcome, summary: &serde_json::Value, issues: &impl Serialize) -> Out<()> {
        self.conn.lock().execute(
            "UPDATE runs SET finished = ?2, outcome = ?3, summary = ?4, issues = ?5 WHERE id = ?1",
            params![id, now, outcome_text(outcome), summary.to_string(), serde_json::to_string(issues)?],
        )?;
        Ok(())
    }

    /// Runs that never finished: the computer lost power or Holdfast was ended.
    pub fn close_unfinished(&self, now: i64) -> Out<Vec<(String, String, i64)>> {
        let conn = self.conn.lock();
        let list: Vec<(String, String, i64)> = conn
            .prepare("SELECT plan_id, kind, started FROM runs WHERE finished IS NULL")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let summary = serde_json::json!({ "error": {
            "message": "The computer or Holdfast was shut down before this finished.",
            "next": "Finished work was kept. It will be tried again."
        }});
        conn.execute("UPDATE runs SET finished = ?1, outcome = 'failed', summary = ?2 WHERE finished IS NULL", params![now, summary.to_string()])?;
        Ok(list)
    }

    pub fn runs(&self, plan: &str, limit: u32, before: Option<i64>) -> Out<Vec<Run>> {
        let conn = self.conn.lock();
        let mut q = conn.prepare(
            "SELECT id, plan_id, kind, reason, started, finished, outcome, summary FROM runs
             WHERE plan_id = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3",
        )?;
        let rows = q.query_map(params![plan, before.unwrap_or(i64::MAX), limit], |r| {
            Ok(Run {
                id: r.get(0)?,
                plan_id: r.get(1)?,
                kind: r.get(2)?,
                reason: r.get(3)?,
                started: r.get(4)?,
                finished: r.get(5)?,
                outcome: r.get::<_, Option<String>>(6)?.and_then(|s| serde_json::from_value(s.into()).ok()),
                summary: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn run_issues(&self, run: i64) -> Out<serde_json::Value> {
        let s: Option<String> = self.conn.lock().query_row("SELECT issues FROM runs WHERE id = ?1", [run], |r| r.get(0)).optional()?;
        Ok(serde_json::from_str(s.as_deref().unwrap_or("[]"))?)
    }

    /// Known snapshots, oldest first, and how many of them can't be seen.
    pub fn snapshots(&self, plan: &str) -> Out<(Vec<SnapInfo>, usize)> {
        let conn = self.conn.lock();
        let mut q = conn.prepare("SELECT info, missing FROM snapshots WHERE plan_id = ?1 ORDER BY time")?;
        let rows: Vec<(String, bool)> = q.query_map([plan], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        let missing = rows.iter().filter(|r| r.1).count();
        let list = rows.iter().filter(|r| !r.1).map(|r| serde_json::from_str(&r.0)).collect::<Result<_, _>>()?;
        Ok((list, missing))
    }

    pub fn known_ids(&self, plan: &str) -> Out<Vec<String>> {
        let conn = self.conn.lock();
        let mut q = conn.prepare("SELECT id FROM snapshots WHERE plan_id = ?1")?;
        Ok(q.query_map([plan], |r| r.get(0))?.collect::<Result<_, _>>()?)
    }

    /// Stores what the repository shows. Snapshots that disappeared are only
    /// marked: they may be back when the drive behaves, and clean-up stops
    /// while any are missing.
    pub fn sync_snapshots(&self, plan: &str, seen: &[SnapInfo], exact: Option<&SnapInfo>) -> Out<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute("UPDATE snapshots SET missing = 1 WHERE plan_id = ?1", [plan])?;
        {
            // `exact` rows come from our own run and know more than the
            // repository does, such as which folder was missing.
            let mut put = tx.prepare(
                "INSERT INTO snapshots (plan_id, id, time, info, missing, exact) VALUES (?1, ?2, ?3, ?4, 0, ?5)
                 ON CONFLICT (plan_id, id) DO UPDATE SET missing = 0,
                   info = CASE WHEN excluded.exact >= exact THEN excluded.info ELSE info END,
                   exact = MAX(exact, excluded.exact)",
            )?;
            for s in seen {
                let own = exact.filter(|e| e.id == s.id);
                put.execute(params![plan, s.id, s.time, serde_json::to_string(own.unwrap_or(s))?, own.is_some()])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn proven(&self, plan: &str) -> Out<Proven> {
        let conn = self.conn.lock();
        let mut q = conn.prepare("SELECT key, at FROM proven WHERE plan_id = ?1")?;
        Ok(q.query_map([plan], |r| Ok((r.get::<_, Key>(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)
    }

    /// A content that failed loses its earlier proof.
    pub fn save_proven(&self, plan: &str, results: &[(Key, bool)], at: i64) -> Out<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for (key, ok) in results {
            if *ok {
                tx.execute(
                    "INSERT INTO proven VALUES (?1, ?2, ?3) ON CONFLICT (plan_id, key) DO UPDATE SET at = ?3",
                    params![plan, key, at],
                )?;
            } else {
                tx.execute("DELETE FROM proven WHERE plan_id = ?1 AND key = ?2", params![plan, key])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn judged(&self, plan: &str) -> Out<Judged> {
        let conn = self.conn.lock();
        let mut q = conn.prepare("SELECT key, health FROM judged WHERE plan_id = ?1")?;
        Ok(q.query_map([plan], |r| Ok((r.get::<_, Key>(0)?, Health::from_code(r.get(1)?))))?.collect::<Result<_, _>>()?)
    }

    pub fn save_judged(&self, plan: &str, results: &[(Key, Health)]) -> Out<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for (key, h) in results {
            tx.execute("INSERT OR REPLACE INTO judged VALUES (?1, ?2, ?3)", params![plan, key, h.code()])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn damage(&self, plan: &str) -> Out<Option<Report>> {
        Ok(self.setting(&format!("damage:{plan}"))?.and_then(|s| serde_json::from_str(&s).ok()))
    }

    /// Keeps the list and the count shown elsewhere in step.
    pub fn save_damage(&self, plan: &str, r: &Report) -> Out<Harm> {
        let harm = Harm {
            at: r.at,
            looked: r.looked,
            damaged: r.total,
            fixable: r.items.iter().filter(|i| i.good.is_some()).count() as u64,
            scrambled: r.items.iter().filter(|i| i.why == Health::Scrambled).count() as u64,
        };
        self.set_setting(&format!("damage:{plan}"), &serde_json::to_string(r)?)?;
        self.change_state(plan, |s| s.harm = Some(harm.clone()))?;
        Ok(harm)
    }

    pub fn forget_snapshots(&self, plan: &str, ids: &[String]) -> Out<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for id in ids {
            tx.execute("DELETE FROM snapshots WHERE plan_id = ?1 AND id = ?2", [plan, id])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn forget_missing(&self, plan: &str) -> Out<()> {
        self.conn.lock().execute("DELETE FROM snapshots WHERE plan_id = ?1 AND missing = 1", [plan])?;
        Ok(())
    }
}

fn outcome_text(o: Outcome) -> &'static str {
    match o {
        Outcome::Complete => "complete",
        Outcome::Partial => "partial",
        Outcome::Failed => "failed",
        Outcome::Cancelled => "cancelled",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        Db::prepare(Connection::open_in_memory().unwrap()).unwrap()
    }
    fn snap(id: &str, time: i64, missed: u64) -> SnapInfo {
        SnapInfo {
            id: id.into(), time, host: String::new(), name: String::new(), paths: vec![], files: 1, bytes: 1,
            new: 0, changed: 0, removed: 0, added_bytes: 0, missed, own: true,
        }
    }

    #[test]
    fn a_vanished_snapshot_is_remembered() {
        let d = db();
        d.sync_snapshots("p", &[snap("a", 1, 0), snap("b", 2, 0)], None).unwrap();
        d.sync_snapshots("p", &[snap("b", 2, 0)], None).unwrap();
        let (seen, missing) = d.snapshots("p").unwrap();
        assert_eq!((seen.len(), missing), (1, 1));
        assert_eq!(d.known_ids("p").unwrap().len(), 2);
        d.sync_snapshots("p", &[snap("a", 1, 0), snap("b", 2, 0)], None).unwrap();
        assert_eq!(d.snapshots("p").unwrap().1, 0);
    }

    #[test]
    fn records_from_the_first_version_open_and_proof_can_be_lost() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.execute("INSERT INTO plans VALUES ('p', '{}', '{}', 1, NULL)", []).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        let d = Db::prepare(conn).unwrap();
        d.save_proven("p", &[([1; 16], true), ([2; 16], true)], 5).unwrap();
        d.save_proven("p", &[([1; 16], false), ([2; 16], true)], 9).unwrap();
        assert_eq!(d.proven("p").unwrap(), Proven::from([([2; 16], 9)]));
    }

    #[test]
    fn a_later_refresh_does_not_whitewash_a_partial_backup() {
        let d = db();
        d.sync_snapshots("p", &[snap("a", 1, 0)], Some(&snap("a", 1, 7))).unwrap();
        d.sync_snapshots("p", &[snap("a", 1, 0)], None).unwrap();
        assert_eq!(d.snapshots("p").unwrap().0[0].missed, 7);
    }

    #[test]
    fn an_unfinished_run_is_closed_as_failed() {
        let d = db();
        d.start_run("p", "backup", "onTime", 5).unwrap();
        assert_eq!(d.close_unfinished(9).unwrap().len(), 1);
        assert_eq!(d.runs("p", 10, None).unwrap()[0].outcome, Some(Outcome::Failed));
        assert!(d.close_unfinished(9).unwrap().is_empty());
    }
}
