// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** Typed calls into Rust. The shapes mirror src-tauri/src. */
import { Channel, invoke } from "@tauri-apps/api/core";

export type Target =
  | { kind: "drive"; path: string; volumeSerial: number | null; volumeLabel: string | null }
  | { kind: "network"; path: string }
  | {
      kind: "sftp";
      host: string;
      port: number;
      user: string;
      path: string;
      keyFile: string | null;
      fingerprint: string;
    }
  | { kind: "s3"; endpoint: string; region: string; bucket: string; prefix: string; accessKey: string };

export type Every = "manual" | "hour" | "day" | "week";
export type Schedule = { every: Every; atMinute: number; weekday: number; onConnect: boolean; catchUp: boolean };
export type Excludes = { presets: string[]; patterns: string[]; skipOnlineOnly: boolean };
export type KeepRules = { last: number; daily: number; weekly: number; monthly: number; yearly: number };

export type Plan = {
  id: string;
  name: string;
  sources: string[];
  target: Target;
  schedule: Schedule;
  excludes: Excludes;
  keep: KeepRules;
  trialEveryDays: number;
  pauseOnBattery: boolean;
  pauseOnMetered: boolean;
  created: number;
  repoId: string;
};

export type Outcome = "complete" | "partial" | "failed" | "cancelled";
export type Unusual = {
  changed: number;
  removed: number;
  before: number;
  percent: number;
  looksScrambled: boolean;
};

/** How much of the newest snapshot was restored and found right. */
export type Proof = {
  snapshotTime: number;
  files: number;
  bytes: number;
  proven: number;
  provenBytes: number;
  oldest: number | null;
  withinReach: number;
};

export type PlanState = {
  lastGood: number | null;
  lastAttempt: number | null;
  lastOutcome: Outcome | null;
  failures: number;
  lastError: { message: string; next: string } | null;
  damaged: boolean;
  trialFailed: boolean;
  lastTrial: number | null;
  lastCheck: number | null;
  unusual: Unusual | null;
  cleanupDue: number | null;
  passwordChecked: number | null;
  sample: boolean;
  proof: Proof | null;
  alarm: Alarm | null;
  harm: HarmCount | null;
};

/** Files being scrambled as it happened. */
export type Alarm = { at: number; changed: number; looked: number; scrambled: number; example: string };
export type HarmCount = { at: number; looked: number; damaged: number; fixable: number; scrambled: number };
export type Harm = "empty" | "blank" | "cutOff" | "scrambled";
export type Harmed = {
  path: string[];
  nowCalled: string | null;
  why: Harm;
  size: number;
  modified: number | null;
  good: { snapshot: string; time: number; size: number; modified: number | null } | null;
};
export type DamageReport = {
  at: number;
  onThisPc: boolean;
  looked: number;
  left: number;
  items: Harmed[];
  total: number;
};
export type RescueRequest = {
  picks: { path: string[]; nowCalled: string | null; snapshot: string }[];
  destination: string | null;
};

export type Concern =
  | "alarm"
  | "filesDamaged"
  | "damaged"
  | "trialFailed"
  | "neverRan"
  | "failed"
  | "overdue"
  | "unusual"
  | "incomplete"
  | "trialOverdue"
  | "targetAway";
export type Level = "good" | "waiting" | "attention" | "trouble";
export type PauseReason = "user" | "battery" | "metered";

export type PlanView = {
  plan: Plan;
  state: PlanState;
  health: { level: Level; concerns: Concern[] };
  nextRun: number | null;
  targetHere: boolean | null;
  place: string;
  heldBy: PauseReason | null;
};

export type JobKind = "backup" | "trial" | "check" | "clean" | "restore" | "look" | "rescue";
export type Job = {
  id: number;
  planId: string;
  kind: JobKind;
  reason: string;
  running: boolean;
  paused: PauseReason | null;
  stopping: boolean;
  since: number;
  meter: { phase: string; current: string; done: number; total: number; files: number };
};

export type AppEvent =
  | { type: "jobs"; jobs: Job[] }
  | { type: "changed"; planId: string | null }
  | { type: "finished"; planId: string; kind: JobKind; run: number; outcome: Outcome };

export type SnapInfo = {
  id: string;
  time: number;
  host: string;
  name: string;
  paths: string[];
  files: number;
  bytes: number;
  new: number;
  changed: number;
  removed: number;
  addedBytes: number;
  missed: number;
  own: boolean;
};

export type IssueKind =
  | "locked"
  | "denied"
  | "readError"
  | "missingSource"
  | "vanished"
  | "changed"
  | "online"
  | "damaged"
  | "writeError"
  | "link"
  | "renamed"
  | "other";
export type Issue = { path: string; kind: IssueKind; detail: string };

export type Fault = { kind: string; message: string; next: string; detail: string | null };

export type BackupSummary = {
  snapshot: SnapInfo;
  missedTotal: number;
  notesTotal: number;
  onlineSkipped: number;
  unusual: Unusual | null;
  seconds: number;
};
export type TrialFile = {
  path: string;
  size: number;
  ok: boolean;
  matchesOriginal: boolean;
  detail: string;
  snapshotTime: number;
};
export type TrialSummary = {
  passed: boolean;
  files: TrialFile[];
  /** Missing in entries written before every file was counted. */
  tested?: number;
  matched?: number;
  failed?: number;
  proof?: Proof | null;
  seconds: number;
};
export type CheckSummary = {
  sound: boolean;
  stoppedEarly: boolean;
  problems: string[];
  problemsTotal: number;
  leftovers: number;
  readData: boolean;
  percentRead: number;
  seconds: number;
};
export type RestoreSummary = {
  files: number;
  bytes: number;
  skipped: number;
  failedTotal: number;
  destination: string;
  /** Where damaged files were moved to. */
  aside?: string[];
  seconds: number;
};
export type CleanSummary = { removed: number; estimate: CleanEstimate };

type RunOf<K extends JobKind, S> = {
  id: number;
  planId: string;
  kind: K;
  reason: string;
  started: number;
  finished: number | null;
  outcome: Outcome | null;
  summary: Partial<S> & { error?: Fault };
};
export type LookSummary = { harm: HarmCount; left: number };
export type Run =
  | RunOf<"look", LookSummary>
  | RunOf<"rescue", RestoreSummary>
  | RunOf<"backup", BackupSummary>
  | RunOf<"trial", TrialSummary>
  | RunOf<"check", CheckSummary>
  | RunOf<"restore", RestoreSummary>
  | RunOf<"clean", CleanSummary>;

export type EntryKind = "folder" | "file" | "link" | "other";
export type Entry = { name: string; kind: EntryKind; size: number; modified: number | null };
export type Hit = {
  path: string[];
  kind: EntryKind;
  size: number;
  modified: number | null;
  newest: string;
  newestTime: number;
  oldestTime: number;
  snapshots: number;
  gone: boolean;
  files: number | null;
};
export type Found = { hits: Hit[]; capped: boolean; searched: number };
export type Version = {
  snapshot: string;
  firstTime: number;
  lastTime: number;
  snapshots: number;
  size: number;
  modified: number | null;
};
export type Change = {
  path: string[];
  change: "added" | "changed" | "removed";
  kind: EntryKind;
  before: number;
  after: number;
};
export type Changes = { items: Change[]; added: number; changed: number; removed: number };
export type DiffLine = { kind: "same" | "added" | "removed"; oldNo: number | null; newNo: number | null; text: string };
export type FileDiff =
  | { kind: "same" }
  | { kind: "text"; groups: DiffLine[][]; added: number; removed: number }
  | { kind: "opaque"; before: number; after: number };

export type Verdict = { id: string; time: number; keep: boolean; reasons: string[] };
export type CleanEstimate = { freedBytes: number; storedBytes: number };
export type Conflict = "keepBoth" | "skip" | "replace";
export type RestoreRequest = {
  snapshot: string;
  items: string[][];
  destination: string | null;
  conflict: Conflict;
};

export type Volume = {
  root: string;
  label: string;
  serial: number;
  removable: boolean;
  network: boolean;
  free: number;
  total: number;
};
export type Preset = { id: string; name: string; why: string; onByDefault: boolean; patterns: string[] };
export type Amount = { files: number; bytes: number };
export type Estimate = {
  total: Amount;
  sources: [string, Amount][];
  presets: [string, Amount][];
  onlineOnly: Amount;
  unreadable: number;
};
export type Place = { found: "free" | "backup"; target: Target; freeBytes: number | null; note: string | null };
export type Strength = "tooShort" | "weak" | "fair" | "strong";
export type Draft = {
  name: string;
  sources: string[];
  target: Target;
  schedule: Schedule;
  excludes: Excludes;
  pauseOnBattery: boolean;
  pauseOnMetered: boolean;
};

export type Theme = "system" | "light" | "dark";
export type Settings = { theme: Theme; keepInTray: boolean; notify: boolean; watch: boolean; view: unknown };
export type Start = {
  version: string;
  settings: Settings;
  jobs: Job[];
  dataDir: string;
  startsWithWindows: boolean;
  test: boolean;
  updatesConfigured: boolean;
};
export type Folder =
  | { kind: "data" }
  | { kind: "logs" }
  | { kind: "licences" }
  | { kind: "place"; id: string }
  | { kind: "restored"; path: string };

/** Turns whatever was thrown into something that can be shown. */
export function asFault(e: unknown): Fault {
  if (e && typeof e === "object" && "message" in e && "next" in e) return e as Fault;
  return {
    kind: "internal",
    message: "Something went wrong inside Holdfast.",
    next: "Try again. If it keeps happening, the log file has the details.",
    detail: e instanceof Error ? e.message : String(e),
  };
}

export const ipc = {
  bootstrap: () => invoke<Start>("bootstrap"),
  subscribe: (onEvent: (e: AppEvent) => void) => {
    const channel = new Channel<AppEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("subscribe", { channel });
  },
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  startWithWindows: (on: boolean) => invoke<void>("start_with_windows", { on }),
  exportData: (path: string) => invoke<void>("export_data", { path }),
  openFolder: (folder: Folder) => invoke<void>("open_folder", { folder }),
  openPage: (page: "author" | "source") => invoke<void>("open_page", { page }),
  checkUpdate: () => invoke<string | null>("check_update"),
  installUpdate: () => invoke<void>("install_update"),

  suggestFolders: () => invoke<{ name: string; path: string }[]>("suggest_folders"),
  listVolumes: () => invoke<Volume[]>("list_volumes"),
  exclusionPresets: () => invoke<Preset[]>("exclusion_presets"),
  estimateSize: (sources: string[], excludes: Excludes) => invoke<Estimate>("estimate_size", { sources, excludes }),
  checkPlace: (target: Target, secret: string | null, sources: string[]) =>
    invoke<Place>("check_place", { target, secret, sources }),
  serverFingerprint: (host: string, port: number) => invoke<string>("server_fingerprint", { host, port }),
  makePassword: () => invoke<string>("make_password"),
  passwordStrength: (password: string) => invoke<Strength>("password_strength", { password }),
  draftKit: (draft: Draft) => invoke<string>("draft_kit", { draft }),
  createPlan: (a: { draft: Draft; secret: string | null; password: string; confirmed: string; adopt: boolean }) =>
    invoke<string>("create_plan", a),
  openExisting: (target: Target, secret: string | null, password: string) =>
    invoke<string>("open_existing", { target, secret, password }),
  listPlans: () => invoke<PlanView[]>("list_plans"),
  updatePlan: (plan: Plan) => invoke<void>("update_plan", { plan }),
  movePlan: (id: string, target: Target, secret: string | null) => invoke<void>("move_plan", { id, target, secret }),
  removePlan: (id: string) => invoke<void>("remove_plan", { id }),
  undoRemovePlan: (id: string) => invoke<void>("undo_remove_plan", { id }),
  createSample: () => invoke<string>("create_sample"),
  recoveryKit: (id: string) => invoke<string>("recovery_kit", { id }),
  saveRecoveryKit: (html: string, path: string) => invoke<void>("save_recovery_kit", { html, path }),
  checkPassword: (id: string, typed: string) => invoke<void>("check_password", { id, typed }),
  savedPassword: (id: string) => invoke<string>("saved_password", { id }),

  runBackup: (id: string) => invoke<number>("run_backup", { id }),
  runTrial: (id: string, all: boolean) => invoke<number>("run_trial", { id, all }),
  runCheck: (id: string, percent: number) => invoke<number>("run_check", { id, percent }),
  runRestore: (id: string, request: RestoreRequest) => invoke<number>("run_restore", { id, request }),
  cancelJob: (job: number) => invoke<void>("cancel_job", { job }),
  pauseJob: (job: number, on: boolean) => invoke<void>("pause_job", { job, on }),
  history: (id: string) => invoke<{ snapshots: SnapInfo[]; missing: number }>("history", { id }),
  refreshHistory: (id: string) => invoke<void>("refresh_history", { id }),
  acceptMissing: (id: string) => invoke<void>("accept_missing", { id }),
  logEntries: (id: string, before: number | null) => invoke<Run[]>("log_entries", { id, before }),
  logIssues: (run: number) => invoke<Issue[] | null>("log_issues", { run }),
  startingFolder: (id: string, snapshot: string) => invoke<string[]>("starting_folder", { id, snapshot }),
  listFolder: (id: string, snapshot: string, path: string[]) => invoke<Entry[]>("list_folder", { id, snapshot, path }),
  searchFiles: (id: string, query: string) => invoke<Found>("search_files", { id, query }),
  lostFiles: (id: string) => invoke<Found>("lost_files", { id }),
  proofReport: (id: string) => invoke<string>("proof_report", { id }),
  runLook: (id: string) => invoke<number>("run_look", { id }),
  damageReport: (id: string) => invoke<DamageReport | null>("damage_report", { id }),
  dismissDamage: (id: string, paths: string[][]) => invoke<void>("dismiss_damage", { id, paths }),
  runRescue: (id: string, request: RescueRequest) => invoke<number>("run_rescue", { id, request }),
  fileVersions: (id: string, path: string[]) => invoke<Version[]>("file_versions", { id, path }),
  compareSnapshots: (id: string, older: string, newer: string) =>
    invoke<Changes>("compare_snapshots", { id, older, newer }),
  compareFile: (id: string, path: string[], older: string, newer: string) =>
    invoke<FileDiff>("compare_file", { id, path, older, newer }),
  previewKeep: (id: string, rules: KeepRules) => invoke<Verdict[]>("preview_keep", { id, rules }),
  estimateClean: (id: string, rules: KeepRules) => invoke<CleanEstimate>("estimate_clean", { id, rules }),
  cleanUp: (id: string, rules: KeepRules, confirmed: string[]) => invoke<number>("clean_up", { id, rules, confirmed }),
  acceptUnusual: (id: string) => invoke<void>("accept_unusual", { id }),
};
