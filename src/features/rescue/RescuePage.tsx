// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useQuery } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { Button, Check, Choice, cx, fieldLook, Tick } from "@/components/ui/controls";
import { Dialog, Loading, Trouble } from "@/components/ui/feedback";
import { query } from "@/lib/data";
import { bytes, count, many, pathWord, stamp, when } from "@/lib/format";
import { asFault, type Fault, type Harmed, ipc, type Harm as Kind, type PlanView } from "@/lib/ipc";
import { held, slash } from "@/lib/os";
import { fail, useApp } from "@/lib/store";
import { harmWord } from "@/lib/words";

const keyOf = (h: Harmed) => h.path.join("\\");

/** What is left of a file, from its beginning to its end. */
function Remains({ why }: { why: Kind }) {
  const id = useId();
  return (
    <svg width="44" height="14" viewBox="0 0 44 14" className="shrink-0" aria-hidden>
      <pattern id={id} width="4" height="4" patternUnits="userSpaceOnUse">
        <rect width="2" height="2" className="fill-port" />
        <rect x="2" y="2" width="2" height="2" className="fill-port" />
      </pattern>
      {why === "empty" ? (
        <path d="M1 7H43" className="stroke-port" strokeWidth="1.5" strokeDasharray="2 3" />
      ) : (
        <>
          <rect
            x="1"
            y="1.5"
            width="42"
            height="11"
            rx="1"
            fill={why === "scrambled" ? `url(#${id})` : "none"}
            className="stroke-port"
            strokeWidth="1.5"
          />
          {why === "cutOff" && <rect x="1" y="1.5" width="19" height="11" rx="1" className="fill-land" />}
        </>
      )}
    </svg>
  );
}

export function RescuePage({ view }: { view: PlanView }) {
  const { plan, state } = view;
  const id = plan.id;
  const jobs = useApp((s) => s.jobs).filter((j) => j.planId === id);
  const looking = jobs.some((j) => j.kind === "look");
  const busy = looking || jobs.some((j) => j.kind === "rescue");
  const report = useQuery({
    queryKey: ["damage", id, state.harm?.at, state.harm?.damaged],
    queryFn: () => query(ipc.damageReport(id)),
    placeholderData: (old) => old,
  });
  const items = useMemo(() => report.data?.items ?? [], [report.data]);
  const [off, setOff] = useState<ReadonlySet<string>>(new Set());
  const [asking, setAsking] = useState(false);
  const [cursor, setCursor] = useState(0);
  const chosen = items.filter((h) => !off.has(keyOf(h)));
  const picks = chosen.filter((h) => h.good);
  const box = useRef<HTMLDivElement>(null);
  const list = useId();
  const rows = useVirtualizer({
    count: items.length,
    getScrollElement: () => box.current,
    estimateSize: () => 52,
    overscan: 8,
  });
  useEffect(() => setCursor((c) => Math.min(c, Math.max(items.length - 1, 0))), [items]);

  const toggle = (h: Harmed | undefined) => {
    if (!h) return;
    const next = new Set(off);
    if (!next.delete(keyOf(h))) next.add(keyOf(h));
    setOff(next);
  };
  const all = () => setOff(off.size ? new Set() : new Set(items.map(keyOf)));
  const look = () => ipc.runLook(id).catch(fail);
  const r = report.data;
  const total = r?.total ?? 0;
  const fixable = items.filter((h) => h.good).length;

  return (
    <div className="flex h-full flex-col">
      <div className="flex shrink-0 flex-col gap-3 px-6 pt-6 pb-4">
        <div className="flex items-start gap-4">
          <div className="min-w-0 flex-1">
            <h1 className="text-title">
              {!r
                ? "Find files that are damaged"
                : total === 0
                  ? `No damaged files ${r.onThisPc ? "on this computer" : "in this backup"}`
                  : `${many(total, "file")} ${r.onThisPc ? "on this computer" : "in this backup"} ${total === 1 ? "is" : "are"} damaged`}
            </h1>
            <p className="mt-1 max-w-[72ch] text-dim">
              {total > 0
                ? fixable === total
                  ? `The backup has a good version of ${total === 1 ? "it" : "every one"}. Each comes from the newest day it was still whole, so newer work in other files stays.`
                  : `The backup has a good version of ${count(fixable)}. The rest were damaged before they were first backed up, so look for them elsewhere.`
                : "Files can be emptied, cut short or scrambled without anyone noticing, and a backup copies them faithfully. Holdfast checks how documents, photos, videos and archives begin and end. It can't see small errors in the middle. It looks again after every backup and tells you on the Log page."}
            </p>
            {r && (
              <p className="mt-1 text-dim text-small">
                Looked at {many(r.looked, "file")} {when(r.at)}.
                {r.left > 0 && ` ${many(r.left, "file")} couldn't be read or are still to come.`}
              </p>
            )}
          </div>
          <Button
            look={r ? "plain" : "lamp"}
            disabled={busy || (!state.lastGood && plan.sources.length > 0)}
            onClick={look}
          >
            {r ? "Look again" : "Look now"}
          </Button>
        </div>
        {state.alarm && (
          <section className="border-port border-l-[3px] py-0.5 pl-4">
            <p className="font-semibold text-port">Something may still be scrambling files.</p>
            <p className="max-w-[72ch]">
              Restoring here could hand it the good versions too. Have this computer cleaned first, or restore on
              another one with “Open an existing backup” and the password.
            </p>
          </section>
        )}
      </div>
      {report.isPending && (
        <div className="px-6">
          <Loading>Opening the list</Loading>
        </div>
      )}
      {report.isError && <Trouble className="mx-6" fault={report.error} onRetry={() => report.refetch()} />}
      {items.length > 0 && (
        <>
          <div className="flex shrink-0 items-center gap-3 border-line border-t px-6 py-2">
            <Check
              label={
                chosen.length === items.length
                  ? "All chosen"
                  : `${count(chosen.length)} of ${count(items.length)} chosen`
              }
              checked={chosen.length === items.length}
              mixed={chosen.length > 0 && chosen.length < items.length}
              onChange={all}
            />
            <span className="flex-1" />
            <Button
              disabled={busy || !chosen.length}
              onClick={() =>
                ipc
                  .dismissDamage(
                    id,
                    chosen.map((h) => h.path),
                  )
                  .catch(fail)
              }
            >
              {chosen.length === 1 ? "This file is fine" : "These files are fine"}
            </Button>
            <Button look="lamp" disabled={busy || !picks.length} onClick={() => setAsking(true)}>
              {picks.length === 1 ? "Bring back 1 good version" : `Bring back ${count(picks.length)} good versions`}
            </Button>
          </div>
          <div
            ref={box}
            role="listbox"
            aria-label="Damaged files"
            aria-multiselectable
            aria-activedescendant={`${list}-${cursor}`}
            tabIndex={0}
            className="min-h-0 flex-1 overflow-auto border-line border-t outline-offset-[-2px]"
            onKeyDown={(e) => {
              const to = {
                ArrowDown: cursor + 1,
                ArrowUp: cursor - 1,
                PageDown: cursor + 10,
                PageUp: cursor - 10,
                Home: 0,
                End: items.length - 1,
              }[e.key];
              if (to !== undefined) {
                const n = Math.min(Math.max(to, 0), items.length - 1);
                setCursor(n);
                rows.scrollToIndex(n);
              } else if (e.key === " ") toggle(items[cursor]);
              else if (e.key === "a" && held(e)) setOff(new Set());
              else return;
              e.preventDefault();
            }}
          >
            <div className="relative" style={{ height: rows.getTotalSize() }}>
              {rows.getVirtualItems().map((v) => {
                const h = items[v.index];
                if (!h) return null;
                const on = !off.has(keyOf(h));
                return (
                  // biome-ignore lint/a11y/useKeyWithClickEvents: the list handles the keys
                  // biome-ignore lint/a11y/useFocusableInteractive: focus stays on the list
                  <div
                    key={keyOf(h)}
                    id={`${list}-${v.index}`}
                    role="option"
                    aria-selected={on}
                    aria-setsize={items.length}
                    aria-posinset={v.index + 1}
                    onClick={() => {
                      setCursor(v.index);
                      toggle(h);
                    }}
                    className={cx(
                      "absolute inset-x-0 top-0 flex h-[52px] items-center gap-4 pr-5 pl-6",
                      v.index === cursor ? "bg-hover shadow-[inset_3px_0_0_var(--chalk)]" : "hover:bg-hover",
                    )}
                    style={{ transform: `translateY(${v.start}px)` }}
                  >
                    <Tick on={on} />
                    <Remains why={h.why} />
                    <span className="min-w-0 flex-[2]">
                      <span className="block truncate" title={pathWord(h.path)}>
                        {h.path.at(-1)}
                      </span>
                      <span className="block truncate text-dim text-small">{pathWord(h.path.slice(0, -1))}</span>
                    </span>
                    <span className="min-w-0 flex-1 text-small">
                      <span className="block truncate text-port">{harmWord[h.why]}</span>
                      <span className="block truncate text-dim" title={h.nowCalled ?? undefined}>
                        {h.nowCalled ? `Now called ${h.nowCalled}` : h.modified ? `Since ${stamp(h.modified)}` : ""}
                      </span>
                    </span>
                    <span className="min-w-0 flex-1 text-small">
                      <span className={cx("block truncate", h.good ? "font-semibold" : "text-dim")}>
                        {h.good ? "Good version" : "No good version"}
                      </span>
                      <span className="block truncate text-dim">
                        {h.good ? `${bytes(h.good.size)}, backed up ${stamp(h.good.time)}` : "in any snapshot"}
                      </span>
                    </span>
                  </div>
                );
              })}
            </div>
          </div>
        </>
      )}
      {asking && <RescueDialog view={view} picks={picks} onClose={() => setAsking(false)} />}
    </div>
  );
}

function RescueDialog({ view, picks, onClose }: { view: PlanView; picks: Harmed[]; onClose: () => void }) {
  const here = view.plan.sources.length > 0;
  const [where, setWhere] = useState<"original" | "folder">(here && !view.state.alarm ? "original" : "folder");
  const usual = useQuery({ queryKey: ["suggest"], queryFn: () => query(ipc.suggestFolders()) });
  const [picked, setFolder] = useState<string | null>(null);
  const desktop = usual.data?.find((s) => s.name === "Desktop")?.path;
  const folder = picked ?? (desktop ? `${desktop}${slash}Good versions` : "");
  const [fault, setFault] = useState<Fault | null>(null);
  const [busy, setBusy] = useState(false);
  const start = async () => {
    setBusy(true);
    setFault(null);
    try {
      await ipc.runRescue(view.plan.id, {
        picks: picks.flatMap((h) =>
          h.good ? [{ path: h.path, nowCalled: h.nowCalled, snapshot: h.good.snapshot }] : [],
        ),
        destination: where === "folder" ? folder.trim() : null,
      });
      onClose();
    } catch (e) {
      setFault(asFault(e));
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={`Bring back ${many(picks.length, "good version")}`}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button look="lamp" busy={busy} disabled={where === "folder" && !folder.trim()} onClick={start}>
            Bring back
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        {here && (
          <Choice
            label="Where to"
            value={where}
            onChange={setWhere}
            options={[
              { value: "original", label: "Where they belong" },
              { value: "folder", label: "A folder I choose" },
            ]}
          />
        )}
        {where === "original" ? (
          <p>
            Each good version is written and checked first. Then the damaged file moves to a folder called “Set aside by
            Holdfast”, next to your files. Nothing is deleted, and a file that was repaired in the meantime is left
            alone. That folder isn't backed up, so delete it when you no longer need it.
          </p>
        ) : (
          <>
            <p>The damaged files stay as they are.</p>
            <div className="flex gap-2">
              <input
                aria-label="Folder for the good versions"
                className={fieldLook}
                value={folder}
                spellCheck={false}
                onChange={(e) => setFolder(e.target.value)}
              />
              <Button
                onClick={() =>
                  open({ directory: true, title: "Restore to" })
                    .then((p) => p && setFolder(p))
                    .catch(fail)
                }
              >
                Browse
              </Button>
            </div>
          </>
        )}
        {fault && <Trouble fault={fault} />}
      </div>
    </Dialog>
  );
}
