// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Speaks up through the system when a backup gets worse and nobody is looking.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::commands::app::{Mode, settings};
use crate::core::health::{Concern, Level};
use crate::service::{PlanView, Service};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

fn words(v: &PlanView) -> Notice {
    let name = &v.plan.name;
    let (title, body) = match v.health.concerns.first() {
        Some(Concern::Alarm) => (
            "Files are being scrambled".into(),
            format!("Unplug the backup drive of “{name}” now and disconnect this computer from the network. Your backup still has the good versions."),
        ),
        Some(Concern::FilesDamaged) => {
            let n = v.state.harm.as_ref().map_or(0, |h| h.damaged);
            (
                if n == 1 { format!("A file in “{name}” is damaged") } else { format!("{n} files in “{name}” are damaged") },
                "They were emptied, cut short or scrambled on this computer. Open Holdfast to bring back good versions.".into(),
            )
        }
        Some(Concern::Damaged) => (format!("“{name}” is damaged"), "Some stored data can't be read back. Open Holdfast to see what to do.".into()),
        Some(Concern::TrialFailed) => (format!("“{name}” failed its restore test"), "A sample file didn't come back the same. Open Holdfast to check the rest.".into()),
        Some(Concern::Failed) => (
            format!("“{name}” couldn't be backed up"),
            v.state.last_error.as_ref().map_or_else(|| "The last backup was cut short.".into(), |e| format!("{} {}", e.message, e.next)),
        ),
        Some(Concern::Overdue) if v.target_here == Some(false) => {
            (format!("“{name}” is out of date"), "Connect its backup drive so it can catch up.".into())
        }
        Some(Concern::Overdue) => (format!("“{name}” is out of date"), "Its schedule has been missed for a while. Open Holdfast to run it.".into()),
        Some(Concern::Unusual) => (
            format!("Many files changed in “{name}”"),
            "If that wasn't you, disconnect the backup drive and look at your files. Older snapshots are kept.".into(),
        ),
        Some(Concern::Incomplete) => (format!("“{name}” is missing some files"), "They couldn't be read, usually because a program had them open. The log lists each one.".into()),
        _ => (format!("“{name}” needs a look"), "Open Holdfast to see why.".into()),
    };
    Notice { title, body }
}

/// Remembers how each backup was, so every turn for the worse is said once.
#[derive(Default)]
pub struct Watch(HashMap<String, Level>);

impl Watch {
    pub fn look(&mut self, plans: &[PlanView]) -> Vec<Notice> {
        let mut out = Vec::new();
        for v in plans.iter().filter(|v| !v.state.sample) {
            let level = v.health.level;
            let before = self.0.insert(v.plan.id.clone(), level).unwrap_or(Level::Good);
            // A backup that was only just set up isn't news.
            let fresh = v.health.concerns.first() == Some(&Concern::NeverRan);
            if level >= Level::Attention && level > before && !fresh {
                out.push(words(v));
            }
        }
        out
    }
}

pub fn start(app: &AppHandle, svc: &Arc<Service>) {
    let watch = Mutex::new(Watch::default());
    let (app, service) = (app.clone(), svc.clone());
    svc.on_change(Box::new(move || {
        let Ok(plans) = service.views() else { return };
        let news = watch.lock().look(&plans);
        let watching = app.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
        if news.is_empty() || !settings(&service.db).notify {
            return;
        }
        let test = app.state::<Mode>().test;
        if watching && !test {
            return;
        }
        for n in news {
            tracing::info!(title = n.title, "notice");
            // Test runs stay off the user's screen.
            if !test && let Err(e) = app.notification().builder().title(&n.title).body(&n.body).show() {
                tracing::warn!("couldn't show a notification: {e}");
            }
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::health::Health;

    fn view(level: Level, concern: Option<Concern>) -> PlanView {
        PlanView {
            plan: serde_json::from_value(serde_json::json!({
                "id": "p", "name": "Papers", "sources": ["C:\\x"],
                "target": { "kind": "network", "path": "\\\\nas\\b" },
                "schedule": { "every": "day", "atMinute": 0, "weekday": 1, "onConnect": false, "catchUp": true },
                "excludes": { "presets": [], "patterns": [], "skipOnlineOnly": false },
                "keep": crate::core::model::KeepRules::default(),
                "trialEveryDays": 7, "pauseOnBattery": false, "pauseOnMetered": false, "created": 0, "repoId": ""
            }))
            .unwrap(),
            state: crate::db::PlanState::default(),
            health: Health { level, concerns: concern.into_iter().collect() },
            next_run: None,
            target_here: None,
            place: String::new(),
            held_by: None,
        }
    }

    #[test]
    fn says_each_turn_for_the_worse_once() {
        let mut w = Watch::default();
        let mut said = |l, c| w.look(&[view(l, c)]).len();
        assert_eq!(said(Level::Attention, Some(Concern::NeverRan)), 0, "just set up");
        assert_eq!(said(Level::Good, None), 0);
        assert_eq!(said(Level::Attention, Some(Concern::Incomplete)), 1);
        assert_eq!(said(Level::Attention, Some(Concern::Incomplete)), 0, "already said");
        assert_eq!(said(Level::Trouble, Some(Concern::Damaged)), 1, "worse");
        assert_eq!(said(Level::Waiting, Some(Concern::TargetAway)), 0, "an unplugged drive is normal");
        assert_eq!(said(Level::Attention, Some(Concern::Failed)), 1);
    }
}
