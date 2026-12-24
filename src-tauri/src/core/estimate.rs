// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! How big a backup would be, and what each suggested exclusion would save.

use std::path::PathBuf;

use rustic_core::{LocalSource, LocalSourceFilterOptions, LocalSourceSaveOptions, ReadSource};
use serde::Serialize;

use super::engine::{Job, tidy_sources};
use super::exclude::{PRESETS, globs};
use super::fault::{Res, contain};
use super::model::Excludes;
use super::source::is_online_only;

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Amount {
    pub files: u64,
    pub bytes: u64,
}

impl Amount {
    fn add(&mut self, bytes: u64) {
        self.files += 1;
        self.bytes += bytes;
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    /// What would be backed up with the current choices.
    pub total: Amount,
    pub sources: Vec<(String, Amount)>,
    /// What each suggestion covers, whether switched on or not.
    pub presets: Vec<(String, Amount)>,
    pub online_only: Amount,
    pub unreadable: u64,
}

pub fn run(sources: &[String], excludes: &Excludes, job: &Job) -> Res<Estimate> {
    contain(|| {
        let roots = tidy_sources(sources);
        let mut est = Estimate {
            total: Amount::default(),
            sources: roots.iter().map(|r| (r.display().to_string(), Amount::default())).collect(),
            presets: PRESETS.iter().map(|p| (p.id.to_owned(), Amount::default())).collect(),
            online_only: Amount::default(),
            unreadable: 0,
        };
        if roots.is_empty() {
            return Ok(est);
        }
        job.meter.begin("Measuring", 0);
        // The user's own patterns prune the walk. Suggestions are matched by
        // hand so their savings can be shown.
        let own = Excludes { presets: Vec::new(), ..excludes.clone() };
        let walk = LocalSource::new(
            LocalSourceSaveOptions::default(),
            &rustic_core::Excludes::default().iglobs(globs(&own)?),
            &LocalSourceFilterOptions::default(),
            &roots,
        )?;
        let mut matchers = Vec::new();
        for p in PRESETS {
            let one = Excludes { presets: vec![p.id.to_owned()], ..Default::default() };
            matchers.push(rustic_core::Excludes::default().iglobs(globs(&one)?).as_override()?);
        }
        // Folder currently covered by each suggestion.
        let mut inside: Vec<Option<PathBuf>> = vec![None; PRESETS.len()];
        for entry in walk.entries() {
            job.check_cancel()?;
            let Ok(e) = entry else {
                est.unreadable += 1;
                continue;
            };
            let dir = e.node.is_dir();
            let mut left_out = false;
            for (i, m) in matchers.iter().enumerate() {
                if inside[i].as_ref().is_some_and(|d| !e.path.starts_with(d)) {
                    inside[i] = None;
                }
                let covered = inside[i].is_some() || m.matched(&e.path, dir).is_ignore();
                if covered && dir && inside[i].is_none() {
                    inside[i] = Some(e.path.clone());
                }
                if covered && e.node.is_file() {
                    est.presets[i].1.add(e.node.meta.size);
                }
                left_out |= covered && excludes.presets.iter().any(|p| p == PRESETS[i].id);
            }
            if left_out || !e.node.is_file() {
                continue;
            }
            job.meter.add(1);
            if std::fs::symlink_metadata(&e.path).is_ok_and(|m| is_online_only(&m)) {
                est.online_only.add(e.node.meta.size);
                if excludes.skip_online_only {
                    continue;
                }
            }
            est.total.add(e.node.meta.size);
            if let Some(i) = roots.iter().position(|r| e.path.starts_with(r)) {
                est.sources[i].1.add(e.node.meta.size);
            }
        }
        Ok(est)
    })
}
