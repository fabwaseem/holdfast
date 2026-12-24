// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Dialog as BDialog } from "@base-ui/react/dialog";
import { useMemo, useState } from "react";
import { cx } from "@/components/ui/controls";
import { Dialog } from "@/components/ui/feedback";
import { usePlans } from "@/lib/data";
import { ipc } from "@/lib/ipc";
import { keyWord } from "@/lib/os";
import { rank } from "@/lib/rank";
import { fail, PAGES, pageName, useApp } from "@/lib/store";

type Command = { name: string; note?: string; keys?: string; run: () => void };

export function useCommands(): Command[] {
  const { screen, go, setTheme, setOverlay, askRestore, setQuery } = useApp();
  const plans = usePlans().data ?? [];
  const id = screen.at === "plan" ? screen.id : plans[0]?.plan.id;
  const here = plans.find((p) => p.plan.id === id);
  const out: Command[] = [];
  if (here) {
    const p = here.plan;
    if (p.sources.length)
      out.push({ name: "Back up now", note: p.name, keys: "Ctrl B", run: () => void ipc.runBackup(p.id).catch(fail) });
    PAGES.forEach((page, i) => {
      out.push({
        name: `Go to ${pageName[page]}`,
        note: p.name,
        keys: `Ctrl ${i + 1}`,
        run: () => go({ at: "plan", id: p.id, page }),
      });
    });
    out.push({
      name: "Restore everything",
      note: p.name,
      run: () =>
        void ipc
          .history(p.id)
          .then(({ snapshots }) => {
            const s = snapshots.at(-1);
            if (s)
              askRestore({ planId: p.id, time: s.time, request: { snapshot: s.id, items: [] }, what: "everything" });
            else useApp.getState().toast({ tone: "plain", title: "There's no snapshot to restore yet" });
          })
          .catch(fail),
    });
    out.push(
      {
        name: "Find a deleted file",
        note: p.name,
        run: () => {
          setQuery(p.id, "");
          go({ at: "plan", id: p.id, page: "search" });
        },
      },
      { name: "Look for damaged files", note: p.name, run: () => void ipc.runLook(p.id).catch(fail) },
      { name: "Test every file", note: p.name, run: () => void ipc.runTrial(p.id, true).catch(fail) },
      { name: "Test a few restores", note: p.name, run: () => void ipc.runTrial(p.id, false).catch(fail) },
    );
    out.push({ name: "Read all stored data back", note: p.name, run: () => void ipc.runCheck(p.id, 100).catch(fail) });
  }
  for (const v of plans)
    if (v.plan.id !== id)
      out.push({ name: `Switch to ${v.plan.name}`, run: () => go({ at: "plan", id: v.plan.id, page: "log" }) });
  out.push(
    { name: "Set up another backup", keys: "Ctrl N", run: () => go({ at: "new", mode: "create" }) },
    { name: "Open an existing backup", run: () => go({ at: "new", mode: "open" }) },
    { name: "Settings", keys: "Ctrl ,", run: () => go({ at: "settings" }) },
    { name: "Use the day theme", run: () => setTheme("light") },
    { name: "Use the night theme", run: () => setTheme("dark") },
    { name: "Keyboard shortcuts", keys: "F1", run: () => setOverlay("shortcuts") },
  );
  return out;
}

export function Palette() {
  const { setOverlay, screen, go, setQuery } = useApp();
  const plans = usePlans().data ?? [];
  const all = useCommands();
  const [typed, setTyped] = useState("");
  const [cursor, setCursor] = useState(0);
  const planId = screen.at === "plan" ? screen.id : plans[0]?.plan.id;
  const list = useMemo(() => {
    const hits = all
      .map((c) => ({ c, r: rank(`${c.name} ${c.note ?? ""}`, typed) }))
      .filter((x) => x.r > 0)
      .sort((a, b) => b.r - a.r)
      .map((x) => x.c);
    const q = typed.trim();
    if (q.length >= 2 && planId)
      hits.push({
        name: `Find files named “${q}”`,
        note: plans.find((p) => p.plan.id === planId)?.plan.name,
        run: () => {
          setQuery(planId, q);
          go({ at: "plan", id: planId, page: "search" });
        },
      });
    return hits;
  }, [all, typed, planId, plans, go, setQuery]);
  const at = Math.min(cursor, list.length - 1);
  const run = (c: Command | undefined) => {
    if (!c) return;
    setOverlay(null);
    c.run();
  };
  return (
    <BDialog.Root open onOpenChange={(o) => !o && setOverlay(null)}>
      <BDialog.Portal>
        <BDialog.Backdrop className="fixed inset-0 z-40 bg-shade" />
        <BDialog.Popup className="pop -translate-x-1/2 fixed top-[44px] left-1/2 z-40 w-[540px] rounded-dialog border border-line bg-raised shadow-float outline-none">
          <BDialog.Title className="sr-only">Find a file or command</BDialog.Title>
          <input
            role="combobox"
            aria-expanded
            aria-controls="commands"
            aria-activedescendant={`command-${at}`}
            aria-label="Find a file or command"
            placeholder="Find a file or command"
            spellCheck={false}
            className="h-[44px] w-full border-line border-b bg-transparent px-4 text-[15px] outline-none placeholder:text-dim"
            value={typed}
            onChange={(e) => {
              setTyped(e.target.value);
              setCursor(0);
            }}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") setCursor(Math.min(at + 1, list.length - 1));
              else if (e.key === "ArrowUp") setCursor(Math.max(at - 1, 0));
              else if (e.key === "Enter") run(list[at]);
              else return;
              e.preventDefault();
            }}
          />
          <div id="commands" role="listbox" aria-label="Commands" className="max-h-[360px] overflow-auto p-1.5">
            {list.length === 0 && <p className="px-3 py-3 text-dim">No command by that name.</p>}
            {list.map((c, i) => (
              // biome-ignore lint/a11y/useKeyWithClickEvents: the field above handles keys
              <div
                key={c.name}
                id={`command-${i}`}
                role="option"
                tabIndex={-1}
                aria-selected={i === at}
                ref={(el) => {
                  if (i === at) el?.scrollIntoView({ block: "nearest" });
                }}
                onPointerMove={() => setCursor(i)}
                onClick={() => run(c)}
                className={cx("flex h-[32px] items-center gap-3 rounded-control px-2.5", i === at && "bg-hover")}
              >
                <span className="truncate">{c.name}</span>
                <span className="flex-1 truncate text-dim text-small">{c.note}</span>
                {c.keys && <kbd className="font-sans text-dim text-small">{keyWord(c.keys)}</kbd>}
              </div>
            ))}
          </div>
        </BDialog.Popup>
      </BDialog.Portal>
    </BDialog.Root>
  );
}

const KEYS: [string, string][] = [
  ["Ctrl K", "Find a file or command"],
  ["Ctrl B", "Back up now"],
  ["Ctrl 1 to 7", "Log, Files, Search, Rescue, Keep rules, Recovery, Setup"],
  ["Ctrl F", "Search every snapshot"],
  ["Ctrl N", "Set up another backup"],
  ["Ctrl ,", "Settings"],
  ["F1", "This list"],
  ["Left, Right", "On the coastline: earlier or later snapshot"],
  ["Home, End", "On the coastline: first or newest snapshot"],
  ["Enter, Backspace", "In files: open a folder, go up"],
  ["Ctrl A, Space", "In files: select all, select one"],
  ["Letters", "In files: jump to a name"],
  ["Esc", "Close what's open on top"],
];

export function Shortcuts() {
  const setOverlay = useApp((s) => s.setOverlay);
  return (
    <Dialog open onClose={() => setOverlay(null)} title="Keyboard shortcuts">
      <dl className="grid grid-cols-[150px_1fr]">
        {KEYS.map(([k, what]) => (
          <div key={k} className="col-span-2 grid grid-cols-subgrid border-line border-t py-1.5 first:border-t-0">
            <dt className="font-semibold">{keyWord(k)}</dt>
            <dd>{what}</dd>
          </div>
        ))}
      </dl>
    </Dialog>
  );
}
