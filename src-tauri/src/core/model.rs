// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Shared data types. These are also the shapes the interface receives.

use serde::{Deserialize, Serialize};

/// One thing a person set up: these folders, to that place, on this schedule.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub id: String,
    pub name: String,
    pub sources: Vec<String>,
    pub target: Target,
    pub schedule: Schedule,
    pub excludes: Excludes,
    pub keep: KeepRules,
    pub trial_every_days: u32,
    pub pause_on_battery: bool,
    pub pause_on_metered: bool,
    pub created: i64,
    /// Identity of the repository, so a swapped drive can't receive this
    /// plan's backups by accident.
    pub repo_id: String,
}

impl Plan {
    /// Snapshots carry this tag. Clean-up only ever touches snapshots with it.
    pub fn tag(&self) -> String {
        format!("holdfast-{}", self.id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Target {
    /// Folder on a drive. The serial finds the drive again if its letter changes.
    Drive { path: String, volume_serial: Option<u32>, volume_label: Option<String> },
    /// `\\server\share\folder`
    Network { path: String },
    Sftp {
        host: String,
        port: u16,
        user: String,
        path: String,
        key_file: Option<String>,
        /// SHA-256 fingerprint the user accepted.
        fingerprint: String,
    },
    S3 { endpoint: String, region: String, bucket: String, prefix: String, access_key: String },
}

impl Target {
    pub fn is_remote(&self) -> bool {
        matches!(self, Self::Sftp { .. } | Self::S3 { .. })
    }

    /// Whether traffic leaves through a network connection.
    pub fn uses_network(&self) -> bool {
        !matches!(self, Self::Drive { .. })
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Drive { path, .. } | Self::Network { path } => path.clone(),
            Self::Sftp { host, port, user, path, .. } => format!("sftp://{user}@{host}:{port}/{}", path.trim_start_matches('/')),
            Self::S3 { endpoint, bucket, prefix, .. } => {
                let end = endpoint.trim_end_matches('/');
                format!("{end}/{bucket}/{}", prefix.trim_matches('/'))
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub every: Every,
    /// Local time, minutes after midnight. Used by daily and weekly.
    pub at_minute: u16,
    /// 1 = Monday to 7 = Sunday. Used by weekly.
    pub weekday: i8,
    pub on_connect: bool,
    pub catch_up: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Every {
    Manual,
    Hour,
    Day,
    Week,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Excludes {
    /// Ids of suggested groups that are switched on.
    pub presets: Vec<String>,
    /// Extra patterns, one gitignore-style glob each.
    pub patterns: Vec<String>,
    /// Leave out files that exist only online (OneDrive and similar).
    pub skip_online_only: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct KeepRules {
    pub last: u16,
    pub daily: u16,
    pub weekly: u16,
    pub monthly: u16,
    pub yearly: u16,
}

impl Default for KeepRules {
    fn default() -> Self {
        Self { last: 10, daily: 14, weekly: 8, monthly: 12, yearly: 5 }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum IssueKind {
    /// Another program has the file open exclusively.
    Locked,
    Denied,
    /// Bad sectors and other drive errors.
    ReadError,
    /// A whole source folder wasn't there.
    MissingSource,
    /// Existed when the folder was listed, gone when it was opened.
    Vanished,
    /// Written to while it was being copied.
    Changed,
    /// Only stored online and couldn't be fetched.
    Online,
    /// Stored data for this file is damaged or missing.
    Damaged,
    /// Couldn't be written while restoring.
    WriteError,
    Link,
    Renamed,
    Other,
}

impl IssueKind {
    /// Notes are shown but don't make a backup incomplete.
    pub fn is_note(self) -> bool {
        matches!(self, Self::Vanished | Self::Changed | Self::Renamed)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub path: String,
    pub kind: IssueKind,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// Every chosen file is in the snapshot.
    Complete,
    /// A snapshot exists but some chosen files are not in it.
    Partial,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SnapInfo {
    pub id: String,
    /// Milliseconds since 1970.
    pub time: i64,
    pub host: String,
    pub name: String,
    pub paths: Vec<String>,
    pub files: u64,
    pub bytes: u64,
    pub new: u64,
    pub changed: u64,
    pub removed: u64,
    pub added_bytes: u64,
    /// Files left out because they couldn't be read.
    pub missed: u64,
    /// Made by this plan, rather than by another computer or program.
    pub own: bool,
}

/// Many files were being scrambled at the same time.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Alarm {
    pub at: i64,
    /// Files written within a few minutes.
    pub changed: u64,
    /// How many of them were looked at, and how many of those were noise.
    pub looked: u64,
    pub scrambled: u64,
    pub example: String,
}

/// Damaged files found among the originals.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Harm {
    pub at: i64,
    pub looked: u64,
    pub damaged: u64,
    /// With a good version in the backup.
    pub fixable: u64,
    pub scrambled: u64,
}

/// How much of the newest snapshot has really been restored and checked.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Proof {
    pub snapshot_time: i64,
    pub files: u64,
    pub bytes: u64,
    pub proven: u64,
    pub proven_bytes: u64,
    /// The proof that is longest ago.
    pub oldest: Option<i64>,
    /// Untested files that automatic tests can still get to. Very large ones
    /// are only tested on request.
    pub within_reach: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Unusual {
    pub changed: u64,
    pub removed: u64,
    pub before: u64,
    pub percent: u8,
    /// New data that doesn't compress, as encrypted files don't.
    pub looks_scrambled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupReport {
    pub snapshot: SnapInfo,
    pub outcome: Outcome,
    pub issues: Vec<Issue>,
    /// Total number, which can exceed the length of `issues`.
    pub missed_total: u64,
    pub notes_total: u64,
    pub online_skipped: u64,
    pub unusual: Option<Unusual>,
    pub seconds: f64,
}
