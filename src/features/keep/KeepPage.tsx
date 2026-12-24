// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useRef, useState } from "react";
import { Button, Check, cx } from "@/components/ui/controls";
import { Confirm, Empty, Loading, Trouble } from "@/components/ui/feedback";
import { query, useHistory } from "@/lib/data";
import { bytes, day, many, stamp } from "@/lib/format";
import { ipc, type KeepRules, type PlanView } from "@/lib/ipc";
import { fail, useApp } from "@/lib/store";
import { fewLeft, keepWord } from "@/lib/words";

const RULES: { key: keyof KeepRules; before: string; after: string }[] = [
  { key: "last", before: "The newest", after: "snapshots, whatever their date" },
  { key: "daily", before: "One a day for", after: "days" },
  { key: "weekly", before: "One a week for", after: "weeks" },
  { key: "monthly", before: "One a month for", after: "months" },
  { key: "yearly", before: "One a year for", after: "years" },
];

export function KeepPage({ view }: { view: PlanView }) {
  const { plan, state } = view;
  const [rules, setRules] = useState(plan.keep);
  const [asking, setAsking] = useState(false);
  const [sure, setSure] = useState(false);
  const [busy, setBusy] = useState(false);
  const past = useHistory(plan.id);
  const jobs = useApp((s) => s.jobs);
  const stampOf = past.data?.snapshots.length;
  const preview = useQuery({
    queryKey: ["keep", plan.id, rules, stampOf, past.dataUpdatedAt],
    queryFn: () => query(ipc.previewKeep(plan.id, rules)),
    placeholderData: keepPreviousData,
  });
  const list = preview.data ?? [];
  const going = list.filter((v) => !v.keep);
  const few = preview.isPlaceholderData ? null : fewLeft(list);
  // Agreed for exactly these rules and this result, so any change asks again.
  const [agreed, setAgreed] = useState("");
  const terms = JSON.stringify([rules, going.map((v) => v.id)]);
  const estimate = useQuery({
    queryKey: ["cleanEstimate", plan.id, rules, stampOf],
    queryFn: () => query(ipc.estimateClean(plan.id, rules)),
    enabled: asking,
    gcTime: 0,
  });
  const changed = JSON.stringify(rules) !== JSON.stringify(plan.keep);
  const held = state.unusual || state.damaged || !!past.data?.missing;
  const box = useRef<HTMLElement>(null);
  const rows = useVirtualizer({
    count: list.length,
    getScrollElement: () => box.current,
    estimateSize: () => 32,
    overscan: 12,
  });

  const save = () =>
    ipc
      .updatePlan({ ...plan, keep: rules })
      .then(() => useApp.getState().toast({ tone: "plain", title: "Keep rules saved", body: "Nothing was removed." }))
      .catch(fail);
  const remove = async () => {
    setBusy(true);
    try {
      if (changed) await ipc.updatePlan({ ...plan, keep: rules });
      await ipc.cleanUp(
        plan.id,
        rules,
        going.map((v) => v.id),
      );
      setAsking(false);
    } catch (e) {
      // The message is under the page, so the question makes way for it.
      setAsking(false);
      fail(e);
    }
    setBusy(false);
  };

  return (
    <div className="flex h-full flex-col overflow-y-auto px-6 pt-6">
      <h1 className="text-title">Which snapshots are worth keeping?</h1>
      <p className="mt-1 max-w-[72ch] text-dim">
        Snapshots share what they have in common, so old ones cost little. Nothing is ever removed unless you press the
        button and confirm the list.
      </p>
      <div className="mt-4 flex flex-col gap-2">
        {RULES.map((r) => (
          <label key={r.key} className="flex items-center gap-2">
            <span className="w-[130px]">{r.before}</span>
            <input
              type="number"
              min={r.key === "last" ? 1 : 0}
              max={999}
              className="h-[30px] w-[72px] rounded-control border border-edge bg-raised px-2 text-right tabular-nums"
              value={rules[r.key]}
              onChange={(e) =>
                setRules({
                  ...rules,
                  [r.key]: Math.min(Math.max(Math.floor(Number(e.target.value)) || 0, r.key === "last" ? 1 : 0), 999),
                })
              }
            />
            <span>{r.after}</span>
          </label>
        ))}
      </div>
      {few && !held && (
        <section className="mt-5 shrink-0 border-lamp-ink border-l-[3px] py-0.5 pl-4" aria-live="polite">
          <h2 className="font-semibold">{few.title}</h2>
          <p className="mb-2 max-w-[72ch]">{few.body}</p>
          <Check label={few.accept} checked={agreed === terms} onChange={(on) => setAgreed(on ? terms : "")} />
        </section>
      )}
      <div className="mt-5 flex shrink-0 items-center gap-3 border-line border-b pb-3">
        <p className="flex-1 font-semibold" aria-live="polite">
          {preview.data &&
            (going.length
              ? `Keeps ${list.length - going.length}, would remove ${many(going.length, "snapshot")}`
              : `Keeps all ${many(list.length, "snapshot")}`)}
        </p>
        {changed && <Button onClick={() => setRules(plan.keep)}>Undo changes</Button>}
        <Button onClick={save} disabled={!changed}>
          Save rules
        </Button>
        <Button
          look="danger"
          disabled={
            !going.length ||
            !!held ||
            preview.isPlaceholderData ||
            (!!few && agreed !== terms) ||
            jobs.some((j) => j.planId === plan.id && j.kind === "clean")
          }
          onClick={() => {
            setSure(false);
            setAsking(true);
          }}
        >
          {going.length ? `Remove ${many(going.length, "snapshot")}` : "Nothing to remove"}
        </Button>
      </div>
      {held && (
        <p className="py-2 font-semibold">
          Removing is on hold while this backup has an open warning. The Log page says why.
        </p>
      )}
      {preview.isPending && <Loading>Working out what the rules keep</Loading>}
      {preview.isError && <Trouble className="mt-4" fault={preview.error} onRetry={() => preview.refetch()} />}
      {preview.data?.length === 0 && (
        <Empty title="No snapshots yet">After the first backup you'll see here what these rules keep.</Empty>
      )}
      <section
        ref={box}
        aria-label="Snapshots"
        // biome-ignore lint/a11y/noNoninteractiveTabindex: lets the keyboard scroll it
        tabIndex={0}
        className="outline-offset-[-2px] min-h-[132px] flex-1 overflow-auto"
      >
        <ul className="relative" style={{ height: rows.getTotalSize() }}>
          {rows.getVirtualItems().map((v) => {
            const s = list[v.index];
            if (!s) return null;
            return (
              <li
                key={s.id}
                className={cx(
                  "absolute inset-x-0 top-0 grid h-[32px] grid-cols-[170px_90px_1fr] items-center border-line border-b",
                  !s.keep && "text-dim",
                )}
                style={{ transform: `translateY(${v.start}px)` }}
              >
                <span className={cx("tabular-nums", !s.keep && "line-through")}>{stamp(s.time)}</span>
                <span className={cx(!s.keep && "font-semibold")}>{s.keep ? "Keep" : "Remove"}</span>
                <span className="truncate text-dim">{s.reasons.map((r) => keepWord[r] ?? r).join(", ")}</span>
              </li>
            );
          })}
        </ul>
      </section>
      <Confirm
        open={asking}
        onClose={() => setAsking(false)}
        onConfirm={remove}
        busy={busy}
        ready={sure}
        title={`Remove ${many(going.length, "snapshot")} for good?`}
        action={`Remove ${many(going.length, "snapshot")}`}
      >
        <p>
          {going.length > 1
            ? day(going.at(-1)?.time ?? 0) === day(going[0]?.time ?? 0)
              ? `They're all from ${day(going[0]?.time ?? 0)}. `
              : `They're from ${day(going.at(-1)?.time ?? 0)} to ${day(going[0]?.time ?? 0)}. `
            : going[0] && `It's from ${stamp(going[0].time)}. `}
          Files that exist only in {going.length === 1 ? "it" : "them"} are gone afterwards. Everything in the snapshots
          you keep stays.
        </p>
        <p className="mt-2 text-dim">
          {estimate.isPending && "Working out how much space this frees."}
          {estimate.data &&
            `Frees about ${bytes(estimate.data.freedBytes)} of ${bytes(estimate.data.storedBytes)}. The space comes back a day or more later, with the next backup.`}
          {estimate.isError && `${estimate.error.message} ${estimate.error.next}`}
        </p>
        <div className="mt-4">
          <Check label="I don't need these snapshots any more" checked={sure} onChange={setSure} />
        </div>
      </Confirm>
    </div>
  );
}
