// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Turns engine and system errors into a plain sentence and a next step.

use std::error::Error as _;

use rustic_core::RusticError;
use serde::Serialize;

use crate::platform::SYSTEM;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FaultKind {
    Cancelled,
    WrongPassword,
    NotFound,
    TargetMissing,
    DiskFull,
    Denied,
    Network,
    Damaged,
    NotSame,
    Refused,
    Invalid,
    Internal,
}

/// An error a person can act on.
#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[error("{message}")]
#[serde(rename_all = "camelCase")]
pub struct Fault {
    pub kind: FaultKind,
    pub message: String,
    pub next: String,
    /// Technical text for a bug report. Never contains secrets.
    pub detail: Option<String>,
}

pub type Res<T> = Result<T, Fault>;

impl Fault {
    pub fn new(kind: FaultKind, message: impl Into<String>, next: impl Into<String>) -> Self {
        Self { kind, message: message.into(), next: next.into(), detail: None }
    }

    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn cancelled() -> Self {
        Self::new(FaultKind::Cancelled, "Stopped before it finished.", "Start it again when you're ready.")
    }

    pub fn internal(detail: impl Into<String>) -> Self {
        Self::new(
            FaultKind::Internal,
            "Something went wrong inside Holdfast.",
            "Try again. If it keeps happening, send the log from Settings with a bug report.",
        )
        .with_detail(detail)
    }

    pub fn is_cancelled(&self) -> bool {
        self.kind == FaultKind::Cancelled
    }

    fn from_os(code: i32) -> Option<Self> {
        #[cfg(windows)]
        let code = Some(code);
        // The same meanings under their Windows numbers.
        #[cfg(unix)]
        let code = match code {
            libc::ENOSPC | libc::EDQUOT => Some(112),
            libc::EACCES | libc::EPERM | libc::EROFS => Some(5),
            libc::ENODEV | libc::ENXIO | libc::ENOTCONN | libc::ESTALE | libc::EHOSTDOWN | libc::EHOSTUNREACH | libc::ENETUNREACH | libc::ETIMEDOUT => Some(53),
            libc::ENOENT => Some(2),
            libc::EIO => Some(1117),
            _ => None,
        };
        Some(match code? {
            // ERROR_HANDLE_DISK_FULL, ERROR_DISK_FULL
            39 | 112 => Self::new(
                FaultKind::DiskFull,
                "The backup drive is full.",
                "Free some space on it, or thin out old snapshots under Keep rules.",
            ),
            5 | 19 => Self::new(
                FaultKind::Denied,
                format!("{SYSTEM} refused access to the backup location."),
                "Check that you can open and save files in that folder.",
            ),
            // not ready, bad network path, unreachable, dropped, gone
            3 | 15 | 21 | 53 | 55 | 64 | 67 | 121 | 433 | 1167 | 1231 => Self::new(
                FaultKind::TargetMissing,
                "The backup location stopped responding.",
                "Reconnect the drive or network folder and run the backup again. Finished work is kept.",
            ),
            // A stored file is gone although its folder is there.
            2 => Self::new(
                FaultKind::Damaged,
                "A file that belongs to this backup is missing.",
                "Run a full check under Recovery to see what is affected.",
            ),
            // CRC, I/O device error
            23 | 1117 => Self::new(
                FaultKind::Damaged,
                "The backup drive reported a read or write error.",
                "The drive may be failing. Start a second backup on another drive soon.",
            ),
            _ => return None,
        })
    }
}

/// First OS error code anywhere in an error's chain.
pub fn os_code(err: &(dyn std::error::Error + 'static)) -> Option<i32> {
    let mut cur = Some(err);
    while let Some(e) = cur {
        if let Some(code) = e.downcast_ref::<std::io::Error>().and_then(std::io::Error::raw_os_error) {
            return Some(code);
        }
        cur = e.source();
    }
    None
}

impl From<Box<RusticError>> for Fault {
    fn from(err: Box<RusticError>) -> Self {
        let detail = err.display_log();
        if detail.contains(super::guard::CANCELLED) {
            return Self::cancelled();
        }
        if err.is_incorrect_password() {
            return Self::new(
                FaultKind::WrongPassword,
                "That password doesn't open this backup.",
                "Check the recovery sheet for this backup. Capital letters matter.",
            );
        }
        if let Some(f) = err.source().and_then(os_code).and_then(Self::from_os) {
            return f.with_detail(detail);
        }
        let low = detail.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
        let fault = if has(&["no repository config file"]) {
            Self::new(
                FaultKind::NotFound,
                "There is no backup at this location.",
                "Check the location, or set up a new backup there.",
            )
        } else if has(&["permission denied", "accessdenied", "invalidaccesskey", "signaturedoesnotmatch", "permissiondenied", "403"]) {
            Self::new(
                FaultKind::Denied,
                "The storage service refused the sign-in.",
                "Check the user name, key or password in this backup's settings.",
            )
        } else if has(&["sending request", "connect", "timed out", "timeout", "dns", "unreachable", "connection"]) {
            Self::new(
                FaultKind::Network,
                "Couldn't reach the backup location over the network.",
                "Check your connection. Holdfast will try again by itself.",
            )
        } else if has(&["cryptography", "data decryption failed", "hash mismatch", "missing in index", "not found in index", "failed to deserialize", "zstd"]) {
            Self::new(
                FaultKind::Damaged,
                "Part of this backup is damaged and can't be read.",
                "Run a full check under Recovery to see what is affected, and start a fresh backup in another place.",
            )
        } else {
            Self::internal("")
        };
        fault.with_detail(detail)
    }
}

impl From<std::io::Error> for Fault {
    fn from(err: std::io::Error) -> Self {
        let detail = err.to_string();
        err.raw_os_error().and_then(Self::from_os).unwrap_or_else(|| Self::internal("")).with_detail(detail)
    }
}

/// Runs engine code that may panic on damaged data and reports it as damage.
pub fn contain<T>(f: impl FnOnce() -> Res<T>) -> Res<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(p) => {
            let text = p
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(ToString::to_string))
                .unwrap_or_else(|| "panic without a message".into());
            tracing::error!(%text, "engine panicked");
            Err(Fault::new(
                FaultKind::Damaged,
                "Holdfast hit data it couldn't make sense of and stopped.",
                "Run a full check under Recovery to find out whether the backup is damaged.",
            )
            .with_detail(text))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_disk_says_so() {
        let f = Fault::from(std::io::Error::from_raw_os_error(if cfg!(windows) { 112 } else { 28 }));
        assert_eq!(f.kind, FaultKind::DiskFull);
    }

    #[test]
    fn a_panic_becomes_a_fault() {
        let f = contain::<()>(|| panic!("bad blob")).unwrap_err();
        assert_eq!(f.kind, FaultKind::Damaged);
        assert_eq!(f.detail.as_deref(), Some("bad blob"));
    }
}
