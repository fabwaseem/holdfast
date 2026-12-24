// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** Every sentence about the state of a backup is made here, so it can be
 * tested and stays the same everywhere. */
import { system } from "@/lib/os";
import { bytes, clock, count, folderName, many, stamp, when } from "./format";
import type {
  Concern,
  Harm,
  IssueKind,
  Job,
  JobKind,
  Level,
  PauseReason,
  PlanView,
  Run,
  Schedule,
  Verdict,
} from "./ipc";

const WEEKDAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
export const weekday = (n: number) => WEEKDAYS[n - 1] ?? "Monday";

/** `Every Sunday at 1:00 pm` */
export function scheduleWord(s: Schedule): string {
  const at = clock(new Date(2026, 0, 1, 0, s.atMinute).getTime());
  switch (s.every) {
    case "hour":
      return "Every hour";
    case "day":
      return `Every day at ${at}`;
    case "week":
      return `Every ${weekday(s.weekday)} at ${at}`;
    case "manual":
      return s.onConnect ? "When the drive is connected" : "When you start it";
  }
}

export function headline(v: PlanView, job: Job | undefined): string {
  if (job?.kind === "backup" && job.running) {
    if (job.stopping) return "Stopping the backup.";
    return job.paused ? "The backup is paused." : "Backing up now.";
  }
  if (v.plan.sources.length === 0 && v.health.level !== "trouble") return "Open for restoring only.";
  switch (v.health.concerns[0]) {
    case "alarm":
      return "Files are being scrambled.";
    case "damaged":
      return "This backup is damaged.";
    case "trialFailed":
      return "The last restore test failed.";
    case "failed":
      return v.state.lastGood ? "The last backup failed." : "Nothing is backed up yet.";
    case "neverRan":
      return "Nothing is backed up yet.";
    case "overdue":
      return "The backup is out of date.";
    case "unusual":
      return "An unusual number of files changed.";
    case "filesDamaged": {
      const n = v.state.harm?.damaged ?? 0;
      return `Backed up, but ${many(n, "file")} ${n === 1 ? "is" : "are"} damaged.`;
    }
    case "incomplete":
      return "Backed up, but some files are missing.";
    case "trialOverdue":
      return "Backed up, but not tested lately.";
    default:
      return "Everything is backed up.";
  }
}

export function underline(v: PlanView, now = Date.now()): string {
  const parts: string[] = [];
  if (v.state.lastGood) parts.push(`Last backup ${when(v.state.lastGood, now)}.`);
  if (v.heldBy === "battery") parts.push("The next one waits until the computer is plugged in.");
  else if (v.heldBy === "metered") parts.push("The next one waits for a connection without a data limit.");
  else if (v.targetHere === false)
    parts.push(
      v.plan.target.kind === "drive"
        ? `${driveName(v)} isn't connected. Backups start again when it is.`
        : "The network folder can't be reached. Backups start again when it can.",
    );
  else if (v.nextRun && v.plan.sources.length) parts.push(`Next one ${when(v.nextRun, now)}.`);
  else if (v.plan.sources.length && v.plan.schedule.every === "manual")
    parts.push(v.plan.schedule.onConnect ? "Runs when the drive is connected." : "Runs only when you start it.");
  return parts.join(" ");
}

/** The one number that says whether the backup can be trusted. */
export function proofWord(v: PlanView): string {
  const p = v.state.proof;
  if (v.state.trialFailed) return "Some files came back wrong in the last restore test";
  if (!p?.files || !p.proven) return "No file has been tested by restoring it yet";
  if (p.proven >= p.files)
    return p.files === 1
      ? "The one file has been restored and came back right"
      : `All ${many(p.files, "file")} have been restored and came back right`;
  return `${count(p.proven)} of ${many(p.files, "file")} have been restored and came back right`;
}

function driveName(v: PlanView) {
  const t = v.plan.target;
  return t.kind === "drive" && t.volumeLabel ? `The drive “${t.volumeLabel}”` : "The backup drive";
}

export const levelWord: Record<Level, string> = {
  good: "Up to date",
  waiting: "Waiting for its drive",
  attention: "Needs a look",
  trouble: "Not protected",
};

export type Advice = {
  concern: Concern;
  title: string;
  body: string;
  action?: "trial" | "checkAll" | "acceptUnusual" | "compare" | "rescue";
  second?: "acceptUnusual";
};

/** What to do about each concern. Missing drives are covered by the line
 * under the headline. */
export function advice(v: PlanView): Advice[] {
  const out: Advice[] = [];
  for (const concern of v.health.concerns) {
    switch (concern) {
      case "alarm": {
        const a = v.state.alarm;
        if (!a) break;
        out.push({
          concern,
          title: `${a.scrambled} of ${many(a.looked, "changed file")} looked at turned into random data ${when(a.at)}.`,
          body: `That is what ransomware does. Unplug the backup drive now, disconnect this computer from the network, and get help before using it again. The backup keeps the good versions, and clean-up is on hold. One of the files is “${folderName(a.example)}”.`,
          action: "rescue",
          second: "acceptUnusual",
        });
        break;
      }
      case "filesDamaged": {
        const h = v.state.harm;
        // The alarm says it already.
        if (!h || v.state.alarm) break;
        const one = h.damaged === 1;
        out.push({
          concern,
          title: `${many(h.damaged, "file")} on this computer ${one ? "was" : "were"} emptied, cut short or scrambled.`,
          body:
            h.fixable === h.damaged
              ? `The backup still has a good version of ${one ? "it" : "each"}.`
              : `The backup has a good version of ${count(h.fixable)}.`,
          action: "rescue",
        });
        break;
      }
      case "damaged":
        out.push({
          concern,
          title: "Some stored data can't be read back.",
          body: "Files in this backup may not be restorable. Set up a second backup on another drive now, while your files are still here. Restoring a file always checks it, so good files can still be told from bad ones.",
          action: "checkAll",
        });
        break;
      case "trialFailed":
        out.push({
          concern,
          title: "A sample file didn't come back the same.",
          body: "Holdfast restored some files to check them and at least one was wrong. Read everything back to find out how far it goes.",
          action: "checkAll",
        });
        break;
      case "failed":
        out.push({
          concern,
          title: v.state.lastError?.message ?? "The last backup didn't finish.",
          body: v.state.lastError?.next ?? "It was cut short, for example by a restart. Run it again.",
        });
        break;
      case "overdue":
        out.push({
          concern,
          title: "Newer changes aren't protected.",
          body:
            v.targetHere === false
              ? "Connect the backup drive so it can catch up."
              : "The schedule has been missed for a while. Start a backup now.",
        });
        break;
      case "unusual": {
        const u = v.state.unusual;
        if (!u) break;
        const what = [
          u.changed ? `${many(u.changed, "file")} changed` : "",
          u.removed ? `${many(u.removed, "file")} disappeared` : "",
        ]
          .filter(Boolean)
          .join(" and ");
        out.push({
          concern,
          title: `${what} since the backup before, ${u.percent}% of everything.`,
          body: `${u.looksScrambled ? "The new contents look encrypted, which is what ransomware does. " : ""}If you did this yourself, for example by moving a folder, carry on. If not, disconnect the backup drive and look at your files. Older snapshots are kept and clean-up is on hold.`,
          action: "compare",
          second: "acceptUnusual",
        });
        break;
      }
      case "incomplete":
        out.push({
          concern,
          title: "The last snapshot doesn't have every file.",
          body: "Usually another program had them open. Close it and back up again. The log lists each file.",
        });
        break;
      case "trialOverdue":
        out.push({
          concern,
          title: "It's been a while since a restore was tested.",
          body: "A test restores some files to a temporary folder and compares them with the originals.",
          action: "trial",
        });
        break;
      default:
        break;
    }
  }
  return out;
}

export const harmWord: Record<Harm, string> = {
  empty: "Nothing left in it",
  blank: "Only zeros left in it",
  cutOff: "The end is missing",
  scrambled: "Turned into random data",
};

export const issueWord: Record<IssueKind, string> = {
  locked: "In use by another program",
  denied: `${system} didn't allow reading it`,
  readError: "The drive couldn't read it",
  missingSource: "The folder wasn't there",
  vanished: "Deleted while the backup ran",
  changed: "Changed while it was copied",
  online: "Only stored online",
  damaged: "The stored copy is damaged",
  writeError: "Couldn't be written",
  link: "Link couldn't be recreated",
  renamed: "Restored under a safe name",
  other: "Couldn't be read",
};

export const isNote = (k: IssueKind) => k === "vanished" || k === "changed" || k === "renamed";

const reasonWord: Record<string, string> = {
  first: "First backup.",
  onTime: "",
  catchUp: "Caught up on a missed backup.",
  connected: "Started when the drive was connected.",
  retry: "Tried again after a failure.",
  asked: "",
  automatic: "",
  rescue: "Right after good versions were brought back.",
};

export type LogLine = { text: string; more: string; tone: "plain" | "quiet" | "attention" | "trouble" };

export function logLine(r: Run): LogLine {
  const why = reasonWord[r.reason] ?? "";
  const join = (...s: string[]) => s.filter(Boolean).join(" ");
  if (!r.finished || !r.outcome) return { text: "Running", more: "", tone: "plain" };
  if (r.outcome === "cancelled") {
    const what = jobName[r.kind];
    return {
      text: `${what} stopped`,
      more: r.kind === "backup" ? "What was already copied is reused next time." : "",
      tone: "quiet",
    };
  }
  const err = r.summary.error;
  if (err) {
    const what = {
      backup: "Backup failed",
      trial: "Restore test couldn't run",
      check: "Check couldn't run",
      restore: "Restore failed",
      clean: "Clean-up didn't run",
      look: "Couldn't look for damaged files",
      rescue: "No good versions were brought back",
    }[r.kind];
    return { text: `${what}. ${err.message}`, more: err.next, tone: "trouble" };
  }
  switch (r.kind) {
    case "backup": {
      const s = r.summary;
      const snap = s.snapshot;
      if (!snap)
        return { text: "Backup was cut short", more: "What was already copied is reused next time.", tone: "trouble" };
      const missed = s.missedTotal ?? 0;
      const moved = snap.new + snap.changed;
      const news =
        moved || snap.removed
          ? join(
              moved ? `${many(moved, "file")} new or changed, ${bytes(snap.addedBytes)} added.` : "",
              snap.removed ? `${many(snap.removed, "file")} no longer there.` : "",
            )
          : missed
            ? "Nothing else had changed."
            : "Nothing had changed.";
      const online = s.onlineSkipped ? `${many(s.onlineSkipped, "online-only file")} left out, as set.` : "";
      if (r.outcome === "partial")
        return {
          text: `Backed up ${many(snap.files, "file")}, but ${many(missed, "file")} couldn't be read`,
          more: join(why, news, online),
          tone: "attention",
        };
      return {
        text: `Backed up ${many(snap.files, "file")}, ${bytes(snap.bytes)}`,
        more: join(why, news, online),
        tone: "plain",
      };
    }
    case "trial": {
      const files = r.summary.files ?? [];
      const tested = r.summary.tested ?? files.length;
      const bad = r.summary.failed ?? files.filter((f) => !f.ok).length;
      const same = r.summary.matched ?? files.filter((f) => f.matchesOriginal).length;
      if (!r.summary.passed)
        return { text: `Restore test failed for ${count(bad)} of ${many(tested, "file")}`, more: "", tone: "trouble" };
      return {
        text: `Restore test passed for ${many(tested, "file")}`,
        more: same
          ? `${count(same)} compared with the original on this computer, byte for byte.`
          : "Checked against the backup's own fingerprints.",
        tone: "plain",
      };
    }
    case "check": {
      const s = r.summary;
      if (!s.sound)
        return {
          text: `Check found ${many(s.problemsTotal ?? 0, "problem")}`,
          more: s.stoppedEarly
            ? "The damage stopped the check, so there may be more. Set up another backup before relying on this one."
            : "Set up another backup before relying on this one.",
          tone: "trouble",
        };
      return {
        text: s.readData ? `Read back ${s.percentRead}% of the stored data, all sound` : "Structure checked, all sound",
        more: s.leftovers ? "Some leftovers from interrupted backups were found. They're harmless." : "",
        tone: "plain",
      };
    }
    case "restore": {
      const s = r.summary;
      const done = `Restored ${many(s.files ?? 0, "file")}, ${bytes(s.bytes ?? 0)}, to ${s.destination}`;
      const skipped = s.skipped ? `${many(s.skipped, "file")} already there and left alone.` : "";
      if (s.failedTotal)
        return {
          text: `${done}. ${many(s.failedTotal, "item")} couldn't be restored`,
          more: skipped,
          tone: "attention",
        };
      return { text: done, more: skipped, tone: "plain" };
    }
    case "look": {
      const h = r.summary.harm;
      const looked = many(h?.looked ?? 0, "file");
      const left = r.summary.left ? `${many(r.summary.left, "file")} couldn't be read.` : "";
      if (!h?.damaged) return { text: `Looked at ${looked}, none damaged`, more: left, tone: "plain" };
      return {
        text: `Found ${many(h.damaged, "damaged file")} among ${looked}`,
        more: join(`${count(h.fixable)} with a good version in the backup.`, left),
        tone: "attention",
      };
    }
    case "rescue": {
      const s = r.summary;
      return {
        text: join(
          `Brought back ${many(s.files ?? 0, "good version")}, to ${s.destination}`,
          s.failedTotal ? `(${many(s.failedTotal, "file")} couldn't be)` : "",
        ),
        more: join(
          s.aside?.length ? "The damaged ones were set aside, not deleted." : "",
          s.skipped ? `${many(s.skipped, "file")} no longer needed it.` : "",
        ),
        tone: s.failedTotal ? "attention" : "plain",
      };
    }
    case "clean": {
      const n = r.summary.removed ?? 0;
      return n
        ? {
            text: `Removed ${many(n, "snapshot")}`,
            more: "The space is freed by a later backup, at least a day from now.",
            tone: "plain",
          }
        : { text: "Freed space from an earlier clean-up", more: "", tone: "quiet" };
    }
  }
}

const jobName: Record<JobKind, string> = {
  backup: "Backup",
  trial: "Restore test",
  check: "Check",
  restore: "Restore",
  clean: "Clean-up",
  look: "Search for damaged files",
  rescue: "Rescue",
};

export function jobTitle(j: Job): string {
  if (!j.running) return `${jobName[j.kind]} is waiting its turn`;
  return {
    backup: "Backing up",
    trial: "Testing a restore",
    check: "Checking stored data",
    restore: "Restoring",
    clean: "Cleaning up",
    look: "Looking for damaged files",
    rescue: "Bringing back good versions",
  }[j.kind];
}

export const pausedWord: Record<PauseReason, string> = {
  user: "Paused",
  battery: "Paused while on battery",
  metered: "Paused on a connection with a data limit",
};

/** Below this many, one bad week can reach every snapshot. */
const FEW = 4;

/** What to warn about before a clean-up that leaves very little, if anything. */
export function fewLeft(list: Verdict[]): { title: string; body: string; accept: string } | null {
  const kept = list.filter((v) => v.keep);
  const oldest = kept.at(-1);
  if (!oldest || kept.length === list.length || kept.length >= FEW) return null;
  const n = many(kept.length, "snapshot");
  return {
    title: `These rules would leave only ${n}`,
    body: `The oldest would be from ${stamp(oldest.time)}. A file that was deleted or damaged before then couldn't be brought back from an older one.`,
    accept: `${kept.length === 1 ? "1 snapshot is" : `${kept.length} snapshots are`} enough for me`,
  };
}

export const keepWord: Record<string, string> = {
  newest: "Newest",
  lastComplete: "Newest with every file",
  last: "Recent",
  daily: "Daily",
  weekly: "Weekly",
  monthly: "Monthly",
  yearly: "Yearly",
  unreadableDate: "Date can't be read",
};
