// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Thin commands. Each one checks its input, calls the service off the main
//! thread and returns plain data.

pub mod app;
pub mod history;
pub mod plans;

use std::sync::Arc;

use crate::core::fault::{Fault, FaultKind, Res};
use crate::service::Service;

pub type Svc<'a> = tauri::State<'a, Arc<Service>>;

/// Runs blocking work on Tauri's thread pool.
pub async fn off<T: Send + 'static>(svc: &Svc<'_>, f: impl FnOnce(Arc<Service>) -> Res<T> + Send + 'static) -> Res<T> {
    let svc = svc.inner().clone();
    tauri::async_runtime::spawn_blocking(move || crate::core::fault::contain(|| f(svc)))
        .await
        .map_err(|e| Fault::internal(e.to_string()))?
}

pub fn absolute(path: &str) -> Res<std::path::PathBuf> {
    let p = std::path::PathBuf::from(path.trim());
    if p.is_absolute() && !p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        Ok(p)
    } else {
        Err(Fault::new(FaultKind::Invalid, "That isn't a full path to a folder.", "Use Browse to pick one."))
    }
}
