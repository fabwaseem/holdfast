// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Passwords live in the system's own password store and nowhere
//! else: Credential Manager, the macOS keychain or the Secret Service.

use crate::core::fault::{Fault, FaultKind, Res};
use crate::platform::{PASSWORD_STORE, SYSTEM};

#[derive(Debug, Clone, Copy)]
pub enum Kind {
    /// Encrypts the backup.
    Password,
    /// Signs in to the server or storage service.
    Service,
}

pub struct Secrets {
    service: String,
}

impl Secrets {
    /// Test runs use their own names so they can't touch real entries.
    pub fn new(test: bool) -> Self {
        Self { service: if test { "Holdfast (test data)".into() } else { "Holdfast".into() } }
    }

    fn entry(&self, plan: &str, kind: Kind) -> Res<keyring::Entry> {
        let name = match kind {
            Kind::Password => format!("{plan}/password"),
            Kind::Service => format!("{plan}/sign-in"),
        };
        keyring::Entry::new(&self.service, &name).map_err(|e| store_fault(&e))
    }

    pub fn set(&self, plan: &str, kind: Kind, value: &str) -> Res<()> {
        self.entry(plan, kind)?.set_password(value).map_err(|e| store_fault(&e))
    }

    pub fn get(&self, plan: &str, kind: Kind) -> Res<Option<String>> {
        match self.entry(plan, kind)?.get_password() {
            Ok(p) => Ok(Some(p)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(store_fault(&e)),
        }
    }

    pub fn password(&self, plan: &str) -> Res<String> {
        self.get(plan, Kind::Password)?.ok_or_else(|| {
            Fault::new(
                FaultKind::WrongPassword,
                format!("{SYSTEM} no longer has this backup's password."),
                "Enter it again under Recovery. It's on your recovery sheet.",
            )
        })
    }

    pub fn forget(&self, plan: &str) {
        for k in [Kind::Password, Kind::Service] {
            if let Ok(e) = self.entry(plan, k) {
                let _ = e.delete_credential();
            }
        }
    }
}

fn store_fault(e: &keyring::Error) -> Fault {
    Fault::new(
        FaultKind::Internal,
        format!("{PASSWORD_STORE} didn't accept or return the password."),
        if cfg!(target_os = "linux") { "Holdfast needs a running, unlocked password store such as GNOME Keyring or KWallet." } else { "Sign out of the computer and in again, then retry." },
    )
    .with_detail(e.to_string())
}
