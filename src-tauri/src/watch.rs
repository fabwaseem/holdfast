// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Notices within seconds when files are being scrambled, long before the
//! next backup would. It only listens: the system says which files changed, and
//! a sample of them is looked at when many change at once.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher, event::ModifyKind};
use parking_lot::Mutex;
use rayon::prelude::*;

use crate::core::model::Alarm;
use crate::core::rescue::ASIDE;
use crate::core::sound::{self, Health};
use crate::core::source::is_online_only;

const WINDOW: Duration = Duration::from_secs(180);
/// People seldom save this many documents and photos in three minutes, and
/// copying them in is told apart by looking at what is in them.
const MANY: usize = 20;
const SAMPLE: usize = 24;
const REMEMBERED: usize = 4000;

type Recent = Arc<Mutex<VecDeque<(Instant, PathBuf)>>>;

struct Listening {
    folders: Vec<PathBuf>,
    recent: Recent,
    _watcher: RecommendedWatcher,
}

#[derive(Default)]
pub struct Tripwire(Mutex<HashMap<String, Listening>>);

fn note(recent: &Recent, e: Event) {
    if !matches!(e.kind, EventKind::Create(_) | EventKind::Modify(ModifyKind::Any | ModifyKind::Data(_) | ModifyKind::Name(_))) {
        return;
    }
    let mut r = recent.lock();
    for p in e.paths {
        let ours = p.components().any(|c| c.as_os_str() == ASIDE);
        if !ours && p.file_name().is_some_and(|n| sound::true_name(&n.to_string_lossy()).is_some()) {
            if r.len() >= REMEMBERED {
                r.pop_front();
            }
            r.push_back((Instant::now(), p));
        }
    }
}

/// Looks at a sample. Files that can't be read are left out.
fn sample(paths: &[PathBuf]) -> (u64, Vec<PathBuf>) {
    // A renamed file is reported under both names, and only one still exists.
    let here: Vec<&PathBuf> = paths.par_iter().filter(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && !is_online_only(&m))).collect();
    let step = (here.len() / SAMPLE).max(1);
    let found: Vec<(PathBuf, Health)> = here
        .par_iter()
        .step_by(step)
        .filter_map(|p| {
            Some((p.to_path_buf(), sound::judge_file(p, &p.file_name()?.to_string_lossy()).ok()??))
        })
        .collect();
    (found.len() as u64, found.into_iter().filter(|f| f.1 == Health::Scrambled).map(|f| f.0).collect())
}

impl Tripwire {
    /// Listens to exactly these folders. Only for drives that stay: listening
    /// would keep a stick from being removed safely.
    pub fn listen(&self, plan: &str, folders: &[PathBuf]) {
        let mut all = self.0.lock();
        if all.get(plan).is_some_and(|l| l.folders == folders) {
            return;
        }
        all.remove(plan);
        if folders.is_empty() {
            return;
        }
        let recent = Recent::default();
        let to = recent.clone();
        let made = notify::recommended_watcher(move |e: notify::Result<Event>| {
            if let Ok(e) = e {
                note(&to, e);
            }
        });
        let mut watcher = match made {
            Ok(w) => w,
            Err(e) => return tracing::warn!("can't listen for changes: {e}"),
        };
        for f in folders {
            if let Err(e) = watcher.watch(f, RecursiveMode::Recursive) {
                tracing::warn!("can't listen for changes in a folder: {e}");
            }
        }
        all.insert(plan.to_owned(), Listening { folders: folders.to_vec(), recent, _watcher: watcher });
    }

    pub fn keep_only(&self, plans: &[String]) {
        self.0.lock().retain(|k, _| plans.contains(k));
    }

    pub fn check(&self, plan: &str, now: i64) -> Option<Alarm> {
        let recent = self.0.lock().get(plan)?.recent.clone();
        let paths: Vec<PathBuf> = {
            let mut r = recent.lock();
            while r.front().is_some_and(|(t, _)| t.elapsed() > WINDOW) {
                r.pop_front();
            }
            let mut p: Vec<PathBuf> = r.iter().map(|(_, p)| p.clone()).collect();
            p.sort_unstable();
            p.dedup();
            p
        };
        if paths.len() < MANY {
            return None;
        }
        let (looked, scrambled) = sample(&paths);
        let alarm = looked >= 10 && scrambled.len() as u64 * 2 >= looked;
        if !alarm {
            return None;
        }
        recent.lock().clear();
        Some(Alarm { at: now, changed: paths.len() as u64, looked, scrambled: scrambled.len() as u64, example: scrambled.first().map(|p| shown(p)).unwrap_or_default() })
    }
}

fn shown(p: &Path) -> String {
    p.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::Rng;

    fn wait_for(t: &Tripwire, n: usize) {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            let recent = t.0.lock().get("p").map(|l| l.recent.clone());
            let names: std::collections::HashSet<PathBuf> = recent.iter().flat_map(|r| r.lock().iter().map(|x| x.1.clone()).collect::<Vec<_>>()).collect();
            if names.len() >= n {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the system didn't report {n} changes");
    }

    #[test]
    fn scrambling_raises_the_alarm_and_ordinary_work_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let t = Tripwire::default();
        t.listen("p", &[dir.path().to_owned()]);
        for i in 0..30 {
            std::fs::write(dir.path().join(format!("Letter {i}.txt")), "Dear Sam, the roof is fixed. ".repeat(100)).unwrap();
        }
        wait_for(&t, 30);
        assert!(t.check("p", 1).is_none(), "copying letters in is fine");

        for i in 0..30 {
            let mut b = vec![0; 3000];
            rand::rng().fill_bytes(&mut b);
            b[0] = 1;
            let p = dir.path().join(format!("Letter {i}.txt"));
            std::fs::write(&p, b).unwrap();
            std::fs::rename(&p, dir.path().join(format!("Letter {i}.txt.locked"))).unwrap();
        }
        wait_for(&t, 60);
        let a = t.check("p", 2).expect("alarm");
        assert!(a.scrambled >= 10 && a.example.ends_with(".locked"), "{a:?}");
        assert!(t.check("p", 3).is_none(), "said once");
        t.keep_only(&[]);
        assert!(t.check("p", 4).is_none());
    }
}
