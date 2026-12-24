// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { create } from "zustand";
import { asFault, ipc, type Job, type RestoreRequest, type Settings, type Start, type Theme } from "./ipc";

export const PAGES = ["log", "files", "search", "rescue", "keep", "recovery", "setup"] as const;
export type Page = (typeof PAGES)[number];
export const pageName: Record<Page, string> = {
  log: "Log",
  files: "Files",
  search: "Search",
  rescue: "Rescue",
  keep: "Keep rules",
  recovery: "Recovery",
  setup: "Setup",
};

export type Screen =
  { at: "plan"; id: string; page: Page } | { at: "new"; mode: "create" | "open" } | { at: "settings" } | { at: "home" };

export type Toast = {
  id: number;
  tone: "plain" | "trouble";
  title: string;
  /** Shown on one line, shortened in the middle. */
  path?: string;
  body?: string;
  action?: { label: string; run: () => void };
};

export type RestoreAsk = {
  planId: string;
  time: number;
  request: Pick<RestoreRequest, "snapshot" | "items">;
  what: string;
};

type Store = {
  start: Start | null;
  screen: Screen;
  jobs: Job[];
  toasts: Toast[];
  overlay: "palette" | "shortcuts" | null;
  restoring: RestoreAsk | null;
  /** Backup whose changes since the snapshot before are being shown. */
  comparing: string | null;
  /** Chosen snapshot and open folder for each backup. */
  chosen: Record<string, string | undefined>;
  folder: Record<string, string[] | undefined>;
  query: Record<string, string | undefined>;
  go: (s: Screen) => void;
  choose: (planId: string, snapshot: string | undefined) => void;
  openFolder: (planId: string, path: string[]) => void;
  setQuery: (planId: string, q: string) => void;
  setOverlay: (o: Store["overlay"]) => void;
  askRestore: (r: RestoreAsk | null) => void;
  setTheme: (t: Theme) => void;
  saveSettings: (s: Partial<Settings>) => void;
  toast: (t: Omit<Toast, "id">) => void;
  dropToast: (id: number) => void;
  clearToasts: () => void;
};

let toastId = 0;
let saveTimer: ReturnType<typeof setTimeout> | undefined;

export const useApp = create<Store>((set, get) => ({
  start: null,
  screen: { at: "home" },
  jobs: [],
  toasts: [],
  overlay: null,
  restoring: null,
  comparing: null,
  chosen: {},
  folder: {},
  query: {},
  go: (screen) => {
    // Plain news belongs to the page it was about.
    set((s) => ({ screen, toasts: s.toasts.filter((t) => t.action || t.tone === "trouble") }));
    // Remembered so the app opens where it was left.
    if (screen.at === "plan") get().saveSettings({ view: { id: screen.id, page: screen.page } });
  },
  choose: (planId, snapshot) => set((s) => ({ chosen: { ...s.chosen, [planId]: snapshot } })),
  openFolder: (planId, path) => set((s) => ({ folder: { ...s.folder, [planId]: path } })),
  setQuery: (planId, q) => set((s) => ({ query: { ...s.query, [planId]: q } })),
  setOverlay: (overlay) => set({ overlay }),
  askRestore: (restoring) => set({ restoring }),
  setTheme: (theme) => {
    get().saveSettings({ theme });
    applyTheme(theme);
  },
  saveSettings: (change) => {
    const { start } = get();
    if (!start) return;
    const settings = { ...start.settings, ...change };
    set({ start: { ...start, settings } });
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      ipc.saveSettings(settings).catch((e) => fail(e));
    }, 300);
  },
  toast: (t) => {
    const id = ++toastId;
    set((s) => {
      // The same news again replaces the first. Good news makes room, errors wait to be dismissed.
      const toasts = s.toasts.filter((x) => x.title !== t.title || x.body !== t.body || x.path !== t.path);
      while (toasts.length > 2) {
        const oldest = toasts.findIndex((x) => x.tone === "plain");
        if (oldest < 0) break;
        toasts.splice(oldest, 1);
      }
      return { toasts: [...toasts, { ...t, id }] };
    });
  },
  dropToast: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
  clearToasts: () => set({ toasts: [] }),
}));

/** Shows a failure from a button press. */
export function fail(e: unknown) {
  const f = asFault(e);
  useApp.getState().toast({ tone: "trouble", title: f.message, body: f.next });
}

const night = window.matchMedia("(prefers-color-scheme: dark)");
export function applyTheme(theme: Theme) {
  const dark = theme === "dark" || (theme === "system" && night.matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}
night.addEventListener("change", () => applyTheme(useApp.getState().start?.settings.theme ?? "system"));
