// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Button, cx } from "@/components/ui/controls";
import { Loading, Trouble } from "@/components/ui/feedback";
import { query } from "@/lib/data";
import { bytes, many, stamp } from "@/lib/format";
import { ipc, type SnapInfo } from "@/lib/ipc";
import { useApp } from "@/lib/store";
import { DiffDialog } from "./DiffDialog";

/** Every different version of one file, newest first. */
export function VersionsPanel({
  planId,
  path,
  entry,
  snap,
}: {
  planId: string;
  path: string[];
  entry: { name: string };
  snap: SnapInfo;
}) {
  const { askRestore } = useApp();
  const versions = useQuery({
    queryKey: ["versions", planId, path],
    queryFn: () => query(ipc.fileVersions(planId, path)),
  });
  const [diff, setDiff] = useState<{ older: string; newer: string; title: string } | null>(null);
  const list = [...(versions.data ?? [])].sort((a, b) => b.lastTime - a.lastTime);
  return (
    <aside
      aria-label="Versions"
      className="flex w-[300px] shrink-0 flex-col overflow-auto border-line border-l px-4 py-3"
    >
      <h2 className="break-words font-sans font-semibold">{entry.name}</h2>
      {versions.isPending && <Loading>Looking through every snapshot</Loading>}
      {versions.isError && <Trouble className="mt-3" fault={versions.error} onRetry={() => versions.refetch()} />}
      {list.length > 0 && (
        <>
          <p className="mb-2 text-dim">{many(list.length, "version")}</p>
          <ul>
            {list.map((v, i) => {
              const before = list[i + 1];
              const here = snap.time >= v.firstTime && snap.time <= v.lastTime;
              return (
                <li key={v.snapshot + v.firstTime} className="border-line border-t py-2">
                  <p className={cx(here && "font-semibold")}>
                    {v.modified ? `Saved ${stamp(v.modified)}` : `Seen ${stamp(v.firstTime)}`}
                  </p>
                  <p className="text-dim text-small">
                    {bytes(v.size)}, in {many(v.snapshots, "snapshot")}
                    {here ? ", including this one" : ""}
                  </p>
                  <div className="mt-1.5 flex gap-2">
                    <Button
                      onClick={() =>
                        askRestore({
                          planId,
                          time: v.lastTime,
                          request: { snapshot: v.snapshot, items: [path] },
                          what: `“${entry.name}”`,
                        })
                      }
                    >
                      Restore
                    </Button>
                    {before && (
                      <Button
                        look="bare"
                        onClick={() =>
                          setDiff({
                            older: before.snapshot,
                            newer: v.snapshot,
                            title: `${entry.name}: ${stamp(before.lastTime)} and ${stamp(v.lastTime)}`,
                          })
                        }
                      >
                        Compare with older
                      </Button>
                    )}
                  </div>
                </li>
              );
            })}
          </ul>
        </>
      )}
      {diff && <DiffDialog planId={planId} path={path} {...diff} onClose={() => setDiff(null)} />}
    </aside>
  );
}
