// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Restore tests: take real files out of the backup and check them, because a
//! backup nobody has restored from is only a hope.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rand::RngExt;
use rayon::prelude::*;
use rustic_core::TreeId;
use rustic_core::repofile::Node;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::browse::{name_of, snapshot};
use super::engine::{FullRepo, Job};
use super::fault::{Fault, FaultKind, Res, contain};
use super::model::{IssueKind, Proof};
use super::restore::write_verified;
use super::source::is_online_only;

const PICK_BYTES: u64 = 50 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialFile {
    pub path: String,
    pub size: u64,
    pub ok: bool,
    /// Also identical to the file on this computer, which hasn't changed since.
    pub matches_original: bool,
    pub detail: String,
    pub snapshot_time: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialReport {
    pub passed: bool,
    /// Every failure up to 200, then a few that passed.
    pub files: Vec<TrialFile>,
    pub tested: u64,
    pub bytes: u64,
    /// Compared with the original on this computer as well.
    pub matched: u64,
    pub failed: u64,
    pub proof: Option<Proof>,
    pub seconds: f64,
}

/// Walks a random route through the folders, so no full listing is needed.
fn pick(repo: &FullRepo, root: TreeId) -> Res<Option<(Vec<String>, Node)>> {
    let mut rng = rand::rng();
    let mut tree = root;
    let mut path = Vec::new();
    loop {
        let mut nodes: Vec<Node> = repo
            .get_tree(&tree)?
            .nodes
            .into_iter()
            .filter(|n| n.is_dir() || (n.is_file() && n.meta.size <= PICK_BYTES))
            .collect();
        if nodes.is_empty() {
            return Ok(None);
        }
        let node = nodes.swap_remove(rng.random_range(0..nodes.len()));
        path.push(name_of(&node));
        match node.subtree {
            Some(t) if node.is_dir() => tree = t,
            _ if node.is_file() => return Ok(Some((path, node))),
            _ => return Ok(None),
        }
    }
}

/// `C`, `Users`, `me` back to `C:\Users\me`, for looking only.
pub fn original_of(path: &[String]) -> Option<PathBuf> {
    super::place::original(path, ToOwned::to_owned)
}

fn same_bytes(a: &Path, b: &Path) -> std::io::Result<bool> {
    let (mut a, mut b) = (fs::File::open(a)?, fs::File::open(b)?);
    let (mut x, mut y) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    loop {
        let n = a.read(&mut x)?;
        if n == 0 {
            return Ok(b.read(&mut y)? == 0);
        }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

fn unchanged_original(path: &[String], node: &Node) -> Option<PathBuf> {
    let p = original_of(path)?;
    let m = fs::metadata(&p).ok()?;
    // Opening it would download it again.
    if is_online_only(&m) {
        return None;
    }
    let mtime = rustic_core::jiff::Timestamp::try_from(m.modified().ok()?).ok()?;
    (m.len() == node.meta.size && Some(mtime) == node.meta.mtime).then_some(p)
}

/// Stands for a file's contents, whatever its name. Proof follows a file that
/// was renamed, and is lost when it changes.
pub type Key = [u8; 16];

pub fn key_of(node: &Node) -> Key {
    let mut h = Sha256::new();
    for id in node.content.as_deref().unwrap_or_default() {
        h.update(id.to_hex().as_str());
    }
    let mut k = Key::default();
    k.copy_from_slice(&h.finalize()[..16]);
    k
}

/// Stores findings about contents.
pub type Save<'a, T> = &'a dyn Fn(&[(Key, T)]) -> Res<()>;

/// When each content was last taken out of the backup and found right.
pub type Proven = HashMap<Key, i64>;

/// Calls `f` for every file below a tree.
pub fn each_file(repo: &FullRepo, job: &Job, root: TreeId, f: &mut impl FnMut(&[String], &Node) -> Res<()>) -> Res<()> {
    fn walk(repo: &FullRepo, job: &Job, tree: TreeId, path: &mut Vec<String>, f: &mut impl FnMut(&[String], &Node) -> Res<()>) -> Res<()> {
        job.check_cancel()?;
        for n in repo.get_tree(&tree)?.nodes {
            path.push(name_of(&n));
            if n.is_file() {
                f(path, &n)?;
            } else if let Some(t) = n.subtree {
                walk(repo, job, t, path, f)?;
            }
            path.pop();
        }
        Ok(())
    }
    walk(repo, job, root, &mut Vec::new(), f)
}

/// How much of a snapshot has been restored and checked so far.
pub fn count(repo: &FullRepo, job: &Job, snap: &(String, i64), known: &Proven) -> Res<Proof> {
    contain(|| {
        let mut p = Proof { snapshot_time: snap.1, ..Proof::default() };
        each_file(repo, job, snapshot(repo, &snap.0)?.tree, &mut |_, n| {
            p.files += 1;
            p.bytes += n.meta.size;
            if let Some(at) = known.get(&key_of(n)) {
                p.proven += 1;
                p.proven_bytes += n.meta.size;
                p.oldest = Some(p.oldest.map_or(*at, |o| o.min(*at)));
            } else if n.meta.size <= QUIET.bytes {
                p.within_reach += 1;
            }
            Ok(())
        })?;
        Ok(p)
    })
}

/// How far one test may go.
#[derive(Debug, Clone, Copy)]
pub struct Limit {
    pub bytes: u64,
    pub files: usize,
    pub time: Duration,
}

/// For tests that run by themselves.
pub const QUIET: Limit = Limit { bytes: 1 << 30, files: 5_000, time: Duration::from_secs(60) };
/// Reading from a server or online storage can cost money.
pub const FRUGAL: Limit = Limit { bytes: 200 << 20, files: 200, time: Duration::from_secs(60) };
/// For someone who wants to be sure about every file.
pub const ALL: Limit = Limit { bytes: u64::MAX, files: usize::MAX, time: Duration::MAX };

const LISTED: usize = 12;
const BATCH: usize = 64;

enum Tried {
    Done(TrialFile, Key),
    /// This computer couldn't hold the copy, which says nothing about the backup.
    NoPlace(String),
}

fn try_one(repo: &FullRepo, job: &Job, path: &[String], node: &Node, time: i64, out: &Path) -> Tried {
    job.meter.file(&super::place::text(path));
    let result = write_verified(repo, &Job { control: job.control.clone(), ..Job::new() }, node, out);
    let mut file = TrialFile {
        path: super::place::text(path),
        size: node.meta.size,
        ok: false,
        matches_original: false,
        detail: String::new(),
        snapshot_time: time,
    };
    let done = match result {
        Ok(_) => {
            file.ok = true;
            if let Some(orig) = unchanged_original(path, node)
                && let Ok(same) = same_bytes(&orig, out)
            {
                file.matches_original = same;
                // Same size and date but other contents: either the
                // disk or the backup is wrong.
                file.ok = same;
                if !same {
                    file.detail = "Differs from the file on this computer although its date and size are the same.".into();
                }
            }
            Tried::Done(file, key_of(node))
        }
        Err(t) if t.kind == IssueKind::Damaged => {
            file.detail = t.detail;
            Tried::Done(file, key_of(node))
        }
        Err(t) => Tried::NoPlace(t.detail),
    };
    let _ = fs::remove_file(out);
    job.meter.add(1);
    done
}

pub struct Trial<'a> {
    /// (id, time), oldest first.
    pub snaps: &'a [(String, i64)],
    pub known: Proven,
    pub limit: Limit,
    /// Free space where the temporary copies go.
    pub room: u64,
    pub work_dir: &'a Path,
    /// Called as results come in, so stopping early keeps what was proven.
    pub save: Save<'a, bool>,
}

/// Restores files to a temporary folder, checks them and deletes them again.
/// Files that were never tested come first, then those tested longest ago. A
/// few come from an older snapshot.
pub fn run(repo: &FullRepo, job: &Job, mut t: Trial<'_>, now: i64) -> Res<TrialReport> {
    contain(|| {
        let started = Instant::now();
        let (latest, older) = t.snaps.split_last().ok_or_else(|| {
            Fault::new(FaultKind::NotFound, "There is nothing to test yet.", "Run a backup first.")
        })?;
        job.meter.begin("Choosing files to test", 0);
        let root = snapshot(repo, &latest.0)?.tree;
        // Half the free space at most, for up to a batch of files at once.
        let biggest = t.room / 2;
        let mut open: HashMap<Key, (Option<i64>, u64)> = HashMap::new();
        each_file(repo, job, root, &mut |_, n| {
            if n.meta.size <= biggest {
                let k = key_of(n);
                open.entry(k).or_insert_with(|| (t.known.get(&k).copied(), n.meta.size));
            }
            Ok(())
        })?;
        let mut order: Vec<(Option<i64>, Key, u64)> = open.into_iter().map(|(k, (at, size))| (at, k, size)).collect();
        // Keys are as good as random, so ties are spread over all folders.
        order.sort_unstable();
        if t.limit.bytes == u64::MAX && order.first().is_some_and(|o| o.0.is_none()) {
            // Someone asked for all of it: carry on where the last test ended.
            order.retain(|o| o.0.is_none());
        }
        let (mut wanted, mut sum) = (HashSet::new(), 0_u64);
        for (_, k, size) in order {
            if wanted.len() < t.limit.files && sum.saturating_add(size) <= t.limit.bytes {
                sum += size;
                wanted.insert(k);
            }
        }

        fs::create_dir_all(t.work_dir)?;
        let mut old_ones: Vec<(Vec<String>, Node, i64)> = Vec::new();
        if t.limit.bytes != u64::MAX && !older.is_empty() {
            let (id, time) = &older[rand::rng().random_range(0..older.len())];
            let root = snapshot(repo, id)?.tree;
            for _ in 0..12 {
                if old_ones.len() < 3
                    && let Some((path, node)) = pick(repo, root)?
                    && node.meta.size <= biggest
                    && !old_ones.iter().any(|(p, _, _)| *p == path)
                {
                    old_ones.push((path, node, *time));
                }
            }
        }
        if wanted.is_empty() && old_ones.is_empty() {
            return Err(Fault::new(
                FaultKind::NotFound,
                "The backup holds no files that could be tested.",
                "Check that the chosen folders contain files, and that this computer has free space for a copy.",
            ));
        }

        job.meter.begin("Restoring files to check them", (wanted.len() + old_ones.len()) as u64);
        let (mut good, mut bad) = (Vec::new(), Vec::new());
        let (mut tested, mut bytes, mut matched, mut failed) = (0_u64, 0_u64, 0_u64, 0_u64);
        let mut no_place = None;
        let room = t.room;
        let mut test = |batch: &mut Vec<(Vec<String>, Node, i64)>| -> Res<()> {
            let tried: Vec<Tried> = batch
                .par_iter()
                .enumerate()
                .map(|(i, (path, node, time))| try_one(repo, job, path, node, *time, &t.work_dir.join(format!("sample-{i}"))))
                .collect();
            batch.clear();
            let mut results = Vec::new();
            for r in tried {
                match r {
                    Tried::NoPlace(why) => no_place = Some(why),
                    Tried::Done(f, key) => {
                        tested += 1;
                        bytes += f.size;
                        matched += u64::from(f.matches_original);
                        results.push((key, f.ok));
                        if f.ok {
                            t.known.insert(key, now);
                            if good.len() < LISTED {
                                good.push(f);
                            }
                        } else {
                            failed += 1;
                            t.known.remove(&key);
                            if bad.len() < 200 {
                                bad.push(f);
                            }
                        }
                    }
                }
            }
            (t.save)(&results)?;
            job.check_cancel()
        };
        test(&mut old_ones)?;
        let (mut batch, mut held) = (Vec::with_capacity(BATCH), 0_u64);
        each_file(repo, job, root, &mut |path, node| {
            if started.elapsed() < t.limit.time && wanted.remove(&key_of(node)) {
                if held + node.meta.size > (room / 2).min(2 << 30) && !batch.is_empty() {
                    test(&mut batch)?;
                    held = 0;
                }
                held += node.meta.size;
                batch.push((path.to_vec(), node.clone(), latest.1));
                if batch.len() == BATCH {
                    test(&mut batch)?;
                    held = 0;
                }
            }
            Ok(())
        })?;
        test(&mut batch)?;
        if tested == 0 {
            let mut f = Fault::new(
                FaultKind::DiskFull,
                "The test copies couldn't be saved on this computer, so nothing was tested.",
                "Free some space on the drive Windows is on and try again. This says nothing about the backup itself.",
            );
            f.detail = no_place;
            return Err(f);
        }
        let proof = count(repo, job, latest, &t.known)?;
        bad.extend(good);
        Ok(TrialReport { passed: failed == 0, files: bad, tested, bytes, matched, failed, proof: Some(proof), seconds: started.elapsed().as_secs_f64() })
    })
}
