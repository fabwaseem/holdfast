// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! What to leave out.

use std::path::Path;

use serde::Serialize;

use super::fault::{Fault, FaultKind, Res};
use super::model::Excludes;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub why: &'static str,
    pub on_by_default: bool,
    pub patterns: &'static [&'static str],
}

pub const PRESETS: &[Preset] = &[
    Preset {
        id: "system",
        name: "System files",
        why: "The bin, disk indexes and similar. They can't be restored usefully.",
        on_by_default: true,
        // All systems' names, since a shared drive may carry any of them.
        patterns: &[
            "$RECYCLE.BIN", "System Volume Information", "pagefile.sys", "hiberfil.sys", "swapfile.sys", "ntuser.dat*", "UsrClass.dat*",
            ".Trash", ".Trashes", ".Trash-*", "**/.local/share/Trash", ".Spotlight-V100", ".fseventsd", ".DocumentRevisions-V100", "lost+found",
        ],
    },
    Preset {
        id: "temp",
        name: "Temporary files",
        why: "Programs recreate these by themselves.",
        on_by_default: true,
        patterns: &["**/AppData/Local/Temp", "*.tmp", "~$*", "Thumbs.db", "*.crdownload", "*.part"],
    },
    Preset {
        id: "caches",
        name: "Browser and app caches",
        why: "Copies of things from the internet. Bookmarks and settings are still backed up.",
        on_by_default: true,
        patterns: &["**/AppData/Local/**/Cache", "**/AppData/Local/**/Code Cache", "**/AppData/Local/**/GPUCache", "**/AppData/Local/Microsoft/Windows/INetCache", "**/AppData/Roaming/**/Cache", "**/Library/Caches", "**/.cache"],
    },
    Preset {
        id: "dev",
        name: "Code packages that can be downloaded again",
        why: "node_modules, Python environments and similar. Your own code is still backed up.",
        on_by_default: true,
        patterns: &["node_modules", ".venv", "__pycache__", ".gradle", ".next", ".turbo"],
    },
    Preset {
        id: "images",
        name: "Virtual machines and disc images",
        why: "Often very large. Leave this off if you keep work inside a virtual machine.",
        on_by_default: false,
        patterns: &["*.vhdx", "*.vhd", "*.vmdk", "*.vdi", "*.iso"],
    },
];

pub fn default_presets() -> Vec<String> {
    PRESETS.iter().filter(|p| p.on_by_default).map(|p| p.id.to_owned()).collect()
}

/// rustic's matcher treats a pattern without `!` as "back up only this", which
/// would silently drop everything else. Every pattern passes through here.
fn exclude_glob(pattern: &str) -> String {
    format!("!{pattern}")
}

fn escape(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    // Outside Windows a backslash is an ordinary letter in a name.
    let path = if cfg!(windows) { path.replace('\\', "/") } else { path.replace('\\', "\\\\") };
    for c in path.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '{' | '}') {
            out.push('[');
            out.push(c);
            out.push(']');
        } else {
            out.push(c);
        }
    }
    out
}

/// Leaves out one exact file or folder.
pub fn literal(path: &Path) -> String {
    exclude_glob(&escape(&path.to_string_lossy()))
}

/// Leaves out every folder with this name.
pub fn named(name: &str) -> String {
    exclude_glob(&escape(name))
}

fn user_glob(raw: &str) -> Res<Option<String>> {
    let p = raw.trim();
    if p.is_empty() {
        return Ok(None);
    }
    if p.starts_with('!') || p.starts_with('#') {
        return Err(Fault::new(
            FaultKind::Invalid,
            format!("\u{201c}{p}\u{201d} can't be used as an exclusion."),
            "Exclusions can't start with ! or #.",
        ));
    }
    if matches!(p, "*" | "**" | "/" | "\\" | "**/*" | "*.*") {
        return Err(Fault::new(
            FaultKind::Invalid,
            format!("\u{201c}{p}\u{201d} would leave out everything."),
            "Use something narrower, such as *.mp4 or a folder name.",
        ));
    }
    // A full path chosen with the folder picker.
    let full = if cfg!(windows) { p.as_bytes().get(1) == Some(&b':') || p.starts_with(r"\\") } else { p.starts_with('/') };
    if full {
        return Ok(Some(literal(Path::new(p.trim_end_matches(['\\', '/'])))));
    }
    let slashed = p.replace('\\', "/");
    let slashed = slashed.trim_matches('/');
    let glob = if slashed.contains('/') && !slashed.starts_with("**") {
        format!("**/{slashed}")
    } else {
        slashed.to_owned()
    };
    Ok(Some(exclude_glob(&glob)))
}

pub fn globs(ex: &Excludes) -> Res<Vec<String>> {
    let mut out: Vec<String> = PRESETS
        .iter()
        .filter(|p| ex.presets.iter().any(|id| id == p.id))
        .flat_map(|p| p.patterns.iter().map(|g| exclude_glob(g)))
        .collect();
    for p in &ex.patterns {
        out.extend(user_glob(p)?);
    }
    // Compile now so a typo is reported while editing, not at 3 in the morning.
    rustic_core::Excludes::default().iglobs(out.clone()).as_override().map_err(|e| {
        Fault::new(FaultKind::Invalid, "One of the exclusions isn't a valid pattern.", "Check for unmatched brackets.")
            .with_detail(e.display_log())
    })?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(patterns: &[&str], path: &str, dir: bool) -> bool {
        let ex = Excludes { patterns: patterns.iter().map(ToString::to_string).collect(), ..Default::default() };
        let o = rustic_core::Excludes::default().iglobs(globs(&ex).unwrap()).as_override().unwrap();
        o.matched(path, dir).is_ignore()
    }

    /// A path in a home folder, in this system's style.
    fn at(rest: &str) -> String {
        if cfg!(windows) { format!(r"C:\Users\a{rest}") } else { format!("/home/a{}", rest.replace('\\', "/")) }
    }

    #[test]
    fn patterns_only_ever_exclude() {
        assert!(matches(&["*.mp4"], &at(r"\clip.MP4"), false));
        assert!(!matches(&["*.mp4"], &at(r"\letter.docx"), false));
    }

    #[test]
    fn a_chosen_folder_is_matched_exactly() {
        let big = at(r"\Big [2020]");
        let p = [big.as_str()];
        assert!(matches(&p, &at(r"\Big [2020]"), true));
        assert!(!matches(&p, &at(r"\Big 2"), true));
        assert!(!matches(&p, if cfg!(windows) { r"D:\Users\a\Big [2020]" } else { "/srv/a/Big [2020]" }, true));
    }

    #[test]
    fn dangerous_patterns_are_refused() {
        for p in ["*", "!keep", "**/*"] {
            let ex = Excludes { patterns: vec![p.into()], ..Default::default() };
            assert!(globs(&ex).is_err(), "{p}");
        }
    }

    #[test]
    fn presets_leave_ordinary_files_alone() {
        let ex = Excludes { presets: PRESETS.iter().map(|p| p.id.to_owned()).collect(), ..Default::default() };
        let o = rustic_core::Excludes::default().iglobs(globs(&ex).unwrap()).as_override().unwrap();
        for f in [&at(r"\Documents\tax.pdf"), &at(r"\AppData\Roaming\App\settings.json"), &at(r"\Cache\mine.txt")] {
            assert!(!o.matched(f.as_str(), false).is_ignore(), "{f}");
        }
        assert!(o.matched(at(r"\AppData\Local\Temp"), true).is_ignore());
        assert!(o.matched(at(r"\AppData\Local\Google\Chrome\User Data\Default\Cache"), true).is_ignore());
    }
}
