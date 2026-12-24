// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Cancel, pause and progress for one running job.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use rustic_core::{Progress, ProgressBars, ProgressType, RusticProgress};
use serde::Serialize;

use super::source::IssueLog;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PauseReason {
    User,
    Battery,
    Metered,
}

/// Shared between the job's worker threads and whoever is steering it.
#[derive(Debug, Default)]
pub struct Control {
    cancelled: AtomicBool,
    pauses: Mutex<Vec<PauseReason>>,
    wake: Condvar,
}

impl Control {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        // Take the lock so a thread about to wait cannot miss the wake-up.
        drop(self.pauses.lock());
        self.wake.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn set_paused(&self, reason: PauseReason, on: bool) {
        let mut pauses = self.pauses.lock();
        pauses.retain(|r| *r != reason);
        if on {
            pauses.push(reason);
        }
        drop(pauses);
        self.wake.notify_all();
    }

    pub fn paused_by(&self) -> Option<PauseReason> {
        self.pauses.lock().first().copied()
    }

    /// Waits while paused. Returns false once the job has been cancelled.
    pub fn checkpoint(&self) -> bool {
        if self.is_cancelled() {
            return false;
        }
        let mut pauses = self.pauses.lock();
        while !pauses.is_empty() && !self.is_cancelled() {
            self.wake.wait_for(&mut pauses, Duration::from_secs(1));
        }
        !self.is_cancelled()
    }
}

/// Numbers the interface polls. Written from many threads, so all atomic.
#[derive(Debug, Default)]
pub struct Meter {
    phase: Mutex<String>,
    current: Mutex<String>,
    done: AtomicU64,
    total: AtomicU64,
    files: AtomicU64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeterReading {
    pub phase: String,
    pub current: String,
    pub done: u64,
    pub total: u64,
    pub files: u64,
}

impl Meter {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn begin(&self, phase: &str, total: u64) {
        phase.clone_into(&mut self.phase.lock());
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }

    pub fn set_total(&self, total: u64) {
        self.total.store(total, Ordering::Relaxed);
    }

    pub fn add(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }

    pub fn file(&self, path: &str) {
        path.clone_into(&mut self.current.lock());
        self.files.fetch_add(1, Ordering::Relaxed);
    }

    pub fn read(&self) -> MeterReading {
        MeterReading {
            phase: self.phase.lock().clone(),
            current: self.current.lock().clone(),
            done: self.done.load(Ordering::Relaxed),
            total: self.total.load(Ordering::Relaxed),
            files: self.files.load(Ordering::Relaxed),
        }
    }
}

/// Feeds rustic's progress callbacks into a [`Meter`], and its per-file
/// errors into the [`IssueLog`] so nothing it skips goes unreported.
#[derive(Debug, Clone)]
pub struct Bars {
    pub meter: Arc<Meter>,
    pub issues: Arc<IssueLog>,
}

impl ProgressBars for Bars {
    fn progress(&self, kind: ProgressType, prefix: &str) -> Progress {
        let phase = plain_phase(prefix);
        if let Some(phase) = phase {
            self.meter.begin(phase, 0);
        }
        Progress::new(Bar {
            meter: self.meter.clone(),
            issues: self.issues.clone(),
            counts: phase.is_some() && !matches!(kind, ProgressType::Spinner),
        })
    }
}

fn plain_phase(prefix: &str) -> Option<&'static str> {
    Some(match prefix {
        "backing up..." => "Copying changed files",
        "reading index..." => "Reading the backup's index",
        "listing packs..." => "Checking that every stored piece is there",
        "checking trees..." => "Checking every folder in every snapshot",
        "reading pack data..." => "Reading back stored data",
        "finding used blobs..." => "Working out what is still needed",
        "getting packs from repository..." => "Listing stored data",
        "repacking tree blobs..." | "repacking data blobs..." | "repacking..." => {
            "Rearranging stored data"
        }
        "removing old index files..." | "removing old packs..." | "removing unindexed packs..." => {
            "Removing data no snapshot needs"
        }
        "removing snapshots..." => "Removing snapshots",
        _ => return None,
    })
}

#[derive(Debug)]
struct Bar {
    meter: Arc<Meter>,
    issues: Arc<IssueLog>,
    counts: bool,
}

impl RusticProgress for Bar {
    fn is_hidden(&self) -> bool {
        // rustic only measures the total size for bars that are visible.
        !self.counts
    }
    fn set_length(&self, len: u64) {
        if self.counts {
            self.meter.set_total(len);
        }
    }
    fn set_title(&self, _title: &str) {}
    fn inc(&self, inc: u64) {
        if self.counts {
            self.meter.add(inc);
        }
    }
    fn finish(&self) {}
    fn error(&self, item: Option<&str>, during: &str, message: &str) {
        tracing::warn!(during, "source item could not be backed up");
        self.issues.from_engine(item, message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_releases_a_paused_worker() {
        let c = Control::new();
        c.set_paused(PauseReason::Battery, true);
        let waiter = c.clone();
        let t = std::thread::spawn(move || waiter.checkpoint());
        std::thread::sleep(Duration::from_millis(30));
        assert!(!t.is_finished());
        c.cancel();
        assert!(!t.join().unwrap());
    }

    #[test]
    fn every_pause_reason_must_clear_before_work_resumes() {
        let c = Control::new();
        c.set_paused(PauseReason::Battery, true);
        c.set_paused(PauseReason::User, true);
        c.set_paused(PauseReason::Battery, false);
        assert_eq!(c.paused_by(), Some(PauseReason::User));
        c.set_paused(PauseReason::User, false);
        assert!(c.checkpoint());
    }
}
