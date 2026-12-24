// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Holdfast: encrypted backup that tells you the truth.

pub mod commands;
pub mod core;
pub mod db;
pub mod kit;
mod notice;
pub mod platform;
pub mod sample;
pub mod secrets;
pub mod service;
mod tray;
pub mod watch;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::{AppHandle, Manager, RunEvent, WebviewWindowBuilder};
use tauri_plugin_window_state::StateFlags;

use commands::app::{Mode, settings};
use service::Service;

/// Points a test run at its own data folder.
const TEST_DIR: &str = "HOLDFAST_DATA_DIR";

fn start_log(dir: &Path) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let files = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("holdfast")
        .filename_suffix("log")
        .max_log_files(7)
        .build(dir.join("logs"))
        .ok()?;
    let (out, guard) = tracing_appender::non_blocking(files);
    let _ = tracing_subscriber::fmt()
        .with_writer(out)
        .with_ansi(false)
        .with_env_filter(tracing_subscriber::EnvFilter::new("warn,holdfast_lib=info"))
        .try_init();
    Some(guard)
}

/// Shows the window, making it again if it was closed to the tray.
pub(crate) fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let app = app.clone();
    // Building a window inside an event handler can deadlock on Windows.
    std::thread::spawn(move || {
        let Some(config) = app.config().app.windows.first().cloned() else { return };
        match WebviewWindowBuilder::from_config(&app, &config).and_then(WebviewWindowBuilder::build) {
            // The page shows the window once it has drawn. If it never does,
            // an empty window still beats an invisible one.
            Ok(w) => {
                std::thread::sleep(std::time::Duration::from_secs(6));
                if !w.is_visible().unwrap_or(true) {
                    let _ = w.show();
                }
            }
            Err(e) => tracing::error!("couldn't open the window: {e}"),
        }
    });
}

fn setup(app: &AppHandle, data_dir: PathBuf, test: bool) -> Result<(), Box<dyn std::error::Error>> {
    let svc = {
        let power = test.then(|| data_dir.join("power.txt"));
        Service::start(data_dir, platform::current(power), test)?
    };
    app.manage(svc.clone());
    app.manage(Mode { test });
    app.manage(commands::plans::Measuring::default());
    app.manage(commands::history::Searching::default());
    if let Err(e) = tray::create(app, &svc) {
        // Some Linux desktops have no place for it. Starting Holdfast again
        // brings the window back, so it can do without.
        tracing::warn!("no icon in the notification area: {e}");
    }
    notice::start(app, &svc);
    if !std::env::args().any(|a| a == "--hidden") {
        show_window(app);
    }
    svc.spawn_loops()?;
    // With the tray switched off, the app leaves once the last job is done.
    let (handle, service) = (app.clone(), svc);
    std::thread::Builder::new().name("leave".into()).spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let closed = LEFT_OPEN.load(std::sync::atomic::Ordering::Relaxed) && handle.webview_windows().is_empty();
            if closed && service.jobs().is_empty() && !settings(&service.db).keep_in_tray {
                handle.exit(0);
                break;
            }
        }
    })?;
    Ok(())
}

/// The last window was closed while work was still running.
static LEFT_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn data_dir() -> (Option<PathBuf>, bool) {
    match std::env::var_os(TEST_DIR).map(PathBuf::from).filter(|p| p.is_absolute()) {
        Some(p) => (Some(p), true),
        None => (platform::data_dir(), false),
    }
}

pub fn run() {
    let (Some(dir), test) = data_dir() else {
        eprintln!("Holdfast can't find the folder for its data.");
        std::process::exit(1);
    };
    let _log = start_log(&dir);
    let context = tauri::generate_context!();
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_window(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .with_filename(dir.join("window.json").display().to_string())
                .build(),
        );
    if context.config().plugins.0.get("updater").is_some_and(|u| u["pubkey"].as_str().is_some_and(|k| !k.is_empty())) {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    let built = builder
        .invoke_handler(tauri::generate_handler![
            commands::app::bootstrap,
            commands::app::subscribe,
            commands::app::save_settings,
            commands::app::start_with_windows,
            commands::app::export_data,
            commands::app::open_folder,
            commands::app::open_page,
            commands::app::check_update,
            commands::app::install_update,
            commands::plans::suggest_folders,
            commands::plans::list_volumes,
            commands::plans::exclusion_presets,
            commands::plans::estimate_size,
            commands::plans::check_place,
            commands::plans::server_fingerprint,
            commands::plans::make_password,
            commands::plans::password_strength,
            commands::plans::draft_kit,
            commands::plans::create_plan,
            commands::plans::open_existing,
            commands::plans::list_plans,
            commands::plans::update_plan,
            commands::plans::move_plan,
            commands::plans::remove_plan,
            commands::plans::undo_remove_plan,
            commands::plans::create_sample,
            commands::plans::recovery_kit,
            commands::plans::save_recovery_kit,
            commands::plans::check_password,
            commands::plans::saved_password,
            commands::history::run_backup,
            commands::history::run_trial,
            commands::history::run_check,
            commands::history::run_restore,
            commands::history::cancel_job,
            commands::history::pause_job,
            commands::history::history,
            commands::history::refresh_history,
            commands::history::accept_missing,
            commands::history::log_entries,
            commands::history::log_issues,
            commands::history::starting_folder,
            commands::history::list_folder,
            commands::history::search_files,
            commands::history::lost_files,
            commands::history::proof_report,
            commands::history::run_look,
            commands::history::damage_report,
            commands::history::dismiss_damage,
            commands::history::run_rescue,
            commands::history::file_versions,
            commands::history::compare_snapshots,
            commands::history::compare_file,
            commands::history::preview_keep,
            commands::history::estimate_clean,
            commands::history::clean_up,
            commands::history::accept_unusual,
        ])
        .setup(move |app| setup(app.handle(), dir, test))
        .build(context);
    let app = match built {
        Ok(a) => a,
        Err(e) => {
            tracing::error!("Holdfast couldn't start: {e}");
            eprintln!("Holdfast couldn't start: {e}");
            drop(_log);
            std::process::exit(1);
        }
    };
    app.run(|app, event| {
        if let RunEvent::ExitRequested { api, code: None, .. } = event
            && let Some(svc) = app.try_state::<Arc<Service>>()
        {
            // The window was closed. Scheduled backups need the app to stay.
            if settings(&svc.db).keep_in_tray || !svc.jobs().is_empty() {
                LEFT_OPEN.store(true, std::sync::atomic::Ordering::Relaxed);
                api.prevent_exit();
            }
        }
    });
}
