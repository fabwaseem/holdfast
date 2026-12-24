// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! What changed between two snapshots or two versions of a file.

use rustic_core::TreeId;
use rustic_core::repofile::Node;
use serde::Serialize;
use similar::{ChangeTag, TextDiff};

use super::browse::{EntryKind, kind_of, locate, name_of, snapshot};
use super::engine::{FullRepo, Job};
use super::fault::{Fault, FaultKind, Res, contain};

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Added,
    Changed,
    Removed,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub path: Vec<String>,
    pub change: ChangeKind,
    pub kind: EntryKind,
    pub before: u64,
    pub after: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    pub items: Vec<Change>,
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
}

const MAX_ITEMS: usize = 3000;

fn walk(repo: &FullRepo, job: &Job, a: Option<TreeId>, b: Option<TreeId>, path: &mut Vec<String>, out: &mut Changes) -> Res<()> {
    if a == b {
        return Ok(());
    }
    job.check_cancel()?;
    let load = |t: Option<TreeId>| -> Res<Vec<Node>> { Ok(match t { Some(t) => repo.get_tree(&t)?.nodes, None => Vec::new() }) };
    let (old, new) = (load(a)?, load(b)?);
    let find = |list: &[Node], n: &Node| list.iter().position(|x| x.name == n.name);
    for n in &new {
        let before = find(&old, n).map(|i| &old[i]);
        path.push(name_of(n));
        let same_kind = before.is_some_and(|o| kind_of(o) == kind_of(n));
        if n.is_dir() {
            walk(repo, job, before.filter(|_| same_kind).and_then(|o| o.subtree), n.subtree, path, out)?;
        } else if !same_kind {
            push(out, path, ChangeKind::Added, n, 0, n.meta.size);
        } else if before.is_some_and(|o| o.content != n.content) {
            push(out, path, ChangeKind::Changed, n, before.map_or(0, |o| o.meta.size), n.meta.size);
        }
        path.pop();
    }
    for o in &old {
        if find(&new, o).is_none_or(|i| kind_of(&new[i]) != kind_of(o)) {
            path.push(name_of(o));
            if o.is_dir() {
                walk(repo, job, o.subtree, None, path, out)?;
            } else {
                push(out, path, ChangeKind::Removed, o, o.meta.size, 0);
            }
            path.pop();
        }
    }
    Ok(())
}

fn push(out: &mut Changes, path: &[String], change: ChangeKind, n: &Node, before: u64, after: u64) {
    match change {
        ChangeKind::Added => out.added += 1,
        ChangeKind::Changed => out.changed += 1,
        ChangeKind::Removed => out.removed += 1,
    }
    if out.items.len() < MAX_ITEMS {
        out.items.push(Change { path: path.to_vec(), change, kind: kind_of(n), before, after });
    }
}

pub fn snapshots(repo: &FullRepo, job: &Job, older: &str, newer: &str) -> Res<Changes> {
    contain(|| {
        let (a, b) = (snapshot(repo, older)?.tree, snapshot(repo, newer)?.tree);
        let mut out = Changes::default();
        walk(repo, job, Some(a), Some(b), &mut Vec::new(), &mut out)?;
        Ok(out)
    })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    /// `same`, `gone` or `new`
    pub kind: &'static str,
    pub old_no: Option<usize>,
    pub new_no: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum FileDiff {
    Same,
    Text { groups: Vec<Vec<Line>>, added: usize, removed: usize },
    /// Too large or not text. Sizes are all that can be compared usefully.
    Opaque { before: u64, after: u64 },
}

const MAX_TEXT: u64 = 2 * 1024 * 1024;

fn text(repo: &FullRepo, node: &Node) -> Res<Option<String>> {
    if node.meta.size > MAX_TEXT {
        return Ok(None);
    }
    let mut buf = Vec::new();
    repo.dump(node, &mut buf)?;
    if buf.contains(&0) {
        return Ok(None);
    }
    Ok(String::from_utf8(buf).ok())
}

pub fn file(repo: &FullRepo, path: &[String], older: &str, newer: &str) -> Res<FileDiff> {
    contain(|| {
        let get = |snap: &str| -> Res<Node> {
            locate(repo, snapshot(repo, snap)?.tree, path)?
                .filter(Node::is_file)
                .ok_or_else(|| Fault::new(FaultKind::Invalid, "Only files can be compared.", "Choose a file."))
        };
        let (a, b) = (get(older)?, get(newer)?);
        if a.content == b.content {
            return Ok(FileDiff::Same);
        }
        let (Some(x), Some(y)) = (text(repo, &a)?, text(repo, &b)?) else {
            return Ok(FileDiff::Opaque { before: a.meta.size, after: b.meta.size });
        };
        let diff = TextDiff::from_lines(&x, &y);
        let (mut added, mut removed) = (0, 0);
        let groups = diff
            .grouped_ops(3)
            .iter()
            .map(|ops| {
                ops.iter()
                    .flat_map(|op| diff.iter_changes(op))
                    .map(|c| Line {
                        kind: match c.tag() {
                            ChangeTag::Equal => "same",
                            ChangeTag::Delete => { removed += 1; "removed" }
                            ChangeTag::Insert => { added += 1; "added" }
                        },
                        old_no: c.old_index().map(|i| i + 1),
                        new_no: c.new_index().map(|i| i + 1),
                        text: c.value().trim_end_matches(['\r', '\n']).chars().take(2000).collect(),
                    })
                    .collect()
            })
            .collect();
        Ok(FileDiff::Text { groups, added, removed })
    })
}
