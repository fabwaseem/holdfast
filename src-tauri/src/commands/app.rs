// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Settings, events, folders and updates.

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_updater::UpdaterExt;

use super::{Svc, absolute, off};
use crate::core::fault::{Fault, FaultKind, Res};
use crate::platform::{self, SYSTEM};
use crate::service::{ActiveView, Event};

/// How this copy was started.
#[derive(Debug, Clone, Copy)]
pub struct Mode {
    /// Test runs keep their data in their own folder and may not register
    /// anything with Windows.
    pub test: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// `system`, `light` or `dark`
    pub theme: String,
    /// Keep running in the notification area when the window is closed.
    pub keep_in_tray: bool,
    /// Tell Windows when a backup gets worse.
    pub notify: bool,
    /// Notice files being scrambled as it happens.
    pub watch: bool,
    /// Which backup and page were open, as the interface wrote it.
    pub view: serde_json::Value,
}

impl Default for Settings {
    fn default() -> Self {
        Self { theme: "system".into(), keep_in_tray: true, notify: true, watch: true, view: serde_json::Value::Null }
    }
}

pub fn settings(db: &crate::db::Db) -> Settings {
    db.setting("settings").ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    version: String,
    settings: Settings,
    jobs: Vec<ActiveView>,
    data_dir: String,
    starts_with_windows: bool,
    test: bool,
    updates_configured: bool,
}

pub fn updates_configured(app: &AppHandle) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .is_some_and(|u| u["pubkey"].as_str().is_some_and(|k| !k.is_empty()) && u["endpoints"].as_array().is_some_and(|e| !e.is_empty()))
}

#[tauri::command]
pub async fn bootstrap(app: AppHandle, svc: Svc<'_>, mode: State<'_, Mode>) -> Res<Start> {
    let test = mode.test;
    off(&svc, move |s| {
        Ok(Start {
            version: app.package_info().version.to_string(),
            settings: settings(&s.db),
            jobs: s.jobs(),
            data_dir: s.data_dir.display().to_string(),
            starts_with_windows: !test && app.autolaunch().is_enabled().unwrap_or(false),
            test,
            updates_configured: updates_configured(&app),
        })
    })
    .await
}

/// Sends events to the window until it goes away.
#[tauri::command]
pub fn subscribe(svc: Svc<'_>, channel: Channel<Event>) {
    svc.listen(Box::new(move |e| channel.send(e).is_ok()));
}

#[tauri::command]
pub async fn save_settings(svc: Svc<'_>, settings: Settings) -> Res<()> {
    off(&svc, move |s| {
        if !["system", "light", "dark"].contains(&settings.theme.as_str()) {
            return Err(Fault::new(FaultKind::Invalid, "That isn't a theme.", "Choose light, dark or system."));
        }
        s.db.set_setting("settings", &serde_json::to_string(&settings)?)
    })
    .await
}

#[tauri::command]
pub async fn start_with_windows(app: AppHandle, svc: Svc<'_>, mode: State<'_, Mode>, on: bool) -> Res<()> {
    if mode.test {
        return Err(Fault::new(FaultKind::Refused, format!("This is a test run, so nothing is registered with {SYSTEM}."), "Use an installed copy to change this."));
    }
    off(&svc, move |_| {
        let auto = app.autolaunch();
        if on { auto.enable() } else { auto.disable() }.map_err(|e| {
            Fault::new(FaultKind::Denied, format!("{SYSTEM} didn't accept the change."), "Look for start-up or login items in the system settings.").with_detail(e.to_string())
        })
    })
    .await
}

/// Everything Holdfast knows, without passwords. The backups themselves are
/// already in an open format.
#[tauri::command]
pub async fn export_data(svc: Svc<'_>, path: String) -> Res<()> {
    off(&svc, move |s| {
        let p = absolute(&path)?;
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            return Err(Fault::new(FaultKind::Invalid, "The export is a .json file.", "Choose a name ending in .json."));
        }
        let mut plans = Vec::new();
        for (plan, state) in s.db.plans()? {
            let (snapshots, _) = s.db.snapshots(&plan.id)?;
            let mut log = Vec::new();
            let mut before = None;
            loop {
                let page = s.db.runs(&plan.id, 500, before)?;
                let Some(last) = page.last() else { break };
                before = Some(last.id);
                for r in page {
                    let issues = s.db.run_issues(r.id)?;
                    log.push(serde_json::json!({ "entry": r, "files": issues }));
                }
            }
            plans.push(serde_json::json!({ "backup": plan, "state": state, "snapshots": snapshots, "log": log }));
        }
        let all = serde_json::json!({ "app": "Holdfast", "format": 1, "settings": settings(&s.db), "backups": plans });
        std::fs::write(p, serde_json::to_vec_pretty(&all)?)?;
        Ok(())
    })
    .await
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Folder {
    Data,
    Logs,
    /// The licence and the notices of everything Holdfast is made with.
    Licences,
    /// Where a backup is kept.
    Place { id: String },
    /// A folder something was restored to.
    Restored { path: String },
}

/// Opens a folder in the file manager. Only folders: never runs a file.
#[tauri::command]
pub async fn open_folder(app: AppHandle, svc: Svc<'_>, folder: Folder) -> Res<()> {
    let licences = app.path().resource_dir().map(|d| d.join("licences")).unwrap_or_default();
    off(&svc, move |s| {
        let dir = match folder {
            Folder::Data => s.data_dir.clone(),
            Folder::Logs => s.data_dir.join("logs"),
            Folder::Licences => licences,
            Folder::Place { id } => absolute(&s.place(&s.db.plan(&id)?.0.target))?,
            Folder::Restored { path } => absolute(&path)?,
        };
        if !dir.is_dir() {
            return Err(Fault::new(FaultKind::NotFound, "That folder isn't there any more.", "It may have been moved, or its drive unplugged."));
        }
        platform::show(dir.as_os_str())?;
        Ok(())
    })
    .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Page {
    Author,
    Source,
}

/// Opens one of two fixed addresses in the browser. The window can't use this
/// to open anything else.
#[tauri::command]
pub async fn open_page(page: Page) -> Res<()> {
    platform::show(match page {
        Page::Author => "https://fabwaseem.com/".as_ref(),
        Page::Source => "https://github.com/fabwaseem/holdfast".as_ref(),
    })?;
    Ok(())
}

fn update_fault(e: &tauri_plugin_updater::Error) -> Fault {
    Fault::new(FaultKind::TargetMissing, "Couldn't check for updates.", "Check the internet connection and try again.").with_detail(e.to_string())
}

/// The newer version's number, if there is one.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> Res<Option<String>> {
    if !updates_configured(&app) {
        return Err(Fault::new(FaultKind::Refused, "This build has no update address.", "Look for new versions where you got Holdfast."));
    }
    let up = app.updater().map_err(|e| update_fault(&e))?.check().await.map_err(|e| update_fault(&e))?;
    Ok(up.map(|u| u.version))
}

#[tauri::command]
pub async fn install_update(app: AppHandle, svc: Svc<'_>) -> Res<()> {
    if !updates_configured(&app) {
        return Err(Fault::new(FaultKind::Refused, "This build has no update address.", "Look for new versions where you got Holdfast."));
    }
    if !svc.jobs().is_empty() {
        return Err(Fault::new(FaultKind::Refused, "A backup job is running.", "Update when it has finished."));
    }
    if let Some(u) = app.updater().map_err(|e| update_fault(&e))?.check().await.map_err(|e| update_fault(&e))? {
        u.download_and_install(|_, _| {}, || {}).await.map_err(|e| update_fault(&e))?;
        app.restart();
    }
    Ok(())
}
