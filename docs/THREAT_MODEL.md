# Threat model

What Holdfast protects, from whom, and where it stops. This is the author's own threat model, not an audit.

## What it holds

| | Where | Protection |
|---|---|---|
| Copies of the chosen files | The backup location | Encrypted and authenticated by the restic format before they leave the computer |
| Backup password, server and storage secrets | The system's password store | Never written to the database, logs, exports or printed pages |
| File names, dates and results of past runs | `app.holdfast.desktop` in your account's data folder | Your own account only. Not encrypted |
| Copies made by restore tests | The same folder, for a moment | Deleted after each batch, and again at the next start |

## Who could attack it

| Attack | What happens | Checked by |
|---|---|---|
| Someone takes the backup drive | They see sizes and dates of encrypted packs and a page of instructions. Files need the password | restic format; `note.html` names no person, folder or computer |
| Someone changes data on the drive | It fails its checksum. Restores name the damaged file and carry on with the rest | `proof.rs`, flow "damage in the backup is found" |
| Ransomware on the computer | Old snapshots are never overwritten. Usually within 20 seconds after many files turn to noise there is an alarm, clean-up stops, and each good version can be brought back | `watch.rs`, `proof.rs`, flow "scrambled files raise the alarm" |
| **Ransomware that also reaches the drive** | **Holdfast can't prevent this.** A connected drive can be wiped like any other. Unplug it between backups, or keep a second backup elsewhere | Not preventable from a normal user program |
| A made-up backup with hostile names (`..\evil`, `CON`, `a:b`) | Names are made safe, and nothing is written outside the chosen folder | `restore.rs` tests |
| A changed rescue request | A file is only moved inside its own backed-up folder, and only if it really is damaged | `proof.rs` "a_rescue_stays_inside" |
| A hostile file name or file in the window | React escapes text, the page allows no outside scripts, and file contents are never rendered. Printed pages run in a frame without scripts | Content policy in `tauri.conf.json` |
| Someone poses as the SFTP server | The server's fingerprint is shown once and compared each time | `sftp` tests |

## How little it may do

- The window can open file dialogs, print and control itself. It has no permission for files, programs or the network, only Holdfast's own commands, which check their input.
- It runs without administrator rights.
- No telemetry. It connects only to the server or storage you set up.
- Looking for damage reads at most 64 KB from each end of a file and never opens it in another program.
- A sample of changed files is read when many change at once. Which files changed is kept in memory for three minutes and never stored. This can be switched off in Settings.

## Known gaps

- The installers aren't signed, so the system can't tell you who made them.
- No outside review of the code has taken place.
- A program that scrambles files slowly, only in the middle, or under made-up names without the old ending won't raise the alarm. The count of changed and vanished files after each backup may still catch it.

Please report problems as [SECURITY.md](../SECURITY.md) describes.
