// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The differences between paths on Windows and elsewhere.

use std::path::{Path, PathBuf};

use super::target::Volume;

/// A path for comparing. Windows and macOS don't tell capitals apart.
pub fn alike(path: &Path) -> PathBuf {
    if cfg!(target_os = "linux") { path.to_owned() } else { PathBuf::from(path.to_string_lossy().to_lowercase()) }
}

pub fn same_or_inside(inner: &Path, outer: &Path) -> bool {
    alike(inner).starts_with(alike(outer))
}

/// The volume a path is on: the one mounted closest to it.
pub fn volume_of<'a>(path: &Path, volumes: &'a [Volume]) -> Option<&'a Volume> {
    volumes.iter().filter(|v| same_or_inside(path, Path::new(&v.root))).max_by_key(|v| v.root.len())
}

/// The first folder of a stored path. `C` on Windows, `home` elsewhere. None
/// when the path comes from another kind of computer.
#[cfg(windows)]
fn start(first: &str) -> Option<PathBuf> {
    let drive = first.len() == 1 && first.as_bytes()[0].is_ascii_alphabetic();
    drive.then(|| PathBuf::from(format!("{first}:\\")))
}

#[cfg(not(windows))]
fn start(first: &str) -> Option<PathBuf> {
    let p = Path::new("/").join(first);
    let plain = !first.is_empty() && !first.contains('/') && first != "." && first != "..";
    (plain && p.is_dir()).then_some(p)
}

/// `C`, `Users`, `me` back to `C:\Users\me`, or `home`, `me` to `/home/me`.
pub fn original(path: &[String], name: impl Fn(&str) -> String) -> Option<PathBuf> {
    let (first, rest) = path.split_first()?;
    let mut out = start(first)?;
    out.extend(rest.iter().map(|p| name(p)));
    Some(out)
}

/// Stored path parts as one line of text.
pub fn text(path: &[String]) -> String {
    path.join(std::path::MAIN_SEPARATOR_STR)
}

/// The part of a path below the place where its drive was mounted.
#[cfg(windows)]
pub fn below_mount<'a>(path: &'a str, _now: &str) -> Option<&'a Path> {
    Some(Path::new(path.get(3..).unwrap_or_default()))
}

/// Elsewhere a drive is a folder, and its name can change between visits.
#[cfg(not(windows))]
pub fn below_mount<'a>(path: &'a str, now: &str) -> Option<&'a Path> {
    let p = Path::new(path);
    if let Ok(rest) = p.strip_prefix(now) {
        return Some(rest);
    }
    // Where desktops mount drives, and how many folders deep.
    [("/run/media", 2), ("/media", 2), ("/Volumes", 1), ("/mnt", 1)].iter().find_map(|(base, deep)| {
        let mut rest = p.strip_prefix(base).ok()?.components();
        for _ in 0..*deep {
            rest.next()?;
        }
        Some(rest.as_path())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vol(root: &str) -> Volume {
        Volume { root: root.into(), label: String::new(), serial: 1, removable: false, network: false, free: 0, total: 0 }
    }

    #[test]
    fn the_closest_volume_wins() {
        let (all, path, want) = if cfg!(windows) {
            ([vol("C:\\"), vol("E:\\")], "e:\\Backups", "E:\\")
        } else {
            ([vol("/"), vol("/media/me/Silver")], "/media/me/Silver/Backups", "/media/me/Silver")
        };
        assert_eq!(volume_of(Path::new(path), &all).map(|v| v.root.as_str()), Some(want));
        if !cfg!(windows) {
            assert_eq!(volume_of(Path::new("/media/me/Silver 2"), &all).map(|v| v.root.as_str()), Some("/"));
        }
    }

    #[test]
    fn paths_from_another_kind_of_computer_have_no_place_here() {
        let p = |s: &[&str]| s.iter().map(ToString::to_string).collect::<Vec<_>>();
        let foreign = if cfg!(windows) { p(&["home", "a"]) } else { p(&["C", "Users", "a"]) };
        assert_eq!(original(&foreign, ToOwned::to_owned), None);
        assert_eq!(original(&p(&["..", "etc"]), ToOwned::to_owned), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_drive_is_followed_to_its_new_folder() {
        assert_eq!(below_mount("/media/me/Silver/pc", "/media/me/Silver1"), Some(Path::new("pc")));
        assert_eq!(below_mount("/Volumes/Silver/pc", "/Volumes/Silver 1"), Some(Path::new("pc")));
        assert_eq!(below_mount("/home/me/pc", "/"), Some(Path::new("home/me/pc")));
        assert_eq!(below_mount("/srv/disk/pc", "/media/me/x"), None);
    }
}
