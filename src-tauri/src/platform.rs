// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! What Holdfast needs to know about the computer. Everything specific to one
//! operating system sits behind this trait.

use std::path::PathBuf;

use crate::core::target::Volume;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Power {
    pub on_battery: bool,
    pub metered: bool,
}

/// What this system is called in sentences.
pub const SYSTEM: &str = if cfg!(windows) {
    "Windows"
} else if cfg!(target_os = "macos") {
    "macOS"
} else {
    "Linux"
};

/// Where the system keeps passwords.
pub const PASSWORD_STORE: &str = if cfg!(windows) {
    "Windows Credential Manager"
} else if cfg!(target_os = "macos") {
    "The macOS keychain"
} else {
    "The system's password store"
};

/// Holdfast's own folder, following each system's custom.
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = dirs::data_local_dir();
    base.map(|p| p.join("app.holdfast.desktop"))
}

/// Opens a folder in the file manager, or a web address in the browser.
pub fn show(what: &std::ffi::OsStr) -> std::io::Result<()> {
    let program = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    let mut child = std::process::Command::new(program).arg(what).spawn()?;
    // Collects the exit, or Linux and macOS keep the ended program around.
    std::thread::spawn(move || child.wait());
    Ok(())
}

pub trait Platform: Send + Sync {
    fn volumes(&self) -> Vec<Volume>;
    fn power(&self) -> Power;
}

/// `rehearse` is only set in test runs: a text file whose words "battery" and
/// "metered" stand in for the real power and network state.
pub fn current(rehearse: Option<PathBuf>) -> Box<dyn Platform> {
    #[cfg(windows)]
    let real = Box::new(windows_impl::Windows);
    #[cfg(not(windows))]
    let real = Box::new(unix_impl::Unix);
    match rehearse {
        Some(file) => Box::new(Rehearsal { real, file }),
        None => real,
    }
}

struct Rehearsal {
    real: Box<dyn Platform>,
    file: PathBuf,
}

impl Platform for Rehearsal {
    fn volumes(&self) -> Vec<Volume> {
        self.real.volumes()
    }
    fn power(&self) -> Power {
        std::fs::read_to_string(&self.file).map_or_else(
            |_| self.real.power(),
            |t| Power { on_battery: t.contains("battery"), metered: t.contains("metered") },
        )
    }
}

#[cfg(unix)]
mod unix_impl {
    use std::path::Path;

    use sha2::{Digest, Sha256};
    use sysinfo::Disks;

    use super::{Platform, Power, Volume};

    pub struct Unix;

    /// A drive's own number, so that another drive in the same place is told
    /// apart. It is saved, so it has to stay the same between versions.
    fn number(id: &str) -> u32 {
        let d = Sha256::digest(id);
        u32::from_le_bytes([d[0], d[1], d[2], d[3]]).max(1)
    }

    /// The name in `/dev/disk/by-…` that points at this device.
    #[cfg(target_os = "linux")]
    fn by(kind: &str, device: &Path) -> Option<String> {
        let device = device.canonicalize().ok()?;
        std::fs::read_dir(Path::new("/dev/disk").join(kind))
            .ok()?
            .flatten()
            .find(|e| e.path().canonicalize().is_ok_and(|p| p == device))
            .map(|e| e.file_name().to_string_lossy().replace("\\x20", " "))
    }

    #[cfg(target_os = "linux")]
    fn identity(device: &Path, _mount: &Path) -> Option<String> {
        by("by-uuid", device)
    }

    #[cfg(target_os = "macos")]
    fn identity(_device: &Path, mount: &Path) -> Option<String> {
        use std::os::unix::ffi::OsStrExt;

        #[repr(C, packed(4))]
        struct Answer {
            length: u32,
            uuid: [u8; 16],
        }
        let path = std::ffi::CString::new(mount.as_os_str().as_bytes()).ok()?;
        // SAFETY: a plain struct of integers, for which zero is valid.
        let mut ask: libc::attrlist = unsafe { std::mem::zeroed() };
        ask.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        ask.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID;
        let mut got = Answer { length: 0, uuid: [0; 16] };
        // SAFETY: `path` is nul-terminated, and both pointers refer to live
        // locals of the sizes given.
        let r = unsafe { libc::getattrlist(path.as_ptr(), (&raw mut ask).cast(), (&raw mut got).cast(), size_of::<Answer>(), 0) };
        let uuid = got.uuid;
        (r == 0 && uuid != [0; 16]).then(|| hex::encode(uuid))
    }

    const NETWORK: &[&str] = &["nfs", "nfs4", "cifs", "smb3", "smbfs", "afpfs", "webdav", "fuse.sshfs"];

    fn hidden(mount: &Path) -> bool {
        ["/boot", "/snap", "/var/snap", "/System/Volumes", "/private/var/vm"].iter().any(|p| mount.starts_with(p))
    }

    impl Platform for Unix {
        fn volumes(&self) -> Vec<Volume> {
            Disks::new_with_refreshed_list()
                .list()
                .iter()
                .filter(|d| d.total_space() > 0 && !hidden(d.mount_point()))
                .map(|d| {
                    let (device, mount) = (Path::new(d.name()), d.mount_point());
                    let network = NETWORK.contains(&d.file_system().to_string_lossy().as_ref());
                    let id = identity(device, mount).or_else(|| network.then(|| d.name().to_string_lossy().into_owned()));
                    #[cfg(target_os = "linux")]
                    let label = by("by-label", device);
                    #[cfg(not(target_os = "linux"))]
                    let label = Some(d.name().to_string_lossy().into_owned());
                    let last = || mount.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    Volume {
                        root: mount.display().to_string(),
                        label: label.unwrap_or_else(last),
                        serial: id.map_or(0, |id| number(&id)),
                        removable: d.is_removable(),
                        network,
                        free: d.available_space(),
                        total: d.total_space(),
                    }
                })
                .collect()
        }

        /// Data limits can't be told here, so the window doesn't offer to wait
        /// for them.
        fn power(&self) -> Power {
            Power { on_battery: on_battery(), metered: false }
        }
    }

    /// On battery when no plugged-in supply is found next to a battery.
    #[cfg(target_os = "linux")]
    fn on_battery() -> bool {
        let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap_or_default().trim().to_owned();
        let supplies: Vec<_> = std::fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().map(|e| e.path()).collect();
        // A mouse has a battery too, but its scope is "Device".
        let draining = |p: &std::path::PathBuf| {
            read(p.join("type")) == "Battery" && read(p.join("scope")) != "Device" && read(p.join("status")) == "Discharging"
        };
        supplies.iter().any(draining) && !supplies.iter().any(|p| read(p.join("online")) == "1")
    }

    #[cfg(target_os = "macos")]
    fn on_battery() -> bool {
        std::process::Command::new("/usr/bin/pmset")
            .args(["-g", "batt"])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("'Battery Power'"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn asking_the_system_does_not_fail() {
            for v in Unix.volumes() {
                assert!(v.root.starts_with('/') && v.total > 0, "{v:?}");
            }
            let _ = Unix.power();
        }
    }
}

#[cfg(windows)]
mod windows_impl {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    };
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::core::HSTRING;

    use super::{Platform, Power, Volume};

    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    const REMOTE: u32 = 4;

    pub struct Windows;

    fn volume(letter: char) -> Option<Volume> {
        let root = format!("{letter}:\\");
        let wide = HSTRING::from(&root);
        // SAFETY: `wide` is a valid nul-terminated string for each call and
        // every output pointer refers to a live local.
        unsafe {
            let kind = GetDriveTypeW(&wide);
            if !matches!(kind, REMOVABLE | FIXED | REMOTE) {
                return None;
            }
            let mut label = [0u16; 261];
            let mut serial = 0u32;
            GetVolumeInformationW(&wide, Some(&mut label), Some(&raw mut serial), None, None, None).ok()?;
            let (mut free, mut total) = (0u64, 0u64);
            GetDiskFreeSpaceExW(&wide, Some(&raw mut free), Some(&raw mut total), None).ok()?;
            let end = label.iter().position(|c| *c == 0).unwrap_or(label.len());
            Some(Volume {
                root,
                label: String::from_utf16_lossy(&label[..end]),
                serial,
                removable: kind == REMOVABLE,
                network: kind == REMOTE,
                free,
                total,
            })
        }
    }

    impl Platform for Windows {
        fn volumes(&self) -> Vec<Volume> {
            // SAFETY: takes no arguments.
            let mask = unsafe { GetLogicalDrives() };
            ('A'..='Z').enumerate().filter(|(i, _)| mask & (1 << i) != 0).filter_map(|(_, c)| volume(c)).collect()
        }

        fn power(&self) -> Power {
            let mut s = SYSTEM_POWER_STATUS::default();
            // SAFETY: `s` is a live, writable struct of the right type.
            let ok = unsafe { GetSystemPowerStatus(&raw mut s) }.is_ok();
            Power { on_battery: ok && s.ACLineStatus == 0, metered: metered().unwrap_or(false) }
        }
    }

    fn metered() -> windows::core::Result<bool> {
        let cost = NetworkInformation::GetInternetConnectionProfile()?.GetConnectionCost()?.NetworkCostType()?;
        Ok(cost == NetworkCostType::Fixed || cost == NetworkCostType::Variable)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_system_drive_is_listed() {
            let v = Windows.volumes();
            assert!(v.iter().any(|v| v.root == "C:\\" && v.total > 0 && v.serial != 0), "{v:?}");
            let _ = Windows.power();
        }
    }
}
