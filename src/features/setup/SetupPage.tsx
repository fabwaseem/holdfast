// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { type ReactNode, useState } from "react";
import { Button, Field, Select, Switch } from "@/components/ui/controls";
import { Dialog, Trouble } from "@/components/ui/feedback";
import { usePlans } from "@/lib/data";
import { asFault, type Fault, ipc, type Plan, type PlanView } from "@/lib/ipc";
import { os } from "@/lib/os";
import { fail, useApp } from "@/lib/store";
import {
  ExcludesEditor,
  emptyPlace,
  FolderPicker,
  PlaceEditor,
  type PlaceValue,
  placeReady,
  ScheduleEditor,
} from "./parts";

export function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="grid grid-cols-[150px_minmax(0,1fr)] gap-6 border-line border-t py-5">
      <h2 className="font-sans font-semibold">{title}</h2>
      <div className="flex min-w-0 flex-col items-stretch gap-3">{children}</div>
    </section>
  );
}

export function SetupPage({ view }: { view: PlanView }) {
  const [plan, setPlan] = useState<Plan>(view.plan);
  const [fault, setFault] = useState<Fault | null>(null);
  const [busy, setBusy] = useState(false);
  const [moving, setMoving] = useState(false);
  const plans = usePlans();
  const { go, toast } = useApp();
  const set = (c: Partial<Plan>) => setPlan({ ...plan, ...c });
  const now = { ...view.plan, target: plan.target, keep: plan.keep };
  const changed = JSON.stringify(plan) !== JSON.stringify(now);

  const save = async () => {
    setBusy(true);
    setFault(null);
    try {
      await ipc.updatePlan({ ...plan, keep: view.plan.keep });
      toast({ tone: "plain", title: "Changes saved", body: "They count from the next backup on." });
    } catch (e) {
      setFault(asFault(e));
    }
    setBusy(false);
  };
  const remove = async () => {
    try {
      await ipc.removePlan(plan.id);
      await plans.refetch();
      go({ at: "home" });
      toast({
        tone: "plain",
        title: `“${plan.name}” is off the list`,
        body: "The backed-up files are still where they were.",
        action: {
          label: "Undo",
          run: () =>
            void ipc
              .undoRemovePlan(plan.id)
              .then(() => plans.refetch())
              .then(() => go({ at: "plan", id: plan.id, page: "log" }))
              .catch(fail),
        },
      });
    } catch (e) {
      fail(e);
    }
  };

  return (
    <div className="flex h-full flex-col">
      <div className="min-h-0 flex-1 overflow-auto px-6 pt-4 pb-8">
        <div className="max-w-[860px] min-[1600px]:mx-auto">
          <Section title="Name">
            <Field
              className="max-w-[340px]"
              label="Shown in the list"
              value={plan.name}
              maxLength={80}
              onChange={(e) => set({ name: e.target.value.replaceAll(",", "") })}
            />
          </Section>
          <Section title="What">
            <FolderPicker sources={plan.sources} onChange={(sources) => set({ sources })} excludes={plan.excludes} />
            <p className="max-w-[68ch] text-dim text-small">
              {os === "windows"
                ? "Files that another program keeps locked can't be copied. Windows shadow copies, which would get around that, need administrator rights and aren't supported yet."
                : "Files are copied as they are at that moment. One that a program changes while it is being read may hold a mix of old and new, and the log marks it. Close mail programs and databases first."}{" "}
              The log lists every file that was left out.
            </p>
          </Section>
          <Section title="Left out">
            <ExcludesEditor sources={plan.sources} value={plan.excludes} onChange={(excludes) => set({ excludes })} />
          </Section>
          <Section title="When">
            <ScheduleEditor
              value={plan.schedule}
              onChange={(schedule) => set({ schedule })}
              local={plan.target.kind === "drive"}
            />
            <Switch
              label="Wait while the computer runs on battery"
              checked={plan.pauseOnBattery}
              onChange={(pauseOnBattery) => set({ pauseOnBattery })}
            />
            {plan.target.kind !== "drive" && os === "windows" && (
              <Switch
                label="Wait on connections with a data limit"
                checked={plan.pauseOnMetered}
                onChange={(pauseOnMetered) => set({ pauseOnMetered })}
              />
            )}
          </Section>
          <Section title="Restore tests">
            <div className="flex items-center gap-2">
              <span>Restore some files and compare them</span>
              <Select
                label="How often to test a restore"
                className="w-[170px]"
                value={String(plan.trialEveryDays)}
                onChange={(v) => set({ trialEveryDays: Number(v) })}
                options={[
                  { value: "1", label: "every day" },
                  { value: "7", label: "every week" },
                  { value: "30", label: "every month" },
                  { value: "0", label: "only when I ask" },
                ]}
              />
            </div>
          </Section>
          <Section title="Where">
            <p className="selectable break-all">{view.place}</p>
            <div className="flex gap-2">
              {(plan.target.kind === "drive" || plan.target.kind === "network") && (
                <Button onClick={() => ipc.openFolder({ kind: "place", id: plan.id }).catch(fail)}>
                  Open the folder
                </Button>
              )}
              <Button onClick={() => setMoving(true)}>
                {plan.target.kind === "s3" || plan.target.kind === "sftp" ? "Change address or sign-in" : "I moved it"}
              </Button>
            </div>
          </Section>
          <Section title="Stop using it">
            <p className="max-w-[68ch]">
              Takes this backup off the list and stops its schedule. The backed-up files stay where they are, and you
              can open them again with the password.
            </p>
            <Button className="self-start" onClick={remove}>
              Take off the list
            </Button>
          </Section>
        </div>
      </div>
      {(changed || fault) && (
        <div className="flex shrink-0 items-center gap-2 border-line border-t bg-ground px-6 py-3">
          <div className="flex-1">{fault ? <Trouble fault={fault} /> : "You have changes that aren't saved."}</div>
          <Button disabled={busy} onClick={() => setPlan(view.plan)}>
            Undo changes
          </Button>
          <Button look="lamp" busy={busy} onClick={save}>
            Save changes
          </Button>
        </div>
      )}
      {moving && <MoveDialog plan={view.plan} onClose={() => setMoving(false)} onMoved={(target) => set({ target })} />}
    </div>
  );
}

function MoveDialog({
  plan,
  onClose,
  onMoved,
}: {
  plan: Plan;
  onClose: () => void;
  onMoved: (t: Plan["target"]) => void;
}) {
  const [place, setPlace] = useState<PlaceValue>({ ...emptyPlace, target: plan.target, trusted: true });
  const [fault, setFault] = useState<Fault | null>(null);
  const [busy, setBusy] = useState(false);
  const move = async () => {
    setBusy(true);
    setFault(null);
    try {
      await ipc.movePlan(plan.id, place.target, place.secret || null);
      onMoved(place.target);
      useApp
        .getState()
        .toast({ tone: "plain", title: "Found it", body: "It's the same backup. Its history carries on." });
      onClose();
    } catch (e) {
      setFault(asFault(e));
      setBusy(false);
    }
  };
  // An empty sign-in field keeps the one already stored.
  const ready = placeReady({ ...place, secret: place.secret || "stored" });
  return (
    <Dialog
      open
      onClose={onClose}
      width={660}
      title="Where is the backup now?"
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button look="lamp" busy={busy} disabled={!ready} onClick={move}>
            Use this place
          </Button>
        </>
      }
    >
      <p className="mb-4 text-dim">
        This doesn't copy anything. Move the folder yourself first, then point Holdfast at it. It checks that it's the
        same backup.
      </p>
      <PlaceEditor value={place} onChange={setPlace} folder={`Holdfast ${plan.name}`} sources={[]} />
      {fault && <Trouble className="mt-4" fault={fault} />}
    </Dialog>
  );
}
