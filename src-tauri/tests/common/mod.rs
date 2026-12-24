// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Generated files only. Nothing here reads or writes the user's folders.
#![allow(dead_code, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use holdfast_lib::core::engine::{self, FullRepo, Job, Reach};
use holdfast_lib::core::fault::Res;
use holdfast_lib::core::guard::Access;
use holdfast_lib::core::model::*;
use holdfast_lib::core::restore::{Conflict, RestoreReport, RestoreRequest, restore};

pub const PASSWORD: &str = "test-only-password-4711";

pub struct Lab {
    pub dir: tempfile::TempDir,
    pub plan: Plan,
    pub secret: Option<String>,
}

pub fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut v = Vec::with_capacity(len + 8);
    while v.len() < len {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.extend_from_slice(&x.to_le_bytes());
    }
    v.truncate(len);
    v
}

/// Noise with the beginning and end of a real format.
pub fn shaped(head: &[u8], seed: u64, len: usize, end: &[u8]) -> Vec<u8> {
    let mut b = noise(seed, len);
    b[..head.len()].copy_from_slice(head);
    b[len - end.len()..].copy_from_slice(end);
    b
}

pub fn put(path: &Path, data: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

impl Lab {
    pub fn new() -> Self {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.fixtures/tests");
        fs::create_dir_all(&base).unwrap();
        let base = PathBuf::from(base.canonicalize().unwrap().to_string_lossy().trim_start_matches(r"\\?\"));
        let dir = tempfile::Builder::new().prefix("lab-").tempdir_in(base).unwrap();
        let plan = Plan {
            id: "p1".into(),
            name: "Papers".into(),
            sources: vec![dir.path().join("source").display().to_string()],
            target: Target::Drive { path: dir.path().join("repo").display().to_string(), volume_serial: None, volume_label: None },
            schedule: Schedule { every: Every::Manual, at_minute: 0, weekday: 1, on_connect: false, catch_up: true },
            excludes: Excludes::default(),
            keep: KeepRules::default(),
            trial_every_days: 7,
            pause_on_battery: false,
            pause_on_metered: false,
            created: 0,
            repo_id: String::new(),
        };
        Self { dir, plan, secret: None }
    }

    pub fn ready() -> Self {
        let mut lab = Self::new();
        lab.fill();
        lab.init();
        lab
    }

    pub fn source(&self) -> PathBuf {
        self.dir.path().join("source")
    }
    pub fn repo_dir(&self) -> PathBuf {
        self.dir.path().join("repo")
    }

    pub fn init(&mut self) {
        self.plan.repo_id = engine::init(&self.reach()).unwrap();
    }

    pub fn reach(&self) -> Reach<'_> {
        Reach { target: &self.plan.target, secret: self.secret.as_deref(), password: PASSWORD, volumes: &[], cache_dir: None }
    }

    /// Names and shapes that tend to break backup programs.
    pub fn fill(&self) {
        let s = self.source();
        put(&s.join("letter.txt"), "Dear reader,\nfirst version\nbye\n");
        put(&s.join("empty.txt"), "");
        put(&s.join("Résumé – 履歴書 🗂.docx"), shaped(b"PK\x03\x04", 1, 70_000, b"PK\x05\x06"));
        put(&s.join("photos/2026/a.jpg"), shaped(b"\xFF\xD8\xFF\xE0", 2, 3_000_000, b"\xFF\xD9"));
        put(&s.join("photos/2026/b.jpg"), shaped(b"\xFF\xD8\xFF\xE0", 3, 9_000_000, b"\xFF\xD9"));
        put(&s.join("zeros.bin"), vec![0; 5_000_000]);
        put(&s.join(" leading space/.hidden"), "x");
        put(&s.join("copy of a.jpg"), shaped(b"\xFF\xD8\xFF\xE0", 2, 3_000_000, b"\xFF\xD9"));
        for i in 0..150 {
            put(&s.join(format!("many/{}/file {i}.txt", i % 7)), format!("file number {i}\n").repeat(i + 1));
        }
        let mut deep = s.join("deep");
        for i in 0..14 {
            deep = deep.join(format!("a rather long folder name {i:02}"));
        }
        put(&deep.join("bottom.txt"), "over 260 characters down");
        fs::create_dir_all(s.join("empty folder")).unwrap();
    }

    pub fn backup_with(&self, job: &Job) -> Res<BackupReport> {
        let repo = engine::open(&self.reach(), job, Access::Append, Some(&self.plan.repo_id))?;
        let history = engine::snapshots(&repo, &self.plan.tag())?;
        engine::backup(repo, &self.plan, Some(&self.repo_dir()), job, &history)
    }

    pub fn backup(&self) -> BackupReport {
        self.backup_with(&Job::new()).unwrap()
    }

    pub fn open(&self) -> FullRepo {
        engine::open(&self.reach(), &Job::new(), Access::Read, None).unwrap().to_indexed().unwrap()
    }

    pub fn snaps(&self) -> Vec<SnapInfo> {
        engine::snapshots(&engine::open(&self.reach(), &Job::new(), Access::Read, None).unwrap(), &self.plan.tag()).unwrap()
    }

    pub fn timeline(&self) -> Vec<(String, i64)> {
        self.snaps().into_iter().map(|s| (s.id, s.time)).collect()
    }

    /// Path parts of the source folder inside a snapshot.
    pub fn inside(&self, rest: &[&str]) -> Vec<String> {
        let full = self.source().display().to_string().replace(':', "");
        full.split(std::path::MAIN_SEPARATOR).filter(|p| !p.is_empty()).map(ToOwned::to_owned).chain(rest.iter().map(ToString::to_string)).collect()
    }

    pub fn restore_to(&self, snapshot: &str, name: &str) -> RestoreReport {
        let req = RestoreRequest {
            snapshot: snapshot.into(),
            items: vec![self.inside(&[])],
            destination: Some(self.dir.path().join(name)),
            conflict: Conflict::KeepBoth,
        };
        restore(&self.open(), &Job::new(), &req).unwrap()
    }
}

/// Every path below a folder with its contents and date.
pub fn tree(root: &Path) -> BTreeMap<String, Option<(Vec<u8>, std::time::SystemTime)>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Option<(Vec<u8>, std::time::SystemTime)>>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let key = p.strip_prefix(root).unwrap().display().to_string();
            if p.is_dir() {
                out.insert(key, None);
                walk(root, &p, out);
            } else {
                out.insert(key, Some((fs::read(&p).unwrap(), fs::metadata(&p).unwrap().modified().unwrap())));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

pub fn assert_same(a: &Path, b: &Path) {
    let (x, y) = (tree(a), tree(b));
    assert_eq!(x.keys().collect::<Vec<_>>(), y.keys().collect::<Vec<_>>(), "different files");
    for (k, v) in &x {
        assert!(v == &y[k], "{k} differs");
    }
}

pub fn packs(repo: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(repo.join("data"))
        .into_iter()
        .flatten()
        .flat_map(|d| fs::read_dir(d.unwrap().path()).unwrap().map(|f| f.unwrap().path()))
        .collect();
    out.sort_by_key(|p| std::cmp::Reverse(fs::metadata(p).map(|m| m.len()).unwrap_or(0)));
    out
}
