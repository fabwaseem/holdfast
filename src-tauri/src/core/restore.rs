// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Writes files back out of a snapshot.
//!
//! Holdfast doesn't use rustic's own restore because that one stops the whole
//! run at the first damaged piece and overwrites what is in the way. Here each
//! file stands on its own: it is written beside its destination, read back and
//! compared with the stored checksums, and only then given its real name.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime};

use parking_lot::Mutex;
use rayon::prelude::*;
use rustic_core::repofile::{BlobType, Node, NodeType};
use rustic_core::{BlobId, DataId, TreeId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::browse::{locate, name_of, snapshot};
use super::engine::{FullRepo, Job};
use super::fault::{Fault, FaultKind, Res, contain};
use super::model::{Issue, IssueKind, Outcome};
use super::source::classify_code;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Conflict {
    /// Give the restored file a new name.
    KeepBoth,
    /// Leave the existing file alone.
    Skip,
    Replace,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreRequest {
    pub snapshot: String,
    /// Path parts of each chosen item. Empty means everything.
    pub items: Vec<Vec<String>>,
    /// None puts items back where they came from.
    pub destination: Option<PathBuf>,
    pub conflict: Conflict,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    pub outcome: Outcome,
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
    pub issues: Vec<Issue>,
    pub failed_total: u64,
    pub destination: String,
    pub seconds: f64,
}

struct Task {
    node: Node,
    dest: PathBuf,
}

#[derive(Default)]
struct Plan {
    dirs: Vec<(PathBuf, Node)>,
    files: Vec<Task>,
    links: Vec<Task>,
    bytes: u64,
}

/// Makes a stored name safe to create. A hostile or foreign repository can
/// hold names such as `..` or `a/b`. Everything else is allowed here.
#[cfg(not(windows))]
pub fn safe_name(name: &str) -> String {
    let s = name.replace(['/', '\0'], "_");
    if matches!(s.as_str(), "" | "." | "..") { "_".repeat(s.len().max(1)) } else { s }
}

/// Makes a stored name safe to create on Windows. A hostile or foreign
/// repository can hold names such as `..`, `a\b` or `CON`.
#[cfg(windows)]
pub fn safe_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    if s.chars().all(|c| c == '.') {
        s = "_".repeat(s.len().max(1));
    }
    while s.ends_with(['.', ' ']) {
        s.pop();
        s.push('_');
    }
    let stem = s.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || (stem.chars().count() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.chars().nth(3).is_some_and(|c| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³')));
    if device { format!("_{s}") } else { s }
}

/// `C`, `Users`, `me` back to `C:\Users\me`.
pub fn original_location(path: &[String]) -> Option<PathBuf> {
    super::place::original(path, safe_name)
}

fn gather(repo: &FullRepo, job: &Job, node: Node, dest: PathBuf, plan: &mut Plan) -> Res<()> {
    match node.node_type {
        NodeType::Dir => {
            job.check_cancel()?;
            match node.subtree {
                Some(tree) => match repo.get_tree(&tree) {
                    Ok(t) => gather_all(repo, job, t.nodes, &dest, plan)?,
                    Err(_) if job.control.is_cancelled() => return Err(Fault::cancelled()),
                    Err(e) => job.issues.add(&dest.display().to_string(), IssueKind::Damaged, e.display_log()),
                },
                None => job.issues.add(&dest.display().to_string(), IssueKind::Damaged, "The folder's contents aren't recorded."),
            }
            plan.dirs.push((dest, node));
        }
        NodeType::File => {
            plan.bytes += node.meta.size;
            plan.files.push(Task { node, dest });
        }
        NodeType::Symlink { .. } => plan.links.push(Task { node, dest }),
        _ => job.issues.add(&dest.display().to_string(), IssueKind::Other, "This kind of item can't be recreated here."),
    }
    Ok(())
}

fn gather_all(repo: &FullRepo, job: &Job, nodes: Vec<Node>, dest: &Path, plan: &mut Plan) -> Res<()> {
    // Windows treats A.txt and a.txt as one file; Linux backups can hold both.
    let mut taken = HashSet::new();
    for n in nodes {
        let name = name_of(&n);
        let safe = safe_name(&name);
        let mut unique = safe.clone();
        let mut i = 2;
        while !taken.insert(unique.to_lowercase()) {
            unique = numbered(&safe, &format!(" ({i})"));
            i += 1;
        }
        let path = dest.join(&unique);
        if unique != name {
            job.issues.add(&path.display().to_string(), IssueKind::Renamed, format!("Was called \u{201c}{name}\u{201d}, which Windows can't use here."));
        }
        gather(repo, job, n, path, plan)?;
    }
    Ok(())
}

fn numbered(name: &str, suffix: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem}{suffix}.{ext}"),
        _ => format!("{name}{suffix}"),
    }
}

/// Why one file couldn't be restored.
pub struct Trouble {
    pub kind: IssueKind,
    pub detail: String,
}

impl Trouble {
    pub fn io(e: &std::io::Error) -> Self {
        let kind = match classify_code(e.raw_os_error()) {
            IssueKind::Locked => IssueKind::Locked,
            IssueKind::Denied => IssueKind::Denied,
            _ => IssueKind::WriteError,
        };
        Self { kind, detail: e.to_string() }
    }
}

fn blob(repo: &FullRepo, id: &DataId) -> Result<bytes::Bytes, Trouble> {
    let damaged = |detail: String| Trouble { kind: IssueKind::Damaged, detail };
    let data = contain(|| Ok(repo.get_blob_cached(&BlobId::from(*id), BlobType::Data)?))
        .map_err(|f| damaged(f.detail.unwrap_or(f.message)))?;
    if hex::encode(Sha256::digest(&data)) != id.to_hex().as_str() {
        return Err(damaged("stored data doesn't match its checksum".into()));
    }
    Ok(data)
}

/// The first and last `len` bytes of a stored file, without the rest.
pub fn ends(repo: &FullRepo, node: &Node, len: usize) -> Result<(Vec<u8>, Vec<u8>), Trouble> {
    let ids = node.content.as_deref().unwrap_or_default();
    let mut head = Vec::new();
    for id in ids {
        if head.len() >= len {
            break;
        }
        head.extend_from_slice(&blob(repo, id)?);
    }
    let mut tail: Vec<u8> = Vec::new();
    for id in ids.iter().rev() {
        if tail.len() >= len {
            break;
        }
        let mut b = blob(repo, id)?.to_vec();
        b.append(&mut tail);
        tail = b;
    }
    head.truncate(len);
    tail.drain(..tail.len().saturating_sub(len));
    Ok((head, tail))
}

/// Writes a file's contents and reads them back from disk. Returns its length.
pub fn write_verified(repo: &FullRepo, job: &Job, node: &Node, to: &Path) -> Result<u64, Trouble> {
    let stop = || Trouble { kind: IssueKind::Other, detail: "stopped".into() };
    let ids = node.content.as_deref().unwrap_or_default();
    let mut lens = Vec::with_capacity(ids.len());
    let mut new = fs::OpenOptions::new();
    new.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Nobody else may read along before the file has its own permissions.
        new.mode(0o600);
    }
    let mut file = new.open(to).map_err(|e| Trouble::io(&e))?;
    for id in ids {
        if !job.control.checkpoint() {
            return Err(stop());
        }
        let data = blob(repo, id)?;
        file.write_all(&data).map_err(|e| Trouble::io(&e))?;
        lens.push(data.len());
        job.meter.add(data.len() as u64);
    }
    file.sync_data().map_err(|e| Trouble::io(&e))?;
    drop(file);

    let mut back = BufReader::with_capacity(1 << 20, File::open(to).map_err(|e| Trouble::io(&e))?);
    let mut total = 0;
    let bad = || Trouble { kind: IssueKind::WriteError, detail: "what was written to the disk doesn't match the backup".into() };
    for (id, len) in ids.iter().zip(lens) {
        if !job.control.checkpoint() {
            return Err(stop());
        }
        let mut buf = vec![0; len];
        back.read_exact(&mut buf).map_err(|_| bad())?;
        if hex::encode(Sha256::digest(&buf)) != id.to_hex().as_str() {
            return Err(bad());
        }
        total += len as u64;
    }
    if back.read(&mut [0]).map_err(|_| bad())? != 0 {
        return Err(bad());
    }
    Ok(total)
}

/// Gives a restored item its date and, where the system has them, its
/// permissions. Never the right to run as someone else.
pub fn set_time(path: &Path, node: &Node) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // A backup made on Windows holds no useful permissions.
        let mode = node.meta.mode.map(|m| m & 0o777).filter(|m| *m != 0).unwrap_or(if node.is_dir() { 0o755 } else { 0o644 });
        if let Err(e) = fs::set_permissions(path, fs::Permissions::from_mode(mode)) {
            tracing::debug!(%e, "couldn't set a restored item's permissions");
        }
    }
    if let Some(t) = node.meta.mtime {
        let when = SystemTime::from(t);
        let mut o = fs::OpenOptions::new();
        // A folder can only be opened for reading outside Windows.
        #[cfg(not(windows))]
        o.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            o.write(true);
            // FILE_FLAG_BACKUP_SEMANTICS opens folders too.
            o.custom_flags(0x0200_0000);
        }
        if let Err(e) = o.open(path).and_then(|f| f.set_modified(when)) {
            tracing::debug!(%e, "couldn't set a restored item's date");
        }
    }
}

enum Done {
    Written(u64),
    Skipped,
}

/// Renames without replacing anything, trying new names until one is free.
pub fn settle(tmp: &Path, dest: &Path, conflict: Conflict) -> Result<Option<PathBuf>, Trouble> {
    if conflict == Conflict::Replace {
        fs::rename(tmp, dest).map_err(|e| Trouble::io(&e))?;
        return Ok(Some(dest.to_owned()));
    }
    let name = dest.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut target = dest.to_owned();
    for i in 1..10_000 {
        // A hard link fails if the name is taken, with no gap between looking
        // and writing.
        match fs::hard_link(tmp, &target) {
            Ok(()) => {
                fs::remove_file(tmp).map_err(|e| Trouble::io(&e))?;
                return Ok(Some(target));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            // exFAT and FAT drives have no hard links.
            Err(_) if !target.exists() => {
                fs::rename(tmp, &target).map_err(|e| Trouble::io(&e))?;
                return Ok(Some(target));
            }
            Err(_) => {}
        }
        if conflict == Conflict::Skip {
            return Ok(None);
        }
        let suffix = if i == 1 { " (restored)".to_owned() } else { format!(" (restored {i})") };
        target = dest.with_file_name(numbered(&name, &suffix));
    }
    Err(Trouble { kind: IssueKind::WriteError, detail: "too many files with this name already".into() })
}

fn restore_file(repo: &FullRepo, job: &Job, task: &Task, conflict: Conflict) -> Result<Done, Trouble> {
    if conflict == Conflict::Skip && task.dest.exists() {
        job.meter.add(task.node.meta.size);
        return Ok(Done::Skipped);
    }
    if task.dest.is_dir() && conflict == Conflict::Replace {
        return Err(Trouble { kind: IssueKind::WriteError, detail: "there is a folder with this name".into() });
    }
    let name = task.dest.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let tmp = task.dest.with_file_name(format!("{name}.holdfast-part"));
    let result = write_verified(repo, job, &task.node, &tmp).and_then(|n| {
        set_time(&tmp, &task.node);
        Ok(settle(&tmp, &task.dest, conflict)?.map_or(Done::Skipped, |_| Done::Written(n)))
    });
    if !matches!(result, Ok(Done::Written(_))) {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(windows)]
fn make_link(target: &Path, at: &Path) -> std::io::Result<()> {
    let real = at.parent().map_or_else(|| target.to_owned(), |p| p.join(target));
    if real.is_dir() {
        std::os::windows::fs::symlink_dir(target, at)
    } else {
        std::os::windows::fs::symlink_file(target, at)
    }
}

#[cfg(not(windows))]
fn make_link(target: &Path, at: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

fn build_plan(repo: &FullRepo, job: &Job, root: TreeId, req: &RestoreRequest) -> Res<Plan> {
    let mut plan = Plan::default();
    if req.items.is_empty() || req.items.iter().any(Vec::is_empty) {
        let nodes = repo.get_tree(&root)?.nodes;
        match &req.destination {
            Some(d) => gather_all(repo, job, nodes, d, &mut plan)?,
            None => {
                for n in nodes {
                    let at = original_location(&[name_of(&n)]).ok_or_else(foreign)?;
                    gather(repo, job, n, at, &mut plan)?;
                }
            }
        }
        return Ok(plan);
    }
    let mut taken: HashMap<String, usize> = HashMap::new();
    for item in &req.items {
        let node = locate(repo, root, item)?.ok_or_else(|| Fault::internal("empty item"))?;
        let dest = match &req.destination {
            Some(d) => {
                let name = safe_name(&name_of(&node));
                let n = taken.entry(name.to_lowercase()).or_default();
                *n += 1;
                d.join(if *n == 1 { name } else { numbered(&name, &format!(" ({n})")) })
            }
            None => original_location(item).ok_or_else(foreign)?,
        };
        gather(repo, job, node, dest, &mut plan)?;
    }
    Ok(plan)
}

fn foreign() -> Fault {
    Fault::new(
        FaultKind::Invalid,
        "These files come from another kind of computer, so there is no original place for them here.",
        "Choose a folder to restore them to.",
    )
}

pub fn restore(repo: &FullRepo, job: &Job, req: &RestoreRequest) -> Res<RestoreReport> {
    contain(|| {
        let started = Instant::now();
        if let Some(d) = &req.destination {
            if !d.is_absolute() {
                return Err(Fault::new(FaultKind::Invalid, "Choose a folder to restore to.", "Use Browse to pick one."));
            }
            fs::create_dir_all(d).map_err(|e| {
                Fault::new(FaultKind::Denied, "Couldn't create the folder to restore to.", "Choose a folder you can save files in.").with_detail(e.to_string())
            })?;
        }
        job.meter.begin("Working out what to restore", 0);
        let root = snapshot(repo, &req.snapshot)?.tree;
        let plan = build_plan(repo, job, root, req)?;
        job.meter.begin("Restoring and checking files", plan.bytes);

        for (dir, _) in &plan.dirs {
            if let Err(e) = fs::create_dir_all(dir) {
                job.issues.add(&dir.display().to_string(), Trouble::io(&e).kind, e.to_string());
            }
        }
        let parents: HashSet<&Path> = plan.files.iter().chain(&plan.links).filter_map(|t| t.dest.parent()).collect();
        for p in parents {
            let _ = fs::create_dir_all(p);
        }

        let (files, bytes, skipped) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
        let fatal: Mutex<Option<Fault>> = Mutex::new(None);
        let pool = rayon::ThreadPoolBuilder::new().num_threads(6).build().map_err(|e| Fault::internal(e.to_string()))?;
        pool.install(|| {
            plan.files.par_iter().for_each(|t| {
                if !job.control.checkpoint() || fatal.lock().is_some() {
                    return;
                }
                let shown = t.dest.display().to_string();
                job.meter.file(&shown);
                match restore_file(repo, job, t, req.conflict) {
                    Ok(Done::Written(n)) => {
                        files.fetch_add(1, Ordering::Relaxed);
                        bytes.fetch_add(n, Ordering::Relaxed);
                    }
                    Ok(Done::Skipped) => {
                        skipped.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(_) if job.control.is_cancelled() => {}
                    Err(tr) => {
                        if tr.detail.contains("os error 112") {
                            *fatal.lock() = Some(Fault::new(
                                FaultKind::DiskFull,
                                "The drive you're restoring to is full.",
                                "Free some space or choose another drive. Files restored so far are complete.",
                            ));
                        }
                        job.issues.add(&shown, tr.kind, tr.detail);
                    }
                }
            });
        });
        job.check_cancel()?;
        if let Some(f) = fatal.into_inner() {
            return Err(f);
        }

        for t in &plan.links {
            if let NodeType::Symlink { linktarget, .. } = &t.node.node_type
                && fs::symlink_metadata(&t.dest).is_err()
                && let Err(e) = make_link(Path::new(linktarget), &t.dest)
            {
                job.issues.add(&t.dest.display().to_string(), IssueKind::Link, format!("Pointed to {linktarget}. {e}"));
            }
        }
        // Deepest first, so writing into a folder doesn't reset its date.
        for (dir, node) in &plan.dirs {
            set_time(dir, node);
        }

        let totals = job.issues.totals();
        Ok(RestoreReport {
            outcome: if totals.missed == 0 { Outcome::Complete } else { Outcome::Partial },
            files: files.into_inner(),
            bytes: bytes.into_inner(),
            skipped: skipped.into_inner(),
            issues: totals.listed,
            failed_total: totals.missed,
            destination: req.destination.as_ref().map_or_else(|| "their original places".into(), |d| d.display().to_string()),
            seconds: started.elapsed().as_secs_f64(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn hostile_names_cannot_leave_the_folder() {
        for bad in ["..", ".", r"..\..\evil", "a/b", "C:", "CON", "nul.txt", "com1", "name. ", "x\u{0}y"] {
            let s = safe_name(bad);
            assert!(!s.contains(['/', '\\', ':', '\0']), "{bad} -> {s}");
            assert!(s != ".." && s != "." && !s.ends_with([' ', '.']), "{bad} -> {s}");
            assert!(!matches!(s.to_uppercase().as_str(), "CON" | "NUL.TXT" | "COM1"));
        }
        assert_eq!(safe_name("Résumé 2026.docx"), "Résumé 2026.docx");
        assert_eq!(safe_name(".gitignore"), ".gitignore");
    }

    #[cfg(not(windows))]
    #[test]
    fn hostile_names_cannot_leave_the_folder() {
        for bad in ["..", ".", "", "../../evil", "/etc/passwd", "x\u{0}y"] {
            let s = safe_name(bad);
            assert!(!s.is_empty() && !s.contains(['/', '\0']) && s != "." && s != "..", "{bad} -> {s}");
        }
        assert_eq!(safe_name("10:30 notes?.txt"), "10:30 notes?.txt");
    }

    #[cfg(windows)]
    #[test]
    fn original_places() {
        let p = |s: &[&str]| s.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(original_location(&p(&["C", "Users", "a"])), Some(PathBuf::from(r"C:\Users\a")));
        assert_eq!(original_location(&p(&["home", "a"])), None);
    }
}
