// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The proof the app rests on: what goes in comes out, and when it can't,
//! Holdfast says so.
#![allow(clippy::unwrap_used)]

mod common;

use std::fs;
use std::time::{Duration, Instant};

use common::*;
use holdfast_lib::core::control::PauseReason;
use holdfast_lib::core::engine::{self, Job, Room};
use holdfast_lib::core::fault::{FaultKind, Res};
use holdfast_lib::core::rescue;
use holdfast_lib::core::sound::Health;
use holdfast_lib::core::guard::Access;
use holdfast_lib::core::model::*;
use holdfast_lib::core::restore::{Conflict, RestoreRequest, restore};
use holdfast_lib::core::{browse, compare, trial};

#[test]
fn everything_comes_back_byte_for_byte() {
    let lab = Lab::ready();
    let r = lab.backup();
    assert_eq!(r.outcome, Outcome::Complete, "{:?}", r.issues);
    assert!(r.issues.is_empty(), "{:?}", r.issues);
    assert_eq!(r.snapshot.files, 159);
    let back = lab.restore_to(&r.snapshot.id, "out");
    assert_eq!((back.outcome, back.files), (Outcome::Complete, 159), "{:?}", back.issues);
    assert_same(&lab.source(), &lab.dir.path().join("out/source"));

    let repo = engine::open(&lab.reach(), &Job::new(), Access::Read, None).unwrap();
    let check = engine::check(&repo, &Job::new(), 100).unwrap();
    assert!(check.sound, "{:?}", check.problems);
}

#[test]
fn cancelling_leaves_no_snapshot_and_the_next_run_continues() {
    let lab = Lab::ready();
    for i in 0..12 {
        put(&lab.source().join(format!("big/{i}.bin")), noise(100 + i, 12_000_000));
    }
    let job = Job::new();
    let stop = job.clone();
    let t = std::thread::spawn(move || {
        while stop.meter.read().done < 60_000_000 {
            std::thread::sleep(Duration::from_millis(2));
        }
        stop.control.cancel();
    });
    let err = lab.backup_with(&job).unwrap_err();
    t.join().unwrap();
    assert_eq!(err.kind, FaultKind::Cancelled, "{err:?}");
    assert!(lab.snaps().is_empty());
    assert!(!packs(&lab.repo_dir()).is_empty(), "work so far should be kept");

    let r = lab.backup();
    assert_eq!(r.outcome, Outcome::Complete);
    assert!(r.snapshot.added_bytes < 130_000_000, "should reuse stored data, added {}", r.snapshot.added_bytes);
    lab.restore_to(&r.snapshot.id, "out");
    assert_same(&lab.source(), &lab.dir.path().join("out/source"));
}

/// Not a test by itself: the process that `a_killed_backup…` kills.
#[test]
fn child_that_gets_killed() {
    let Ok(plan) = std::env::var("HOLDFAST_CHILD_PLAN") else { return };
    let plan: Plan = serde_json::from_str(&plan).unwrap();
    let reach = engine::Reach { target: &plan.target, secret: None, password: PASSWORD, volumes: &[], cache_dir: None };
    let repo = engine::open(&reach, &Job::new(), Access::Append, None).unwrap();
    let _ = engine::backup(repo, &plan, None, &Job::new(), &[]);
}

#[test]
fn a_killed_backup_does_no_harm() {
    let lab = Lab::ready();
    let first = lab.backup();
    for i in 0..30 {
        put(&lab.source().join(format!("big/{i}.bin")), noise(200 + i, 12_000_000));
    }
    let before = packs(&lab.repo_dir()).len();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child_that_gets_killed"])
        .env("HOLDFAST_CHILD_PLAN", serde_json::to_string(&lab.plan).unwrap())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while packs(&lab.repo_dir()).len() < before + 2 {
        assert!(start.elapsed() < Duration::from_secs(60), "child never wrote");
        assert!(child.try_wait().unwrap().is_none(), "child finished before it could be killed");
        std::thread::sleep(Duration::from_millis(1));
    }
    child.kill().unwrap();
    child.wait().unwrap();

    assert_eq!(lab.snaps().len(), 1, "the killed run must not appear");
    let repo = engine::open(&lab.reach(), &Job::new(), Access::Read, None).unwrap();
    let check = engine::check(&repo, &Job::new(), 100).unwrap();
    assert!(check.sound, "{:?}", check.problems);
    assert_eq!(lab.restore_to(&first.snapshot.id, "old").outcome, Outcome::Complete);

    let r = lab.backup();
    assert_eq!(r.outcome, Outcome::Complete);
    lab.restore_to(&r.snapshot.id, "out");
    assert_same(&lab.source(), &lab.dir.path().join("out/source"));
}

#[cfg(windows)]
#[test]
fn a_locked_file_is_reported_and_the_rest_is_saved() {
    use std::os::windows::fs::OpenOptionsExt;
    let lab = Lab::ready();
    let path = lab.source().join("mail.pst");
    put(&path, noise(9, 400_000));
    let lock = fs::OpenOptions::new().read(true).write(true).share_mode(0).open(&path).unwrap();
    let r = lab.backup();
    assert_eq!(r.outcome, Outcome::Partial);
    assert_eq!((r.missed_total, r.issues.len()), (1, 1), "{:?}", r.issues);
    assert_eq!(r.issues[0].kind, IssueKind::Locked);
    assert!(r.issues[0].path.ends_with("mail.pst"));
    let back = lab.restore_to(&r.snapshot.id, "out");
    assert_eq!(back.files, 159);

    drop(lock);
    let r = lab.backup();
    assert_eq!(r.outcome, Outcome::Complete);
    assert_eq!(r.snapshot.files, 160);
    lab.restore_to(&r.snapshot.id, "out2");
    assert_same(&lab.source(), &lab.dir.path().join("out2/source"));
}

#[cfg(windows)]
#[test]
fn a_folder_windows_wont_open_is_reported() {
    let lab = Lab::ready();
    let dir = lab.source().join("private");
    put(&dir.join("secret.txt"), "x");
    let who = std::env::var("USERNAME").unwrap();
    let acl = |args: &[&str]| assert!(std::process::Command::new("icacls").arg(&dir).args(args).output().unwrap().status.success());
    acl(&["/deny", &format!("{who}:(RD)")]);
    // Programs with the backup privilege may read it anyway, as on some build machines.
    let readable = fs::read_dir(&dir).is_ok();
    println!("readable in spite of the rule: {readable}");
    let r = lab.backup_with(&Job::new());
    acl(&["/remove:d", &who]);
    let r = r.unwrap();
    if readable {
        // Then the file has to be in the backup. Leaving it out in silence is the one wrong answer.
        assert_eq!((r.outcome, r.snapshot.files), (Outcome::Complete, 160), "{:?}", r.issues);
        lab.restore_to(&r.snapshot.id, "out");
        assert_same(&lab.source(), &lab.dir.path().join("out/source"));
        return;
    }
    assert_eq!(r.outcome, Outcome::Partial);
    assert!(r.issues.iter().any(|i| i.kind == IssueKind::Denied && i.path.contains("private")), "{:?}", r.issues);
}

#[cfg(windows)]
#[test]
fn online_only_files_are_left_out_only_when_asked() {
    let mut lab = Lab::ready();
    let f = lab.source().join("cloud.docx");
    put(&f, "placeholder");
    assert!(std::process::Command::new("attrib").arg("+O").arg(&f).status().unwrap().success());
    assert_eq!(lab.backup().snapshot.files, 160);
    lab.plan.excludes.skip_online_only = true;
    let r = lab.backup();
    assert_eq!((r.snapshot.files, r.online_skipped, r.outcome), (159, 1, Outcome::Complete));
}

#[test]
fn a_missing_source_folder_is_never_a_success() {
    let mut lab = Lab::ready();
    lab.plan.sources.push(lab.dir.path().join("gone").display().to_string());
    let r = lab.backup();
    assert_eq!(r.outcome, Outcome::Partial);
    assert_eq!(r.issues[0].kind, IssueKind::MissingSource);

    lab.plan.sources = vec![lab.dir.path().join("gone").display().to_string()];
    assert_eq!(lab.backup_with(&Job::new()).unwrap_err().kind, FaultKind::NotFound);
    assert_eq!(lab.snaps().len(), 1, "no empty snapshot");
}

#[test]
fn a_backup_never_contains_itself() {
    let mut lab = Lab::ready();
    lab.plan.target = Target::Drive { path: lab.source().join("backups").display().to_string(), volume_serial: None, volume_label: None };
    lab.init();
    let job = Job::new();
    let repo = engine::open(&lab.reach(), &job, Access::Append, None).unwrap();
    let r = engine::backup(repo, &lab.plan, Some(&lab.source().join("backups")), &job, &[]).unwrap();
    assert_eq!(r.snapshot.files, 159);
}

#[test]
fn damage_is_found_named_and_contained() {
    let lab = Lab::ready();
    let r = lab.backup();
    // Flip one byte in the middle of the biggest data pack.
    let pack = &packs(&lab.repo_dir())[0];
    let mut data = fs::read(pack).unwrap();
    let mid = data.len() / 2;
    data[mid] ^= 0x40;
    fs::write(pack, &data).unwrap();

    let repo = engine::open(&lab.reach(), &Job::new(), Access::Read, None).unwrap();
    assert!(engine::check(&repo, &Job::new(), 0).unwrap().sound, "a structure check can't see this");
    let check = engine::check(&repo, &Job::new(), 100).unwrap();
    assert!(!check.sound);

    let back = lab.restore_to(&r.snapshot.id, "out");
    assert_eq!(back.outcome, Outcome::Partial);
    assert!(back.issues.iter().all(|i| i.kind == IssueKind::Damaged), "{:?}", back.issues);
    assert_eq!(back.files + back.failed_total, 159);
    assert!(back.failed_total >= 1 && back.failed_total < 10, "{}", back.failed_total);
    // What did come back is right, and nothing half-written is left behind.
    let (want, got) = (tree(&lab.source()), tree(&lab.dir.path().join("out/source")));
    for (k, v) in &got {
        assert!(!k.ends_with(".holdfast-part"), "{k}");
        assert!(v == &want[k], "{k}");
    }
}

#[test]
fn a_missing_pack_is_found_without_reading_everything() {
    let lab = Lab::ready();
    let r = lab.backup();
    fs::remove_file(&packs(&lab.repo_dir())[0]).unwrap();
    let repo = engine::open(&lab.reach(), &Job::new(), Access::Read, None).unwrap();
    assert!(!engine::check(&repo, &Job::new(), 0).unwrap().sound);
    assert_eq!(lab.restore_to(&r.snapshot.id, "out").outcome, Outcome::Partial);
}

#[test]
fn damage_to_the_index_or_a_snapshot_is_an_error_not_a_crash() {
    let lab = Lab::ready();
    lab.backup();
    for kind in ["index", "snapshots"] {
        let f = fs::read_dir(lab.repo_dir().join(kind)).unwrap().next().unwrap().unwrap().path();
        let good = fs::read(&f).unwrap();
        fs::write(&f, &good[..good.len() / 2]).unwrap();
        let repo = engine::open(&lab.reach(), &Job::new(), Access::Read, None).unwrap();
        let result = engine::check(&repo, &Job::new(), 0);
        assert!(result.as_ref().map_or(true, |c| !c.sound), "{kind}: {result:?}");
        let next = lab.backup_with(&Job::new());
        assert!(next.is_err(), "{kind}: a backup onto damage must not look fine");
        fs::write(&f, good).unwrap();
    }
}

#[test]
fn wrong_password_and_wrong_drive_are_refused() {
    let lab = Lab::ready();
    let mut reach = lab.reach();
    reach.password = "nope";
    assert_eq!(engine::open(&reach, &Job::new(), Access::Read, None).err().unwrap().kind, FaultKind::WrongPassword);
    assert_eq!(engine::open(&lab.reach(), &Job::new(), Access::Append, Some("other")).err().unwrap().kind, FaultKind::NotSame);
    assert_eq!(engine::init(&lab.reach()).unwrap_err().kind, FaultKind::Refused, "never overwrite a backup");
    fs::rename(lab.repo_dir(), lab.dir.path().join("moved")).unwrap();
    assert_eq!(engine::open(&lab.reach(), &Job::new(), Access::Append, None).err().unwrap().kind, FaultKind::TargetMissing);
    assert!(!lab.repo_dir().exists(), "must not create a folder on a missing drive");
}

#[test]
fn history_search_versions_and_comparison() {
    let lab = Lab::ready();
    let a = lab.backup();
    std::thread::sleep(Duration::from_millis(20));
    put(&lab.source().join("letter.txt"), "Dear reader,\nsecond version\nbye\n");
    fs::remove_file(lab.source().join("many/0/file 0.txt")).unwrap();
    put(&lab.source().join("new.txt"), "new");
    let b = lab.backup();
    assert_eq!((b.snapshot.new, b.snapshot.changed, b.snapshot.removed), (1, 1, 1));
    lab.backup();

    let (repo, line, job) = (lab.open(), lab.timeline(), Job::new());
    let v = browse::versions(&repo, &job, &line, &lab.inside(&["letter.txt"])).unwrap();
    assert_eq!(v.iter().map(|v| v.snapshots).collect::<Vec<_>>(), [2, 1]);

    let found = browse::search(&repo, &job, &line, "file 0.txt").unwrap();
    assert_eq!(found.hits.len(), 1);
    assert!(found.hits[0].gone);
    assert_eq!(found.hits[0].newest, a.snapshot.id);

    let c = compare::snapshots(&repo, &job, &a.snapshot.id, &b.snapshot.id).unwrap();
    assert_eq!((c.added, c.changed, c.removed), (1, 1, 1));
    match compare::file(&repo, &lab.inside(&["letter.txt"]), &a.snapshot.id, &b.snapshot.id).unwrap() {
        compare::FileDiff::Text { added, removed, .. } => assert_eq!((added, removed), (1, 1)),
        other => panic!("{other:?}"),
    }
    assert_eq!(browse::starting_path(&repo, &a.snapshot.id).unwrap(), lab.inside(&[]));
    let names: Vec<_> = browse::list(&repo, &a.snapshot.id, &lab.inside(&[])).unwrap().into_iter().map(|e| e.name).collect();
    assert!(names.contains(&"Résumé – 履歴書 🗂.docx".to_owned()));

    // The older version of one file, next to today's.
    let req = |conflict| RestoreRequest { snapshot: a.snapshot.id.clone(), items: vec![lab.inside(&["letter.txt"])], destination: Some(lab.source()), conflict };
    restore(&repo, &Job::new(), &req(Conflict::KeepBoth)).unwrap();
    assert!(fs::read_to_string(lab.source().join("letter (restored).txt")).unwrap().contains("first"));
    assert!(fs::read_to_string(lab.source().join("letter.txt")).unwrap().contains("second"));
    assert_eq!(restore(&repo, &Job::new(), &req(Conflict::Skip)).unwrap().skipped, 1);
    let mut original = req(Conflict::Replace);
    original.destination = None;
    restore(&repo, &Job::new(), &original).unwrap();
    assert!(fs::read_to_string(lab.source().join("letter.txt")).unwrap().contains("first"));
}

fn test_some(lab: &Lab, repo: &engine::FullRepo, work: &std::path::Path, limit: trial::Limit, known: trial::Proven) -> Res<trial::TrialReport> {
    let snaps = lab.timeline();
    trial::run(repo, &Job::new(), trial::Trial { snaps: &snaps, known, limit, room: 1 << 30, work_dir: work, save: &|_| Ok(()) }, 7)
}

#[test]
fn restore_tests_work_through_every_file() {
    let lab = Lab::ready();
    lab.backup();
    let work = lab.dir.path().join("trial");
    let book = std::cell::RefCell::new(trial::Proven::new());
    let go = |limit, at| {
        let (repo, snaps, known) = (lab.open(), lab.timeline(), book.borrow().clone());
        let save = |r: &[(trial::Key, bool)]| {
            for (k, ok) in r {
                assert!(ok);
                book.borrow_mut().insert(*k, at);
            }
            Ok(())
        };
        trial::run(&repo, &Job::new(), trial::Trial { snaps: &snaps, known, limit, room: 1 << 30, work_dir: &work, save: &save }, at).unwrap()
    };
    let few = trial::Limit { files: 20, ..trial::QUIET };
    let a = go(few, 1).proof.unwrap();
    let b = go(few, 2).proof.unwrap();
    assert_eq!(a.files, 159);
    // Two files have the same contents, so a count can be one higher.
    assert!((20..=21).contains(&a.proven) && (40..=41).contains(&b.proven), "{a:?} {b:?}");
    let all = go(trial::ALL, 3);
    assert!(all.passed && all.tested < 125, "only the rest: {}", all.tested);
    let p = all.proof.unwrap();
    assert_eq!((p.proven, p.bytes, p.within_reach, p.oldest), (159, p.proven_bytes, 0, Some(1)));

    // A new name keeps the proof, new contents lose it.
    fs::rename(lab.source().join("zeros.bin"), lab.source().join("renamed.bin")).unwrap();
    put(&lab.source().join("letter.txt"), "never tested\n");
    lab.backup();
    let snaps = lab.timeline();
    let p = trial::count(&lab.open(), &Job::new(), snaps.last().unwrap(), &book.borrow()).unwrap();
    assert_eq!((p.files, p.proven, p.within_reach), (159, 158, 1));
}

#[test]
fn a_test_that_is_stopped_keeps_its_results_and_a_full_disk_is_not_damage() {
    let lab = Lab::ready();
    lab.backup();
    let (repo, snaps, work) = (lab.open(), lab.timeline(), lab.dir.path().join("trial"));
    let (job, saved) = (Job::new(), std::cell::Cell::new(0));
    let save = |r: &[(trial::Key, bool)]| {
        saved.set(saved.get() + r.len());
        if saved.get() > 0 {
            job.control.cancel();
        }
        Ok(())
    };
    let t = trial::Trial { snaps: &snaps, known: trial::Proven::new(), limit: trial::ALL, room: 1 << 30, work_dir: &work, save: &save };
    assert_eq!(trial::run(&repo, &job, t, 1).unwrap_err().kind, FaultKind::Cancelled);
    assert!(saved.get() > 0 && saved.get() < 159, "{}", saved.get());

    // Folders where the copies should go stand in for a disk that won't take them.
    for i in 0..64 {
        fs::create_dir_all(work.join(format!("sample-{i}"))).unwrap();
    }
    let f = test_some(&lab, &repo, &work, trial::ALL, trial::Proven::new()).unwrap_err();
    assert!(f.message.contains("nothing was tested"), "{f:?}");
}

fn picture(seed: u64, len: usize) -> Vec<u8> {
    let mut b = noise(seed, len);
    b[..4].copy_from_slice(b"\xFF\xD8\xFF\xE0");
    b[len - 2..].copy_from_slice(b"\xFF\xD9");
    b
}

fn survey(lab: &Lab, on_this_pc: bool, judged: rescue::Judged) -> rescue::Report {
    let snaps = lab.timeline();
    let look = rescue::Look { snaps: &snaps, judged, on_this_pc, limit: std::time::Duration::MAX, save: &|_| Ok(()) };
    rescue::survey(&lab.open(), &Job::new(), look, 9).unwrap()
}

fn all_of(r: &rescue::Report) -> Vec<rescue::Pick> {
    r.items
        .iter()
        .filter_map(|h| Some(rescue::Pick { path: h.path.clone(), now_called: h.now_called.clone(), snapshot: h.good.as_ref()?.snapshot.clone() }))
        .collect()
}

/// The day this app is for: files spoiled at different times, one of them
/// already spoiled in the newest backup, and good work done since.
#[test]
fn every_damaged_file_gets_its_own_last_good_version() {
    let lab = Lab::ready();
    let s = lab.source();
    put(&s.join("a.jpg"), picture(1, 9000));
    put(&s.join("b.jpg"), picture(2, 9000));
    put(&s.join("report.txt"), "first draft. ".repeat(200));
    put(&s.join("kept.txt"), "monday. ".repeat(200));
    lab.backup();
    put(&s.join("report.txt"), "second draft. ".repeat(200));
    // Cut short long before anyone noticed.
    let mut cut = picture(1, 9000);
    cut[3000..].fill(0);
    put(&s.join("a.jpg"), &cut);
    lab.backup();
    put(&s.join("kept.txt"), "tuesday. ".repeat(200));
    put(&s.join("report.txt"), noise(5, 2600));
    fs::rename(s.join("report.txt"), s.join("report.txt.x9f")).unwrap();
    put(&s.join("b.jpg"), vec![0; 9000]);

    let check = |r: &rescue::Report| {
        let found: Vec<_> = r.items.iter().map(|h| (h.path.last().unwrap().as_str(), h.why)).collect();
        assert_eq!(found, [("a.jpg", Health::CutOff), ("b.jpg", Health::Blank), ("report.txt", Health::Scrambled)]);
        assert_eq!(r.items[2].now_called.as_deref(), Some("report.txt.x9f"));
        let snaps = lab.timeline();
        let from: Vec<_> = r.items.iter().map(|h| h.good.as_ref().unwrap().time).collect();
        assert_eq!(from, [snaps[0].1, snaps[1].1, snaps[1].1]);
    };
    // Before the damage is in a backup, and after.
    check(&survey(&lab, true, rescue::Judged::new()));
    lab.backup();
    let r = survey(&lab, true, rescue::Judged::new());
    check(&r);
    // The same from another computer, where only the backup can be read.
    check(&survey(&lab, false, rescue::Judged::new()));

    // Into a folder first, touching nothing.
    let out = lab.dir.path().join("out");
    let req = rescue::RescueRequest { picks: all_of(&r), destination: Some(out.clone()) };
    let (done, aside) = rescue::rescue(&lab.open(), &Job::new(), std::slice::from_ref(&s), &req, "now").unwrap();
    assert_eq!((done.files, done.failed_total, aside.len()), (3, 0, 0));
    assert!(s.join("report.txt.x9f").exists() && !s.join("report.txt").exists());

    let req = rescue::RescueRequest { picks: all_of(&r), destination: None };
    let (done, aside) = rescue::rescue(&lab.open(), &Job::new(), std::slice::from_ref(&s), &req, "now").unwrap();
    assert_eq!((done.files, done.failed_total), (3, 0), "{:?}", done.issues);
    assert_eq!(fs::read(s.join("a.jpg")).unwrap(), picture(1, 9000));
    assert_eq!(fs::read(s.join("b.jpg")).unwrap(), picture(2, 9000));
    assert_eq!(fs::read_to_string(s.join("report.txt")).unwrap(), "second draft. ".repeat(200));
    // Newer good work stays, and nothing damaged was deleted.
    assert_eq!(fs::read_to_string(s.join("kept.txt")).unwrap(), "tuesday. ".repeat(200));
    let kept = s.join(rescue::ASIDE).join("now");
    assert_eq!(aside, std::slice::from_ref(&kept));
    assert_eq!(fs::read(kept.join("a.jpg")).unwrap(), cut);
    assert!(kept.join("report.txt.x9f").exists() && !s.join("report.txt.x9f").exists());

    // Asking twice does nothing twice, and the folder of old ones is no news.
    let (again, _) = rescue::rescue(&lab.open(), &Job::new(), std::slice::from_ref(&s), &req, "later").unwrap();
    assert_eq!((again.files, again.skipped), (0, 3));
    lab.backup();
    assert_eq!(survey(&lab, true, rescue::Judged::new()).total, 0);
}

#[test]
fn a_rescue_stays_inside_the_backed_up_folders() {
    let lab = Lab::ready();
    lab.backup();
    let snap = lab.timeline().pop().unwrap().0;
    let path = lab.inside(&["letter.txt"]);
    let go = |sources: &[std::path::PathBuf], now_called: Option<&str>| {
        let picks = vec![rescue::Pick { path: path.clone(), now_called: now_called.map(Into::into), snapshot: snap.clone() }];
        rescue::rescue(&lab.open(), &Job::new(), sources, &rescue::RescueRequest { picks, destination: None }, "now")
    };
    assert_eq!(go(&[lab.dir.path().join("elsewhere")], None).unwrap_err().kind, FaultKind::Invalid);
    // A healthy file is never replaced, whatever the request says.
    let before = fs::read(lab.source().join("letter.txt")).unwrap();
    assert_eq!(go(&[lab.source()], None).unwrap().0.skipped, 1);
    let victim = lab.dir.path().join("victim.txt");
    put(&victim, noise(3, 4000));
    let _ = go(&[lab.source()], Some(r"..\victim.txt"));
    assert_eq!(fs::read(&victim).unwrap(), noise(3, 4000));
    assert_eq!(fs::read(lab.source().join("letter.txt")).unwrap(), before);
}

#[test]
fn a_file_called_fine_is_not_mentioned_again() {
    let lab = Lab::ready();
    put(&lab.source().join("odd.jpg"), noise(8, 5000));
    lab.backup();
    let r = survey(&lab, true, rescue::Judged::new());
    assert_eq!((r.total, r.items[0].good.is_none()), (1, true));
    let judged = rescue::Judged::from([(rescue::dismissal(&r.items[0]), Health::Fine)]);
    assert_eq!(survey(&lab, true, judged).total, 0);
}

#[test]
fn lost_files_are_listed_and_moved_ones_are_not() {
    let lab = Lab::ready();
    let s = lab.source();
    for i in 0..3 {
        put(&s.join(format!("trip/{i}.jpg")), noise(700 + i, 5000));
    }
    put(&s.join("contract.txt"), "sign here");
    put(&s.join("back again.txt"), "gone for a day");
    lab.backup();
    fs::remove_file(s.join("contract.txt")).unwrap();
    fs::remove_file(s.join("back again.txt")).unwrap();
    fs::rename(s.join("photos/2026/b.jpg"), s.join("beach.jpg")).unwrap();
    lab.backup();
    fs::remove_dir_all(s.join("trip")).unwrap();
    fs::remove_file(s.join("letter.txt")).unwrap();
    put(&s.join("back again.txt"), "gone for a day");
    lab.backup();
    let there = lab.inside(&["letter.txt"]);
    let found = browse::lost(&lab.open(), &Job::new(), &lab.timeline(), &|p| p == there.as_slice()).unwrap();
    let names: Vec<_> = found.hits.iter().map(|h| (h.path.last().unwrap().as_str(), h.files)).collect();
    // The letter is only missing from the backup, not from the computer.
    assert_eq!(names, [("trip", Some(3)), ("contract.txt", None)]);
    let hit = &found.hits[1];
    let req = RestoreRequest { snapshot: hit.newest.clone(), items: vec![hit.path.clone()], destination: Some(lab.dir.path().join("out")), conflict: Conflict::KeepBoth };
    assert_eq!(restore(&lab.open(), &Job::new(), &req).unwrap().files, 1);
}

#[test]
fn restore_tests_pass_on_good_data_and_fail_on_bad() {
    let lab = Lab::ready();
    lab.backup();
    let work = lab.dir.path().join("trial");
    let r = test_some(&lab, &lab.open(), &work, trial::QUIET, trial::Proven::new()).unwrap();
    assert!(r.passed, "{:?}", r.files);
    assert!(r.files.len() >= 6);
    assert!(r.files.iter().all(|f| f.matches_original), "{:?}", r.files);
    assert_eq!((r.tested, r.matched), (158, 158));
    assert_eq!(fs::read_dir(&work).unwrap().count(), 0, "samples are cleaned up");

    // Wipe every pack's contents but keep names and sizes.
    let trees_and_data = packs(&lab.repo_dir());
    let repo = lab.open();
    for p in trees_and_data {
        let n = fs::metadata(&p).unwrap().len();
        if n > 100_000 {
            fs::write(&p, noise(5, usize::try_from(n).unwrap())).unwrap();
        }
    }
    let r = test_some(&lab, &repo, &work, trial::QUIET, trial::Proven::new()).unwrap();
    assert!(!r.passed);
}

#[test]
fn mass_changes_raise_a_question() {
    let lab = Lab::ready();
    lab.backup();
    for i in 0..150 {
        let old = lab.source().join(format!("many/{}/file {i}.txt", i % 7));
        fs::remove_file(&old).unwrap();
        put(&old.with_extension("txt.locked"), noise(i as u64 + 900, 3000));
    }
    let r = lab.backup();
    let u = r.unusual.expect("should notice");
    assert_eq!(u.removed, 150);
    assert!(u.looks_scrambled);
    assert_eq!(r.outcome, Outcome::Complete, "the backup itself still runs");
}

#[test]
fn clean_up_removes_only_what_it_was_told_to() {
    let lab = Lab::ready();
    let mut ids = Vec::new();
    for i in 0..4 {
        put(&lab.source().join("changing.bin"), noise(50 + i, 6_000_000));
        ids.push(lab.backup().snapshot.id);
    }
    let tag = lab.plan.tag();
    let open = |access| engine::open(&lab.reach(), &Job::new(), access, None).unwrap();

    // An append job can't delete, whatever it is asked.
    assert!(engine::clean(&open(Access::Append), &Job::new(), &tag, &ids[..1], &ids, Room::Plenty).is_err());
    assert_eq!(lab.snaps().len(), 4);

    // A snapshot on record that can't be seen stops everything.
    let ghost = "0".repeat(64);
    let known: Vec<_> = ids.iter().cloned().chain([ghost]).collect();
    assert_eq!(engine::clean(&open(Access::Clean), &Job::new(), &tag, &ids[..1], &known, Room::Plenty).unwrap_err().kind, FaultKind::Refused);
    // Another plan's snapshots are off limits, and so is removing them all.
    assert!(engine::clean(&open(Access::Clean), &Job::new(), "holdfast-other", &ids[..1], &ids, Room::Plenty).is_err());
    assert!(engine::clean(&open(Access::Clean), &Job::new(), &tag, &ids, &ids, Room::Plenty).is_err());
    assert_eq!(lab.snaps().len(), 4);

    let size = || packs(&lab.repo_dir()).iter().map(|p| std::fs::metadata(p).unwrap().len()).sum::<u64>();
    let before = size();
    let tight = engine::estimate_clean(&open(Access::Read), &ids[..2], Room::Free(0)).unwrap();
    let est = engine::estimate_clean(&open(Access::Read), &ids[..2], Room::Plenty).unwrap();
    assert!(est.freed_bytes > tight.freed_bytes, "a full drive gets less rewriting: {est:?} {tight:?}");
    engine::clean(&open(Access::Clean), &Job::new(), &tag, &ids[..2], &ids, Room::Plenty).unwrap();
    assert_eq!(lab.snaps().iter().map(|s| s.id.clone()).collect::<Vec<_>>(), ids[2..]);
    let check = engine::check(&open(Access::Read), &Job::new(), 100).unwrap();
    assert!(check.sound, "{:?}", check.problems);
    lab.restore_to(&ids[3], "out");
    assert_same(&lab.source(), &lab.dir.path().join("out/source"));

    // Nothing is deleted on the same day. Once the wait is over, the space
    // comes back and everything kept is still whole.
    let marked = size();
    engine::prune(&open(Access::Clean), engine::KEEP_MARKED_HOURS, Room::Plenty).unwrap();
    assert_eq!(size(), marked);
    engine::prune(&open(Access::Clean), 0, Room::Plenty).unwrap();
    let freed = before - size();
    assert!(freed > 11_000_000, "two 6 MB versions should be gone, not {freed}");
    assert!(freed.abs_diff(est.freed_bytes) < est.freed_bytes / 50, "promised {} and freed {freed}", est.freed_bytes);
    assert!(engine::check(&open(Access::Read), &Job::new(), 100).unwrap().sound);
    lab.restore_to(&ids[3], "freed");
    assert_same(&lab.source(), &lab.dir.path().join("freed/source"));
}

#[test]
fn pausing_holds_and_resumes() {
    let lab = Lab::ready();
    let job = Job::new();
    job.control.set_paused(PauseReason::User, true);
    let j = job.clone();
    std::thread::scope(|s| {
        let t = s.spawn(|| lab.backup_with(&j));
        std::thread::sleep(Duration::from_millis(400));
        assert!(!t.is_finished());
        job.control.set_paused(PauseReason::User, false);
        assert_eq!(t.join().unwrap().unwrap().outcome, Outcome::Complete);
    });
}
