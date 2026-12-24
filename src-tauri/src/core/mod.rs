// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Backup logic with no Tauri types. Everything here is testable on its own.

pub mod browse;
pub mod compare;
pub mod control;
pub mod engine;
pub mod estimate;
pub mod exclude;
pub mod fault;
pub mod guard;
pub mod health;
pub mod model;
pub mod password;
pub mod place;
pub mod restore;
pub mod retention;
pub mod schedule;
pub mod sftp;
pub mod source;
pub mod target;
pub mod trial;
pub mod rescue;
pub mod sound;
pub mod unusual;
