// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The recovery sheet: everything needed to get files back if this computer is
//! gone, except the password, which is written in by hand.

use rustic_core::jiff::{Timestamp, Zoned, tz::TimeZone};

use crate::core::model::{Outcome, Plan, SnapInfo, Target};
use crate::db::{PlanState, Run};

pub fn today() -> String {
    Zoned::now().strftime("%-d %B %Y").to_string()
}

pub fn computer() -> String {
    #[cfg(windows)]
    return std::env::var("COMPUTERNAME").unwrap_or_default();
    #[cfg(not(windows))]
    return gethostname::gethostname().to_string_lossy().into_owned();
}

/// Left beside the backed-up data. It names no person, folder or computer, because
/// it isn't encrypted.
pub const NOTE_NAME: &str = "HOW TO GET THESE FILES BACK.html";
/// Where the restic commands put the files.
const TO: &str = if cfg!(windows) { "C:\\Restored" } else { "Restored" };
pub const NOTE: &str = include_str!("note.html");

const STYLE: &str = r#"@page { size: A4; margin: 13mm 16mm }
body { font: 10pt/1.4 "Atkinson Hyperlegible Next Variable", "Segoe UI", sans-serif; color: #111; background: #fff; margin: 0 auto; max-width: 178mm }
h1 { font: 500 22pt/1.2 "Besley Variable", Georgia, serif; margin: 0 0 2mm }
h2 { font: 500 13pt/1.3 "Besley Variable", Georgia, serif; margin: 5mm 0 1.5mm }
p { margin: 0 0 2mm } ol { margin: 0; padding-left: 6mm } li { margin-bottom: 1mm }
table { border-collapse: collapse; width: 100%; margin-top: 4mm }
th, td { text-align: left; vertical-align: top; border-top: .3mm solid #999; padding: 1mm 0; overflow-wrap: anywhere }
th { width: 32mm; font-weight: 600 }
.pw { display: grid; grid-template-columns: repeat(16, 1fr); gap: 3mm 0; margin: 3mm 0 }
.pw i { height: 9mm; border: .3mm solid #555; margin-right: -.3mm }
pre { font: 8.5pt/1.45 Consolas, monospace; border-left: 1mm solid #111; padding-left: 3mm; white-space: pre-wrap; overflow-wrap: anywhere; margin: 2mm 0 }"#;

fn esc(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            c => c.to_string(),
        })
        .collect()
}

fn restic_location(plan: &Plan, place: &str) -> (String, Vec<String>) {
    match &plan.target {
        Target::Drive { .. } | Target::Network { .. } => (place.to_owned(), vec![]),
        Target::Sftp { host, port, user, path, .. } => (format!("sftp://{user}@{host}:{port}/{path}"), vec![]),
        Target::S3 { endpoint, region, bucket, prefix, access_key } => (
            format!("s3:{}/{bucket}/{}", endpoint.trim_end_matches('/'), prefix.trim_matches('/')),
            vec![
                format!("set AWS_ACCESS_KEY_ID={access_key}"),
                "set AWS_SECRET_ACCESS_KEY=(your secret key)".into(),
                format!("set AWS_DEFAULT_REGION={region}"),
            ],
        ),
    }
}

/// A complete page that prints on one sheet and opens in any browser.
pub fn html(plan: &Plan, place: &str, today: &str, computer: &str) -> String {
    let (location, env) = restic_location(plan, place);
    let kind = match &plan.target {
        Target::Drive { volume_label, .. } => match volume_label.as_deref() {
            Some(l) if !l.is_empty() => format!("Drive named “{l}”"),
            _ => "Drive".into(),
        },
        Target::Network { .. } => "Network folder".into(),
        Target::Sftp { .. } => "Server (SFTP)".into(),
        Target::S3 { .. } => "Online storage (S3)".into(),
    };
    let mut rows = vec![
        ("Backup", plan.name.clone()),
        ("Computer", computer.to_owned()),
        ("Kept on", kind),
        ("Location", place.to_owned()),
        ("Folders", plan.sources.join("\n")),
        ("Backup ID", plan.repo_id.clone()),
        ("Printed", today.to_owned()),
    ];
    if let Target::Sftp { user, .. } = &plan.target {
        rows.insert(4, ("Server user", user.clone()));
    }
    if let Target::S3 { access_key, .. } = &plan.target {
        rows.insert(4, ("Access key", access_key.clone()));
    }
    let table: String = rows
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("<tr><th>{}</th><td>{}</td></tr>", esc(k), esc(v).replace('\n', "<br>")))
        .collect();
    let boxes = "<i></i>".repeat(32);
    let mut cmds = env;
    cmds.push(format!("restic -r \"{location}\" snapshots"));
    cmds.push(format!("restic -r \"{location}\" restore latest --target \"{TO}\""));
    let cmds: String = cmds.iter().map(|c| format!("{}\n", esc(c))).collect();
    format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Recovery sheet: {name}</title><style>
{STYLE}</style></head><body>
<h1>Recovery sheet for “{name}”</h1>
<p>Keep this on paper, away from the computer. With this sheet and the backup itself, all files can be restored on any computer.</p>
<table>{table}</table>
<h2>Password</h2>
<p>Write the password here by hand, one character per box. Capital letters and dashes count. Without it nobody can open this backup, including the people who make Holdfast.</p>
<div class="pw">{boxes}</div>
<h2>To get files back with Holdfast</h2>
<ol><li>Install Holdfast and connect the drive or network named above.</li><li>Choose “Open an existing backup” and pick the location.</li><li>Enter the password, choose a day, and restore.</li></ol>
<h2>To get files back without Holdfast</h2>
<p>This backup uses the open restic format. The free program restic, from restic.net, can read it on Windows, macOS and Linux:</p>
<pre>{cmds}</pre>
</body></html>"#,
        name = esc(&plan.name),
    )
}

fn date(ms: i64) -> String {
    Timestamp::from_millisecond(ms)
        .map(|t| t.to_zoned(TimeZone::system()).strftime("%-d %B %Y, %H:%M").to_string())
        .unwrap_or_default()
}

fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn files(n: u64) -> String {
    if n == 1 { "1 file".into() } else { format!("{} files", grouped(n)) }
}

/// What is known about a backup, good or bad, with a way for the reader to
/// check it without trusting Holdfast.
pub fn proof_page(plan: &Plan, state: &PlanState, place: &str, runs: &[Run], newest: Option<&SnapInfo>, now: i64) -> String {
    let (location, env) = restic_location(plan, place);
    let of = |k: &str, o: Outcome| runs.iter().filter(|r| r.kind == k && r.outcome == Some(o)).count();
    let backups = format!(
        "{} complete, {} with files missing, {} failed",
        of("backup", Outcome::Complete), of("backup", Outcome::Partial), of("backup", Outcome::Failed)
    );
    let verdict = match &state.proof {
        _ if state.damaged => "Some stored data can\u{2019}t be read back.".to_owned(),
        _ if state.trial_failed => "The last restore test found files that came back wrong.".to_owned(),
        Some(p) if p.files > 0 && p.proven == p.files => format!("All {} have been restored and checked.", files(p.files)),
        Some(p) if p.proven > 0 => format!("{} of {} have been restored and checked.", grouped(p.proven), files(p.files)),
        _ => "No file has been restored and checked yet.".to_owned(),
    };
    let mut rows = vec![("Backup", plan.name.clone()), ("Computer", computer()), ("Location", place.to_owned()), ("Folders", plan.sources.join("\n"))];
    if let Some(s) = newest {
        rows.push(("Newest snapshot", format!("{}, {}", date(s.time), files(s.files))));
        rows.push(("Missing from it", if s.missed == 0 { "Nothing".into() } else { format!("{}, usually open in another program", files(s.missed)) }));
    }
    rows.push(("Last 30 days", backups));
    rows.push(("Last restore test", state.last_trial.map_or("Never".into(), date)));
    if let Some(t) = state.proof.as_ref().and_then(|p| p.oldest) {
        rows.push(("Oldest test of a file", date(t)));
    }
    if let Some(h) = &state.harm {
        let what = if h.damaged == 0 { format!("None among {} looked at", files(h.looked)) } else { files(h.damaged) };
        rows.push(("Damaged originals", format!("{what}, {}", date(h.at))));
    }
    rows.push(("Password checked", state.password_checked.map_or("Never".into(), date)));
    rows.push(("Written", date(now)));
    let table: String = rows
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("<tr><th>{}</th><td>{}</td></tr>", esc(k), esc(v).replace('\n', "<br>")))
        .collect();
    let mut cmds = env;
    cmds.push(format!("restic -r \"{location}\" check --read-data"));
    cmds.push(format!("restic -r \"{location}\" restore latest --target \"{TO}\""));
    let cmds: String = cmds.iter().map(|c| format!("{}\n", esc(c))).collect();
    format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Backup proof: {name}</title><style>
{STYLE}</style></head><body>
<h1>{verdict}</h1>
<p>Holdfast takes files out of the backup, saves them to a temporary folder and checks every byte against the fingerprint made when they were backed up. Where the original is still on the computer unchanged, it is compared with that too.</p>
<table>{table}</table>
<h2>What this doesn’t show</h2>
<p>Only the folders above are backed up, not the system or installed programs. A file is as good as on the day it was tested. The backup can only be opened with its password, which is not on this page.</p>
<h2>Check it without Holdfast</h2>
<p>The backup uses the open restic format. The free program restic, from restic.net, can read and check it on any computer:</p>
<pre>{cmds}</pre>
</body></html>"#,
        name = esc(&plan.name),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{Every, Excludes, KeepRules, Schedule};

    #[test]
    fn names_are_escaped_and_no_secret_is_printed() {
        let plan = Plan {
            id: "x".into(), name: "<img src=x>".into(), sources: vec![r"C:\A & B".into()],
            target: Target::S3 { endpoint: "https://s3.example.com/".into(), region: "eu".into(), bucket: "b".into(), prefix: "/p/".into(), access_key: "AK".into() },
            schedule: Schedule { every: Every::Day, at_minute: 0, weekday: 1, on_connect: false, catch_up: true },
            excludes: Excludes::default(), keep: KeepRules::default(), trial_every_days: 7, pause_on_battery: false, pause_on_metered: false, created: 0, repo_id: "abc".into(),
        };
        let h = html(&plan, "place", "today", "computer");
        assert!(!h.contains("<img src=x>") && h.contains("A &amp; B"));
        assert!(h.contains("s3:https://s3.example.com/b/p"));
        assert!(h.contains("(your secret key)"));
    }

    #[test]
    fn the_proof_page_never_claims_more_than_was_tested() {
        let mut plan = Plan {
            id: "x".into(), name: "A <b>".into(), sources: vec![], target: Target::Network { path: r"\\nas\b".into() },
            schedule: Schedule { every: Every::Day, at_minute: 0, weekday: 1, on_connect: false, catch_up: true },
            excludes: Excludes::default(), keep: KeepRules::default(), trial_every_days: 7, pause_on_battery: false, pause_on_metered: false, created: 0, repo_id: "abc".into(),
        };
        plan.sources.push(r"C:\A".into());
        let page = |s: &PlanState| proof_page(&plan, s, "place", &[], None, 0);
        let mut s = PlanState::default();
        assert!(page(&s).contains("No file has been restored"));
        s.proof = Some(crate::core::model::Proof { files: 1200, proven: 1199, ..Default::default() });
        assert!(page(&s).contains("1,199 of 1,200 files") && !page(&s).contains("<b>"));
        s.damaged = true;
        assert!(page(&s).contains("<h1>Some stored data can"));
    }
}
