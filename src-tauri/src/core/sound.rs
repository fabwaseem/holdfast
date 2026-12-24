// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Tells from its first and last bytes whether a file still holds what its
//! name says. It is careful: anything it doesn't know counts as fine, so a
//! finding means something. Small errors in the middle of a file go unseen.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Health {
    Fine,
    /// No contents at all.
    Empty,
    /// Nothing but zeros where the contents should be.
    Blank,
    /// It starts well and its end is missing.
    CutOff,
    /// Random bytes instead of its own format, as encryption leaves behind.
    Scrambled,
}

impl Health {
    pub fn code(self) -> u8 {
        self as u8
    }
    pub fn from_code(c: u8) -> Self {
        match c {
            1 => Self::Empty,
            2 => Self::Blank,
            3 => Self::CutOff,
            4 => Self::Scrambled,
            _ => Self::Fine,
        }
    }
}

/// How much of each end is looked at.
pub const END: usize = 64 * 1024;

/// Types whose beginning is well known, and plain text.
const KNOWN: &[&str] = &[
    "docx", "xlsx", "pptx", "docm", "xlsm", "odt", "ods", "odp", "zip", "epub", "pages", "numbers", "doc", "xls", "ppt", "msg", "pdf",
    "jpg", "jpeg", "png", "gif", "tif", "tiff", "webp", "heic", "bmp", "psd", "cr2", "nef", "dng", "mp4", "mov", "m4v", "m4a", "mkv",
    "avi", "wav", "flac", "ogg", "mp3", "7z", "rar", "gz", "sqlite", "txt", "csv", "tsv", "json", "xml", "html", "htm", "md", "rtf",
    "svg", "ics", "vcf", "eml", "tex", "srt",
];

/// Endings people use when they encrypt a file on purpose.
const MEANT: &[&str] = &["gpg", "pgp", "asc", "age", "aes", "axx", "p7m", "cpt", "enc", "kdbx", "vera", "tc", "hc"];

fn ending(name: &str) -> Option<(&str, String)> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| (stem, ext.to_ascii_lowercase()))
}

/// The name a file should have if its contents can be judged. A stranger's
/// ending added to a known one, as in `Letter.docx.locked`, is taken off.
pub fn true_name(name: &str) -> Option<&str> {
    let (stem, ext) = ending(name)?;
    if KNOWN.contains(&ext.as_str()) {
        return Some(name);
    }
    let (_, inner) = ending(stem)?;
    (KNOWN.contains(&inner.as_str()) && !MEANT.contains(&ext.as_str())).then_some(stem)
}

fn has(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn recognised(head: &[u8]) -> bool {
    const STARTS: &[&[u8]] = &[
        b"PK\x03\x04", b"PK\x05\x06", b"\xD0\xCF\x11\xE0", b"\xFF\xD8\xFF", b"\x89PNG", b"GIF8", b"II*\0", b"MM\0*", b"II+\0", b"RIFF", b"BM", b"8BPS",
        b"\x1A\x45\xDF\xA3", b"fLaC", b"OggS", b"ID3", b"7z\xBC\xAF", b"Rar!", b"\x1F\x8B", b"SQLite format 3", b"{\\rtf", b"\xEF\xBB\xBF",
        b"\xFF\xFE", b"\xFE\xFF",
    ];
    STARTS.iter().any(|s| head.starts_with(s))
        || (head.len() > 1 && head[0] == 0xFF && head[1] & 0xE0 == 0xE0)
        || head.get(4..8).is_some_and(|b| [&b"ftyp"[..], b"moov", b"mdat", b"free", b"skip", b"wide"].contains(&b))
        || has(&head[..head.len().min(1024)], b"%PDF-")
}

/// Pearson's test against evenly spread bytes. Compressed formats have their
/// own beginnings, so what reaches this and passes is noise.
fn is_noise(b: &[u8]) -> bool {
    let b = &b[..b.len().min(4096)];
    if b.len() < 1024 {
        return false;
    }
    let mut counts = [0_u32; 256];
    for x in b {
        counts[usize::from(*x)] += 1;
    }
    #[allow(clippy::cast_precision_loss)]
    let expected = b.len() as f64 / 256.0;
    let chi: f64 = counts.iter().map(|c| (f64::from(*c) - expected).powi(2) / expected).sum();
    // 255 on average for true noise, and above 400 about never.
    chi < 400.0
}

fn cut_off(head: &[u8], tail: &[u8]) -> bool {
    let zeros = tail.iter().rev().take_while(|b| **b == 0).count();
    let before = &tail[..tail.len() - zeros];
    if head.starts_with(b"PK\x03\x04") {
        !has(tail, b"PK\x05\x06")
    } else if head.starts_with(b"\x89PNG") {
        !has(tail, b"IEND")
    } else if head.starts_with(b"\xFF\xD8\xFF") {
        // Some cameras fill the space after a complete picture.
        zeros >= 4096 && !before.ends_with(b"\xFF\xD9")
    } else if head.starts_with(b"%PDF-") {
        !has(tail, b"%%EOF")
    } else {
        false
    }
}

/// `None` when the name says nothing about the contents.
pub fn judge(name: &str, size: u64, head: &[u8], tail: &[u8]) -> Option<Health> {
    let renamed = true_name(name)? != name;
    Some(if size == 0 {
        Health::Empty
    } else if size >= 16 && head.iter().chain(tail).all(|b| *b == 0) {
        Health::Blank
    } else if recognised(head) {
        // Under a stranger's ending, a good beginning means a copy or a
        // download in progress.
        if !renamed && cut_off(head, tail) { Health::CutOff } else { Health::Fine }
    } else if is_noise(head) {
        Health::Scrambled
    } else {
        Health::Fine
    })
}

/// Reads both ends of a file on this computer.
pub fn judge_file(path: &Path, name: &str) -> std::io::Result<Option<Health>> {
    if true_name(name).is_none() {
        return Ok(None);
    }
    let mut f = File::open(path)?;
    let size = f.metadata()?.len();
    let mut head = Vec::new();
    f.by_ref().take(END as u64).read_to_end(&mut head)?;
    let tail = if size > END as u64 {
        f.seek(SeekFrom::Start(size - END as u64))?;
        let mut t = Vec::new();
        f.take(END as u64).read_to_end(&mut t)?;
        t
    } else {
        head.clone()
    };
    Ok(judge(name, size, &head, &tail))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::Rng;

    fn noise(n: usize) -> Vec<u8> {
        let mut v = vec![0; n];
        rand::rng().fill_bytes(&mut v);
        // Never a known beginning by accident.
        v[0] = 0x13;
        v[4] = 0x13;
        v
    }
    fn look(name: &str, b: &[u8]) -> Option<Health> {
        judge(name, b.len() as u64, &b[..b.len().min(END)], &b[b.len().saturating_sub(END)..])
    }
    fn wrap(a: &[u8], mid: usize, z: &[u8]) -> Vec<u8> {
        [a, &noise(mid), z].concat()
    }

    #[test]
    fn healthy_files_are_left_alone() {
        for (n, b) in [
            ("a.docx", wrap(b"PK\x03\x04", 90_000, b"PK\x05\x06\0\0\0\0")),
            ("a.jpg", wrap(b"\xFF\xD8\xFF\xE0", 200_000, b"\xFF\xD9")),
            ("padded.jpg", [wrap(b"\xFF\xD8\xFF\xE0", 9000, b"\xFF\xD9"), vec![0; 9000]].concat()),
            ("really a png.jpg", wrap(b"\x89PNG", 9000, b"IEND\xAE\x42\x60\x82")),
            ("a.pdf", wrap(b"%PDF-1.7", 9000, b"%%EOF\n")),
            ("locked with a password.xlsx", wrap(b"\xD0\xCF\x11\xE0", 9000, b"")),
            ("notes.txt", "Dear Sam, the roof is fixed. ".repeat(200).into_bytes()),
            ("short.txt", noise(200)),
            ("being copied.mp4.part", wrap(b"\0\0\0\x20ftyp", 9000, b"")),
        ] {
            assert_eq!(look(n, &b), Some(Health::Fine), "{n}");
        }
        for n in ["program.exe", "secret.pdf.gpg", "disk.img", "README", ".txt"] {
            assert_eq!(look(n, &noise(9000)), None, "{n}");
        }
    }

    #[test]
    fn each_kind_of_damage_is_named() {
        assert_eq!(look("a.docx", b""), Some(Health::Empty));
        assert_eq!(look("a.docx", &[0; 70_000]), Some(Health::Blank));
        assert_eq!(look("a.docx", &wrap(b"PK\x03\x04", 90_000, b"")), Some(Health::CutOff));
        assert_eq!(look("a.jpg", &[wrap(b"\xFF\xD8\xFF\xE0", 9000, b"\x01"), vec![0; 9000]].concat()), Some(Health::CutOff));
        assert_eq!(look("a.pdf", &noise(9000)), Some(Health::Scrambled));
        assert_eq!(look("a.txt", &noise(1024)), Some(Health::Scrambled));
        assert_eq!(look("a.pdf.x3f9", &noise(9000)), Some(Health::Scrambled));
        assert_eq!(true_name("a.pdf.x3f9"), Some("a.pdf"));
    }

    #[test]
    fn noise_is_told_apart_reliably() {
        let hits = (0..2000).filter(|_| is_noise(&noise(1024))).count();
        assert!(hits >= 1998, "{hits}");
        // Text, and text written in base64, never pass.
        assert!(!is_noise(&"QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVo".repeat(60).into_bytes()));
    }
}
