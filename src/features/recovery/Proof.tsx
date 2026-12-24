// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Button, cx } from "@/components/ui/controls";
import { Dialog, Loading, Trouble } from "@/components/ui/feedback";
import { query } from "@/lib/data";
import { when } from "@/lib/format";
import { ipc, type PlanView } from "@/lib/ipc";
import { fail, useApp } from "@/lib/store";
import { proofWord } from "@/lib/words";
import { Sheet } from "./Sheet";

/** How much of the backup has been restored and found right. */
export function ProofBar({ view, className }: { view: PlanView; className?: string }) {
  const p = view.state.proof;
  const share = p?.files ? p.proven / p.files : 0;
  return (
    <div
      role="img"
      aria-label={proofWord(view)}
      className={cx("h-[6px] overflow-hidden rounded-full bg-sunk", className)}
    >
      <div className="h-full bg-lamp" style={{ width: `${share > 0 ? Math.max(share * 100, 1) : 0}%` }} />
    </div>
  );
}

export function Proof({ view }: { view: PlanView }) {
  const { plan, state } = view;
  const [showing, setShowing] = useState(false);
  const busy = useApp((s) => s.jobs).some((j) => j.planId === plan.id && (j.kind === "trial" || j.kind === "check"));
  const p = state.proof;
  const left = p ? p.files - p.proven : 0;
  const every = plan.trialEveryDays;
  return (
    <section>
      <h1 className="text-title">{proofWord(view)}</h1>
      <ProofBar view={view} className="mt-3 mb-3 max-w-[560px]" />
      <p className="max-w-[68ch] text-dim">
        Holdfast takes files out of the backup, compares every byte, and deletes the copies again.{" "}
        {every
          ? left && p?.withinReach
            ? "After a backup it tests another share by itself, until every file has had its turn."
            : "It keeps doing that by itself, starting with files tested longest ago."
          : "It only does that when you ask, as set."}
        {left > 0 && !p?.withinReach && " What's left are large files, which are only tested when you ask."}
      </p>
      <p className="my-3">
        {state.lastTrial
          ? state.trialFailed
            ? `The last restore test, ${when(state.lastTrial)}, failed. The log lists the files.`
            : `The last restore test passed ${when(state.lastTrial)}.`
          : "No restore has been tested yet."}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          look={left ? "lamp" : "plain"}
          disabled={busy || (!state.lastGood && !!plan.sources.length)}
          onClick={() => ipc.runTrial(plan.id, true).catch(fail)}
        >
          {left && p?.proven ? "Test the rest now" : p && !left ? "Test every file again" : "Test every file now"}
        </Button>
        <Button onClick={() => setShowing(true)}>Show the proof as a page</Button>
      </div>
      <details className="mt-3">
        <summary className="text-dim text-small">Check the stored data without restoring</summary>
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <Button disabled={busy} onClick={() => ipc.runCheck(plan.id, 5).catch(fail)}>
            Read back a 5% sample
          </Button>
          <Button disabled={busy} onClick={() => ipc.runCheck(plan.id, 100).catch(fail)}>
            Read everything back
          </Button>
          <span className="text-dim text-small">
            Also covers older snapshots. {state.lastCheck && `Last done ${when(state.lastCheck)}.`}
          </span>
        </div>
      </details>
      {showing && <ProofDialog id={plan.id} name={plan.name} onClose={() => setShowing(false)} />}
    </section>
  );
}

function ProofDialog({ id, name, onClose }: { id: string; name: string; onClose: () => void }) {
  const page = useQuery({ queryKey: ["proofPage", id], queryFn: () => query(ipc.proofReport(id)), gcTime: 0 });
  return (
    <Dialog open onClose={onClose} title="Proof for an insurer, a client or yourself" width={780}>
      {page.isPending && <Loading>Writing the page</Loading>}
      {page.isError && <Trouble fault={page.error} onRetry={() => page.refetch()} />}
      {page.data && <Sheet html={page.data} name={name} what="Backup proof" saved="It holds no password." />}
    </Dialog>
  );
}
