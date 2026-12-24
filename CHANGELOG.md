# Changelog

This file follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-24

First release, for Windows. Nobody outside the project has tried it yet, so keep another copy of anything that matters.

### Added

- Encrypted backups in restic's format to drives, network folders, SFTP servers and S3 storage.
- Schedules that catch up, start when a drive is connected and can wait on battery.
- Browsing, searching, comparing and restoring files from any snapshot.
- Rescue: finds damaged files and brings back each one's last good version.
- An alarm when many files turn into random data within minutes.
- Restore tests that work through every file, and a proof page.
- A recovery sheet, and instructions left on the backup drive.
- First code for macOS and Linux, never built or run there.
