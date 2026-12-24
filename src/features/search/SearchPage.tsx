// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useQuery } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useRef, useState } from "react";
import { Button, cx, fieldLook } from "@/components/ui/controls";
import { Empty, Loading, Trouble } from "@/components/ui/feedback";
import { KindIcon } from "@/features/files/FilesPage";
import { VersionsPanel } from "@/features/files/VersionsPanel";
import { query, useHistory } from "@/lib/data";
import { bytes, day, many, pathWord, stamp } from "@/lib/format";
import { ipc, type PlanView } from "@/lib/ipc";
import { useApp } from "@/lib/store";

export function SearchPage({ view }: { view: PlanView }) {
  const id = view.plan.id;
  const { query: queries, setQuery, choose, openFolder, go, askRestore } = useApp();
  const text = queries[id] ?? "";
  const [asked, setAsked] = useState(text.trim());
  const [cursor, setCursor] = useState(0);
  const past = useHistory(id);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => field.current?.focus(), []);
  useEffect(() => {
    const t = setTimeout(() => {
      setAsked(text.trim());
      setCursor(0);
    }, 250);
    return () => clearTimeout(t);
  }, [text]);

  const ready = asked.length >= 2;
  const found = useQuery({
    queryKey: ["search", id, asked, past.data?.snapshots.length],
    queryFn: () => query(ipc.searchFiles(id, asked)),
    enabled: ready && !!past.data,
    staleTime: Number.POSITIVE_INFINITY,
  });
  // Before anything is typed: what disappeared, for a name nobody remembers.
  const lost = useQuery({
    queryKey: ["lost", id, past.data?.snapshots.at(-1)?.id, past.data?.snapshots.length],
    queryFn: () => query(ipc.lostFiles(id)),
    enabled: !text.trim() && (past.data?.snapshots.length ?? 0) > 1,
    staleTime: 60_000,
  });
  const typing = !!text.trim();
  const hits = (typing ? (ready ? found.data : undefined) : lost.data)?.hits ?? [];
  const box = useRef<HTMLDivElement>(null);
  const rows = useVirtualizer({
    count: hits.length,
    getScrollElement: () => box.current,
    estimateSize: () => 48,
    overscan: 8,
  });
  const hit = hits[cursor];
  const snap = past.data?.snapshots.find((s) => s.id === hit?.newest);

  const show = () => {
    if (!hit) return;
    choose(id, hit.newest);
    openFolder(id, hit.kind === "folder" ? hit.path : hit.path.slice(0, -1));
    go({ at: "plan", id, page: "files" });
  };

  return (
    <div className="flex h-full flex-col">
      <div className="shrink-0 px-6 pt-5 pb-3">
        <input
          ref={field}
          type="search"
          aria-label="Search every snapshot"
          placeholder="Part of a name, or a pattern like *.pdf"
          className={cx(fieldLook, "max-w-[560px]")}
          value={text}
          onChange={(e) => {
            setCursor(0);
            setQuery(id, e.target.value);
          }}
          onKeyDown={(e) => {
            const to = { ArrowDown: cursor + 1, ArrowUp: cursor - 1 }[e.key];
            if (to !== undefined && hits.length) {
              e.preventDefault();
              const n = Math.min(Math.max(to, 0), hits.length - 1);
              setCursor(n);
              rows.scrollToIndex(n);
            } else if (e.key === "Enter") show();
          }}
        />
        <p className="mt-1.5 text-dim text-small" aria-live="polite">
          {!typing
            ? "Every snapshot is searched, including files you've since deleted."
            : found.data
              ? `${many(hits.length, "match", "matches")}${found.data.capped ? " shown, there are more" : ""} in ${many(found.data.searched, "snapshot")}`
              : "Every snapshot is searched, including files you've since deleted."}
        </p>
      </div>
      {!typing && (
        <div className="px-6 pb-2">
          {lost.isFetching && !lost.data && <Loading>Looking for files that disappeared</Loading>}
          {lost.isError && lost.error.kind !== "cancelled" && (
            <Trouble fault={lost.error} onRetry={() => lost.refetch()} />
          )}
          {hits.length > 0 && (
            <h2 className="font-sans font-semibold">
              Not on this computer any more
              <span className="ml-2 font-normal text-dim">
                {lost.data?.capped ? "The newest 500, latest first" : "Latest first. Moved files aren't listed."}
              </span>
            </h2>
          )}
          {((lost.data && !hits.length) || past.data?.snapshots.length === 1) && (
            <Empty title="Nothing has disappeared">
              Files you delete are listed here after the next backup, so you can get one back without knowing its name.
            </Empty>
          )}
        </div>
      )}
      {typing && found.isFetching && !found.data && (
        <div className="px-6">
          <Loading>Searching every snapshot</Loading>
        </div>
      )}
      {typing && found.isError && found.error.kind !== "cancelled" && (
        <Trouble className="mx-6" fault={found.error} onRetry={() => found.refetch()} />
      )}
      {typing && ready && found.data && hits.length === 0 && (
        <div className="px-6">
          <Empty title="No file by that name">
            Try a shorter part of the name. Only names are searched, not what's inside files. Folders you've excluded
            were never backed up.
          </Empty>
        </div>
      )}
      <div className="flex min-h-0 flex-1 border-line border-t">
        <div ref={box} className="min-w-0 flex-1 overflow-auto">
          <ul className="relative" style={{ height: rows.getTotalSize() }}>
            {rows.getVirtualItems().map((v) => {
              const h = hits[v.index];
              if (!h) return null;
              return (
                <li
                  key={h.path.join("/")}
                  className="absolute inset-x-0 top-0"
                  style={{ transform: `translateY(${v.start}px)` }}
                >
                  <button
                    type="button"
                    aria-current={v.index === cursor}
                    onClick={() => setCursor(v.index)}
                    onDoubleClick={show}
                    className={cx(
                      "flex h-[48px] w-full items-center gap-3 pr-4 pl-6 text-left outline-offset-[-2px]",
                      v.index === cursor ? "bg-hover shadow-[inset_3px_0_0_var(--chalk)]" : "hover:bg-hover",
                    )}
                  >
                    <KindIcon kind={h.kind} />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate">
                        {h.path.at(-1)}
                        {h.files !== null && <span className="text-dim"> with {many(h.files, "file")}</span>}
                      </span>
                      <span className="block truncate text-dim text-small">{pathWord(h.path.slice(0, -1))}</span>
                    </span>
                    <span className="w-[150px] shrink-0 text-small">
                      <span className={cx("block", h.gone ? "font-semibold" : "text-dim")}>
                        {h.gone ? "No longer there" : "Still there"}
                      </span>
                      <span className="block text-dim">
                        {h.gone ? `Last seen ${day(h.newestTime)}` : `Since ${day(h.oldestTime)}`}
                      </span>
                    </span>
                    <span className="w-[64px] shrink-0 text-right text-dim tabular-nums">
                      {h.kind === "file" || h.files !== null ? bytes(h.size) : ""}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </div>
        {hit && snap && (
          <div className="flex min-h-0 flex-col">
            <div className="flex gap-2 px-4 pt-3">
              <Button onClick={show}>Show in Files</Button>
              {hit.kind !== "file" && (
                <Button
                  onClick={() =>
                    askRestore({
                      planId: id,
                      time: snap.time,
                      request: { snapshot: snap.id, items: [hit.path] },
                      what: `“${hit.path.at(-1)}”`,
                    })
                  }
                >
                  Restore
                </Button>
              )}
            </div>
            {hit.kind === "file" ? (
              <VersionsPanel
                key={hit.path.join("/")}
                planId={id}
                path={hit.path}
                entry={{ name: hit.path.at(-1) ?? "" }}
                snap={snap}
              />
            ) : (
              <p className="w-[300px] px-4 py-3 text-dim">Last seen in the snapshot from {stamp(snap.time)}.</p>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
