// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { ArrowBendLeftUpIcon, FileIcon, FolderIcon, LinkSimpleIcon } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useMemo, useRef, useState } from "react";
import { Button, Check, cx, IconButton, Tick } from "@/components/ui/controls";
import { Empty, Loading, Trouble } from "@/components/ui/feedback";
import { Coastline } from "@/features/coast/Coastline";
import { query, useHistory } from "@/lib/data";
import { bytes, pathWord, stamp } from "@/lib/format";
import { type Entry, type EntryKind, ipc, type PlanView, type SnapInfo } from "@/lib/ipc";
import { held } from "@/lib/os";
import { useApp } from "@/lib/store";
import { ChangesList } from "./ChangesList";
import { VersionsPanel } from "./VersionsPanel";

export function KindIcon({ kind }: { kind: EntryKind }) {
  const I = kind === "folder" ? FolderIcon : kind === "link" ? LinkSimpleIcon : FileIcon;
  return <I size={16} weight={kind === "folder" ? "fill" : "regular"} className="shrink-0 text-dim" />;
}

export function FilesPage({ view }: { view: PlanView }) {
  const id = view.plan.id;
  const { chosen, choose, comparing } = useApp();
  const past = useHistory(id);
  const snaps = past.data?.snapshots ?? [];
  const at = snaps.findIndex((s) => s.id === chosen[id]);
  const index = at < 0 ? snaps.length - 1 : at;
  const snap = snaps[index];

  if (past.isPending) return <Loading>Looking up the snapshots</Loading>;
  if (past.isError) return <Trouble className="m-6" fault={past.error} onRetry={() => past.refetch()} />;
  if (!snap)
    return (
      <div className="px-6">
        <Empty title="Nothing to browse yet">
          After the first backup you can walk through your files as they were on any day.
        </Empty>
      </div>
    );
  return (
    <div className="flex h-full flex-col">
      <div className="shrink-0 px-6 pt-4">
        <Coastline
          snaps={snaps}
          chosen={snap.id}
          low
          level={view.health.level}
          onChoose={(s) => choose(id, s === snaps.at(-1)?.id ? undefined : s)}
        />
      </div>
      {comparing === id ? (
        <ChangesList planId={id} snaps={snaps} index={index} />
      ) : (
        <Browser planId={id} snap={snap} hasEarlier={index > 0} />
      )}
    </div>
  );
}

function Browser({ planId, snap, hasEarlier }: { planId: string; snap: SnapInfo; hasEarlier: boolean }) {
  const { folder, openFolder, askRestore } = useApp();
  const start = useQuery({
    queryKey: ["start", planId, snap.id],
    queryFn: () => query(ipc.startingFolder(planId, snap.id)),
    enabled: !folder[planId],
  });
  const path = folder[planId] ?? start.data;
  const list = useQuery({
    queryKey: ["folder", planId, snap.id, path],
    queryFn: () => query(ipc.listFolder(planId, snap.id, path ?? [])),
    enabled: !!path,
    staleTime: Number.POSITIVE_INFINITY,
    placeholderData: (before, q) => (q?.queryKey[1] === planId ? before : undefined),
  });
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [cursor, setCursor] = useState(0);
  const key = path?.join("/");
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new folder starts fresh
  useEffect(() => {
    setPicked(new Set());
    setCursor(0);
  }, [key, planId]);

  const items = useMemo(() => list.data ?? [], [list.data]);
  const entry = items[cursor];
  const fault = start.error ?? list.error;
  const go = (p: string[]) => openFolder(planId, p);
  const toggle = (name: string, on: boolean) => {
    const next = new Set(picked);
    if (on) next.add(name);
    else next.delete(name);
    setPicked(next);
  };
  const restore = () => {
    const names = items.filter((e) => picked.has(e.name)).map((e) => e.name);
    askRestore({
      planId,
      time: snap.time,
      request: { snapshot: snap.id, items: names.map((n) => [...(path ?? []), n]) },
      what: names.length === 0 ? "everything" : names.length === 1 ? `“${names[0]}”` : `${names.length} items`,
    });
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-2 border-line border-b px-6 py-2">
        <IconButton label="Up one folder" disabled={!path?.length} onClick={() => path && go(path.slice(0, -1))}>
          <ArrowBendLeftUpIcon size={16} />
        </IconButton>
        <Crumbs path={path ?? []} go={go} />
        <Button disabled={!hasEarlier} onClick={() => useApp.setState({ comparing: planId })}>
          See changes
        </Button>
        <Button look="lamp" onClick={restore}>
          {picked.size ? `Restore ${picked.size} selected` : "Restore everything"}
        </Button>
      </div>
      {fault ? (
        fault.kind === "notFound" ? (
          <div className="px-6">
            <Empty
              title="This folder isn't in that snapshot"
              action={<Button onClick={() => go([])}>Go to the top</Button>}
            >
              It was added later, or removed before {stamp(snap.time)}.
            </Empty>
          </div>
        ) : (
          <Trouble className="m-6" fault={fault} onRetry={() => (start.error ? start.refetch() : list.refetch())} />
        )
      ) : list.isPending ? (
        <div className="px-6">
          <Loading>Opening the backup. The first look can take a moment.</Loading>
        </div>
      ) : (
        <div className="flex min-h-0 flex-1">
          <Rows
            items={items}
            cursor={cursor}
            setCursor={setCursor}
            picked={picked}
            toggle={toggle}
            toggleAll={(on) => setPicked(on ? new Set(items.map((e) => e.name)) : new Set())}
            open={(e) => e.kind === "folder" && path && go([...path, e.name])}
            up={() => path?.length && go(path.slice(0, -1))}
          />
          {entry?.kind === "file" && path && (
            <VersionsPanel key={entry.name} planId={planId} path={[...path, entry.name]} entry={entry} snap={snap} />
          )}
        </div>
      )}
    </div>
  );
}

function Crumbs({ path, go }: { path: string[]; go: (p: string[]) => void }) {
  const mark = /^[A-Za-z]$/.test(path[0] ?? "") ? "\\" : "/";
  return (
    <nav aria-label="Folder" className="flex min-w-0 flex-1 items-center overflow-hidden">
      <button type="button" className="shrink-0 rounded-control px-1.5 py-1 hover:bg-hover" onClick={() => go([])}>
        This computer
      </button>
      {path.map((p, i) =>
        i > 0 && i < path.length - 3 ? (
          // Deep paths keep their start and their end.
          i === 1 && (
            <span key="gap" className="shrink-0 text-dim" title={pathWord(path)}>
              {mark} …
            </span>
          )
        ) : (
          <span key={path.slice(0, i + 1).join("/")} className="flex min-w-0 items-center last:shrink-0">
            <span className="text-dim">{mark}</span>
            <button
              type="button"
              className="truncate rounded-control px-1.5 py-1 hover:bg-hover"
              aria-current={i === path.length - 1 ? "location" : undefined}
              onClick={() => go(path.slice(0, i + 1))}
            >
              {/^[A-Z]$/i.test(p) && i === 0 ? `${p}:` : p}
            </button>
          </span>
        ),
      )}
    </nav>
  );
}

function Rows({
  items,
  cursor,
  setCursor,
  picked,
  toggle,
  toggleAll,
  open,
  up,
}: {
  items: Entry[];
  cursor: number;
  setCursor: (n: number) => void;
  picked: ReadonlySet<string>;
  toggle: (name: string, on: boolean) => void;
  toggleAll: (on: boolean) => void;
  open: (e: Entry) => void;
  up: () => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const rows = useVirtualizer({
    count: items.length,
    getScrollElement: () => box.current,
    estimateSize: () => 32,
    overscan: 12,
  });
  const columns = "grid grid-cols-[28px_1fr_90px_170px] items-center gap-x-4 pr-4 pl-6";
  const typed = useRef({ text: "", at: 0 });

  const key = (e: React.KeyboardEvent) => {
    const last = items.length - 1;
    const here = items[cursor];
    const to = {
      ArrowDown: cursor + 1,
      ArrowUp: cursor - 1,
      Home: 0,
      End: last,
      PageDown: cursor + 12,
      PageUp: cursor - 12,
    }[e.key];
    if (to !== undefined) {
      const n = Math.min(Math.max(to, 0), last);
      setCursor(n);
      rows.scrollToIndex(n);
    } else if (e.key === "Enter" && here) open(here);
    else if (e.key === "Backspace") up();
    else if (e.key === " " && here) toggle(here.name, !picked.has(here.name));
    else if (e.key === "a" && held(e)) toggleAll(true);
    else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      // Type the start of a name to jump to it.
      const t = typed.current;
      t.text = (e.timeStamp - t.at < 800 ? t.text : "") + e.key.toLowerCase();
      t.at = e.timeStamp;
      const n = items.findIndex((x) => x.name.toLowerCase().startsWith(t.text));
      if (n >= 0) {
        setCursor(n);
        rows.scrollToIndex(n);
      }
    } else return;
    e.preventDefault();
  };

  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <div className={cx(columns, "h-[28px] shrink-0 border-line border-b text-dim text-small")}>
        <Check
          hidden
          label="Select everything in this folder"
          checked={items.length > 0 && picked.size === items.length}
          mixed={picked.size > 0 && picked.size < items.length}
          onChange={toggleAll}
        />
        <span>Name</span>
        <span className="text-right">Size</span>
        <span>Modified</span>
      </div>
      {items.length === 0 ? (
        <p className="px-6 py-4 text-dim">This folder is empty.</p>
      ) : (
        <div
          ref={box}
          role="listbox"
          aria-label="Files and folders"
          aria-multiselectable
          aria-activedescendant={`row-${cursor}`}
          tabIndex={0}
          onKeyDown={key}
          className="group min-h-0 flex-1 overflow-auto outline-offset-[-2px]"
        >
          <div className="relative" style={{ height: rows.getTotalSize() }}>
            {rows.getVirtualItems().map((v) => {
              const e = items[v.index];
              if (!e) return null;
              return (
                // biome-ignore lint/a11y/useKeyWithClickEvents: the list handles keys
                <div
                  key={e.name}
                  id={`row-${v.index}`}
                  role="option"
                  aria-selected={picked.has(e.name)}
                  tabIndex={-1}
                  title={e.name}
                  onClick={() => setCursor(v.index)}
                  onDoubleClick={() => open(e)}
                  className={cx(
                    columns,
                    "absolute inset-x-0 top-0 h-[32px]",
                    v.index === cursor ? "bg-hover shadow-[inset_3px_0_0_var(--chalk)]" : "hover:bg-hover",
                  )}
                  style={{ transform: `translateY(${v.start}px)` }}
                >
                  <Tick on={picked.has(e.name)} onClick={() => toggle(e.name, !picked.has(e.name))} />
                  {/* The row is one target: columns can shift between two clicks. */}
                  <span className="pointer-events-none flex min-w-0 items-center gap-2">
                    <KindIcon kind={e.kind} />
                    <span className="truncate">{e.name}</span>
                  </span>
                  <span className="pointer-events-none text-right text-dim tabular-nums">
                    {e.kind === "file" ? bytes(e.size) : ""}
                  </span>
                  <span className="pointer-events-none truncate text-dim tabular-nums">
                    {e.modified ? stamp(e.modified) : ""}
                  </span>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
