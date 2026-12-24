// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The restic program itself against Holdfast, in both directions.
//! `scripts/get-tools.mjs` fetches restic into `.tools/restic`; without it
//! these tests fail, unless HOLDFAST_NO_RESTIC is set.
#![allow(clippy::unwrap_used)]

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use common::*;
use holdfast_lib::core::engine::{self, Job};
use holdfast_lib::core::guard::Access;
use holdfast_lib::core::model::Outcome;

fn program() -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.tools/restic");
    let found = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "exe"));
    if found.is_none() {
        assert!(std::env::var_os("HOLDFAST_NO_RESTIC").is_some(), "restic is missing: run `pnpm get-tools`");
    }
    found
}

fn restic(exe: &Path, lab: &Lab, args: &[&str]) -> String {
    let out = Command::new(exe)
        .args(["--no-cache", "--repo"])
        .arg(lab.repo_dir())
        .args(args)
        .env("RESTIC_PASSWORD", PASSWORD)
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "restic {args:?} failed:\n{text}");
    text
}

fn restic_restores(exe: &Path, lab: &Lab, snapshot: &str, name: &str) -> PathBuf {
    let to = lab.dir.path().join(name);
    let from = format!("{snapshot}:/{}", lab.inside(&[]).join("/"));
    restic(exe, lab, &["restore", &from, "--target", &to.display().to_string()]);
    to
}

#[test]
fn restic_reads_what_holdfast_wrote() {
    let Some(exe) = program() else { return };
    let lab = Lab::ready();
    let first = lab.backup();
    assert_same(&lab.source(), &restic_restores(&exe, &lab, &first.snapshot.id, "first"));
    // The instructions Holdfast leaves beside the data must bother nobody.
    put(&lab.repo_dir().join(holdfast_lib::kit::NOTE_NAME), holdfast_lib::kit::NOTE);
    restic(&exe, &lab, &["check", "--read-data"]);

    put(&lab.source().join("letter.txt"), "second version\n");
    std::fs::remove_file(lab.source().join("copy of a.jpg")).unwrap();
    let second = lab.backup();
    assert_same(&lab.source(), &restic_restores(&exe, &lab, &second.snapshot.id, "second"));

    let list: serde_json::Value = serde_json::from_str(&restic(&exe, &lab, &["snapshots", "--json"])).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert!(restic(&exe, &lab, &["check", "--read-data"]).contains("no errors were found"));
}

#[test]
fn restic_is_happy_after_holdfast_cleans_up() {
    let Some(exe) = program() else { return };
    let lab = Lab::ready();
    let first = lab.backup().snapshot.id;
    put(&lab.source().join("photos/2026/c.jpg"), noise(9, 2_000_000));
    std::fs::remove_file(lab.source().join("photos/2026/b.jpg")).unwrap();
    let second = lab.backup().snapshot.id;

    let job = Job::new();
    let repo = engine::open(&lab.reach(), &job, Access::Clean, Some(&lab.plan.repo_id)).unwrap();
    engine::clean(&repo, &job, &lab.plan.tag(), std::slice::from_ref(&first), &[first.clone(), second.clone()], engine::Room::Plenty).unwrap();

    assert!(restic(&exe, &lab, &["check", "--read-data"]).contains("no errors were found"));
    assert_same(&lab.source(), &restic_restores(&exe, &lab, &second, "after"));
}

#[test]
fn holdfast_reads_what_restic_wrote() {
    let Some(exe) = program() else { return };
    let mut lab = Lab::new();
    lab.fill();
    restic(&exe, &lab, &["init"]);
    let source = lab.source().display().to_string();
    restic(&exe, &lab, &["backup", &source]);

    lab.plan.repo_id = engine::repo_id(&lab.reach()).unwrap();
    let snaps = lab.snaps();
    assert_eq!(snaps.len(), 1);
    assert!(!snaps[0].own, "a restic snapshot is never counted as Holdfast's own");
    let report = lab.restore_to(&snaps[0].id, "back");
    assert_eq!(report.outcome, Outcome::Complete, "{:?}", report.issues);
    assert_same(&lab.source(), &lab.dir.path().join("back").join("source"));

    let repo = engine::open(&lab.reach(), &Job::new(), Access::Read, None).unwrap();
    assert!(engine::check(&repo, &Job::new(), 100).unwrap().sound);
}

#[test]
fn both_programs_share_one_repository() {
    let Some(exe) = program() else { return };
    let lab = Lab::ready();
    let ours = lab.backup().snapshot.id;
    let source = lab.source().display().to_string();
    let before = packs(&lab.repo_dir()).iter().map(|p| std::fs::metadata(p).unwrap().len()).sum::<u64>();
    restic(&exe, &lab, &["backup", &source]);
    let after = packs(&lab.repo_dir()).iter().map(|p| std::fs::metadata(p).unwrap().len()).sum::<u64>();
    assert!(after - before < before / 4, "restic should reuse stored data: {before} then {after}");

    put(&lab.source().join("letter.txt"), "third version\n");
    let last = lab.backup().snapshot.id;
    let snaps = lab.snaps();
    assert_eq!(snaps.iter().map(|s| s.own).collect::<Vec<_>>(), [true, false, true]);

    // restic removes one of ours and prunes. The rest must still come back.
    restic(&exe, &lab, &["forget", &ours, "--prune"]);
    assert_eq!(lab.snaps().len(), 2);
    assert_eq!(lab.restore_to(&last, "last").outcome, Outcome::Complete);
    assert_same(&lab.source(), &lab.dir.path().join("last").join("source"));
    assert!(restic(&exe, &lab, &["check", "--read-data"]).contains("no errors were found"));
}
