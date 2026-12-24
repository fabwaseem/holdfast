// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! A wrapper every repository is opened through. It exists to make data loss
//! hard:
//!
//! * nothing can be deleted unless the job was opened for clean-up;
//! * once a job is cancelled, no snapshot can be written, so an interrupted
//!   backup can never look like a finished one;
//! * a folder that cannot be listed is an error. rustic's own local backend
//!   logs it and carries on, which would make clean-up believe that the
//!   snapshots it could not see do not exist.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;
use rustic_core::{
    BytesList, ErrorKind, FileType, Id, ReadBackend, RusticError, RusticResult, WriteBackend,
};

use super::control::Control;

pub const CANCELLED: &str = "holdfast-cancelled";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Reading only: browse, restore, check.
    Read,
    /// Reading and adding. Never removes anything.
    Append,
    /// Clean-up the user has confirmed.
    Clean,
}

#[derive(Debug)]
pub struct Guard {
    inner: Arc<dyn WriteBackend>,
    control: Arc<Control>,
    access: Access,
    local: Option<PathBuf>,
    written: AtomicU64,
}

impl Guard {
    pub fn new(
        inner: Arc<dyn WriteBackend>,
        control: Arc<Control>,
        access: Access,
        local: Option<PathBuf>,
    ) -> Self {
        Self { inner, control, access, local, written: AtomicU64::new(0) }
    }

    fn live(&self) -> RusticResult<()> {
        if self.control.checkpoint() {
            Ok(())
        } else {
            Err(RusticError::new(ErrorKind::Other, CANCELLED))
        }
    }

    fn strict_list(&self, root: &std::path::Path, tpe: FileType) -> std::io::Result<Vec<(Id, u32)>> {
        fn walk(dir: &std::path::Path, deep: bool, out: &mut Vec<(Id, u32)>) -> std::io::Result<()> {
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    if deep {
                        walk(&entry.path(), false, out)?;
                    }
                } else if let Ok(id) = entry.file_name().to_string_lossy().parse::<Id>() {
                    let len = u32::try_from(entry.metadata()?.len()).map_err(std::io::Error::other)?;
                    out.push((id, len));
                }
            }
            Ok(())
        }
        let mut out = Vec::new();
        walk(&root.join(tpe.dirname()), tpe == FileType::Pack, &mut out)?;
        Ok(out)
    }
}

fn refused(what: &'static str) -> Box<RusticError> {
    RusticError::new(ErrorKind::AppendOnly, what)
}

impl ReadBackend for Guard {
    fn location(&self) -> String {
        self.inner.location()
    }

    fn list_with_size(&self, tpe: FileType) -> RusticResult<Vec<(Id, u32)>> {
        self.live()?;
        match &self.local {
            Some(root) if tpe != FileType::Config => self.strict_list(root, tpe).map_err(|err| {
                RusticError::with_source(
                    ErrorKind::Backend,
                    "The backup folder could not be listed completely.",
                    err,
                )
            }),
            _ => self.inner.list_with_size(tpe),
        }
    }

    fn read_full(&self, tpe: FileType, id: &Id) -> RusticResult<Bytes> {
        self.live()?;
        self.inner.read_full(tpe, id)
    }

    fn read_partial(
        &self,
        tpe: FileType,
        id: &Id,
        cacheable: bool,
        offset: u32,
        length: u32,
    ) -> RusticResult<Bytes> {
        self.live()?;
        self.inner.read_partial(tpe, id, cacheable, offset, length)
    }

    fn warmup_path(&self, tpe: FileType, id: &Id) -> String {
        self.inner.warmup_path(tpe, id)
    }
}

impl WriteBackend for Guard {
    fn create(&self) -> RusticResult<()> {
        if self.access == Access::Read {
            return Err(refused("This job may only read."));
        }
        self.inner.create()
    }

    fn write_bytes(
        &self,
        tpe: FileType,
        id: &Id,
        cacheable: bool,
        content: BytesList,
    ) -> RusticResult<()> {
        if self.access == Access::Read {
            return Err(refused("This job may only read."));
        }
        // After a cancel, data already read and its index are still stored so
        // the next run doesn't repeat the work. The snapshot is what must not
        // appear.
        if self.control.is_cancelled() && matches!(tpe, FileType::Snapshot | FileType::Config | FileType::Key) {
            return Err(RusticError::new(ErrorKind::Other, CANCELLED));
        }
        self.written.fetch_add(content.size() as u64, Ordering::Relaxed);
        self.inner.write_bytes(tpe, id, cacheable, content)
    }

    fn remove(&self, tpe: FileType, id: &Id, cacheable: bool) -> RusticResult<()> {
        if self.access != Access::Clean {
            return Err(refused("This job is not allowed to delete anything."));
        }
        self.live()?;
        self.inner.remove(tpe, id, cacheable)
    }
}
