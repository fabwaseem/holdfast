// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Looking inside snapshots: folders, search across time, versions of a file.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rustic_core::TreeId;
use rustic_core::repofile::{Node, NodeType, SnapshotFile};
use serde::{Deserialize, Serialize};

use super::engine::{FullRepo, Job};
use super::fault::{Fault, FaultKind, Res, contain};
use super::trial::{Key, each_file, key_of};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum EntryKind {
    Folder,
    File,
    Link,
    Other,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub kind: EntryKind,
    pub size: u64,
    pub modified: Option<i64>,
}

pub fn kind_of(node: &Node) -> EntryKind {
    match node.node_type {
        NodeType::Dir => EntryKind::Folder,
        NodeType::File => EntryKind::File,
        NodeType::Symlink { .. } => EntryKind::Link,
        _ => EntryKind::Other,
    }
}

pub fn name_of(node: &Node) -> String {
    node.name().to_string_lossy().into_owned()
}

/// Actual stored length. The recorded size can differ if the file was being
/// written to during the backup.
pub fn size_of(node: &Node) -> u64 {
    node.meta.size
}

fn modified(node: &Node) -> Option<i64> {
    node.meta.mtime.map(|t| t.as_millisecond())
}

fn no_snapshot() -> Fault {
    Fault::new(FaultKind::NotFound, "That snapshot is no longer in the backup.", "Refresh the history and choose another.")
}

pub fn snapshot(repo: &FullRepo, id: &str) -> Res<SnapshotFile> {
    let id = id.parse().map_err(|_| no_snapshot())?;
    let mut s: SnapshotFile = repo.get_file(&id)?;
    s.id = id;
    Ok(s)
}

/// Finds a node by its path parts. An empty path gives `None`: the top.
pub fn locate(repo: &FullRepo, root: TreeId, path: &[String]) -> Res<Option<Node>> {
    let mut tree = root;
    let mut found = None;
    for (i, part) in path.iter().enumerate() {
        let node = repo.get_tree(&tree)?.nodes.into_iter().find(|n| name_of(n) == *part).ok_or_else(|| {
            Fault::new(FaultKind::NotFound, format!("\u{201c}{part}\u{201d} isn't in this snapshot."), "Choose another snapshot, or go up a folder.")
        })?;
        if i + 1 < path.len() {
            tree = node.subtree.ok_or_else(|| Fault::new(FaultKind::NotFound, format!("\u{201c}{part}\u{201d} isn't a folder."), "Go up a folder."))?;
        }
        found = Some(node);
    }
    Ok(found)
}

pub fn list(repo: &FullRepo, snap: &str, path: &[String]) -> Res<Vec<Entry>> {
    contain(|| {
        let root = snapshot(repo, snap)?.tree;
        let tree = match locate(repo, root, path)? {
            None => root,
            Some(n) => n.subtree.ok_or_else(|| Fault::new(FaultKind::Invalid, "That's a file, not a folder.", "Go up a folder."))?,
        };
        let mut out: Vec<Entry> = repo
            .get_tree(&tree)?
            .nodes
            .iter()
            .map(|n| Entry { name: name_of(n), kind: kind_of(n), size: size_of(n), modified: modified(n) })
            .collect();
        out.sort_by_cached_key(|e| (e.kind != EntryKind::Folder, e.name.to_lowercase()));
        Ok(out)
    })
}

/// The deepest folder that contains everything, so browsing starts somewhere
/// useful instead of at `C`.
pub fn starting_path(repo: &FullRepo, snap: &str) -> Res<Vec<String>> {
    contain(|| {
        let mut tree = snapshot(repo, snap)?.tree;
        let mut path = Vec::new();
        loop {
            let nodes = repo.get_tree(&tree)?.nodes;
            match nodes.as_slice() {
                [only] if only.is_dir() => {
                    path.push(name_of(only));
                    match only.subtree {
                        Some(t) => tree = t,
                        None => return Ok(path),
                    }
                }
                _ => return Ok(path),
            }
        }
    })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub path: Vec<String>,
    pub kind: EntryKind,
    pub size: u64,
    pub modified: Option<i64>,
    /// Newest snapshot that has it, and how many do.
    pub newest: String,
    pub newest_time: i64,
    pub oldest_time: i64,
    pub snapshots: usize,
    /// Not in the latest snapshot searched: deleted or moved since.
    pub gone: bool,
    /// For a folder that was lost whole: the files in it.
    pub files: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub hits: Vec<Hit>,
    pub capped: bool,
    pub searched: usize,
}

const MAX_HITS: usize = 1000;

/// Matches found below one tree. Snapshots share most trees, so each is only
/// ever read once.
type Below = Rc<Vec<(Vec<String>, EntryKind, u64, Option<i64>)>>;

fn below(repo: &FullRepo, job: &Job, tree: TreeId, want: &dyn Fn(&str) -> bool, memo: &mut HashMap<TreeId, Below>) -> Res<Below> {
    if let Some(b) = memo.get(&tree) {
        return Ok(b.clone());
    }
    job.check_cancel()?;
    job.meter.add(1);
    let mut out = Vec::new();
    for n in repo.get_tree(&tree)?.nodes {
        let name = name_of(&n);
        if want(&name) {
            out.push((vec![name.clone()], kind_of(&n), size_of(&n), modified(&n)));
        }
        if let Some(t) = n.subtree {
            for (p, k, s, m) in below(repo, job, t, want, memo)?.iter() {
                let mut path = Vec::with_capacity(p.len() + 1);
                path.push(name.clone());
                path.extend(p.iter().cloned());
                out.push((path, *k, *s, *m));
            }
        }
    }
    let out = Rc::new(out);
    memo.insert(tree, out.clone());
    Ok(out)
}

type NameTest = Box<dyn Fn(&str) -> bool>;

/// `*` and `?` work as wildcards; anything else matches part of the name.
pub fn matcher(query: &str) -> Res<NameTest> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Err(Fault::new(FaultKind::Invalid, "Type part of a file name to search.", "For example: invoice, or *.pdf"));
    }
    if q.contains(['*', '?']) {
        let o = ignore::overrides::OverrideBuilder::new("")
            .add(&q.replace(['/', '\\'], ""))
            .and_then(|b| b.build())
            .map_err(|_| Fault::new(FaultKind::Invalid, "That search pattern isn't valid.", "Use * for any text and ? for one character."))?;
        Ok(Box::new(move |n| o.matched(n.to_lowercase(), false).is_whitelist()))
    } else {
        Ok(Box::new(move |n| n.to_lowercase().contains(&q)))
    }
}

/// `snaps` are (id, time) oldest first.
pub fn search(repo: &FullRepo, job: &Job, snaps: &[(String, i64)], query: &str) -> Res<Found> {
    contain(|| {
        let want = matcher(query)?;
        job.meter.begin("Searching every snapshot", 0);
        let mut memo = HashMap::new();
        let mut hits: HashMap<Vec<String>, Hit> = HashMap::new();
        let mut capped = false;
        // Newest first, so a full list still holds the most recent matches.
        for (i, (id, time)) in snaps.iter().rev().enumerate() {
            let root = snapshot(repo, id)?.tree;
            for (path, kind, size, modified) in below(repo, job, root, &want, &mut memo)?.iter() {
                if let Some(h) = hits.get_mut(path) {
                    h.snapshots += 1;
                    h.oldest_time = *time;
                } else if hits.len() < MAX_HITS {
                    hits.insert(path.clone(), Hit {
                        path: path.clone(), kind: *kind, size: *size, modified: *modified,
                        newest: id.clone(), newest_time: *time, oldest_time: *time, snapshots: 1, gone: i > 0, files: None,
                    });
                } else {
                    capped = true;
                }
            }
        }
        let mut hits: Vec<Hit> = hits.into_values().collect();
        hits.sort_by(|a, b| b.newest_time.cmp(&a.newest_time).then_with(|| a.path.cmp(&b.path)));
        Ok(Found { hits, capped, searched: snaps.len() })
    })
}

const MAX_LOST: usize = 500;

/// Files that disappeared between two snapshots and never came back, newest
/// loss first. Files that only moved are left out, and so is anything
/// `on_disk` still finds. A folder lost whole is one entry.
pub fn lost(repo: &FullRepo, job: &Job, snaps: &[(String, i64)], on_disk: &dyn Fn(&[String]) -> bool) -> Res<Found> {
    contain(|| {
        let mut out = Found { hits: Vec::new(), capped: false, searched: snaps.len() };
        let Some((latest, _)) = snaps.last() else { return Ok(out) };
        job.meter.begin("Looking for lost files", 0);
        let last_root = snapshot(repo, latest)?.tree;
        let mut present: HashSet<Key> = HashSet::new();
        each_file(repo, job, last_root, &mut |_, n| {
            present.insert(key_of(n));
            Ok(())
        })?;
        let mut newer = last_root;
        for (id, time) in snaps.iter().rev().skip(1) {
            let older = snapshot(repo, id)?.tree;
            let mut removed = Vec::new();
            vanished(repo, job, older, Some(newer), &mut Vec::new(), &mut removed)?;
            for (path, node) in removed {
                if out.hits.iter().any(|h| h.path == path) || on_disk(&path) || matches!(locate(repo, last_root, &path), Ok(Some(_))) {
                    continue;
                }
                let hit = |path: Vec<String>, n: &Node, size: u64, files: Option<u64>| Hit {
                    path, kind: kind_of(n), size, modified: modified(n), newest: id.clone(),
                    newest_time: *time, oldest_time: *time, snapshots: 1, gone: true, files,
                };
                if let Some(tree) = node.subtree {
                    let (mut inside, mut all) = (Vec::new(), 0_u64);
                    each_file(repo, job, tree, &mut |p, n| {
                        all += 1;
                        let full: Vec<String> = path.iter().chain(p).cloned().collect();
                        if n.meta.size > 0 && !present.contains(&key_of(n)) && !on_disk(&full) {
                            inside.push((full, n.clone()));
                        }
                        Ok(())
                    })?;
                    if all > 0 && inside.len() as u64 == all {
                        out.hits.push(hit(path, &node, inside.iter().map(|(_, n)| size_of(n)).sum(), Some(all)));
                    } else {
                        out.hits.extend(inside.into_iter().map(|(p, n)| hit(p, &n, size_of(&n), None)));
                    }
                } else if node.is_file() && node.meta.size > 0 && !present.contains(&key_of(&node)) {
                    let size = size_of(&node);
                    out.hits.push(hit(path, &node, size, None));
                }
                if out.hits.len() >= MAX_LOST {
                    out.hits.truncate(MAX_LOST);
                    out.capped = true;
                    return Ok(out);
                }
            }
            newer = older;
        }
        Ok(out)
    })
}

/// Collects what one tree has and a newer one doesn't. Equal folders are
/// skipped unread.
fn vanished(repo: &FullRepo, job: &Job, older: TreeId, newer: Option<TreeId>, path: &mut Vec<String>, out: &mut Vec<(Vec<String>, Node)>) -> Res<()> {
    if Some(older) == newer {
        return Ok(());
    }
    job.check_cancel()?;
    let now: HashMap<String, Node> = match newer {
        Some(t) => repo.get_tree(&t)?.nodes.into_iter().map(|n| (name_of(&n), n)).collect(),
        None => HashMap::new(),
    };
    for n in repo.get_tree(&older)?.nodes {
        let name = name_of(&n);
        path.push(name.clone());
        match (n.subtree, now.get(&name)) {
            (Some(t), Some(Node { subtree: Some(u), .. })) => vanished(repo, job, t, Some(*u), path, out)?,
            (_, Some(_)) => {}
            (_, None) => out.push((path.clone(), n)),
        }
        path.pop();
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    /// First snapshot holding this content.
    pub snapshot: String,
    pub first_time: i64,
    pub last_time: i64,
    pub snapshots: usize,
    pub size: u64,
    pub modified: Option<i64>,
}

/// Distinct contents of one file over time, newest first.
pub fn versions(repo: &FullRepo, job: &Job, snaps: &[(String, i64)], path: &[String]) -> Res<Vec<Version>> {
    contain(|| {
        let mut out: Vec<Version> = Vec::new();
        let mut last: Option<Vec<rustic_core::DataId>> = None;
        for (id, time) in snaps {
            job.check_cancel()?;
            let root = snapshot(repo, id)?.tree;
            let node = match locate(repo, root, path) {
                Ok(Some(n)) if n.is_file() => n,
                Ok(_) => continue,
                Err(f) if f.kind == FaultKind::NotFound => {
                    last = None;
                    continue;
                }
                Err(f) => return Err(f),
            };
            let content = node.content.clone().unwrap_or_default();
            match out.last_mut() {
                Some(v) if last.as_ref() == Some(&content) => {
                    v.last_time = *time;
                    v.snapshots += 1;
                }
                _ => out.push(Version {
                    snapshot: id.clone(), first_time: *time, last_time: *time, snapshots: 1,
                    size: size_of(&node), modified: modified(&node),
                }),
            }
            last = Some(content);
        }
        out.reverse();
        Ok(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_terms() {
        assert!(matcher("Inv").unwrap()("my invoice.pdf"));
        let pdf = matcher("*.PDF").unwrap();
        assert!(pdf("a.pdf") && !pdf("a.pdfx"));
        assert!(matcher("  ").is_err());
    }
}
