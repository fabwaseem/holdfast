<p align="center"><img src="assets/logo.png" width="128" alt="Holdfast logo: a lighthouse with its lamp lit"></p>

<h1 align="center">Holdfast</h1>

<p align="center">Encrypted backup that proves your files come back, and finds the ones that broke.</p>

<p align="center">
  <a href="https://github.com/fabwaseem/holdfast/actions/workflows/ci.yml"><img src="https://github.com/fabwaseem/holdfast/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <a href="https://github.com/fabwaseem/holdfast/releases/latest"><img src="https://img.shields.io/github/v/release/fabwaseem/holdfast" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-AGPL--3.0--only-blue" alt="Licence: AGPL-3.0-only"></a>
</p>

![The Log page: a plain sentence about the backup, a coastline of past snapshots and a dated log](docs/screenshots/log.png)

## Why it exists

"I had a backup, and when I needed it, it didn't work." Most backup programs show a green tick and leave the rest to hope. Holdfast copies your folders to a drive, network folder, SFTP server or S3 storage. Then it takes files out again, compares every byte, and tells you how many are proven to come back. It writes down what it had to leave out, too.

You don't have to trust it. Backups use the open format of [restic](https://restic.net), so restic can check and restore them without Holdfast.

**Holdfast is new.** This is a first release that nobody outside the project has tried. Keep another copy of anything that matters.

## Main features

**Rescue.** After each backup, Holdfast looks for documents, photos, videos and archives that were emptied, cut short or scrambled, and brings back each one's own last good version. Newer work in other files stays, and damaged files are set aside, not deleted.

![The Rescue page with damaged files and the good version of each](docs/screenshots/rescue.png)

**Lost files.** Files that disappeared from your folders are listed, latest first. You don't need to remember a name.

![The Search page listing files that are no longer on the computer](docs/screenshots/lost-files.png)

**Proof.** Restore tests work through every file by themselves. A page to print or save says what is covered and how much was tested.

![A proof page saying that all 42 files have been restored and checked](docs/screenshots/proof.png)

**Every day at hand.** Browse any snapshot like a folder, search all of them, compare versions, and restore one file or everything.

![The Files page showing a folder as it was on an earlier day](docs/screenshots/files.png)

Also: an alarm when many files turn into random data within minutes, schedules that catch up after a missed run, a printed recovery sheet, and clean-up that shows exactly which snapshots would go.

## Download

Get the installer from the [latest release](https://github.com/fabwaseem/holdfast/releases/latest):

| System | File |
|---|---|
| Windows 10 22H2 or 11, 64-bit | `.exe` |

The installer isn't signed, so Windows will warn you. [Installing](docs/INSTALL.md) says what you'll see and how to check a download.

## First steps

1. Choose **Set up a backup**, or **Try it with made-up files** to look around first.
2. Answer three questions: what, where and when.
3. Print or save the recovery sheet and write the password on it. Without the password, nobody can open the backup.
4. Holdfast makes the first backup and tests it.

The [user guide](docs/USER_GUIDE.md) goes on from there.

## Platform support

Windows 10 22H2 and Windows 11 are supported. Files that another program locks are skipped and listed.

macOS and Linux are not supported yet. The code for them is written but has never been built or run there, so contributions are welcome.

## Limits worth knowing

- It backs up files, not the system. It can't restore Windows, macOS, Linux or installed programs.
- Backups only run while Holdfast is running. It can stay out of sight when you close the window.
- Rescue looks at the beginning and end of nearly 60 common file types. It can't see a small error in the middle.
- The alarm can't stop ransomware, and a backup drive that is plugged in can be harmed like any other. Unplug it between backups.

## Privacy

No telemetry, no account. Holdfast connects only to the server or storage you enter. Files are encrypted before they leave the computer. [More about privacy](docs/PRIVACY.md) and the [threat model](docs/THREAT_MODEL.md).

## Building from source

You need [Node 24](https://nodejs.org), [pnpm](https://pnpm.io), [Rust](https://rustup.rs) 1.95 or later and [Tauri's requirements](https://tauri.app/start/prerequisites/) for your system.

```
pnpm install
pnpm tauri dev
pnpm tauri build
```

[Development](docs/DEVELOPMENT.md) has the tests, and [Architecture](docs/ARCHITECTURE.md) explains the parts.

## Contributing

Bug reports, ideas and code are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md). Questions: [SUPPORT.md](SUPPORT.md). Plans: [ROADMAP.md](ROADMAP.md).

## Licence and author

Copyright (C) 2026 [Waseem Anjum](https://fabwaseem.com/). Free software under [AGPL-3.0-only](LICENSE). The work it builds on keeps its own licences, listed in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

Holdfast is not connected with the restic or rustic projects.
