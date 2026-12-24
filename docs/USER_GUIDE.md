# User guide

On a Mac, use Command where this guide says Ctrl.

## Set up a backup

1. **What.** Choose folders. The usual clutter, such as caches and temporary files, is left out, and you can change that.
2. **Where.** An external drive is the simplest. Network folders, SFTP servers and S3 storage work too.
3. **When.** At a set time, when the drive is connected, or only when you ask.

Then comes the password. Print or save the recovery sheet, write the password on it, and type it once more. If the computer is gone, that password is the only way in. Nobody can reset it.

## The pages

| Page | What it is for |
|---|---|
| **Log** | One sentence about the backup, and what happened on each day. The coastline shows the history: open water means no backup was made |
| **Files** | Your folders as they were on any day. Choose a post on the coastline to go to that day |
| **Search** | Every snapshot at once. Left empty, it lists files that disappeared |
| **Rescue** | Files that were emptied, cut short or scrambled, with the last good version of each |
| **Keep rules** | How many old snapshots to keep. Nothing is removed until you look at the list and confirm |
| **Recovery** | Restore tests, the proof page and the recovery sheet |
| **Setup** | Everything you chose at the start |

## Get a file back

Find it under **Files** or **Search**, select it and choose **Restore**. By default it goes into a new folder on your desktop and overwrites nothing. You can also put it back where it was, and choose what happens to a file that is already there.

## When files are damaged

**Rescue** lists them after a backup. **Bring back** writes each good version, checks it, and moves the damaged file to a folder called "Set aside by Holdfast". That folder isn't backed up, so delete it when you no longer need it. If a file is fine after all, choose **These files are fine**.

## When the alarm sounds

"Files are being scrambled" means that many files turned into random data within minutes, as ransomware does.

1. Unplug the backup drive.
2. Disconnect the computer from the network.
3. Get help before using it again.
4. Restore on a clean computer: install Holdfast there and choose **Open an existing backup**.

If you did it yourself, for example by encrypting a folder, choose **I made these changes**.

## Get everything back on another computer

Install Holdfast, choose **Open an existing backup**, point it at the drive or server and type the password. Or use the restic commands on the recovery sheet.

## Keyboard

Press **F1** for the list. **Ctrl K** finds files and commands, **Ctrl B** backs up now, and **Ctrl 1** to **Ctrl 7** open the pages.
