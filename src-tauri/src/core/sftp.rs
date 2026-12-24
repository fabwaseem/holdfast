// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! An SFTP repository backend. rustic gets SFTP from a library that does not
//! support Windows, so Holdfast brings its own, using the same folder layout
//! as restic.

use std::future::Future;
use std::io::SeekFrom;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use parking_lot::Mutex;
use russh::client::{self, Handle};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate, load_secret_key};
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::OpenFlags;
use rustic_core::{
    ALL_FILE_TYPES, BytesList, ErrorKind, FileType, Id, ReadBackend, RusticError, RusticResult,
    WriteBackend,
};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::runtime::Runtime;

const ATTEMPTS: u32 = 4;

fn runtime() -> std::io::Result<&'static Runtime> {
    static RT: OnceLock<Option<Runtime>> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("holdfast-sftp")
            .enable_all()
            .build()
            .ok()
    })
    .as_ref()
    .ok_or_else(|| std::io::Error::other("the network runtime could not start"))
}

#[derive(Debug, thiserror::Error)]
pub enum SftpError {
    #[error("connection failed: {0}")]
    Connect(String),
    #[error("the server's identity changed: expected {expected}, got {got}")]
    HostKey { expected: String, got: String },
    #[error("permission denied: the server refused the user name, password or key")]
    Auth,
    #[error("the key file could not be read: {0}")]
    KeyFile(String),
    #[error("{0}")]
    File(String),
}

impl SftpError {
    fn retryable(&self) -> bool {
        matches!(self, Self::Connect(_) | Self::File(_))
    }
}

#[derive(Clone)]
pub struct SftpConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub path: String,
    pub key_file: Option<String>,
    /// Password, or the key file's passphrase.
    pub secret: Option<String>,
    pub fingerprint: String,
}

impl std::fmt::Debug for SftpConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "sftp://{}@{}:{}/{}", self.user, self.host, self.port, self.path)
    }
}

struct Checker {
    expected: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
}

impl client::Handler for Checker {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let got = key.public_key().fingerprint(HashAlg::Sha256).to_string();
        let ok = self.expected.as_deref() == Some(got.as_str());
        *self.seen.lock() = Some(got);
        Ok(ok)
    }
}

fn ssh_config() -> Arc<client::Config> {
    let mut c = client::Config::default();
    c.keepalive_interval = Some(Duration::from_secs(20));
    c.keepalive_max = 3;
    c.nodelay = true;
    Arc::new(c)
}

/// Asks a server for its key fingerprint without signing in.
pub fn fingerprint(host: &str, port: u16) -> Result<String, SftpError> {
    let rt = runtime().map_err(|e| SftpError::Connect(e.to_string()))?;
    let seen = Arc::new(Mutex::new(None));
    let checker = Checker { expected: None, seen: seen.clone() };
    let result = rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(20), client::connect(ssh_config(), (host, port), checker)).await
    });
    if let Some(f) = seen.lock().take() {
        return Ok(f);
    }
    Err(SftpError::Connect(match result {
        Err(_) => "timed out".into(),
        Ok(Err(e)) => e.to_string(),
        Ok(Ok(_)) => "the server sent no key".into(),
    }))
}

struct Conn {
    sftp: SftpSession,
    handle: Handle<Checker>,
}

pub struct SftpBackend {
    cfg: SftpConfig,
    conn: tokio::sync::Mutex<Option<Arc<Conn>>>,
}

impl std::fmt::Debug for SftpBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cfg.fmt(f)
    }
}

async fn dial(cfg: &SftpConfig) -> Result<Conn, SftpError> {
    let seen = Arc::new(Mutex::new(None));
    let checker = Checker { expected: Some(cfg.fingerprint.clone()), seen: seen.clone() };
    let connected = tokio::time::timeout(
        Duration::from_secs(20),
        client::connect(ssh_config(), (cfg.host.as_str(), cfg.port), checker),
    )
    .await
    .map_err(|_| SftpError::Connect("timed out".into()))?;
    let mut handle = connected.map_err(|e| match seen.lock().take() {
        Some(got) if got != cfg.fingerprint => SftpError::HostKey { expected: cfg.fingerprint.clone(), got },
        _ => SftpError::Connect(e.to_string()),
    })?;
    let auth = if let Some(file) = &cfg.key_file {
        let key = load_secret_key(file, cfg.secret.as_deref().filter(|s| !s.is_empty()))
            .map_err(|e| SftpError::KeyFile(e.to_string()))?;
        let hash = handle.best_supported_rsa_hash().await.ok().flatten().flatten();
        handle
            .authenticate_publickey(&cfg.user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
            .await
    } else {
        handle.authenticate_password(&cfg.user, cfg.secret.clone().unwrap_or_default()).await
    }
    .map_err(|e| SftpError::Connect(e.to_string()))?;
    if !auth.success() {
        return Err(SftpError::Auth);
    }
    let conn = |e: russh::Error| SftpError::Connect(e.to_string());
    let channel = handle.channel_open_session().await.map_err(conn)?;
    channel.request_subsystem(true, "sftp").await.map_err(conn)?;
    let sftp = SftpSession::new(channel.into_stream()).await.map_err(|e| SftpError::Connect(e.to_string()))?;
    sftp.set_timeout(60);
    Ok(Conn { sftp, handle })
}

fn file_err(e: impl std::fmt::Display) -> SftpError {
    SftpError::File(e.to_string())
}

impl SftpBackend {
    /// Connects and signs in, so mistakes show up here rather than mid-backup.
    pub fn connect(cfg: SftpConfig) -> Result<Self, SftpError> {
        let rt = runtime().map_err(|e| SftpError::Connect(e.to_string()))?;
        let conn = rt.block_on(dial(&cfg))?;
        Ok(Self { cfg, conn: tokio::sync::Mutex::new(Some(Arc::new(conn))) })
    }

    async fn conn(&self) -> Result<Arc<Conn>, SftpError> {
        let mut slot = self.conn.lock().await;
        if let Some(c) = slot.as_ref()
            && !c.handle.is_closed()
        {
            return Ok(c.clone());
        }
        let c = Arc::new(dial(&self.cfg).await?);
        *slot = Some(c.clone());
        Ok(c)
    }

    fn run<T, F>(&self, what: &'static str, op: impl Fn(Arc<Conn>) -> F) -> RusticResult<T>
    where
        F: Future<Output = Result<T, SftpError>>,
    {
        let wrap = |e: SftpError| RusticError::with_source(ErrorKind::Backend, what, e);
        let rt = runtime().map_err(|e| wrap(SftpError::Connect(e.to_string())))?;
        rt.block_on(async {
            let mut wait = Duration::from_millis(500);
            for attempt in 1.. {
                let result = match self.conn().await {
                    Ok(c) => op(c).await,
                    Err(e) => Err(e),
                };
                match result {
                    Ok(v) => return Ok(v),
                    Err(e) if attempt < ATTEMPTS && e.retryable() => {
                        tracing::warn!(what, attempt, "sftp operation failed, trying again");
                        tokio::time::sleep(wait).await;
                        wait *= 3;
                    }
                    Err(e) => return Err(wrap(e)),
                }
            }
            Err(wrap(SftpError::Connect("gave up".into())))
        })
    }

    fn dir(&self, tpe: FileType, id: &Id) -> String {
        let root = self.root();
        match tpe {
            FileType::Config => root.to_owned(),
            FileType::Pack => format!("{root}/data/{}", &id.to_hex()[0..2]),
            _ => format!("{root}/{}", tpe.dirname()),
        }
    }

    fn root(&self) -> &str {
        let p = self.cfg.path.trim_end_matches('/');
        if p.is_empty() { "." } else { p }
    }

    fn file(&self, tpe: FileType, id: &Id) -> String {
        match tpe {
            FileType::Config => format!("{}/config", self.root()),
            _ => format!("{}/{}", self.dir(tpe, id), id.to_hex().as_str()),
        }
    }
}

async fn make_dirs(sftp: &SftpSession, path: &str) -> Result<(), SftpError> {
    let mut so_far = String::new();
    for (i, part) in path.split('/').enumerate() {
        if i > 0 {
            so_far.push('/');
        }
        so_far.push_str(part);
        if part.is_empty() || part == "." || sftp.try_exists(&so_far).await.map_err(file_err)? {
            continue;
        }
        if let Err(e) = sftp.create_dir(&so_far).await
            && !sftp.try_exists(&so_far).await.map_err(file_err)?
        {
            return Err(file_err(e));
        }
    }
    Ok(())
}

async fn list_dir(sftp: &SftpSession, dir: &str) -> Result<Vec<(Id, u32)>, SftpError> {
    let mut out = Vec::new();
    for entry in sftp.read_dir(dir).await.map_err(file_err)? {
        let name = entry.file_name().to_string();
        if let Ok(id) = name.parse::<Id>() {
            let size = entry.metadata().size.unwrap_or_default();
            out.push((id, u32::try_from(size).map_err(file_err)?));
        }
    }
    Ok(out)
}

impl ReadBackend for SftpBackend {
    fn location(&self) -> String {
        format!("{:?}", self.cfg)
    }

    fn list_with_size(&self, tpe: FileType) -> RusticResult<Vec<(Id, u32)>> {
        let root = self.root().to_owned();
        self.run("Couldn't list the backup folder on the server.", |c| {
            let root = root.clone();
            async move {
                if tpe == FileType::Config {
                    let path = format!("{root}/config");
                    if !c.sftp.try_exists(&path).await.map_err(file_err)? {
                        return Ok(Vec::new());
                    }
                    let size = c.sftp.metadata(&path).await.map_err(file_err)?.size.unwrap_or_default();
                    return Ok(vec![(Id::default(), u32::try_from(size).unwrap_or_default())]);
                }
                let base = format!("{root}/{}", tpe.dirname());
                if tpe != FileType::Pack {
                    return list_dir(&c.sftp, &base).await;
                }
                let dirs: Vec<String> = c
                    .sftp
                    .read_dir(&base)
                    .await
                    .map_err(file_err)?
                    .filter(|e| e.file_type().is_dir())
                    .map(|e| e.file_name().to_string())
                    .filter(|n| n.len() == 2)
                    .collect();
                let mut out = Vec::new();
                for d in dirs {
                    out.extend(list_dir(&c.sftp, &format!("{base}/{d}")).await?);
                }
                Ok(out)
            }
        })
    }

    fn read_full(&self, tpe: FileType, id: &Id) -> RusticResult<Bytes> {
        let path = self.file(tpe, id);
        self.run("Couldn't read a file from the server.", |c| {
            let path = path.clone();
            async move { c.sftp.read(&path).await.map(Bytes::from).map_err(file_err) }
        })
    }

    fn read_partial(&self, tpe: FileType, id: &Id, _cacheable: bool, offset: u32, length: u32) -> RusticResult<Bytes> {
        let path = self.file(tpe, id);
        self.run("Couldn't read part of a file from the server.", |c| {
            let path = path.clone();
            async move {
                let mut f = c.sftp.open(&path).await.map_err(file_err)?;
                f.seek(SeekFrom::Start(offset.into())).await.map_err(file_err)?;
                let mut buf = vec![0; length as usize];
                f.read_exact(&mut buf).await.map_err(file_err)?;
                let _ = f.close().await;
                Ok(Bytes::from(buf))
            }
        })
    }

    fn warmup_path(&self, tpe: FileType, id: &Id) -> String {
        self.file(tpe, id)
    }
}

impl WriteBackend for SftpBackend {
    fn create(&self) -> RusticResult<()> {
        let root = self.root().to_owned();
        self.run("Couldn't create the backup folder on the server.", |c| {
            let root = root.clone();
            async move {
                make_dirs(&c.sftp, &root).await?;
                for tpe in ALL_FILE_TYPES {
                    make_dirs(&c.sftp, &format!("{root}/{}", tpe.dirname())).await?;
                }
                Ok(())
            }
        })
    }

    fn write_bytes(&self, tpe: FileType, id: &Id, _cacheable: bool, content: BytesList) -> RusticResult<()> {
        let dir = self.dir(tpe, id);
        let path = self.file(tpe, id);
        let parts = Arc::new(content.into_vec());
        self.run("Couldn't store a file on the server.", |c| {
            let (dir, path, parts) = (dir.clone(), path.clone(), parts.clone());
            async move {
                let sftp = &c.sftp;
                let tmp = format!("{path}-tmp-");
                let flags = OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE;
                let mut f = match sftp.open_with_flags(&tmp, flags).await {
                    Ok(f) => f,
                    Err(_) => {
                        make_dirs(sftp, &dir).await?;
                        sftp.open_with_flags(&tmp, flags).await.map_err(file_err)?
                    }
                };
                let mut size = 0;
                for p in parts.iter() {
                    f.write_all(p).await.map_err(file_err)?;
                    size += p.len() as u64;
                }
                f.flush().await.map_err(file_err)?;
                f.sync_all().await.map_err(file_err)?;
                f.close().await.map_err(file_err)?;
                let stored = sftp.metadata(&tmp).await.map_err(file_err)?.size;
                if stored != Some(size) {
                    return Err(SftpError::File(format!("server stored {stored:?} of {size} bytes")));
                }
                if sftp.posix_rename(&tmp, &path).await.unwrap_or(false) {
                    return Ok(());
                }
                if let Err(e) = sftp.rename(&tmp, &path).await {
                    // Names come from content, so an existing file of the same
                    // size is this file.
                    let there = sftp.metadata(&path).await.ok().and_then(|m| m.size);
                    if tpe == FileType::Config || there != Some(size) {
                        return Err(file_err(e));
                    }
                    let _ = sftp.remove_file(&tmp).await;
                }
                Ok(())
            }
        })
    }

    fn remove(&self, tpe: FileType, id: &Id, _cacheable: bool) -> RusticResult<()> {
        let path = self.file(tpe, id);
        self.run("Couldn't remove a file on the server.", |c| {
            let path = path.clone();
            async move { c.sftp.remove_file(&path).await.map_err(file_err) }
        })
    }
}
