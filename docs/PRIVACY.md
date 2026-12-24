# Privacy

Holdfast has no account, no telemetry and no ads. Nothing is sent to the author.

## Connections

It connects to the SFTP server, S3 address or network folder you enter for a backup. This version has no update check. The Windows installer may download WebView2 from Microsoft if it's missing. The links in Settings open your browser.

## What is kept on your computer

| What | Where |
|---|---|
| Settings, list of backups, log, file names in the log | `holdfast.db` in Holdfast's folder |
| Troubleshooting logs, seven days | `logs` in the same folder |
| Index of your backups | `cache` in the same folder |
| Passwords and secret keys | Your system's password store, under "Holdfast" |

Holdfast's folder is `app.holdfast.desktop` in `%LOCALAPPDATA%` on Windows, `~/Library/Application Support` on macOS and `~/.local/share` on Linux. **Settings, Your data** opens it, and exports everything except passwords.

## What is in a backup

File contents and names are encrypted. Someone holding the drive can see how much data there is and when it was written, and a page saying how to restore it. That page names no person, folder or computer.

## Looking at your files

For Rescue, Holdfast reads the beginning and end of files on your computer to see whether they are whole. For the alarm, the system tells it which backed-up files change, and it samples a few when many change at once. The list of changes stays in memory for three minutes. You can switch the alarm off in Settings.

## Before you share

Logs, exports, recovery sheets and proof pages contain folder names, and sheets and proof pages also contain the computer's name. Look through them before attaching them to a public issue.
