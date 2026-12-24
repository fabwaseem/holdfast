// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { describe, expect, it } from "vitest";
import type { Concern, PlanView, Run } from "./ipc";
import { rank } from "./rank";
import { advice, fewLeft, headline, logLine, proofWord, underline } from "./words";

const now = new Date(2026, 11, 24, 15, 0).getTime();
const schedule = { every: "day", atMinute: 780, weekday: 1, onConnect: false, catchUp: true } as const;

function view(concerns: Concern[], state: Partial<PlanView["state"]> = {}, more: Partial<PlanView> = {}): PlanView {
  return {
    plan: {
      id: "a",
      name: "Papers",
      sources: ["C:\\Papers"],
      target: { kind: "drive", path: "E:\\x", volumeSerial: 1, volumeLabel: "Silver" },
      schedule,
      excludes: { presets: [], patterns: [], skipOnlineOnly: false },
      keep: { last: 1, daily: 1, weekly: 1, monthly: 1, yearly: 1 },
      trialEveryDays: 7,
      pauseOnBattery: false,
      pauseOnMetered: false,
      created: 0,
      repoId: "r",
    },
    state: {
      lastGood: now - 3_600_000,
      lastAttempt: null,
      lastOutcome: "complete",
      failures: 0,
      lastError: null,
      damaged: false,
      trialFailed: false,
      lastTrial: null,
      lastCheck: null,
      unusual: null,
      cleanupDue: null,
      passwordChecked: null,
      sample: false,
      proof: null,
      alarm: null,
      harm: null,
      ...state,
    },
    health: { level: concerns.length ? "attention" : "good", concerns },
    nextRun: null,
    targetHere: true,
    place: "E:\\x",
    heldBy: null,
    ...more,
  };
}

const run = (r: Partial<Run>) =>
  ({
    id: 1,
    planId: "a",
    kind: "backup",
    reason: "onTime",
    started: 0,
    finished: 1000,
    outcome: "complete",
    summary: {},
    ...r,
  }) as Run;
const snapshot = {
  id: "s",
  time: 0,
  host: "",
  name: "",
  paths: [],
  files: 10,
  bytes: 5000,
  new: 0,
  changed: 0,
  removed: 0,
  addedBytes: 0,
  missed: 0,
  own: true,
};

describe("status", () => {
  it("says all is well only when nothing is wrong", () => {
    expect(headline(view([]), undefined)).toBe("Everything is backed up.");
    const all: Concern[] = [
      "alarm",
      "filesDamaged",
      "damaged",
      "trialFailed",
      "neverRan",
      "failed",
      "overdue",
      "unusual",
      "incomplete",
      "trialOverdue",
    ];
    for (const c of all) expect(headline(view([c]), undefined)).not.toBe("Everything is backed up.");
  });
  it("names the drive it waits for", () => {
    expect(underline(view(["targetAway"], {}, { targetHere: false }), now)).toContain(
      "The drive “Silver” isn't connected.",
    );
  });
  it("says how much was tested, and never rounds up to all", () => {
    const proof = { snapshotTime: 0, files: 2000, bytes: 0, proven: 1999, provenBytes: 0, oldest: 0, withinReach: 1 };
    expect(proofWord(view([]))).toBe("No file has been tested by restoring it yet");
    expect(proofWord(view([], { proof }))).toBe("1,999 of 2,000 files have been restored and came back right");
    expect(proofWord(view([], { proof: { ...proof, proven: 2000 } }))).toContain("All 2,000 files");
    expect(proofWord(view([], { proof, trialFailed: true }))).toContain("came back wrong");
  });
  it("has advice for each concern that needs it", () => {
    const u = { changed: 900, removed: 0, before: 1000, percent: 90, looksScrambled: true };
    for (const c of ["damaged", "trialFailed", "failed", "overdue", "incomplete", "trialOverdue"] as const)
      expect(advice(view([c]))).toHaveLength(1);
    expect(advice(view(["unusual"], { unusual: u }))[0]?.body).toContain("ransomware");
    expect(advice(view(["targetAway"]))).toEqual([]);
    const alarm = { at: now, changed: 80, looked: 24, scrambled: 24, example: "C:\\a.docx.x9" };
    expect(advice(view(["alarm"], { alarm }))[0]?.body).toContain("Unplug the backup drive now");
    const harm = { at: now, looked: 90, damaged: 3, fixable: 2, scrambled: 0 };
    expect(advice(view(["filesDamaged"], { harm }))[0]?.body).toBe("The backup has a good version of 2.");
  });
});

describe("log lines", () => {
  it("never calls a partial backup complete", () => {
    const l = logLine(run({ outcome: "partial", summary: { snapshot: { ...snapshot, missed: 2 }, missedTotal: 2 } }));
    expect(l.text).toBe("Backed up 10 files, but 2 files couldn't be read");
    expect(l.tone).toBe("attention");
  });
  it("doesn't say nothing changed when a file was missed", () => {
    const quiet = { ...snapshot, new: 0, changed: 0, removed: 0, missed: 1 };
    const l = logLine(run({ outcome: "partial", summary: { snapshot: quiet, missedTotal: 1 } }));
    expect(l.more).toBe("Nothing else had changed.");
  });
  it("shows the reason for a failure", () => {
    const error = { kind: "diskFull", message: "The drive is full.", next: "Free some space.", detail: null };
    expect(logLine(run({ outcome: "failed", summary: { error } }))).toEqual({
      text: "Backup failed. The drive is full.",
      more: "Free some space.",
      tone: "trouble",
    });
  });
  it("treats an entry without a snapshot as cut short", () => {
    expect(logLine(run({ outcome: "failed" })).text).toBe("Backup was cut short");
  });
  it("counts what a restore left behind", () => {
    const l = logLine(
      run({
        kind: "restore",
        outcome: "partial",
        summary: { files: 3, bytes: 10, skipped: 0, failedTotal: 1, destination: "D:\\R", seconds: 1 },
      } as Partial<Run>),
    );
    expect(l.text).toContain("1 item couldn't be restored");
  });
});

describe("few snapshots left", () => {
  const list = (kept: number, gone: number) =>
    Array.from({ length: kept + gone }, (_, i) => ({
      id: `${i}`,
      time: now - i * 86_400_000,
      keep: i < kept,
      reasons: [],
    }));
  it("warns when a clean-up leaves three or fewer", () => {
    expect(fewLeft(list(2, 3))?.title).toBe("These rules would leave only 2 snapshots");
    expect(fewLeft(list(1, 1))?.accept).toBe("1 snapshot is enough for me");
    expect(fewLeft(list(3, 9))?.body).toContain("22 Dec");
  });
  it("stays quiet when enough stay, or nothing goes", () => {
    expect(fewLeft(list(4, 9))).toBeNull();
    expect(fewLeft(list(2, 0))).toBeNull();
    expect(fewLeft([])).toBeNull();
  });
});

it("ranks commands", () => {
  expect(rank("Back up now", "bac no")).toBe(3);
  expect(rank("Back up now", "ack")).toBe(2);
  expect(rank("Back up now", "zzz")).toBe(0);
});
