// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Finds files that were emptied, cut short or scrambled, and brings back the
//! last good version of each. Restoring a whole day would lose good work that
//! is newer, so every file gets the snapshot that suits it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use rayon::prelude::*;
use rustic_core::TreeId;
use rustic_core::repofile::Node;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::browse::{name_of, snapshot};
use super::engine::{FullRepo, Job};
use super::fault::{Fault, FaultKind, Res, contain};
use super::model::{IssueKind, Outcome};
use super::restore::{Conflict, RestoreReport, Trouble, ends, original_location, safe_name, set_time, settle, write_verified};
use super::sound::{self, Health};
use super::source::is_online_only;
use super::trial::{Key, Save, each_file, key_of, original_of};

/// Damaged files are moved here, inside their own backed-up folder, so the
/// move is instant and can be undone by hand.
pub const ASIDE: &str = "Set aside by Holdfast";
const MAX: usize = 5000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Good {
    pub snapshot: String,
    pub time: i64,
    pub size: u64,
    pub modified: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Harmed {
    /// Where the file belongs.
    pub path: Vec<String>,
    /// Its name now, if something renamed it.
    pub now_called: Option<String>,
    pub why: Health,
    pub size: u64,
    pub modified: Option<i64>,
    /// The newest version that is still what its name says.
    pub good: Option<Good>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub at: i64,
    /// False when only the backup could be looked at, as on another computer.
    pub on_this_pc: bool,
    /// Files of a kind that can be judged.
    pub looked: u64,
    /// Not reached this time, or not readable.
    pub left: u64,
    pub items: Vec<Harmed>,
    pub total: u64,
}

pub type Judged = HashMap<Key, Health>;

pub struct Look<'a> {
    /// (id, time), oldest first.
    pub snaps: &'a [(String, i64)],
    pub judged: Judged,
    pub on_this_pc: bool,
    pub limit: Duration,
    pub save: Save<'a, Health>,
}

/// Remembers that someone called this very file fine.
pub fn dismissal(h: &Harmed) -> Key {
    let mut s = Sha256::new();
    s.update(b"dismissed");
    for p in &h.path {
        s.update(p.as_bytes());
        s.update([0]);
    }
    s.update(h.size.to_le_bytes());
    s.update(h.modified.unwrap_or_default().to_le_bytes());
    let mut k = Key::default();
    k.copy_from_slice(&s.finalize()[..16]);
    k
}

fn millis(m: &fs::Metadata) -> Option<i64> {
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(t.as_millis()).ok()
}

struct Task {
    path: Vec<String>,
    node: Node,
}

struct Seen {
    path: Vec<String>,
    now_called: Option<String>,
    size: u64,
    modified: Option<i64>,
    health: Health,
    /// Set when the backup holds exactly these contents.
    key: Option<Key>,
}

fn seen(path: &[String], name: &str, size: u64, modified: Option<i64>, health: Health, key: Option<Key>) -> Seen {
    let mut path = path.to_vec();
    let real = sound::true_name(name).unwrap_or(name).to_owned();
    let now_called = (real != name).then(|| name.to_owned());
    if let Some(last) = path.last_mut() {
        *last = real;
    }
    Seen { path, now_called, size, modified, health, key }
}

/// Files whose name got a stranger's ending, for each name they had before.
fn renamed_in(dir: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some(real) = sound::true_name(&name).filter(|r| *r != name) {
            out.insert(real.to_owned(), name);
        }
    }
    out
}

fn from_repo(repo: &FullRepo, name: &str, node: &Node) -> Result<Option<Health>, Trouble> {
    let (head, tail) = ends(repo, node, sound::END)?;
    Ok(sound::judge(name, node.meta.size, &head, &tail))
}

/// `Err` means it couldn't be read, which says nothing about its contents.
fn look_at(repo: &FullRepo, t: &Task, on_this_pc: bool, judged: &Judged, renamed: &HashMap<PathBuf, HashMap<String, String>>) -> Result<Option<Seen>, ()> {
    let name = t.path.last().map_or("", String::as_str);
    let key = key_of(&t.node);
    let when = t.node.meta.mtime.map(|m| m.as_millisecond());
    if !on_this_pc {
        let health = match judged.get(&key) {
            Some(h) => Some(*h),
            None => from_repo(repo, name, &t.node).map_err(|_| ())?,
        };
        return Ok(health.map(|h| seen(&t.path, name, t.node.meta.size, when, h, Some(key))));
    }
    let Some(at) = original_of(&t.path) else { return Ok(None) };
    let (at, name) = match fs::metadata(&at) {
        Ok(_) => (at, name.to_owned()),
        // Gone, or renamed by whatever scrambled it.
        Err(_) => {
            let found = at.parent().and_then(|d| Some((d, renamed.get(d)?.get(name)?)));
            let Some((dir, other)) = found else { return Ok(None) };
            (dir.join(other), other.clone())
        }
    };
    let m = fs::metadata(&at).map_err(|_| ())?;
    if !m.is_file() || is_online_only(&m) {
        return Ok(None);
    }
    let same = m.len() == t.node.meta.size && millis(&m) == when && Some(&name) == t.path.last();
    let known = same.then(|| judged.get(&key)).flatten();
    let health = match known {
        Some(h) => Some(*h),
        None => sound::judge_file(&at, &name).map_err(|_| ())?,
    };
    Ok(health.map(|h| seen(&t.path, &name, m.len(), millis(&m), h, same.then_some(key))))
}

pub fn survey(repo: &FullRepo, job: &Job, mut look: Look<'_>, now: i64) -> Res<Report> {
    contain(|| {
        let started = Instant::now();
        let mut out = Report { at: now, on_this_pc: look.on_this_pc, ..Report::default() };
        let Some((latest, _)) = look.snaps.last() else { return Ok(out) };
        job.meter.begin("Finding files to look at", 0);
        let mut tasks = Vec::new();
        each_file(repo, job, snapshot(repo, latest)?.tree, &mut |path, node| {
            let judged = path.last().is_some_and(|n| sound::true_name(n).is_some());
            if judged && !path.iter().any(|p| p == ASIDE) {
                tasks.push(Task { path: path.to_vec(), node: node.clone() });
            }
            Ok(())
        })?;
        // One listing for each folder that lost files, not one for each file.
        let mut renamed = HashMap::new();
        if look.on_this_pc {
            for t in &tasks {
                if let Some(at) = original_of(&t.path)
                    && let Some(dir) = at.parent()
                    && !renamed.contains_key(dir)
                    && !at.exists()
                {
                    renamed.insert(dir.to_owned(), renamed_in(dir));
                }
            }
        }
        // What is already known costs nothing, so it never waits.
        tasks.sort_by_key(|t| !look.judged.contains_key(&key_of(&t.node)));
        job.meter.begin("Looking for damaged files", tasks.len() as u64);
        let mut harmed: Vec<Seen> = Vec::new();
        for (i, batch) in tasks.chunks(256).enumerate() {
            job.check_cancel()?;
            if i > 0 && started.elapsed() > look.limit {
                out.left += (tasks.len() - i * 256) as u64;
                break;
            }
            let (here, judged) = (look.on_this_pc, &look.judged);
            let results: Vec<_> = batch.par_iter().map(|t| look_at(repo, t, here, judged, &renamed)).collect();
            job.meter.add(batch.len() as u64);
            let mut fresh = Vec::new();
            for r in results {
                match r {
                    Err(()) => out.left += 1,
                    Ok(None) => {}
                    Ok(Some(s)) => {
                        out.looked += 1;
                        if let Some(k) = s.key
                            && look.judged.insert(k, s.health).is_none()
                        {
                            fresh.push((k, s.health));
                        }
                        if s.health != Health::Fine {
                            harmed.push(s);
                        }
                    }
                }
            }
            (look.save)(&fresh)?;
        }

        // A renamed file and its old name can both be in the snapshot.
        let mut items: BTreeMap<Vec<String>, Harmed> = BTreeMap::new();
        for s in harmed {
            let h = Harmed { path: s.path, now_called: s.now_called, why: s.health, size: s.size, modified: s.modified, good: None };
            let healthy_twin = h.now_called.is_some() && look.on_this_pc && original_of(&h.path).is_some_and(|p| p.exists());
            if !healthy_twin && look.judged.get(&dismissal(&h)) != Some(&Health::Fine) {
                items.insert(h.path.clone(), h);
            }
        }
        find_good(repo, job, &mut look, &mut items)?;
        // An empty file that never held anything isn't damaged.
        let mut items: Vec<Harmed> = items.into_values().filter(|h| h.why != Health::Empty || h.good.is_some()).collect();
        items.sort_by_key(|h| h.good.is_none());
        out.total = items.len() as u64;
        items.truncate(MAX);
        out.items = items;
        Ok(out)
    })
}

type Folder = Rc<HashMap<String, Node>>;

/// Goes back in time until every damaged file has a healthy version.
fn find_good(repo: &FullRepo, job: &Job, look: &mut Look<'_>, items: &mut BTreeMap<Vec<String>, Harmed>) -> Res<()> {
    let mut open: HashSet<Vec<String>> = items.keys().cloned().collect();
    job.meter.begin("Finding the last good version of each", open.len() as u64);
    for (id, time) in look.snaps.iter().rev() {
        if open.is_empty() {
            break;
        }
        job.check_cancel()?;
        let root = snapshot(repo, id)?.tree;
        let mut folders: HashMap<TreeId, Folder> = HashMap::new();
        let mut fresh = Vec::new();
        let mut done = Vec::new();
        for path in &open {
            let Some(node) = find(repo, root, path, &mut folders)? else { continue };
            if !node.is_file() || node.meta.size == 0 {
                continue;
            }
            let key = key_of(&node);
            let health = if let Some(h) = look.judged.get(&key) {
                *h
            } else {
                // Unreadable data can't be a good version.
                let Ok(Some(h)) = from_repo(repo, path.last().map_or("", String::as_str), &node) else { continue };
                look.judged.insert(key, h);
                fresh.push((key, h));
                h
            };
            if health == Health::Fine {
                done.push((path.clone(), Good { snapshot: id.clone(), time: *time, size: node.meta.size, modified: node.meta.mtime.map(|m| m.as_millisecond()) }));
            }
        }
        (look.save)(&fresh)?;
        job.meter.add(done.len() as u64);
        for (path, good) in done {
            open.remove(&path);
            if let Some(h) = items.get_mut(&path) {
                h.good = Some(good);
            }
        }
    }
    Ok(())
}

fn find(repo: &FullRepo, root: TreeId, path: &[String], folders: &mut HashMap<TreeId, Folder>) -> Res<Option<Node>> {
    let mut tree = root;
    for (i, part) in path.iter().enumerate() {
        let folder = match folders.get(&tree) {
            Some(f) => f.clone(),
            None => {
                let f: Folder = Rc::new(repo.get_tree(&tree)?.nodes.into_iter().map(|n| (name_of(&n), n)).collect());
                folders.insert(tree, f.clone());
                f
            }
        };
        let Some(node) = folder.get(part) else { return Ok(None) };
        if i + 1 == path.len() {
            return Ok(Some(node.clone()));
        }
        let Some(t) = node.subtree else { return Ok(None) };
        tree = t;
    }
    Ok(None)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    pub path: Vec<String>,
    pub now_called: Option<String>,
    pub snapshot: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RescueRequest {
    pub picks: Vec<Pick>,
    /// `None` puts the good versions back in place.
    pub destination: Option<PathBuf>,
}

struct Plan {
    node: Node,
    to: PathBuf,
    /// The damaged file and where it goes first.
    aside: Option<(PathBuf, PathBuf)>,
}

fn plan(pick: &Pick, node: Node, sources: &[PathBuf], req: &RescueRequest, stamp: &str) -> Res<Plan> {
    if let Some(d) = &req.destination {
        let mut to = d.clone();
        to.extend(pick.path.iter().map(|p| safe_name(p)));
        return Ok(Plan { node, to, aside: None });
    }
    let nowhere = || Fault::new(FaultKind::Invalid, "These files don't belong to a folder of this backup on this computer.", "Choose a folder to restore them to.");
    let to = original_location(&pick.path).ok_or_else(nowhere)?;
    let home = sources
        .iter()
        .filter(|s| to.starts_with(s))
        .max_by_key(|s| s.as_os_str().len())
        .map(|s| if s.is_file() { s.parent().map_or_else(|| s.clone(), Path::to_owned) } else { s.clone() })
        .ok_or_else(nowhere)?;
    let bad = pick.now_called.as_ref().map_or_else(|| to.clone(), |n| to.with_file_name(safe_name(n)));
    let rest = bad.strip_prefix(&home).map_err(|_| nowhere())?;
    let put = home.join(ASIDE).join(stamp).join(rest);
    Ok(Plan { node, to, aside: Some((bad, put)) })
}

fn bring_back(repo: &FullRepo, job: &Job, p: &Plan) -> Result<Option<u64>, Trouble> {
    let other = |detail: &str| Trouble { kind: IssueKind::Other, detail: detail.into() };
    if let Some((bad, _)) = &p.aside {
        // Either may have been repaired since the list was made.
        for at in [bad, &p.to] {
            let name = at.file_name().unwrap_or_default().to_string_lossy();
            if let Ok(m) = fs::symlink_metadata(at)
                && (!m.is_file() || matches!(sound::judge_file(at, &name), Ok(None | Some(Health::Fine))))
            {
                return Ok(None);
            }
        }
    }
    let dir = p.to.parent().ok_or_else(|| other("no folder"))?;
    fs::create_dir_all(dir).map_err(|e| Trouble::io(&e))?;
    let tmp = p.to.with_file_name(format!("{}.holdfast-part", p.to.file_name().unwrap_or_default().to_string_lossy()));
    // Nothing is touched until the good version is safely on the disk.
    let result = write_verified(repo, job, &p.node, &tmp).and_then(|n| {
        set_time(&tmp, &p.node);
        let moved = match &p.aside {
            Some((bad, put)) if bad.exists() => {
                if let Some(d) = put.parent() {
                    fs::create_dir_all(d).map_err(|e| Trouble::io(&e))?;
                }
                if put.exists() {
                    return Err(other("the damaged file couldn't be set aside"));
                }
                fs::rename(bad, put).map_err(|e| Trouble::io(&e))?;
                Some((bad, put))
            }
            _ => None,
        };
        settle(&tmp, &p.to, Conflict::KeepBoth).inspect_err(|_| {
            if let Some((bad, put)) = moved {
                let _ = fs::rename(put, bad);
            }
        })?;
        Ok(Some(n))
    });
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Brings back the chosen files. Damaged ones are moved, never deleted.
pub fn rescue(repo: &FullRepo, job: &Job, sources: &[PathBuf], req: &RescueRequest, stamp: &str) -> Res<(RestoreReport, Vec<PathBuf>)> {
    contain(|| {
        let started = Instant::now();
        job.meter.begin("Finding the good versions", 0);
        let mut roots: HashMap<&str, TreeId> = HashMap::new();
        let mut folders = HashMap::new();
        let mut plans = Vec::new();
        for pick in &req.picks {
            if pick.path.is_empty() {
                continue;
            }
            let root = match roots.get(pick.snapshot.as_str()) {
                Some(r) => *r,
                None => {
                    let r = snapshot(repo, &pick.snapshot)?.tree;
                    roots.insert(&pick.snapshot, r);
                    r
                }
            };
            match find(repo, root, &pick.path, &mut folders)?.filter(Node::is_file) {
                Some(node) => plans.push(plan(pick, node, sources, req, stamp)?),
                None => job.issues.add(&super::place::text(&pick.path), IssueKind::Other, "It isn't in that snapshot any more."),
            }
        }
        job.meter.begin("Restoring and checking files", plans.iter().map(|p| p.node.meta.size).sum());
        let (mut files, mut bytes, mut skipped) = (0, 0, 0);
        let mut aside = Vec::new();
        for p in &plans {
            job.check_cancel()?;
            let shown = p.to.display().to_string();
            job.meter.file(&shown);
            match bring_back(repo, job, p) {
                Ok(Some(n)) => {
                    files += 1;
                    bytes += n;
                    // `…\Set aside by Holdfast\<date>`, for opening it later.
                    if let Some(top) = p.aside.as_ref().and_then(|(_, put)| put.ancestors().find(|a| a.ends_with(stamp)))
                        && !aside.iter().any(|a: &PathBuf| a == top)
                    {
                        aside.push(top.to_owned());
                    }
                }
                Ok(None) => skipped += 1,
                Err(_) if job.control.is_cancelled() => {}
                Err(t) => job.issues.add(&shown, t.kind, t.detail),
            }
        }
        let totals = job.issues.totals();
        let report = RestoreReport {
            outcome: if totals.missed == 0 { Outcome::Complete } else { Outcome::Partial },
            files,
            bytes,
            skipped,
            issues: totals.listed,
            failed_total: totals.missed,
            destination: req.destination.as_ref().map_or_else(|| "their original places".into(), |d| d.display().to_string()),
            seconds: started.elapsed().as_secs_f64(),
        };
        aside.retain(|a| a.is_dir());
        Ok((report, aside))
    })
}
