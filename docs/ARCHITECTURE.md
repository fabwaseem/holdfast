# Architecture

Holdfast is a [Tauri 2](https://tauri.app) app: a Rust program that does the work, and a React window that shows it.

```
src-tauri/src/core/        backup engine. Knows nothing about Tauri
src-tauri/src/service.rs   job queue, schedule, events
src-tauri/src/commands/    thin commands the window may call
src-tauri/src/db/          SQLite with migrations
src-tauri/src/platform.rs  drives, power, folders: one part for each system
src-tauri/src/core/place.rs  how paths differ between systems
src-tauri/src/watch.rs     notices many files being scrambled at once
src/features/              one folder for each page
src/lib/words.ts           every sentence about the state of a backup
src/lib/os.ts              what differs between systems in the window
e2e/                       tests that drive the real app on Windows
```

## Decisions

- **An existing format.** Repositories are made with [rustic_core](https://crates.io/crates/rustic_core) in restic's format. `rustic_core` 0.14.0 and `rustic_backend` 0.8.0 are pinned exactly, because their API still changes between releases.
- **A guard under the storage.** Cleaning up is the only job that may delete. A layer below the engine refuses deletes and overwrites from every other job.
- **Own restore code.** The one in `rustic_core` stops at the first damaged file. Here each file is written under a temporary name, compared with its fingerprints, and only then given its real name.
- **Own SFTP storage**, on top of `russh`, because rustic's isn't available on Windows.
- **Typed by hand.** The calls between window and Rust are in `src/lib/ipc.ts`.

## How a backup runs

The service starts one job at a time. The engine walks the folders through a reader that records each file it couldn't read. The new snapshot is read back from the drive before the log says anything. Then a share of the files goes through a restore test, and Rescue looks at what changed. It reads up to 64 KB from each end of a file and remembers the verdict for each content.

## Files in use

- **Windows** lets a program lock a file. Such files are skipped, listed, and the backup is called incomplete. Shadow copies would get around it but need administrator rights.
- **macOS and Linux** rarely lock files. A file is read as it is, and one whose size changes while it is read is marked in the log.

## Schedule

Holdfast keeps time itself, with a check every 15 seconds, on every system. Nothing is added to Task Scheduler, launchd or cron. "Start at login" uses the registry on Windows, a launch agent on macOS and an autostart entry on Linux.
