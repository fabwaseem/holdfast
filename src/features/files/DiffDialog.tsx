// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useQuery } from "@tanstack/react-query";
import { cx } from "@/components/ui/controls";
import { Dialog, Loading, Trouble } from "@/components/ui/feedback";
import { query } from "@/lib/data";
import { bytes, many } from "@/lib/format";
import { ipc } from "@/lib/ipc";

export function DiffDialog({
  planId,
  path,
  older,
  newer,
  title,
  onClose,
}: {
  planId: string;
  path: string[];
  older: string;
  newer: string;
  title: string;
  onClose: () => void;
}) {
  const diff = useQuery({
    queryKey: ["diff", planId, path, older, newer],
    queryFn: () => query(ipc.compareFile(planId, path, older, newer)),
  });
  const d = diff.data;
  return (
    <Dialog open onClose={onClose} title={title} width={820}>
      {diff.isPending && <Loading>Reading both versions</Loading>}
      {diff.isError && <Trouble fault={diff.error} onRetry={() => diff.refetch()} />}
      {d?.kind === "same" && <p>The contents are the same.</p>}
      {d?.kind === "opaque" && (
        <p>
          The contents differ. The older version is {bytes(d.before)} and the newer one {bytes(d.after)}. This isn't
          plain text, or it's too large to show line by line. Restore both to a folder to look at them.
        </p>
      )}
      {d?.kind === "text" && (
        <>
          <p className="mb-2 text-dim">
            {many(d.added, "line")} added, {many(d.removed, "line")} removed
          </p>
          <div className="selectable overflow-x-auto rounded-control border border-line font-[Consolas,monospace] text-small">
            {d.groups.map((g, i) => (
              <div key={g[0] ? `${g[0].oldNo}-${g[0].newNo}` : i} className="min-w-fit border-line not-first:border-t">
                {g.map((l) => (
                  <div
                    key={`${l.kind}${l.oldNo}-${l.newNo}`}
                    className={cx(
                      "flex whitespace-pre",
                      l.kind === "added" && "bg-add",
                      l.kind === "removed" && "bg-cut",
                    )}
                  >
                    <span className="w-[44px] shrink-0 pr-2 text-right text-dim">{l.oldNo ?? ""}</span>
                    <span className="w-[44px] shrink-0 pr-2 text-right text-dim">{l.newNo ?? ""}</span>
                    <span className="w-[18px] shrink-0">
                      {l.kind === "added" ? "+" : l.kind === "removed" ? "-" : ""}
                    </span>
                    <span className="pr-4">{l.text}</span>
                  </div>
                ))}
              </div>
            ))}
          </div>
        </>
      )}
    </Dialog>
  );
}
