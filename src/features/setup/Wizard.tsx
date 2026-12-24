// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { type UseQueryResult, useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { Button, Check, cx, Field, Switch } from "@/components/ui/controls";
import { Loading, Trouble } from "@/components/ui/feedback";
import { Sheet } from "@/features/recovery/Sheet";
import { query, usePlans, usePresets } from "@/lib/data";
import { bytes, folderName } from "@/lib/format";
import {
  asFault,
  type Draft,
  type Excludes,
  type Fault,
  ipc,
  type Place,
  type Schedule,
  type Strength,
  type Target,
} from "@/lib/ipc";
import { os } from "@/lib/os";
import { useApp } from "@/lib/store";
import { scheduleWord } from "@/lib/words";
import {
  ExcludesEditor,
  emptyPlace,
  FolderPicker,
  PlaceEditor,
  type PlaceValue,
  placeReady,
  ScheduleEditor,
  useEstimate,
} from "./parts";

const STEPS = ["What", "Where", "When", "Password"] as const;

export function Wizard() {
  const go = useApp((s) => s.go);
  const plans = usePlans();
  const presets = usePresets();
  const [step, setStep] = useState(0);
  const [sources, setSources] = useState<string[]>([]);
  const [name, setName] = useState("");
  const [ownExcludes, setExcludes] = useState<Excludes | null>(null);
  const [place, setPlace] = useState<PlaceValue>(emptyPlace);
  const [found, setFound] = useState<Place | null>(null);
  const [schedule, setSchedule] = useState<Schedule>({
    every: "day",
    atMinute: 780,
    weekday: 7,
    onConnect: true,
    catchUp: true,
  });
  const [battery, setBattery] = useState(true);
  // Only Windows says whether a connection has a data limit.
  const [metered, setMetered] = useState(os === "windows");
  const [fault, setFault] = useState<Fault | null>(null);
  const [busy, setBusy] = useState(false);

  const excludes = ownExcludes ?? {
    presets: presets.data?.filter((p) => p.onByDefault).map((p) => p.id) ?? [],
    patterns: [],
    skipOnlineOnly: false,
  };
  const taken = new Set(plans.data?.map((p) => p.plan.name));
  const first = folderName(sources[0] ?? "");
  const guess = sources.length > 1 ? `${first} and more` : first;
  const title = name.trim() || (taken.has(guess) ? `${guess} 2` : guess);
  const local = place.target.kind === "drive";
  const estimate = useEstimate(sources, excludes);

  const draft: Draft = {
    name: title.replaceAll(",", " "),
    sources,
    target: found?.target ?? place.target,
    schedule: { ...schedule, onConnect: local && schedule.onConnect },
    excludes,
    pauseOnBattery: battery,
    pauseOnMetered: metered,
  };

  // Held here so going back a step never swaps a password already on paper.
  const made = useQuery({
    queryKey: ["password"],
    queryFn: () => query(ipc.makePassword()),
    enabled: step === 3,
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 0,
  });
  const page = useRef<HTMLDivElement>(null);
  useEffect(() => {
    page.current?.scrollIntoView();
    if (step) page.current?.querySelector("h1")?.focus();
  }, [step]);

  const checkPlace = async () => {
    setBusy(true);
    setFault(null);
    try {
      setFound(await ipc.checkPlace(place.target, place.secret || null, sources));
      setStep(2);
    } catch (e) {
      setFault(asFault(e));
    }
    setBusy(false);
  };
  const need = estimate.data?.total.bytes ?? 0;
  const tight = found?.freeBytes != null && need > found.freeBytes;

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: Enter in a field presses Next
    <div
      ref={page}
      className="flex max-w-[720px] flex-col min-[1600px]:mx-auto min-[1600px]:pt-12 gap-6 px-6 pt-6 pb-10"
      onKeyDown={(e) => {
        if (e.key !== "Enter" || !(e.target instanceof HTMLInputElement) || e.target.form) return;
        e.currentTarget.querySelector<HTMLButtonElement>("[data-next]")?.click();
      }}
    >
      <Steps
        step={step}
        answers={[
          sources.map(folderName).join(", "),
          step > 1 ? placeWord(found?.target) : "",
          step > 2 ? scheduleWord(draft.schedule) : "",
          "",
        ]}
        onGo={(i) => !busy && setStep(i)}
      />
      {step === 0 && (
        <>
          <h1 tabIndex={-1} className="text-status outline-none">
            What should be safe?
          </h1>
          <FolderPicker suggest sources={sources} onChange={setSources} excludes={excludes} />
          <details>
            <summary className="w-fit rounded-control py-1 font-semibold">What gets left out</summary>
            <div className="pt-2 pl-4">
              <ExcludesEditor sources={sources} value={excludes} onChange={setExcludes} />
            </div>
          </details>
          <p className="max-w-[68ch] text-dim">
            Files that another program keeps locked, such as an open Outlook mailbox or a running database, can't be
            copied. Holdfast lists each one it had to leave out.
          </p>
          <Foot onNext={() => setStep(1)} ready={sources.length > 0} onBack={() => go({ at: "home" })} back="Cancel" />
        </>
      )}
      {step === 1 && (
        <>
          <h1 tabIndex={-1} className="text-status outline-none">
            Where should the copy live?
          </h1>
          <PlaceEditor
            value={place}
            sources={sources}
            folder={`Holdfast ${title.replace(/[<>:"/\\|?*]/g, " ")}`}
            onChange={(p) => {
              setPlace(p);
              setFault(null);
            }}
          />
          {fault && <Trouble fault={fault} />}
          <Foot
            onBack={() => setStep(0)}
            onNext={checkPlace}
            ready={placeReady(place)}
            busy={busy}
            next={busy ? "Checking the place" : "Next"}
          />
        </>
      )}
      {step === 2 && (
        <>
          <h1 tabIndex={-1} className="text-status outline-none">
            When should it run?
          </h1>
          {(found?.note || tight) && (
            <div className="border-lamp-ink border-l-[3px] pl-4">
              {tight && (
                <p className="font-semibold">
                  The first backup needs up to {bytes(need)}, but only {bytes(found?.freeBytes ?? 0)} is free there.
                </p>
              )}
              {found?.note && <p>{found.note}</p>}
            </div>
          )}
          <ScheduleEditor value={schedule} onChange={setSchedule} local={local} />
          <div className="flex flex-col gap-3">
            <Switch label="Wait while the computer runs on battery" checked={battery} onChange={setBattery} />
            {!local && os === "windows" && (
              <Switch label="Wait on connections with a data limit" checked={metered} onChange={setMetered} />
            )}
          </div>
          <Field
            className="max-w-[340px]"
            label="Name"
            placeholder={title}
            value={name}
            maxLength={80}
            onChange={(e) => setName(e.target.value)}
          />
          <Foot onBack={() => setStep(1)} onNext={() => setStep(3)} ready={!!title} />
        </>
      )}
      {step === 3 &&
        (found?.found === "backup" ? (
          <Adopt draft={draft} secret={place.secret || null} onBack={() => setStep(2)} />
        ) : (
          <NewPassword made={made} draft={draft} secret={place.secret || null} onBack={() => setStep(2)} />
        ))}
    </div>
  );
}

/** Each finished step shows its answer and leads back to it. */
function Steps({ step, answers, onGo }: { step: number; answers: string[]; onGo: (i: number) => void }) {
  return (
    <ol className="grid grid-cols-4 gap-3" aria-label="Steps">
      {STEPS.map((s, i) => (
        <li key={s} aria-current={i === step ? "step" : undefined} className="min-w-0">
          <button
            type="button"
            disabled={i >= step}
            title={i < step ? answers[i] : undefined}
            onClick={() => onGo(i)}
            className={cx(
              "flex h-[44px] w-full flex-col items-start rounded-t-control border-b-2 px-1 text-left enabled:active:bg-press enabled:hover:bg-hover",
              i === step ? "border-chalk" : i < step ? "border-land" : "border-line text-dim",
            )}
          >
            <span className={cx(i === step && "font-semibold")}>
              {i + 1}. {s}
            </span>
            <span className="w-full truncate text-dim text-small">{i < step ? answers[i] : ""}</span>
          </button>
        </li>
      ))}
    </ol>
  );
}

function placeWord(t: Target | undefined): string {
  if (!t) return "";
  if (t.kind === "drive") return `${folderName(t.path)} on ${t.path.slice(0, 2)}`;
  if (t.kind === "network") return folderName(t.path);
  return t.kind === "sftp" ? t.host : t.bucket;
}

function Foot({
  onBack,
  onNext,
  ready,
  busy,
  next = "Next",
  back = "Back",
}: {
  onBack: () => void;
  onNext: () => void;
  ready: boolean;
  busy?: boolean;
  next?: string;
  back?: string;
}) {
  return (
    <div className="flex gap-2 border-line border-t pt-4">
      <Button data-next look="lamp" disabled={!ready} busy={busy} onClick={onNext}>
        {next}
      </Button>
      <Button onClick={onBack} disabled={busy}>
        {back}
      </Button>
    </div>
  );
}

const strengthWord: Record<Strength, string> = {
  tooShort: "Use at least 10 characters.",
  weak: "Easy to guess. Add more words.",
  fair: "Fair. Another word would make it strong.",
  strong: "Strong.",
};

function useCreate(draft: Draft, secret: string | null) {
  const go = useApp((s) => s.go);
  const plans = usePlans();
  const [fault, setFault] = useState<Fault | null>(null);
  const [busy, setBusy] = useState(false);
  const create = async (password: string, confirmed: string, adopt: boolean) => {
    setBusy(true);
    setFault(null);
    try {
      const id = await ipc.createPlan({ draft, secret, password, confirmed, adopt });
      await plans.refetch();
      go({ at: "plan", id, page: "log" });
    } catch (e) {
      setFault(asFault(e));
      setBusy(false);
    }
  };
  return { create, busy, fault, clear: () => setFault(null) };
}

function NewPassword({
  made,
  draft,
  secret,
  onBack,
}: {
  made: UseQueryResult<string, Fault>;
  draft: Draft;
  secret: string | null;
  onBack: () => void;
}) {
  const [stage, setStage] = useState<"write" | "prove">("write");
  const [own, setOwn] = useState<string | null>(null);
  const strength = useQuery({
    queryKey: ["strength", own],
    queryFn: () => query(ipc.passwordStrength(own ?? "")),
    enabled: !!own,
    gcTime: 0,
  });
  const kit = useQuery({ queryKey: ["draftKit", draft], queryFn: () => query(ipc.draftKit(draft)), gcTime: 0 });
  const [typed, setTyped] = useState("");
  const [understood, setUnderstood] = useState(false);
  const { create, busy, fault, clear } = useCreate(draft, secret);
  const password = own ?? made.data ?? "";
  const usable = own === null ? !!made.data : !!strength.data && strength.data !== "tooShort";

  if (stage === "prove")
    return (
      <>
        <h1 tabIndex={-1} className="text-status outline-none">
          Now read it back
        </h1>
        <p className="max-w-[68ch]">
          Type the password from your sheet. This makes sure it was written down correctly. Nothing is created until it
          matches.
        </p>
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            if (understood && typed) void create(password, typed, false);
          }}
        >
          <Field
            autoFocus
            className="max-w-[420px]"
            label="Password from the sheet"
            value={typed}
            onChange={(e) => {
              setTyped(e.target.value);
              clear();
            }}
            onPaste={(e) => e.preventDefault()}
            hint="Pasting is switched off here on purpose."
          />
          <Check
            label="I understand that nobody can open this backup without the password, not even with this computer"
            checked={understood}
            onChange={setUnderstood}
          />
          {fault && <Trouble fault={fault} />}
          <div className="flex gap-2 border-line border-t pt-4">
            <Button type="submit" look="lamp" busy={busy} disabled={!typed || !understood}>
              {busy ? "Creating the backup" : "Create the backup"}
            </Button>
            <Button disabled={busy} onClick={() => setStage("write")}>
              Show the password again
            </Button>
          </div>
        </form>
      </>
    );

  return (
    <>
      <h1 tabIndex={-1} className="text-status outline-none">
        Write this password down
      </h1>
      <p className="max-w-[68ch]">
        The backup is encrypted before it leaves this computer. If the computer is lost, this password is the only way
        back in. Print the sheet and copy the password onto it by hand.
      </p>
      {own === null ? (
        <div className="flex items-center gap-4 border-line border-y py-4">
          <output
            aria-label="Password"
            className="selectable flex-1 break-all font-[Consolas,monospace] text-[22px] leading-[30px]"
          >
            {made.data ?? ""}
          </output>
          <Button onClick={() => made.refetch()}>Make another</Button>
          <Button onClick={() => setOwn("")}>Use my own</Button>
        </div>
      ) : (
        <div className="flex items-start gap-3 border-line border-y py-4">
          <Field
            autoFocus
            className="flex-1"
            label="Your password"
            value={own}
            onChange={(e) => setOwn(e.target.value)}
            hint={own && strength.data ? strengthWord[strength.data] : "Four or five unrelated words work well."}
          />
          <Button className="mt-[24px]" onClick={() => setOwn(null)}>
            Make one for me
          </Button>
        </div>
      )}
      {made.isError && <Trouble fault={made.error} />}
      {kit.isPending && <Loading>Making the sheet</Loading>}
      {kit.isError && <Trouble fault={kit.error} />}
      {kit.data && <Sheet html={kit.data} name={draft.name} />}
      <Foot onBack={onBack} onNext={() => setStage("prove")} ready={usable} next="I've written it down" />
    </>
  );
}

/** The chosen place already holds a backup. Carry on with it. */
function Adopt({ draft, secret, onBack }: { draft: Draft; secret: string | null; onBack: () => void }) {
  const [password, setPassword] = useState("");
  const { create, busy, fault, clear } = useCreate(draft, secret);
  return (
    <form
      className="flex flex-col gap-6"
      onSubmit={(e) => {
        e.preventDefault();
        if (password) void create(password, password, true);
      }}
    >
      <h1 tabIndex={-1} className="text-status outline-none">
        There's already a backup here
      </h1>
      <p className="max-w-[68ch]">
        Enter its password to add to it. Its older snapshots stay as they are and can be restored too. To start
        separately, go back and choose another folder.
      </p>
      <Field
        autoFocus
        type="password"
        className="max-w-[420px]"
        label="Password of the existing backup"
        value={password}
        onChange={(e) => {
          setPassword(e.target.value);
          clear();
        }}
      />
      {fault && <Trouble fault={fault} />}
      <div className="flex gap-2 border-line border-t pt-4">
        <Button type="submit" look="lamp" busy={busy} disabled={!password}>
          {busy ? "Opening the backup" : "Carry on with this backup"}
        </Button>
        <Button disabled={busy} onClick={onBack}>
          Back
        </Button>
      </div>
    </form>
  );
}

/** Recovery on a new computer: open a backup without setting anything up. */
export function OpenExisting() {
  const go = useApp((s) => s.go);
  const plans = usePlans();
  const [place, setPlace] = useState<PlaceValue>(emptyPlace);
  const [password, setPassword] = useState("");
  const [fault, setFault] = useState<Fault | null>(null);
  const [busy, setBusy] = useState(false);
  const start = async () => {
    setBusy(true);
    setFault(null);
    try {
      const p = await ipc.checkPlace(place.target, place.secret || null, []);
      if (p.found === "free") {
        setFault({
          kind: "notFound",
          message: "There's no backup in that folder.",
          next: "Pick the folder that has “config” and “data” in it.",
          detail: null,
        });
      } else {
        const id = await ipc.openExisting(p.target, place.secret || null, password);
        await plans.refetch();
        go({ at: "plan", id, page: "files" });
        return;
      }
    } catch (e) {
      setFault(asFault(e));
    }
    setBusy(false);
  };
  return (
    <form
      className="flex max-w-[720px] flex-col min-[1600px]:mx-auto min-[1600px]:pt-12 gap-6 px-6 pt-6 pb-10"
      onSubmit={(e) => {
        e.preventDefault();
        void start();
      }}
    >
      <div>
        <h1 tabIndex={-1} className="text-status outline-none">
          Open an existing backup
        </h1>
        <p className="mt-1 text-dim">
          Have the recovery sheet next to you. Opening a backup never changes it. Backups made with restic open too.
        </p>
      </div>
      <PlaceEditor value={place} onChange={setPlace} folder="Holdfast Documents" sources={[]} />
      <Field
        className="max-w-[420px]"
        label="Password from the sheet"
        value={password}
        onChange={(e) => setPassword(e.target.value)}
      />
      {fault && <Trouble fault={fault} />}
      <div className="flex gap-2 border-line border-t pt-4">
        <Button type="submit" look="lamp" busy={busy} disabled={!placeReady(place) || !password}>
          {busy ? "Opening the backup" : "Open the backup"}
        </Button>
        <Button disabled={busy} onClick={() => go({ at: "home" })}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
