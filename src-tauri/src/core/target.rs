// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Where backups go: finding the place and opening it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustic_backend::{LocalBackend, OpenDALBackend};
use rustic_core::WriteBackend;
use serde::Serialize;

use super::fault::{Fault, FaultKind, Res};
use super::model::Target;
use super::place::below_mount;
use super::sftp::{SftpBackend, SftpConfig, SftpError};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    /// `E:\`, or the folder the drive is mounted at.
    pub root: String,
    pub label: String,
    /// Tells this drive from every other one. 0 when the system can't.
    pub serial: u32,
    pub removable: bool,
    pub network: bool,
    pub free: u64,
    pub total: u64,
}

/// Finds a drive target even when the system gave the drive another letter or
/// folder, and refuses a different drive that happens to have the old one.
pub fn resolve(path: &str, serial: Option<u32>, volumes: &[Volume]) -> Option<PathBuf> {
    let Some(serial) = serial else {
        return Some(PathBuf::from(path));
    };
    let v = volumes.iter().find(|v| v.serial == serial)?;
    Some(Path::new(&v.root).join(below_mount(path, &v.root)?))
}

pub struct Opened {
    pub backend: Arc<dyn WriteBackend>,
    pub local: Option<PathBuf>,
}

fn missing(what: &str) -> Fault {
    Fault::new(
        FaultKind::TargetMissing,
        format!("{what} isn't connected."),
        "Connect it and the backup will carry on. Nothing is lost.",
    )
}

/// `create` is true only while setting up a new backup.
pub fn open(target: &Target, secret: Option<&str>, volumes: &[Volume], create: bool) -> Res<Opened> {
    match target {
        Target::Drive { path, volume_serial, volume_label } => {
            let name = volume_label.as_deref().filter(|l| !l.is_empty()).map_or_else(
                || format!("The drive for {path}"),
                |l| format!("The drive \u{201c}{l}\u{201d}"),
            );
            let dir = resolve(path, *volume_serial, volumes).ok_or_else(|| missing(&name))?;
            local(&dir, &name, create)
        }
        Target::Network { path } => local(Path::new(path), "The network folder", create),
        Target::Sftp { host, port, user, path, key_file, fingerprint } => {
            let cfg = SftpConfig {
                host: host.clone(),
                port: *port,
                user: user.clone(),
                path: path.clone(),
                key_file: key_file.clone(),
                secret: secret.map(ToOwned::to_owned),
                fingerprint: fingerprint.clone(),
            };
            Ok(Opened { backend: Arc::new(SftpBackend::connect(cfg)?), local: None })
        }
        Target::S3 { endpoint, region, bucket, prefix, access_key } => {
            let opt = |k: &str, v: &str| (k.to_owned(), v.to_owned());
            let options = BTreeMap::from([
                opt("bucket", bucket),
                opt("root", &format!("/{}", prefix.trim_matches('/'))),
                opt("endpoint", endpoint.trim_end_matches('/')),
                opt("region", if region.is_empty() { "auto" } else { region }),
                opt("access_key_id", access_key),
                opt("secret_access_key", secret.unwrap_or_default()),
                // Use only what the user typed, never keys lying around on the computer.
                opt("disable_config_load", "true"),
                opt("connections", "8"),
            ]);
            Ok(Opened { backend: Arc::new(OpenDALBackend::new("s3", options)?), local: None })
        }
    }
}

fn local(dir: &Path, name: &str, create: bool) -> Res<Opened> {
    if !create && !dir.is_dir() {
        return Err(missing(name));
    }
    let backend = LocalBackend::new(dir.to_string_lossy(), [])?;
    Ok(Opened { backend: Arc::new(backend), local: Some(dir.to_owned()) })
}

impl From<SftpError> for Fault {
    fn from(e: SftpError) -> Self {
        let detail = e.to_string();
        match e {
            SftpError::HostKey { .. } => Self::new(
                FaultKind::NotSame,
                "This server is not the one you approved: its identity key has changed.",
                "If the server was reinstalled, open this backup's settings and approve the new key. Otherwise ask whoever runs it before going on.",
            ),
            SftpError::Auth => Self::new(
                FaultKind::Denied,
                "The server refused the user name, password or key.",
                "Check the sign-in details and try again.",
            ),
            SftpError::KeyFile(_) => Self::new(
                FaultKind::Denied,
                "The key file couldn't be opened.",
                "Check that the file exists and that its passphrase is right.",
            ),
            SftpError::Connect(_) | SftpError::File(_) => Self::new(
                FaultKind::Network,
                "Couldn't reach the server.",
                "Check the address and your connection.",
            ),
        }
        .with_detail(detail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vol(root: &str, serial: u32) -> Volume {
        Volume { root: root.into(), label: String::new(), serial, removable: true, network: false, free: 0, total: 0 }
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_is_found_under_a_new_letter() {
        let got = resolve(r"E:\Backups\pc", Some(7), &[vol(r"C:\", 1), vol(r"F:\", 7)]);
        assert_eq!(got, Some(PathBuf::from(r"F:\Backups\pc")));
    }

    #[test]
    fn another_drive_with_the_old_letter_is_not_used() {
        assert_eq!(resolve(r"E:\Backups", Some(7), &[vol(r"E:\", 9)]), None);
        assert_eq!(resolve("/media/me/a", Some(7), &[vol("/media/me/a", 9)]), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_drive_is_found_in_a_new_folder() {
        let got = resolve("/media/me/Silver/pc", Some(7), &[vol("/", 1), vol("/media/me/Silver1", 7)]);
        assert_eq!(got, Some(PathBuf::from("/media/me/Silver1/pc")));
    }
}
