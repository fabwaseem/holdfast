# Questions

**Can I trust a new backup program?**
You don't have to. Open the backup with [restic](https://restic.net), using the commands on the recovery sheet. And while Holdfast is this new, keep another copy of anything that matters.

**I forgot the password. Can you help?**
No. Nobody can open the backup without it. If the old computer still works, Holdfast can show the saved password under Recovery.

**Why does it say a file is locked?**
On Windows, another program has it open. Close Outlook, for example, and back up again.

**Does it protect me from ransomware?**
It can't stop it. It can notice many files being scrambled and bring back good versions, as long as the backup itself survived. Unplug the drive between backups.

**Rescue says a file is damaged, but it opens fine.**
Choose **These files are fine** and it won't ask again for that content. Please report the file type.

**Can restic and Holdfast use the same backup?**
Reading and restoring with restic is fine at any time. Don't run `restic prune` or `restic forget --prune` while Holdfast may be backing up, because Holdfast doesn't take part in restic's lock files.

**Can it back up my whole system?**
No. It copies files, and doesn't make an image of the system or of installed programs.

**What does it cost?**
Nothing. All of it is free, under [AGPL-3.0-only](../LICENSE).
