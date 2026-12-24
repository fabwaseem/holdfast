// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { Button } from "@/components/ui/controls";
import { Progress } from "@/components/ui/feedback";
import { bytes, many } from "@/lib/format";
import { ipc, type Job } from "@/lib/ipc";
import { fail, useApp } from "@/lib/store";
import { jobTitle, pausedWord } from "@/lib/words";

function amount(j: Job) {
  const { done, total, files } = j.meter;
  const size = total ? `${bytes(Math.min(done, total))} of ${bytes(total)}` : done ? bytes(done) : "";
  // Only copying and restoring count in bytes and files.
  if (j.kind !== "backup" && j.kind !== "restore" && j.kind !== "rescue")
    return total ? `${Math.floor((done / total) * 100)}%` : "";
  return [files ? many(files, "file") : "", size].filter(Boolean).join(", ");
}

/** What is running for this backup, always with a way to stop it. */
export function JobStrip({ planId }: { planId: string }) {
  const jobs = useApp((s) => s.jobs).filter((j) => j.planId === planId);
  if (!jobs.length) return null;
  return (
    <div className="border-line border-t bg-ground px-6">
      {jobs.map((j) => {
        const { total, done, phase, current } = j.meter;
        const state = j.stopping
          ? "Stopping at a safe point"
          : j.paused
            ? pausedWord[j.paused]
            : j.running
              ? phase
              : "";
        return (
          <div key={j.id} className="flex items-center gap-4 border-line py-2 not-first:border-t">
            <div className="min-w-0 flex-1">
              <div className="flex items-baseline gap-3">
                <span className="font-semibold">{jobTitle(j)}</span>
                <span className="min-w-0 flex-1 truncate text-dim text-small" title={current}>
                  {[state, j.paused || j.stopping ? "" : current].filter(Boolean).join(": ")}
                </span>
                <span className="shrink-0 text-dim text-small tabular-nums">{j.running && amount(j)}</span>
              </div>
              {j.running && (
                <div className="mt-1.5">
                  <Progress label={jobTitle(j)} value={total ? Math.min(done / total, 1) : null} />
                </div>
              )}
            </div>
            {j.running &&
              (j.kind === "backup" || j.kind === "restore" || j.kind === "trial" || j.kind === "rescue") && (
                <Button disabled={j.stopping} onClick={() => ipc.pauseJob(j.id, !j.paused).catch(fail)}>
                  {j.paused ? "Carry on" : "Pause"}
                </Button>
              )}
            <Button disabled={j.stopping} onClick={() => ipc.cancelJob(j.id).catch(fail)}>
              Stop
            </Button>
          </div>
        );
      })}
    </div>
  );
}
