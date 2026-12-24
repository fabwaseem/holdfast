// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { XIcon } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { Button, Check, Choice, cx, Field, fieldLook, IconButton, Select, Switch } from "@/components/ui/controls";
import { Loading, Trouble } from "@/components/ui/feedback";
import { query, usePresets } from "@/lib/data";
import { bytes, folderName, many, minuteToTime, timeToMinute } from "@/lib/format";
import { asFault, type Every, type Excludes, type Fault, ipc, type Schedule, type Target } from "@/lib/ipc";
import { os, passwordStore } from "@/lib/os";
import { fail } from "@/lib/store";
import { weekday } from "@/lib/words";

/** Follows a value once it has been still for a moment. */
function useSettled<T>(value: T, ms: number): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const t = setTimeout(() => setV(value), ms);
    return () => clearTimeout(t);
  }, [value, ms]);
  return v;
}

export function useEstimate(sources: string[], excludes: Excludes) {
  const wanted = JSON.stringify([sources, excludes]);
  const settled = useSettled(wanted, 400);
  const [s, e] = JSON.parse(settled) as [string[], Excludes];
  const { data, error, isError, isFetching } = useQuery({
    queryKey: ["estimate", settled],
    queryFn: () => query(ipc.estimateSize(s, e)),
    enabled: s.length > 0,
    staleTime: 60_000,
  });
  // Numbers for an earlier choice would be wrong for this one.
  const current = settled === wanted;
  return { data: current ? data : undefined, error, isError: current && isError, isFetching: !current || isFetching };
}

export function FolderPicker({
  sources,
  onChange,
  excludes,
  suggest,
}: {
  sources: string[];
  onChange: (s: string[]) => void;
  excludes: Excludes;
  suggest?: boolean;
}) {
  const suggestions = useQuery({
    queryKey: ["suggest"],
    queryFn: () => query(ipc.suggestFolders()),
    enabled: !!suggest,
  });
  const estimate = useEstimate(sources, excludes);
  const [typed, setTyped] = useState("");
  const add = (paths: string[]) => onChange([...new Set([...sources, ...paths.map((p) => p.trim()).filter(Boolean)])]);
  const browse = () =>
    open({ directory: true, multiple: true, title: "Folders to back up" })
      .then((p) => p && add(p))
      .catch(fail);
  const size = (s: string) => estimate.data?.sources.find(([p]) => p === s)?.[1];
  // Cached answers arrive even when nobody asked here.
  const usual = (suggest && suggestions.data) || [];
  const rows = [
    ...usual,
    ...sources.filter((s) => !usual.some((u) => u.path === s)).map((path) => ({ name: "", path })),
  ];
  return (
    <div className="flex flex-col gap-3">
      {rows.length > 0 && (
        <ul className="border-line border-y">
          {rows.map(({ name, path }) => {
            const on = sources.includes(path);
            const label = name || folderName(path);
            const text = (
              <span className="flex min-w-0 flex-1 items-baseline gap-2" title={path}>
                <span className="shrink-0 font-semibold">{label}</span>
                <span className="truncate text-dim text-small">{path}</span>
              </span>
            );
            return (
              <li key={path} className="flex h-[36px] items-center gap-3 border-line not-first:border-t hover:bg-hover">
                {name ? (
                  // biome-ignore lint/a11y/noLabelWithoutControl: Check is the control
                  <label className="flex h-full min-w-0 flex-1 items-center gap-3 pl-1">
                    <Check
                      hidden
                      label={label}
                      checked={on}
                      onChange={() => onChange(on ? sources.filter((x) => x !== path) : [...sources, path])}
                    />
                    {text}
                  </label>
                ) : (
                  <span className="flex min-w-0 flex-1 items-center gap-3 pl-1">{text}</span>
                )}
                <span className="shrink-0 text-dim tabular-nums">
                  {on && (estimate.isFetching ? "Measuring" : size(path) ? bytes(size(path)?.bytes ?? 0) : "")}
                </span>
                {name ? (
                  <span className="w-[30px]" />
                ) : (
                  <IconButton
                    label={`Take ${label} off the list`}
                    onClick={() => onChange(sources.filter((x) => x !== path))}
                  >
                    <XIcon size={14} />
                  </IconButton>
                )}
              </li>
            );
          })}
        </ul>
      )}
      <form
        className="flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (typed.trim()) add([typed]);
          setTyped("");
        }}
      >
        <input
          aria-label="Folder path"
          className={fieldLook}
          placeholder={suggest ? "Another folder" : "Paste a folder path"}
          spellCheck={false}
          value={typed}
          onChange={(e) => setTyped(e.target.value)}
        />
        {typed.trim() ? <Button type="submit">Add</Button> : <Button onClick={browse}>Browse</Button>}
      </form>
      {estimate.isError && estimate.error && estimate.error.kind !== "cancelled" && <Trouble fault={estimate.error} />}
      {estimate.data && sources.length > 0 && !estimate.isFetching && (
        <p>
          {suggest ? "The first backup copies" : "These folders hold"} about {bytes(estimate.data.total.bytes)} in{" "}
          {many(estimate.data.total.files, "file")}.{suggest && " Later ones copy only what changed."}
          {estimate.data.unreadable > 0 &&
            ` ${many(estimate.data.unreadable, "folder")} couldn't be opened and may be left out.`}
        </p>
      )}
    </div>
  );
}

export function ExcludesEditor({
  sources,
  value,
  onChange,
}: {
  sources: string[];
  value: Excludes;
  onChange: (e: Excludes) => void;
}) {
  const presets = usePresets();
  const estimate = useEstimate(sources, value);
  const [text, setText] = useState(value.patterns.join("\n"));
  const saved = (id: string) => estimate.data?.presets.find(([p]) => p === id)?.[1];
  const online = estimate.data?.onlineOnly;
  return (
    <div className="flex flex-col gap-3">
      {presets.data?.map((p) => {
        const s = saved(p.id);
        return (
          <Check
            key={p.id}
            label={p.name}
            checked={value.presets.includes(p.id)}
            onChange={(on) =>
              onChange({ ...value, presets: on ? [...value.presets, p.id] : value.presets.filter((x) => x !== p.id) })
            }
          >
            <p className="text-dim text-small">
              {p.why}
              {!!s?.files && ` Here: ${bytes(s.bytes)}.`}
            </p>
          </Check>
        );
      })}
      {(!!online?.files || value.skipOnlineOnly) && (
        <Check
          label="Files that are only stored online"
          checked={value.skipOnlineOnly}
          onChange={(on) => onChange({ ...value, skipOnlineOnly: on })}
        >
          <p className="text-dim text-small">
            {{ windows: "OneDrive", macos: "iCloud Drive", linux: "Online drives" }[os]} and similar keep some files off
            this computer. Backing them up downloads them first
            {online?.files ? `, ${bytes(online.bytes)} here` : ""}. The log says how many were left out.
          </p>
        </Check>
      )}
      <label className="flex flex-col gap-1">
        <span className="font-medium">Also leave out</span>
        <textarea
          className={cx(fieldLook, "h-[72px] resize-y py-1.5")}
          spellCheck={false}
          placeholder={"*.log\nOld downloads"}
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            onChange({
              ...value,
              patterns: e.target.value
                .split("\n")
                .map((l) => l.trim())
                .filter(Boolean),
            });
          }}
        />
        <span className="text-dim text-small">One name or pattern on each line. * stands for anything.</span>
      </label>
    </div>
  );
}

export function ScheduleEditor({
  value,
  onChange,
  local,
}: {
  value: Schedule;
  onChange: (s: Schedule) => void;
  local: boolean;
}) {
  return (
    <div className="flex flex-col gap-4">
      <Choice<Every>
        label="How often"
        value={value.every}
        onChange={(every) => onChange({ ...value, every })}
        options={[
          { value: "hour", label: "Every hour" },
          { value: "day", label: "Every day" },
          { value: "week", label: "Every week" },
          { value: "manual", label: "Only when I start it" },
        ]}
      />
      {(value.every === "day" || value.every === "week") && (
        <div className="flex items-center gap-2">
          {value.every === "week" && (
            <>
              On
              <Select
                label="Day of the week"
                className="w-[130px]"
                value={String(value.weekday)}
                onChange={(d) => onChange({ ...value, weekday: Number(d) })}
                options={[1, 2, 3, 4, 5, 6, 7].map((d) => ({ value: String(d), label: weekday(d) }))}
              />
            </>
          )}
          <span>{value.every === "week" ? "at" : "At"}</span>
          <input
            type="time"
            aria-label="Time of day"
            className="h-[30px] w-[120px] rounded-control border border-edge bg-raised px-2.5"
            value={minuteToTime(value.atMinute)}
            onChange={(e) => {
              const m = timeToMinute(e.target.value);
              if (m !== null) onChange({ ...value, atMinute: m });
            }}
          />
        </div>
      )}
      {local && (
        <Switch
          label="Also when the drive is connected"
          checked={value.onConnect}
          onChange={(onConnect) => onChange({ ...value, onConnect })}
        />
      )}
      {value.every !== "manual" && (
        <Switch
          label="Catch up after a missed backup"
          hint="If the computer was off at the set time, the backup runs soon after it's back on."
          checked={value.catchUp}
          onChange={(catchUp) => onChange({ ...value, catchUp })}
        />
      )}
    </div>
  );
}

export type PlaceValue = { target: Target; secret: string; trusted: boolean };

export const emptyPlace: PlaceValue = {
  target: { kind: "drive", path: "", volumeSerial: null, volumeLabel: null },
  secret: "",
  trusted: false,
};

export function placeReady({ target: t, secret, trusted }: PlaceValue): boolean {
  switch (t.kind) {
    case "drive":
    case "network":
      return !!t.path.trim();
    case "sftp":
      return !!(t.host && t.user && t.fingerprint && trusted && (secret || t.keyFile));
    case "s3":
      return !!(t.endpoint && t.bucket && t.accessKey && secret);
  }
}

const blank: Record<Target["kind"], Target> = {
  drive: { kind: "drive", path: "", volumeSerial: null, volumeLabel: null },
  network: { kind: "network", path: "" },
  sftp: { kind: "sftp", host: "", port: 22, user: "", path: "holdfast", keyFile: null, fingerprint: "" },
  s3: { kind: "s3", endpoint: "", region: "us-east-1", bucket: "", prefix: "holdfast", accessKey: "" },
};

export function PlaceEditor({
  value,
  onChange,
  folder,
  sources,
}: {
  value: PlaceValue;
  onChange: (p: PlaceValue) => void;
  /** Name suggested for a new folder on a drive. */
  folder: string;
  sources: string[];
}) {
  const t = value.target;
  const set = (target: Target, more: Partial<PlaceValue> = {}) => onChange({ ...value, target, ...more });
  return (
    <div className="flex flex-col gap-4">
      <Choice<Target["kind"]>
        label="Kind of place"
        columns={2}
        value={t.kind}
        onChange={(k) => onChange({ target: blank[k], secret: "", trusted: false })}
        options={[
          { value: "drive", label: "A drive", hint: "USB or external, the simplest" },
          { value: "network", label: "A network folder", hint: "On a NAS or another computer" },
          { value: "sftp", label: "A server", hint: "Your own or rented, over SFTP" },
          { value: "s3", label: "Online storage", hint: "Backblaze B2 or other S3 storage" },
        ]}
      />
      {t.kind === "drive" && (
        <DrivePicker
          path={t.path}
          folder={folder}
          sources={sources}
          onPath={(path) => set({ ...blank.drive, path } as Target)}
        />
      )}
      {t.kind === "network" && (
        <PathField
          label="Folder on the network"
          placeholder={
            { windows: "\\\\nas\\backups\\study", macos: "/Volumes/backups/study", linux: "/mnt/nas/backups/study" }[os]
          }
          path={t.path}
          onPath={(path) => set({ kind: "network", path })}
        />
      )}
      {t.kind === "sftp" && <SftpFields value={value} target={t} set={set} />}
      {t.kind === "s3" && (
        <div className="grid grid-cols-2 gap-3">
          <Field
            className="col-span-2"
            label="Address"
            placeholder="https://s3.eu-central-1.amazonaws.com"
            value={t.endpoint}
            onChange={(e) => set({ ...t, endpoint: e.target.value.trim() })}
            hint="Backblaze B2, Cloudflare R2, Wasabi and MinIO work too. Use their S3 address."
          />
          <Field label="Bucket" value={t.bucket} onChange={(e) => set({ ...t, bucket: e.target.value.trim() })} />
          <Field
            label="Folder in the bucket"
            value={t.prefix}
            onChange={(e) => set({ ...t, prefix: e.target.value.trim() })}
          />
          <Field label="Region" value={t.region} onChange={(e) => set({ ...t, region: e.target.value.trim() })} />
          <Field
            label="Access key"
            value={t.accessKey}
            onChange={(e) => set({ ...t, accessKey: e.target.value.trim() })}
          />
          <Field
            className="col-span-2"
            type="password"
            label="Secret key"
            value={value.secret}
            onChange={(e) => onChange({ ...value, secret: e.target.value })}
            hint={`Kept in ${passwordStore}.`}
          />
        </div>
      )}
    </div>
  );
}

function PathField({
  label,
  placeholder,
  path,
  onPath,
}: {
  label: string;
  placeholder: string;
  path: string;
  onPath: (p: string) => void;
}) {
  return (
    <div className="flex items-end gap-2">
      <Field
        className="flex-1"
        label={label}
        placeholder={placeholder}
        value={path}
        onChange={(e) => onPath(e.target.value)}
      />
      <Button
        onClick={() =>
          open({ directory: true, title: "Where to keep the backup" })
            .then((p) => p && onPath(p))
            .catch(fail)
        }
      >
        Browse
      </Button>
    </div>
  );
}

function DrivePicker({
  path,
  onPath,
  folder,
  sources,
}: {
  path: string;
  onPath: (p: string) => void;
  folder: string;
  sources: string[];
}) {
  const volumes = useQuery({
    queryKey: ["volumes"],
    queryFn: () => query(ipc.listVolumes()),
    refetchInterval: 3_000,
    staleTime: 0,
  });
  const home = new Set(sources.map((s) => s.slice(0, 3).toLowerCase()));
  const drives = (volumes.data ?? [])
    .filter((v) => !v.network)
    .sort((a, b) => Number(b.removable) - Number(a.removable));
  const apart = drives.filter((v) => !home.has(v.root.toLowerCase()) && v.root[0]?.toUpperCase() !== "C");
  // With one obvious drive there's nothing to decide.
  const only = sources.length > 0 && apart.length === 1 ? apart[0]?.root : undefined;
  const [offered, setOffered] = useState(false);
  useEffect(() => {
    if (!only || offered) return;
    setOffered(true);
    if (!path) onPath(`${only}${folder}`);
  }, [only, offered, path, folder, onPath]);
  return (
    <div className="flex flex-col gap-3">
      {volumes.isPending && <Loading>Looking for drives</Loading>}
      {volumes.isError && <Trouble fault={volumes.error} />}
      {volumes.data && (
        <fieldset>
          <legend className="sr-only">Drive</legend>
          {drives.map((v) => (
            <label
              key={v.root}
              className="flex h-[36px] cursor-default items-center gap-3 border-line border-t px-1 last:border-b hover:bg-hover has-focus-visible:outline-2 has-focus-visible:outline-lamp-ink"
            >
              <input
                type="radio"
                name="drive"
                className="outline-none"
                checked={path.toLowerCase().startsWith(v.root.toLowerCase())}
                onChange={() => onPath(`${v.root}${folder}`)}
              />
              <span className="font-semibold">
                {v.label || "Drive"} ({v.root.slice(0, 2)})
              </span>
              <span className="flex-1 truncate text-dim">
                {home.has(v.root.toLowerCase()) ? "Your files are on this one" : v.removable ? "Removable" : ""}
              </span>
              <span className="text-dim tabular-nums">
                {bytes(v.free)} free of {bytes(v.total)}
              </span>
            </label>
          ))}
        </fieldset>
      )}
      {volumes.data && sources.length > 0 && !apart.length && (
        <p className="border-lamp-ink border-l-[3px] pl-3">
          No separate drive is connected. Plug one in and it appears here by itself.
        </p>
      )}
      <PathField
        label="Folder"
        placeholder={
          { windows: `E:\\${folder}`, macos: `/Volumes/Drive/${folder}`, linux: `/media/me/Drive/${folder}` }[os]
        }
        path={path}
        onPath={onPath}
      />
      <p className="text-dim text-small">
        {sources.length > 0
          ? "A new folder is made if there isn't one."
          : "Pick the folder that has “config” and “data” in it."}{" "}
        The drive is recognised even if its letter changes.
      </p>
    </div>
  );
}

function SftpFields({
  value,
  target: t,
  set,
}: {
  value: PlaceValue;
  target: Extract<Target, { kind: "sftp" }>;
  set: (t: Target, more?: Partial<PlaceValue>) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [fault, setFault] = useState<Fault | null>(null);
  // A different server means a different fingerprint.
  const server = (change: Partial<typeof t>) => set({ ...t, ...change, fingerprint: "" }, { trusted: false });
  const ask = async () => {
    setBusy(true);
    setFault(null);
    try {
      set({ ...t, fingerprint: await ipc.serverFingerprint(t.host, t.port) }, { trusted: false });
    } catch (e) {
      setFault(asFault(e));
    }
    setBusy(false);
  };
  return (
    <div className="flex flex-col gap-3">
      <div className="grid grid-cols-[1fr_90px] gap-3">
        <Field
          label="Server"
          placeholder="backup.example.com"
          value={t.host}
          onChange={(e) => server({ host: e.target.value.trim() })}
        />
        <Field
          label="Port"
          type="number"
          min={1}
          max={65535}
          value={t.port}
          onChange={(e) => server({ port: Number(e.target.value) || 22 })}
        />
        <Field label="User name" value={t.user} onChange={(e) => set({ ...t, user: e.target.value.trim() })} />
        <span />
        <Field
          className="col-span-2"
          label="Folder on the server"
          value={t.path}
          onChange={(e) => set({ ...t, path: e.target.value.trim() })}
        />
      </div>
      <div className="flex items-end gap-2">
        <Field
          className="flex-1"
          label="Key file, if you sign in with one"
          value={t.keyFile ?? ""}
          onChange={(e) => set({ ...t, keyFile: e.target.value || null })}
        />
        <Button
          onClick={() =>
            open({ title: "Private key" })
              .then((p) => p && set({ ...t, keyFile: p }))
              .catch(fail)
          }
        >
          Browse
        </Button>
      </div>
      <Field
        type="password"
        label={t.keyFile ? "Passphrase of the key, if it has one" : "Password for the server"}
        hint={`Kept in ${passwordStore}.`}
        value={value.secret}
        onChange={(e) => set(t, { secret: e.target.value })}
      />
      {fault && <Trouble fault={fault} />}
      {t.fingerprint ? (
        <div className="flex flex-col gap-2 border-line border-y py-3">
          <p>The server identifies itself with this fingerprint:</p>
          <p className="selectable break-all font-[Consolas,monospace]">{t.fingerprint}</p>
          <Check label="This is my server" checked={value.trusted} onChange={(trusted) => set(t, { trusted })}>
            <p className="text-dim text-small">
              Compare it with what your provider or server shows. If it ever changes, Holdfast stops and tells you.
            </p>
          </Check>
        </div>
      ) : (
        <Button className="self-start" busy={busy} disabled={!t.host} onClick={ask}>
          {busy ? "Asking the server" : "Check the server's identity"}
        </Button>
      )}
    </div>
  );
}
