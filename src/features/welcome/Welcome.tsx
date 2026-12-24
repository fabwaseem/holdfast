// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useState } from "react";
import { Button } from "@/components/ui/controls";
import { Lighthouse } from "@/features/coast/Coastline";
import { usePlans } from "@/lib/data";
import { ipc } from "@/lib/ipc";
import { fail, useApp } from "@/lib/store";

export function Welcome() {
  const go = useApp((s) => s.go);
  const plans = usePlans();
  const [busy, setBusy] = useState(false);
  const sample = async () => {
    setBusy(true);
    try {
      const id = await ipc.createSample();
      await plans.refetch();
      go({ at: "plan", id, page: "log" });
    } catch (e) {
      fail(e);
      setBusy(false);
    }
  };
  return (
    <div className="flex h-full flex-col">
      <div className="flex flex-1 flex-col justify-center px-10">
        <h1 className="max-w-[20ch] font-display text-[40px] leading-[46px]">
          Holdfast isn't looking after anything yet.
        </h1>
        <p className="mt-3 max-w-[56ch] text-[16px] leading-[24px]">
          Choose folders, a place and a time. Holdfast encrypts a copy, tests that it can be restored, and writes down
          exactly what happened each time.
        </p>
        <div className="mt-6 flex gap-2">
          <Button look="lamp" onClick={() => go({ at: "new", mode: "create" })}>
            Set up a backup
          </Button>
          <Button onClick={() => go({ at: "new", mode: "open" })}>Open an existing backup</Button>
        </div>
        <p className="mt-6 flex items-center gap-1 text-dim">
          Just looking?
          <Button look="bare" busy={busy} onClick={sample} className="underline underline-offset-2">
            {busy ? "Making three months of sample history" : "Try it with made-up files"}
          </Button>
        </p>
      </div>
      <svg
        viewBox="0 -14 460 92"
        preserveAspectRatio="xMaxYMax slice"
        className="h-[230px] w-full shrink-0"
        aria-hidden
      >
        <rect y="66" width="460" height="12" className="fill-sunk" />
        <path d="M250 66C300 66 318 50 356 50S420 45 460 43V66Z" className="fill-land" />
        <Lighthouse x={362} sea={66} level="attention" />
      </svg>
    </div>
  );
}
