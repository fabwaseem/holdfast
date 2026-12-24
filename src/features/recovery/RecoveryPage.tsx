// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Button, Field } from "@/components/ui/controls";
import { Loading, Trouble } from "@/components/ui/feedback";
import { query } from "@/lib/data";
import { when } from "@/lib/format";
import { asFault, type Fault, ipc, type PlanView } from "@/lib/ipc";
import { fail, useApp } from "@/lib/store";
import { Proof } from "./Proof";
import { Sheet } from "./Sheet";

export function RecoveryPage({ view }: { view: PlanView }) {
  const { plan, state } = view;
  const kit = useQuery({ queryKey: ["kit", plan.id, view.place], queryFn: () => query(ipc.recoveryKit(plan.id)) });
  return (
    <div className="flex max-w-[760px] flex-col min-[1600px]:mx-auto gap-8 px-6 pt-6 pb-10">
      <Proof view={view} />
      <section>
        <h2 className="text-title">If this computer is gone, this sheet gets your files back</h2>
        <p className="mt-1 mb-3 max-w-[68ch] text-dim">
          It has everything except the password. Write that in by hand, and keep the sheet away from the computer.
        </p>
        {kit.isPending && <Loading>Making the sheet</Loading>}
        {kit.isError && <Trouble fault={kit.error} onRetry={() => kit.refetch()} />}
        {kit.data && <Sheet html={kit.data} name={plan.name} />}
      </section>
      <PasswordCheck planId={plan.id} checked={state.passwordChecked} />
    </div>
  );
}

function PasswordCheck({ planId, checked }: { planId: string; checked: number | null }) {
  const [typed, setTyped] = useState("");
  const [fault, setFault] = useState<Fault | null>(null);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);
  const check = async () => {
    setBusy(true);
    setFault(null);
    try {
      await ipc.checkPassword(planId, typed);
      setTyped("");
      useApp.getState().toast({ tone: "plain", title: "That's the right password" });
    } catch (e) {
      setFault(asFault(e));
    }
    setBusy(false);
  };
  return (
    <section>
      <h2 className="text-title">Do you still have the password?</h2>
      <p className="mt-1 mb-3 text-dim">
        {checked ? `Last checked ${when(checked)}. ` : ""}Type it from your sheet to be sure it's readable.
      </p>
      <form
        className="flex max-w-[480px] items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void check();
        }}
      >
        <Field className="flex-1" label="Password" value={typed} onChange={(e) => setTyped(e.target.value)} />
        <Button type="submit" busy={busy} disabled={!typed.trim()}>
          Check it
        </Button>
      </form>
      {fault && <Trouble className="mt-3" fault={fault} />}
      <div className="mt-3">
        {saved ? (
          <p className="flex items-center gap-3">
            <span className="selectable font-[Consolas,monospace] text-[16px]">{saved}</span>
            <Button look="bare" onClick={() => setSaved(null)}>
              Hide
            </Button>
          </p>
        ) : (
          <Button look="bare" className="-ml-3" onClick={() => ipc.savedPassword(planId).then(setSaved).catch(fail)}>
            I lost the sheet. Show the password
          </Button>
        )}
      </div>
    </section>
  );
}
