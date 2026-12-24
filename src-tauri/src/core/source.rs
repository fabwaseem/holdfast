// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Reads the user's files for rustic, and keeps an honest record of anything
//! that could not be read.

use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use rustic_core::{
    ErrorKind, LocalSource, ReadSource, ReadSourceEntry, ReadSourceOpen, RusticError, RusticResult,
};

use super::control::{Control, Meter};
use super::fault::os_code;
use super::guard::CANCELLED;
use super::model::{Issue, IssueKind};

/// Issues are counted without limit but listed up to this many.
pub const MAX_LISTED: usize = 2000;

#[derive(Debug, Default)]
pub struct IssueLog {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    listed: Vec<Issue>,
    seen: std::collections::HashSet<String>,
    missed: u64,
    notes: u64,
}

pub struct IssueTotals {
    pub listed: Vec<Issue>,
    pub missed: u64,
    pub notes: u64,
}

impl IssueLog {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn add(&self, path: &str, kind: IssueKind, detail: impl Into<String>) {
        let mut g = self.inner.lock();
        // rustic reports the same file again after our own reader did.
        if !g.seen.insert(path.to_owned()) {
            return;
        }
        if kind.is_note() {
            g.notes += 1;
        } else {
            g.missed += 1;
        }
        if g.listed.len() < MAX_LISTED {
            g.listed.push(Issue { path: path.to_owned(), kind, detail: detail.into() });
        }
    }

    pub fn from_engine(&self, item: Option<&str>, message: &str) {
        if message.contains(CANCELLED) {
            return;
        }
        self.add(item.unwrap_or("(unknown item)"), classify_text(message), message);
    }

    pub fn totals(&self) -> IssueTotals {
        let g = self.inner.lock();
        IssueTotals { listed: g.listed.clone(), missed: g.missed, notes: g.notes }
    }
}

/// What an error number means, outside Windows.
#[cfg(unix)]
pub fn classify_code(code: Option<i32>) -> IssueKind {
    match code {
        Some(libc::EACCES | libc::EPERM) => IssueKind::Denied,
        Some(libc::ENOENT | libc::ENOTDIR | libc::ESTALE) => IssueKind::Vanished,
        Some(libc::EBUSY | libc::ETXTBSY | libc::EAGAIN) => IssueKind::Locked,
        Some(libc::EIO) => IssueKind::ReadError,
        _ => IssueKind::Other,
    }
}

#[cfg(windows)]
pub fn classify_code(code: Option<i32>) -> IssueKind {
    match code {
        Some(32 | 33) => IssueKind::Locked,
        Some(5 | 1314) => IssueKind::Denied,
        Some(2 | 3) => IssueKind::Vanished,
        Some(23 | 1117 | 1392) => IssueKind::ReadError,
        // ERROR_CLOUD_FILE_*
        Some(358..=404 | 426 | 434 | 475 | 476) => IssueKind::Online,
        _ => IssueKind::Other,
    }
}

/// Folder listing errors reach us only as text ending in "(os error N)".
fn classify_text(message: &str) -> IssueKind {
    let code = message
        .rsplit_once("(os error ")
        .and_then(|(_, rest)| rest.split(')').next())
        .and_then(|n| n.parse().ok());
    classify_code(code)
}

/// Files that are only a placeholder on this computer.
#[cfg(windows)]
pub fn is_online_only(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x0004_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    meta.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

/// iCloud keeps such files as "dataless": listed, but not here.
#[cfg(target_os = "macos")]
pub fn is_online_only(meta: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    meta.st_flags() & SF_DATALESS != 0
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn is_online_only(_meta: &std::fs::Metadata) -> bool {
    false
}

#[derive(Debug)]
pub struct HonestSource {
    inner: LocalSource,
    ctx: Arc<Ctx>,
}

#[derive(Debug)]
struct Ctx {
    control: Arc<Control>,
    meter: Arc<Meter>,
    issues: Arc<IssueLog>,
    skip_online: bool,
    online_skipped: AtomicU64,
}

impl HonestSource {
    pub fn new(
        inner: LocalSource,
        control: Arc<Control>,
        meter: Arc<Meter>,
        issues: Arc<IssueLog>,
        skip_online: bool,
    ) -> Self {
        let ctx = Ctx { control, meter, issues, skip_online, online_skipped: AtomicU64::new(0) };
        Self { inner, ctx: Arc::new(ctx) }
    }

    pub fn online_skipped(&self) -> u64 {
        self.ctx.online_skipped.load(Ordering::Relaxed)
    }
}

impl ReadSource for HonestSource {
    type Open = HonestOpen;
    type Iter = HonestIter;

    fn size(&self) -> RusticResult<Option<u64>> {
        self.inner.size()
    }

    fn entries(&self) -> Self::Iter {
        HonestIter { inner: self.inner.entries(), ctx: self.ctx.clone() }
    }
}

// The inner walker has no Debug.
#[allow(missing_debug_implementations)]
pub struct HonestIter {
    inner: <LocalSource as ReadSource>::Iter,
    ctx: Arc<Ctx>,
}

impl Iterator for HonestIter {
    type Item = RusticResult<ReadSourceEntry<HonestOpen>>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            // Ending early is safe: the guard refuses to write a snapshot for
            // a cancelled job.
            if !self.ctx.control.checkpoint() {
                return None;
            }
            let entry = match self.inner.next()? {
                Ok(e) => e,
                Err(e) => return Some(Err(e)),
            };
            if self.ctx.skip_online
                && entry.node.is_file()
                && std::fs::symlink_metadata(&entry.path).is_ok_and(|m| is_online_only(&m))
            {
                self.ctx.online_skipped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let ReadSourceEntry { path, node, open } = entry;
            let open = open.map(|_| HonestOpen {
                path: path.clone(),
                size: node.meta.size,
                ctx: self.ctx.clone(),
            });
            return Some(Ok(ReadSourceEntry { path, node, open }));
        }
    }
}

#[derive(Debug)]
pub struct HonestOpen {
    path: PathBuf,
    size: u64,
    ctx: Arc<Ctx>,
}

impl ReadSourceOpen for HonestOpen {
    type Reader = HonestReader;

    fn open(self) -> RusticResult<HonestReader> {
        if !self.ctx.control.checkpoint() {
            return Err(RusticError::new(ErrorKind::Other, CANCELLED));
        }
        let name = self.path.display().to_string();
        self.ctx.meter.file(&name);
        match File::open(&self.path) {
            Ok(file) => Ok(HonestReader { file, name, expected: self.size, got: 0, ctx: self.ctx }),
            Err(err) => {
                self.ctx.issues.add(&name, classify_code(err.raw_os_error()), err.to_string());
                Err(RusticError::with_source(ErrorKind::InputOutput, "Couldn't open `{path}`.", err)
                    .attach_context("path", name))
            }
        }
    }
}

#[derive(Debug)]
pub struct HonestReader {
    file: File,
    name: String,
    expected: u64,
    got: u64,
    ctx: Arc<Ctx>,
}

impl Read for HonestReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if !self.ctx.control.checkpoint() {
            return Err(std::io::Error::other(CANCELLED));
        }
        match self.file.read(buf) {
            Ok(0) if !buf.is_empty() => {
                if self.got != self.expected {
                    self.ctx.issues.add(
                        &self.name,
                        IssueKind::Changed,
                        format!("Was {} bytes when listed, {} bytes when read.", self.expected, self.got),
                    );
                }
                Ok(0)
            }
            Ok(n) => {
                self.got += n as u64;
                Ok(n)
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => Err(err),
            Err(err) => {
                self.ctx.issues.add(&self.name, classify_code(os_code(&err)), err.to_string());
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_errors_are_classified_from_their_text() {
        assert_eq!(classify_text(if cfg!(windows) { "x: Access is denied. (os error 5)" } else { "x: Permission denied (os error 13)" }), IssueKind::Denied);
        assert_eq!(classify_text("no code here"), IssueKind::Other);
    }

    #[test]
    fn a_file_reported_twice_counts_once() {
        let log = IssueLog::new();
        log.add("a", IssueKind::Locked, "");
        log.from_engine(Some("a"), "again");
        log.add("b", IssueKind::Changed, "");
        let t = log.totals();
        assert_eq!((t.missed, t.notes, t.listed.len()), (1, 1, 2));
    }
}
