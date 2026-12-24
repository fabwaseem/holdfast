// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { Lamp } from "@/components/Lamp";
import { Button, cx, Keys } from "@/components/ui/controls";
import { Empty, Loading, Trouble } from "@/components/ui/feedback";
import { Coastline } from "@/features/coast/Coastline";
import { ProofBar } from "@/features/recovery/Proof";
import { query, useHistory } from "@/lib/data";
import { bytes, clock, day, longDay, many, seconds, stamp } from "@/lib/format";
import { ipc, type PlanView, type Run } from "@/lib/ipc";
import { fail, useApp } from "@/lib/store";
import { type Advice, advice, headline, isNote, issueWord, logLine, proofWord, underline } from "@/lib/words";

export function LogPage({ view }: { view: PlanView }) {
  const { plan, health } = view;
  const { jobs, chosen, choose, go } = useApp();
  const job = jobs.find((j) => j.planId === plan.id && j.kind === "backup");
  const past = useHistory(plan.id);
  const snaps = past.data?.snapshots ?? [];

  return (
    <div className="mx-auto flex max-w-[1500px] flex-col gap-6 px-6 pt-6 pb-8 min-[1600px]:pt-12">
      <section aria-label="Status" className="flex items-start gap-4">
        <span className="pt-[9px]">
          <Lamp level={health.level} size={20} />
        </span>
        <div className="min-w-0 flex-1">
          <h1 className="text-status">{headline(view, job)}</h1>
          <p className="selectable mt-1 max-w-[72ch] text-dim">{underline(view)}</p>
          {!!view.state.lastGood && (
            <button
              type="button"
              onClick={() => go({ at: "plan", id: plan.id, page: "recovery" })}
              className="mt-3 flex max-w-full items-center gap-3 rounded-control text-left underline-offset-2 hover:underline"
            >
              <ProofBar view={view} className="w-[140px] shrink-0" />
              <span className="min-w-0">{proofWord(view)}</span>
            </button>
          )}
        </div>
        {plan.sources.length > 0 ? (
          <Keys keys="Ctrl B">
            <Button
              look={view.state.alarm ? "plain" : "lamp"}
              className="mt-1"
              disabled={!!job || view.targetHere === false}
              onClick={() => ipc.runBackup(plan.id).catch(fail)}
            >
              Back up now
            </Button>
          </Keys>
        ) : (
          <Button look="lamp" className="mt-1" onClick={() => go({ at: "plan", id: plan.id, page: "files" })}>
            Browse files
          </Button>
        )}
      </section>

      {advice(view).map((a) => (
        <AdviceNote key={a.concern} view={view} advice={a} busy={!!job} />
      ))}
      {!!past.data?.missing && <MissingNote planId={plan.id} missing={past.data.missing} />}

      {past.isError && <Trouble fault={past.error} onRetry={() => past.refetch()} />}
      {snaps.length > 0 && (
        <Coastline
          snaps={snaps}
          chosen={chosen[plan.id]}
          onChoose={(id) => choose(plan.id, id === snaps.at(-1)?.id ? undefined : id)}
          level={health.level}
          grow
        />
      )}
      <Entries planId={plan.id} chosenTime={snaps.find((s) => s.id === chosen[plan.id])?.time} />
    </div>
  );
}

function AdviceNote({ view, advice: a, busy }: { view: PlanView; advice: Advice; busy: boolean }) {
  const { go, choose } = useApp();
  const id = view.plan.id;
  const past = useHistory(id);
  const bad = a.concern === "alarm" || a.concern === "damaged" || a.concern === "trialFailed" || a.concern === "failed";
  const run = {
    trial: ["Test a restore", () => ipc.runTrial(id, false).catch(fail)],
    checkAll: ["Read everything back", () => ipc.runCheck(id, 100).catch(fail)],
    rescue: ["See the files", () => go({ at: "plan", id, page: "rescue" })],
    acceptUnusual: ["I made these changes", () => ipc.acceptUnusual(id).catch(fail)],
    compare: [
      "See what changed",
      () => {
        choose(id, past.data?.snapshots.at(-1)?.id);
        go({ at: "plan", id, page: "files" });
        useApp.setState({ comparing: id });
      },
    ],
  } as const;
  const first = a.action && run[a.action];
  const second = a.second && run[a.second];
  return (
    <section
      className={cx("flex items-start gap-4 border-l-[3px] py-0.5 pl-4", bad ? "border-port" : "border-lamp-ink")}
    >
      <div className="selectable min-w-0 flex-1">
        <p className={cx("font-semibold", bad && "text-port")}>{a.title}</p>
        <p className="max-w-[72ch]">{a.body}</p>
      </div>
      {second && <Button onClick={second[1]}>{second[0]}</Button>}
      {first && (
        <Button look={a.concern === "alarm" ? "lamp" : "plain"} onClick={first[1]} disabled={busy}>
          {first[0]}
        </Button>
      )}
    </section>
  );
}

function MissingNote({ planId, missing }: { planId: string; missing: number }) {
  const [busy, setBusy] = useState(false);
  const act = (f: Promise<void>) => {
    setBusy(true);
    f.catch(fail).finally(() => setBusy(false));
  };
  return (
    <section className="flex items-start gap-4 border-port border-l-[3px] py-0.5 pl-4">
      <div className="min-w-0 flex-1">
        <p className="font-semibold text-port">
          {missing} snapshots on record {missing === 1 ? "isn't" : "aren't"} at the backup location.
        </p>
        <p className="max-w-[72ch]">
          Someone may have deleted them, or the drive may have lost them. Clean-up is on hold so nothing else is
          removed.
        </p>
      </div>
      <Button busy={busy} onClick={() => act(ipc.acceptMissing(planId))}>
        I removed them
      </Button>
      <Button busy={busy} onClick={() => act(ipc.refreshHistory(planId))}>
        Look again
      </Button>
    </section>
  );
}

const PAGE = 100;

function Entries({ planId, chosenTime }: { planId: string; chosenTime: number | undefined }) {
  const log = useInfiniteQuery({
    queryKey: ["log", planId],
    queryFn: ({ pageParam }) => query(ipc.logEntries(planId, pageParam)),
    initialPageParam: null as number | null,
    getNextPageParam: (last) => (last.length < PAGE ? undefined : last.at(-1)?.id),
  });
  const runs = useMemo(() => log.data?.pages.flat().filter((r) => r.finished) ?? [], [log.data]);
  if (log.isError) return <Trouble fault={log.error} onRetry={() => log.refetch()} />;
  if (log.isPending) return <Loading>Opening the log</Loading>;
  if (!runs.length)
    return (
      <Empty title="The log is empty">
        Every backup, restore and check is written down here, including the ones that fail.
      </Empty>
    );
  return (
    <section aria-label="Log">
      <ol>
        {runs.map((r, i) => {
          const above = runs[i - 1];
          const newDay = !above || day(above.started) !== day(r.started);
          const isChosen = chosenTime !== undefined && r.kind === "backup" && r.summary.snapshot?.time === chosenTime;
          return <Entry key={r.id} run={r} newDay={newDay} chosen={isChosen} />;
        })}
      </ol>
      {log.hasNextPage && (
        <Button className="mt-4" busy={log.isFetchingNextPage} onClick={() => log.fetchNextPage()}>
          Show older entries
        </Button>
      )}
    </section>
  );
}

function hasMore(r: Run) {
  if (r.summary.error?.detail) return true;
  if (r.kind === "look") return false;
  if (r.outcome === "partial" || (r.kind === "restore" && r.summary.failedTotal)) return true;
  if (r.kind === "backup") return !!r.summary.notesTotal;
  if (r.kind === "trial") return !!r.summary.files?.length;
  return r.kind === "check" && !!r.summary.problems?.length;
}

function Entry({ run, newDay, chosen }: { run: Run; newDay: boolean; chosen: boolean }) {
  const [open, setOpen] = useState(false);
  const line = logLine(run);
  const more = hasMore(run);
  return (
    <li className={cx("grid grid-cols-[72px_1fr]", newDay ? "border-line border-t" : "")}>
      <span className="border-line border-r py-2 text-dim" title={longDay(run.started)}>
        {newDay ? day(run.started) : ""}
      </span>
      <div className={cx("min-w-0", chosen && "bg-hover")}>
        <div className="flex items-baseline gap-4 py-2 pl-4">
          <time className="w-[62px] shrink-0 text-dim tabular-nums">{clock(run.started)}</time>
          <div className="selectable min-w-0 flex-1">
            <span
              className={cx(
                "break-words",
                line.tone === "trouble" && "font-semibold text-port",
                line.tone === "attention" && "font-semibold",
                line.tone === "quiet" && "text-dim",
              )}
            >
              {line.text}
            </span>
            {line.more && <span className="block text-dim text-small">{line.more}</span>}
          </div>
          {more && (
            <button
              type="button"
              aria-expanded={open}
              onClick={() => setOpen(!open)}
              className="shrink-0 rounded-control px-1.5 text-dim text-small underline underline-offset-2 hover:text-chalk"
            >
              {open ? "Hide details" : "Details"}
            </button>
          )}
          <span className="w-[72px] shrink-0 pr-1 text-right text-dim text-small tabular-nums">
            {run.finished && run.outcome !== "cancelled" ? seconds((run.finished - run.started) / 1000) : ""}
          </span>
        </div>
        {open && <Details run={run} />}
      </div>
    </li>
  );
}

function Details({ run }: { run: Run }) {
  const issues = useQuery({ queryKey: ["issues", run.id], queryFn: () => query(ipc.logIssues(run.id)) });
  if (run.kind === "trial" && run.summary.files?.length)
    return (
      <ul className="selectable pb-3 pl-[94px] text-small">
        {run.summary.files.map((f) => (
          <li key={`${f.path}${f.snapshotTime}`} className="flex gap-4 py-0.5">
            <span className="min-w-0 flex-1 truncate" title={f.path}>
              {f.path}
            </span>
            <span className="shrink-0 text-dim">{bytes(f.size)}</span>
            <span className="shrink-0 text-dim">from {stamp(f.snapshotTime)}</span>
            <span className={cx("w-[150px] shrink-0", !f.ok && "text-port")}>
              {f.ok ? (f.matchesOriginal ? "Same as the original" : "Intact") : f.detail || "Wrong"}
            </span>
          </li>
        ))}
        {(run.summary.tested ?? 0) > run.summary.files.length && (
          <li className="py-0.5 text-dim">
            and {many((run.summary.tested ?? 0) - run.summary.files.length, "more file")}
            {(run.summary.failed ?? 0) <= 200 && " that passed"}
          </li>
        )}
      </ul>
    );
  const list = issues.data ?? [];
  const problems = run.kind === "check" ? (run.summary.problems ?? []) : [];
  const locked = list.some((i) => i.kind === "locked");
  const notes = list.filter((i) => isNote(i.kind)).length;
  return (
    <div className="selectable flex flex-col gap-2 pb-3 pl-[94px] text-small">
      {issues.isPending && <Loading>Reading the details</Loading>}
      {issues.isError && <Trouble fault={issues.error} />}
      {run.summary.error?.detail && <p className="break-words text-dim">{run.summary.error.detail}</p>}
      {locked && (
        <p className="max-w-[76ch]">
          Holdfast can't copy a file while another program keeps it locked. Close that program and back up again. If an
          older snapshot has the file, that copy is still there.
        </p>
      )}
      {problems.map((p) => (
        <p key={p} className="break-words">
          {p}
        </p>
      ))}
      {list.length > 0 && (
        <ul className="max-h-[320px] overflow-auto">
          {list.map((i) => (
            <li key={`${i.path}${i.kind}`} className="flex gap-4 py-0.5">
              <span className="min-w-0 flex-1 truncate" title={`${i.path}\n${i.detail}`}>
                {i.path}
              </span>
              <span className={cx("w-[220px] shrink-0", isNote(i.kind) ? "text-dim" : "")}>{issueWord[i.kind]}</span>
            </li>
          ))}
        </ul>
      )}
      {run.kind === "backup" && (run.summary.missedTotal ?? 0) > list.length - notes && (
        <p className="text-dim">Only the first {list.length} are listed.</p>
      )}
    </div>
  );
}
