// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useQuery } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useRef, useState } from "react";
import { Button, cx, Select } from "@/components/ui/controls";
import { Loading, Trouble } from "@/components/ui/feedback";
import { query } from "@/lib/data";
import { bytes, count, pathWord, stamp } from "@/lib/format";
import { type Change, ipc, type SnapInfo } from "@/lib/ipc";
import { useApp } from "@/lib/store";
import { DiffDialog } from "./DiffDialog";
import { KindIcon } from "./FilesPage";

const word = { added: "New", changed: "Changed", removed: "Gone" };

export function ChangesList({ planId, snaps, index }: { planId: string; snaps: SnapInfo[]; index: number }) {
  const newer = snaps[index];
  const [base, setBase] = useState<string | null>(null);
  const older = snaps.slice(0, index).find((s) => s.id === base) ?? snaps[index - 1];
  // biome-ignore lint/correctness/useExhaustiveDependencies: another snapshot starts from the one before it
  useEffect(() => setBase(null), [newer?.id]);
  const changes = useQuery({
    queryKey: ["changes", planId, older?.id, newer?.id],
    queryFn: () => query(ipc.compareSnapshots(planId, older?.id ?? "", newer?.id ?? "")),
    enabled: !!older && !!newer,
    staleTime: Number.POSITIVE_INFINITY,
  });
  const [diff, setDiff] = useState<Change | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const items = changes.data?.items ?? [];
  const rows = useVirtualizer({
    count: items.length,
    getScrollElement: () => box.current,
    estimateSize: () => 32,
    overscan: 12,
  });
  const done = () => useApp.setState({ comparing: null });

  if (!older || !newer)
    return (
      <div className="flex items-center gap-4 px-6 py-4">
        <p className="flex-1">This is the oldest snapshot, so there is nothing earlier to compare it with.</p>
        <Button onClick={done}>Back to files</Button>
      </div>
    );
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-2 border-line border-b px-6 py-2">
        <span>Changes up to {stamp(newer.time)}, since</span>
        <Select
          label="Earlier snapshot"
          value={older.id}
          onChange={setBase}
          options={snaps
            .slice(0, index)
            .reverse()
            .map((s) => ({ value: s.id, label: stamp(s.time) }))}
        />
        <span className="flex-1 truncate text-dim">
          {changes.data &&
            `${count(changes.data.added)} new, ${count(changes.data.changed)} changed, ${count(changes.data.removed)} gone`}
        </span>
        <Button onClick={done}>Back to files</Button>
      </div>
      {changes.isPending && (
        <div className="px-6">
          <Loading>Comparing the two snapshots</Loading>
        </div>
      )}
      {changes.isError && <Trouble className="m-6" fault={changes.error} onRetry={() => changes.refetch()} />}
      {changes.data && items.length === 0 && <p className="px-6 py-4">Nothing changed between these two snapshots.</p>}
      <div ref={box} className="min-h-0 flex-1 overflow-auto">
        <ul className="relative" style={{ height: rows.getTotalSize() }}>
          {rows.getVirtualItems().map((v) => {
            const c = items[v.index];
            if (!c) return null;
            const parent = pathWord(c.path.slice(0, -1));
            return (
              <li
                key={c.path.join("/") + c.change}
                className="absolute inset-x-0 top-0 grid h-[32px] grid-cols-[64px_1fr_170px_90px] items-center gap-3 pr-4 pl-6 hover:bg-hover"
                style={{ transform: `translateY(${v.start}px)` }}
              >
                <span className={cx(c.change === "removed" ? "font-semibold" : "text-dim")}>{word[c.change]}</span>
                <span className="flex min-w-0 items-center gap-2" title={pathWord(c.path)}>
                  <KindIcon kind={c.kind} />
                  <span className="shrink-0">{c.path.at(-1)}</span>
                  <span className="truncate text-dim text-small">{parent}</span>
                </span>
                <span className="text-right text-dim tabular-nums">
                  {c.kind !== "file"
                    ? ""
                    : c.change === "changed"
                      ? `${bytes(c.before)} to ${bytes(c.after)}`
                      : bytes(c.change === "added" ? c.after : c.before)}
                </span>
                <span className="text-right">
                  {c.change === "changed" && c.kind === "file" && (
                    <button
                      type="button"
                      className="rounded-control px-1.5 underline underline-offset-2"
                      onClick={() => setDiff(c)}
                    >
                      Compare
                    </button>
                  )}
                </span>
              </li>
            );
          })}
        </ul>
      </div>
      {diff && (
        <DiffDialog
          planId={planId}
          path={diff.path}
          older={older.id}
          newer={newer.id}
          title={diff.path.at(-1) ?? "Changes"}
          onClose={() => setDiff(null)}
        />
      )}
    </div>
  );
}
