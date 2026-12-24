// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! SFTP and S3 against servers that live inside this test.
#![allow(clippy::unwrap_used)]

mod common;

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::Arc;

use common::*;
use holdfast_lib::core::engine::{self, Job};
use holdfast_lib::core::fault::FaultKind;
use holdfast_lib::core::guard::Access;
use holdfast_lib::core::model::*;
use holdfast_lib::core::sftp;
use russh::keys::{Algorithm, PrivateKey};
use russh::server::{Auth, ChannelOpenHandle, Msg, Server as _, Session};
use russh::{Channel, ChannelId};
use russh_sftp::protocol::{Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, SftpString, Status, StatusCode, Version};

const USER: &str = "keeper";
const PASS: &str = "server-only-for-tests";

#[derive(Clone)]
struct Ssh {
    root: PathBuf,
}

impl russh::server::Server for Ssh {
    type Handler = SshSession;
    fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> SshSession {
        SshSession { root: self.root.clone(), channels: HashMap::new() }
    }
}

struct SshSession {
    root: PathBuf,
    channels: HashMap<ChannelId, Channel<Msg>>,
}

impl russh::server::Handler for SshSession {
    type Error = russh::Error;
    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if user == USER && password == PASS { Auth::Accept } else { Auth::reject() })
    }
    async fn channel_open_session(&mut self, channel: Channel<Msg>, reply: ChannelOpenHandle, _: &mut Session) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }
    async fn subsystem_request(&mut self, id: ChannelId, _name: &str, session: &mut Session) -> Result<(), Self::Error> {
        let channel = self.channels.remove(&id).unwrap();
        session.channel_success(id)?;
        let sftp = Files { root: self.root.clone(), open: HashMap::new(), next: 0 };
        russh_sftp::server::run(channel.into_stream(), sftp).await;
        Ok(())
    }
}

enum Open {
    File(std::fs::File),
    Dir(Option<PathBuf>),
}

/// Just enough of an SFTP server, without any extensions, like old ones.
struct Files {
    root: PathBuf,
    open: HashMap<String, Open>,
    next: u32,
}

impl Files {
    fn at(&self, p: &SftpString) -> PathBuf {
        self.root.join(p.to_string().trim_start_matches(['/', '.']))
    }
    fn handle(&mut self, id: u32, o: Open) -> Handle {
        self.next += 1;
        let key = self.next.to_string();
        self.open.insert(key.clone(), o);
        Handle { id, handle: SftpString::from(key).into() }
    }
    fn key(h: &SftpHandle) -> String {
        String::from_utf8_lossy(h.as_bytes()).into_owned()
    }
}

fn ok(id: u32) -> Status {
    Status { id, status_code: StatusCode::Ok, error_message: String::new(), language_tag: String::new() }
}
fn code(e: std::io::Error) -> StatusCode {
    if e.kind() == std::io::ErrorKind::NotFound { StatusCode::NoSuchFile } else { StatusCode::Failure }
}

impl russh_sftp::server::Handler for Files {
    type Error = StatusCode;
    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }
    async fn init(&mut self, _: u32, _: HashMap<String, String>) -> Result<Version, StatusCode> {
        Ok(Version::new())
    }
    async fn open(&mut self, id: u32, path: SftpString, flags: OpenFlags, _: FileAttributes) -> Result<Handle, StatusCode> {
        let mut o = std::fs::OpenOptions::new();
        let w = flags.contains(OpenFlags::WRITE);
        o.read(!w).write(w).create(flags.contains(OpenFlags::CREATE)).truncate(flags.contains(OpenFlags::TRUNCATE));
        let f = o.open(self.at(&path)).map_err(code)?;
        Ok(self.handle(id, Open::File(f)))
    }
    async fn close(&mut self, id: u32, h: SftpHandle) -> Result<Status, StatusCode> {
        self.open.remove(&Self::key(&h));
        Ok(ok(id))
    }
    async fn read(&mut self, id: u32, h: SftpHandle, offset: u64, len: u32) -> Result<Data, StatusCode> {
        let Some(Open::File(f)) = self.open.get_mut(&Self::key(&h)) else { return Err(StatusCode::Failure) };
        f.seek(SeekFrom::Start(offset)).map_err(code)?;
        let mut buf = vec![0; len as usize];
        let n = f.read(&mut buf).map_err(code)?;
        if n == 0 {
            return Err(StatusCode::Eof);
        }
        buf.truncate(n);
        Ok(Data { id, data: buf })
    }
    async fn write(&mut self, id: u32, h: SftpHandle, offset: u64, data: Vec<u8>) -> Result<Status, StatusCode> {
        let Some(Open::File(f)) = self.open.get_mut(&Self::key(&h)) else { return Err(StatusCode::Failure) };
        f.seek(SeekFrom::Start(offset)).map_err(code)?;
        f.write_all(&data).map_err(code)?;
        Ok(ok(id))
    }
    async fn stat(&mut self, id: u32, path: SftpString) -> Result<Attrs, StatusCode> {
        Ok(Attrs { id, attrs: (&std::fs::metadata(self.at(&path)).map_err(code)?).into() })
    }
    async fn opendir(&mut self, id: u32, path: SftpString) -> Result<Handle, StatusCode> {
        let p = self.at(&path);
        std::fs::read_dir(&p).map_err(code)?;
        Ok(self.handle(id, Open::Dir(Some(p))))
    }
    async fn readdir(&mut self, id: u32, h: SftpHandle) -> Result<Name, StatusCode> {
        let Some(Open::Dir(d)) = self.open.get_mut(&Self::key(&h)) else { return Err(StatusCode::Failure) };
        let dir = d.take().ok_or(StatusCode::Eof)?;
        let files = std::fs::read_dir(dir)
            .map_err(code)?
            .map(|e| e.unwrap())
            .map(|e| File::new(e.file_name().to_string_lossy().into_owned(), (&e.metadata().unwrap()).into()))
            .collect();
        Ok(Name { id, files })
    }
    async fn mkdir(&mut self, id: u32, path: SftpString, _: FileAttributes) -> Result<Status, StatusCode> {
        std::fs::create_dir(self.at(&path)).map_err(code)?;
        Ok(ok(id))
    }
    async fn remove(&mut self, id: u32, path: SftpString) -> Result<Status, StatusCode> {
        std::fs::remove_file(self.at(&path)).map_err(code)?;
        Ok(ok(id))
    }
    async fn rename(&mut self, id: u32, from: SftpString, to: SftpString) -> Result<Status, StatusCode> {
        let to = self.at(&to);
        if to.exists() {
            return Err(StatusCode::Failure);
        }
        std::fs::rename(self.at(&from), to).map_err(code)?;
        Ok(ok(id))
    }
}

fn serve_ssh(root: PathBuf) -> (tokio::runtime::Runtime, u16) {
    std::fs::create_dir_all(&root).unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let listener = rt.block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0))).unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut config = russh::server::Config::default();
    config.keys = vec![PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()];
    config.auth_rejection_time = std::time::Duration::from_millis(1);
    let config = Arc::new(config);
    rt.spawn(async move { Ssh { root }.run_on_socket(config, &listener).await });
    (rt, port)
}

#[test]
fn sftp_round_trip() {
    let mut lab = Lab::new();
    lab.fill();
    let (_rt, port) = serve_ssh(lab.dir.path().join("server"));
    let print = sftp::fingerprint("127.0.0.1", port).unwrap();
    assert!(print.starts_with("SHA256:"));
    let target = |fingerprint: &str| Target::Sftp {
        host: "127.0.0.1".into(), port, user: USER.into(), path: "/home/pc backup".into(), key_file: None, fingerprint: fingerprint.into(),
    };

    lab.plan.target = target("SHA256:somethingelse");
    lab.secret = Some(PASS.into());
    assert_eq!(engine::init(&lab.reach()).unwrap_err().kind, FaultKind::NotSame, "a changed server key must stop everything");
    lab.plan.target = target(&print);
    lab.secret = Some("wrong".into());
    assert_eq!(engine::init(&lab.reach()).unwrap_err().kind, FaultKind::Denied);
    lab.secret = Some(PASS.into());

    lab.init();
    round_trip(&lab);
}

fn round_trip(lab: &Lab) {
    let job = Job::new();
    let repo = engine::open(&lab.reach(), &job, Access::Append, Some(&lab.plan.repo_id)).unwrap();
    let r = engine::backup(repo, &lab.plan, None, &job, &[]).unwrap();
    assert_eq!((r.outcome, r.snapshot.files), (Outcome::Complete, 159), "{:?}", r.issues);
    lab.restore_to(&r.snapshot.id, "out");
    assert_same(&lab.source(), &lab.dir.path().join("out/source"));
    let repo = engine::open(&lab.reach(), &Job::new(), Access::Read, None).unwrap();
    let c = engine::check(&repo, &Job::new(), 100).unwrap();
    assert!(c.sound, "{:?}", c.problems);

    put(&lab.source().join("letter.txt"), "changed");
    let job = Job::new();
    let repo = engine::open(&lab.reach(), &job, Access::Append, None).unwrap();
    engine::backup(repo, &lab.plan, None, &job, &[]).unwrap();
    let known: Vec<String> = lab.snaps().into_iter().map(|s| s.id).collect();
    let repo = engine::open(&lab.reach(), &Job::new(), Access::Clean, None).unwrap();
    engine::clean(&repo, &Job::new(), &lab.plan.tag(), &known[..1], &known, engine::Room::Plenty).unwrap();
    assert_eq!(lab.snaps().len(), 1);
    assert_eq!(lab.restore_to(&known[1], "out2").outcome, Outcome::Complete);
}

#[test]
fn s3_round_trip() {
    let mut lab = Lab::new();
    lab.fill();
    let root = lab.dir.path().join("s3");
    std::fs::create_dir_all(root.join("vault")).unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let listener = rt.block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0))).unwrap();
    let port = listener.local_addr().unwrap().port();
    let service = {
        let mut b = s3s::service::S3ServiceBuilder::new(s3s_fs::FileSystem::new(&root).unwrap());
        b.set_auth(s3s::auth::SimpleAuth::from_single("AKTEST", "secret-for-tests"));
        b.build()
    };
    rt.spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            let service = service.clone();
            tokio::spawn(async move {
                let _ = hyper_util::server::conn::auto::Builder::new(hyper_util::rt::TokioExecutor::new())
                    .serve_connection(hyper_util::rt::TokioIo::new(socket), service)
                    .await;
            });
        }
    });
    lab.plan.target = Target::S3 {
        endpoint: format!("http://127.0.0.1:{port}"), region: "us-east-1".into(), bucket: "vault".into(), prefix: "pcs/home".into(), access_key: "AKTEST".into(),
    };
    lab.secret = Some("wrong".into());
    assert_eq!(engine::init(&lab.reach()).unwrap_err().kind, FaultKind::Denied);
    lab.secret = Some("secret-for-tests".into());
    lab.init();
    round_trip(&lab);
}
