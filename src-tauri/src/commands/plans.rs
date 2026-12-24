// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Setting up and changing backups.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::app::Mode;
use super::{Svc, absolute, off};
use crate::core::engine::{self, Job, Reach};
use crate::core::estimate::{self, Estimate};
use crate::core::exclude;
use crate::core::fault::{Fault, FaultKind, Res};
use crate::core::guard::Access;
use crate::core::model::*;
use crate::core::password::{self, Strength};
use crate::core::place::{same_or_inside, volume_of};
use crate::core::sftp;
use crate::core::target::Volume;
use crate::db::PlanState;
use crate::kit;
use crate::secrets::Kind;
use crate::service::{PlanView, Service, Work, now};

#[derive(Debug, Serialize)]
pub struct Suggestion {
    name: String,
    path: String,
}

/// The usual personal folders that exist on this computer. Only their paths are
/// looked at.
#[tauri::command]
pub fn suggest_folders(app: AppHandle, svc: Svc<'_>, mode: tauri::State<'_, Mode>) -> Vec<Suggestion> {
    if mode.test {
        // Never point a test run at someone's real folders.
        let home = svc.data_dir.with_file_name("Home");
        return ["Documents", "Pictures", "Desktop"]
            .into_iter()
            .map(|n| Suggestion { name: n.into(), path: home.join(n).display().to_string() })
            .filter(|s| std::path::Path::new(&s.path).is_dir())
            .collect();
    }
    let p = app.path();
    [
        ("Documents", p.document_dir()),
        ("Pictures", p.picture_dir()),
        ("Desktop", p.desktop_dir()),
        ("Videos", p.video_dir()),
        ("Music", p.audio_dir()),
        ("Downloads", p.download_dir()),
    ]
    .into_iter()
    .filter_map(|(name, dir)| {
        let dir = dir.ok().filter(|d| d.is_dir())?;
        Some(Suggestion { name: name.into(), path: dir.display().to_string() })
    })
    .collect()
}

#[tauri::command]
pub async fn list_volumes(svc: Svc<'_>) -> Res<Vec<Volume>> {
    off(&svc, |s| Ok(s.volumes())).await
}

#[tauri::command]
pub fn exclusion_presets() -> &'static [exclude::Preset] {
    exclude::PRESETS
}

/// Measures the chosen folders. A new request stops the one before.
#[tauri::command]
pub async fn estimate_size(svc: Svc<'_>, running: tauri::State<'_, Measuring>, sources: Vec<String>, excludes: Excludes) -> Res<Estimate> {
    let job = Job::new();
    if let Some(old) = running.0.lock().replace(job.clone()) {
        old.control.cancel();
    }
    for s in &sources {
        absolute(s)?;
    }
    off(&svc, move |_| estimate::run(&sources, &excludes, &job)).await
}

#[derive(Default)]
pub struct Measuring(parking_lot::Mutex<Option<Job>>);

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// `free` or `backup`
    found: &'static str,
    target: Target,
    free_bytes: Option<u64>,
    note: Option<String>,
}

fn pin_drive(path: &std::path::Path, volumes: &[Volume]) -> (Target, Option<Volume>) {
    let text = path.display().to_string();
    let v = volume_of(path, volumes);
    let target = if (cfg!(windows) && text.starts_with(r"\\")) || v.is_some_and(|v| v.network) {
        Target::Network { path: text }
    } else {
        Target::Drive { path: text, volume_serial: v.map(|v| v.serial).filter(|s| *s != 0), volume_label: v.map(|v| v.label.clone()) }
    };
    (target, v.cloned())
}

/// Looks at a place before anything is created there.
#[tauri::command]
pub async fn check_place(svc: Svc<'_>, target: Target, secret: Option<String>, sources: Vec<String>) -> Res<Place> {
    off(&svc, move |s| {
        let volumes = s.volumes();
        let (mut target, mut free, mut note) = (target, None, None);
        if let Target::Drive { path, .. } | Target::Network { path } = &target {
            let mut dir = absolute(path)?;
            if !dir.exists() && dir.parent().is_none_or(|p| !p.is_dir()) {
                return Err(Fault::new(FaultKind::TargetMissing, "That folder can't be found.", "Connect the drive or check the path."));
            }
            let is_repo = dir.join("config").is_file() && dir.join("keys").is_dir();
            let used = dir.is_dir() && std::fs::read_dir(&dir)?.next().is_some();
            if used && !is_repo {
                // Keep the user's own files and the backup's apart.
                dir = dir.join("Holdfast backup");
                note = Some("That folder already has files in it, so the backup goes in its own folder inside.".into());
            }
            for src in &sources {
                let src = absolute(src)?;
                if same_or_inside(&dir, &src) {
                    return Err(Fault::new(FaultKind::Invalid, "The backup can't be kept in a folder that is being backed up.", "Choose another drive or folder."));
                }
            }
            let (t, v) = pin_drive(&dir, &volumes);
            if let Some(v) = &v {
                free = Some(v.free);
                if sources.iter().any(|x| volume_of(std::path::Path::new(x), &volumes) == Some(v)) && note.is_none() {
                    note = Some("This is the same drive your files are on. If that drive fails, both are lost. Another drive is safer.".into());
                }
            }
            target = t;
        }
        let reach = Reach { target: &target, secret: secret.as_deref(), password: "", volumes: &volumes, cache_dir: None };
        let found = if engine::exists(&reach)? { "backup" } else { "free" };
        Ok(Place { found, target, free_bytes: free, note })
    })
    .await
}

#[tauri::command]
pub async fn server_fingerprint(svc: Svc<'_>, host: String, port: u16) -> Res<String> {
    off(&svc, move |_| Ok(sftp::fingerprint(host.trim(), port)?)).await
}

#[tauri::command]
pub fn make_password() -> String {
    password::generate()
}

#[tauri::command]
pub fn password_strength(password: &str) -> Strength {
    password::strength(password)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    name: String,
    sources: Vec<String>,
    target: Target,
    schedule: Schedule,
    excludes: Excludes,
    pause_on_battery: bool,
    pause_on_metered: bool,
}

impl Draft {
    fn into_plan(self, repo_id: String) -> Plan {
        Plan {
            id: format!("{:x}{:04x}", now(), rand::random::<u16>()),
            name: self.name.trim().to_owned(),
            sources: self.sources,
            target: self.target,
            schedule: self.schedule,
            excludes: self.excludes,
            keep: KeepRules::default(),
            trial_every_days: 7,
            pause_on_battery: self.pause_on_battery,
            pause_on_metered: self.pause_on_metered,
            created: now(),
            repo_id,
        }
    }
}

fn validate(name: &str, sources: &[String], ex: &Excludes) -> Res<()> {
    if name.trim().is_empty() || name.chars().count() > 80 || name.contains(',') {
        return Err(Fault::new(FaultKind::Invalid, "Give the backup a short name without commas.", "For example: Documents."));
    }
    if sources.is_empty() {
        return Err(Fault::new(FaultKind::Invalid, "Choose at least one folder to back up.", "Add a folder first."));
    }
    for s in sources {
        absolute(s)?;
    }
    exclude::globs(ex).map(|_| ())
}

/// The sheet shown during setup, before the backup exists.
#[tauri::command]
pub fn draft_kit(draft: Draft) -> String {
    let place = draft.target.describe();
    kit::html(&draft.into_plan(String::new()), &place, &kit::today(), &kit::computer())
}

/// Creates or opens the repository and starts the first backup.
///
/// `confirmed` is the password typed again from the recovery sheet. Without a
/// match nothing is created, so nobody ends up with a backup they can't open.
#[tauri::command]
pub async fn create_plan(svc: Svc<'_>, draft: Draft, secret: Option<String>, password: String, confirmed: String, adopt: bool) -> Res<String> {
    off(&svc, move |s| {
        validate(&draft.name, &draft.sources, &draft.excludes)?;
        if !adopt {
            if password::strength(&password) == Strength::TooShort {
                return Err(Fault::new(FaultKind::Invalid, "The password is too short.", "Use at least 10 characters."));
            }
            if !password::matches(&confirmed, &password) {
                return Err(Fault::new(FaultKind::WrongPassword, "That isn't the password.", "Type it exactly as you wrote it on the sheet."));
            }
        }
        let (volumes, cache) = (s.volumes(), s.cache_dir());
        let reach = Reach { target: &draft.target, secret: secret.as_deref(), password: &password, volumes: &volumes, cache_dir: Some(&cache) };
        let repo_id = if adopt { engine::repo_id(&reach)? } else { engine::init(&reach)? };
        let plan = draft.into_plan(repo_id);
        s.secrets.set(&plan.id, Kind::Password, &password)?;
        if let Some(x) = secret.as_deref().filter(|x| !x.is_empty()) {
            s.secrets.set(&plan.id, Kind::Service, x)?;
        }
        s.db.add_plan(&plan, &PlanState { password_checked: Some(now()), ..Default::default() })?;
        if adopt {
            s.refresh(&plan.id)?;
        }
        s.changed(Some(&plan.id));
        s.submit(&plan.id, Work::Backup, "asked")?;
        Ok(plan.id)
    })
    .await
}

/// Opens a backup only to restore from it: nothing is scheduled and nothing
/// will be written.
#[tauri::command]
pub async fn open_existing(svc: Svc<'_>, target: Target, secret: Option<String>, password: String) -> Res<String> {
    off(&svc, move |s| {
        let (volumes, cache) = (s.volumes(), s.cache_dir());
        let reach = Reach { target: &target, secret: secret.as_deref(), password: &password, volumes: &volumes, cache_dir: Some(&cache) };
        let repo = engine::open(&reach, &Job::new(), Access::Read, None)?;
        let snaps = engine::snapshots(&repo, "")?;
        let last = snaps.last();
        let plan = Draft {
            name: last.map(|l| l.name.replace(',', " ")).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Existing backup".into()),
            sources: Vec::new(),
            target: target.clone(),
            schedule: Schedule { every: Every::Manual, at_minute: 780, weekday: 1, on_connect: false, catch_up: true },
            excludes: Excludes { presets: exclude::default_presets(), ..Default::default() },
            pause_on_battery: false,
            pause_on_metered: false,
        }
        .into_plan(repo.config().id.to_hex().as_str().to_owned());
        s.secrets.set(&plan.id, Kind::Password, &password)?;
        if let Some(x) = secret.as_deref().filter(|x| !x.is_empty()) {
            s.secrets.set(&plan.id, Kind::Service, x)?;
        }
        s.db.add_plan(&plan, &PlanState { password_checked: Some(now()), ..Default::default() })?;
        s.db.sync_snapshots(&plan.id, &snaps, None)?;
        s.changed(Some(&plan.id));
        Ok(plan.id)
    })
    .await
}

#[tauri::command]
pub async fn list_plans(svc: Svc<'_>) -> Res<Vec<PlanView>> {
    off(&svc, |s| s.views()).await
}

/// Saves changed settings. Identity and location can't be changed here.
#[tauri::command]
pub async fn update_plan(svc: Svc<'_>, plan: Plan) -> Res<()> {
    off(&svc, move |s| {
        let (old, _) = s.db.plan(&plan.id)?;
        if !(plan.sources.is_empty() && old.sources.is_empty()) {
            validate(&plan.name, &plan.sources, &plan.excludes)?;
        }
        let plan = Plan { target: old.target, repo_id: old.repo_id, created: old.created, ..plan };
        s.db.save_plan(&plan)?;
        s.changed(Some(&plan.id));
        Ok(())
    })
    .await
}

/// Points a backup at the place it moved to, or gives new sign-in details.
/// The repository there must be the same one.
#[tauri::command]
pub async fn move_plan(svc: Svc<'_>, id: String, target: Target, secret: Option<String>) -> Res<()> {
    off(&svc, move |s| {
        let (mut plan, _) = s.db.plan(&id)?;
        let volumes = s.volumes();
        let target = match &target {
            Target::Drive { path, .. } | Target::Network { path } => pin_drive(&absolute(path)?, &volumes).0,
            t => t.clone(),
        };
        let password = s.secrets.password(&id)?;
        let stored = s.secrets.get(&id, Kind::Service)?;
        let used = secret.clone().filter(|x| !x.is_empty()).or(stored);
        let reach = Reach { target: &target, secret: used.as_deref(), password: &password, volumes: &volumes, cache_dir: None };
        engine::open(&reach, &Job::new(), Access::Read, Some(&plan.repo_id))?;
        plan.target = target;
        if let Some(x) = secret.as_deref().filter(|x| !x.is_empty()) {
            s.secrets.set(&id, Kind::Service, x)?;
        }
        s.db.save_plan(&plan)?;
        s.drop_session(&id);
        s.changed(Some(&id));
        Ok(())
    })
    .await
}

/// Takes a backup off the list. The backed-up files stay where they are.
#[tauri::command]
pub async fn remove_plan(svc: Svc<'_>, id: String) -> Res<()> {
    off(&svc, move |s| {
        if s.is_busy(&id) {
            return Err(Fault::new(FaultKind::Refused, "This backup is busy.", "Stop the running job first."));
        }
        s.db.delete_plan(&id, Some(now()))?;
        s.drop_session(&id);
        s.changed(Some(&id));
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn undo_remove_plan(svc: Svc<'_>, id: String) -> Res<()> {
    off(&svc, move |s| {
        s.db.delete_plan(&id, None)?;
        s.changed(Some(&id));
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn create_sample(svc: Svc<'_>) -> Res<String> {
    off(&svc, |s| crate::sample::create(&s)).await
}

fn kit_of(s: &Service, id: &str) -> Res<String> {
    let (plan, _) = s.db.plan(id)?;
    Ok(kit::html(&plan, &s.place(&plan.target), &kit::today(), &kit::computer()))
}

#[tauri::command]
pub async fn recovery_kit(svc: Svc<'_>, id: String) -> Res<String> {
    off(&svc, move |s| kit_of(&s, &id)).await
}

#[tauri::command]
pub async fn save_recovery_kit(svc: Svc<'_>, html: String, path: String) -> Res<()> {
    off(&svc, move |_| {
        let p = absolute(&path)?;
        if p.extension().and_then(|e| e.to_str()) != Some("html") || !html.starts_with("<!doctype html>") {
            return Err(Fault::new(FaultKind::Invalid, "The sheet is saved as an .html file.", "Choose a name ending in .html."));
        }
        std::fs::write(p, html)?;
        Ok(())
    })
    .await
}

/// Checks a typed password against the real backup and stores it if it opens.
#[tauri::command]
pub async fn check_password(svc: Svc<'_>, id: String, typed: String) -> Res<()> {
    off(&svc, move |s| {
        let (plan, _) = s.db.plan(&id)?;
        let typed = typed.trim().to_owned();
        match s.secrets.get(&id, Kind::Password)? {
            Some(real) if password::matches(&typed, &real) => {}
            _ => {
                let (secret, volumes) = (s.secrets.get(&id, Kind::Service)?, s.volumes());
                let reach = Reach { target: &plan.target, secret: secret.as_deref(), password: &typed, volumes: &volumes, cache_dir: None };
                engine::open(&reach, &Job::new(), Access::Read, Some(&plan.repo_id))?;
                s.secrets.set(&id, Kind::Password, &typed)?;
            }
        }
        s.db.change_state(&id, |st| st.password_checked = Some(now()))?;
        s.changed(Some(&id));
        Ok(())
    })
    .await
}

/// Shows the stored password to the person at the keyboard, for writing a new
/// recovery sheet.
#[tauri::command]
pub async fn saved_password(svc: Svc<'_>, id: String) -> Res<String> {
    off(&svc, move |s| s.secrets.password(&id)).await
}
