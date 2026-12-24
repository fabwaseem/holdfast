// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useQuery } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { Button, Choice, fieldLook } from "@/components/ui/controls";
import { Dialog, Trouble } from "@/components/ui/feedback";
import { query } from "@/lib/data";
import { stamp } from "@/lib/format";
import { asFault, type Conflict, type Fault, ipc } from "@/lib/ipc";
import { slash } from "@/lib/os";
import { fail, type RestoreAsk, useApp } from "@/lib/store";

export function RestoreDialog({ ask }: { ask: RestoreAsk }) {
  const close = () => useApp.getState().askRestore(null);
  const [where, setWhere] = useState<"folder" | "original">("folder");
  const usual = useQuery({ queryKey: ["suggest"], queryFn: () => query(ipc.suggestFolders()) });
  const [picked, setFolder] = useState<string | null>(null);
  // A new folder on the desktop is easy to find and overwrites nothing.
  const desktop = usual.data?.find((s) => s.name === "Desktop")?.path;
  const folder = picked ?? (desktop ? `${desktop}${slash}Restored files` : "");
  const [conflict, setConflict] = useState<Conflict>("keepBoth");
  const [fault, setFault] = useState<Fault | null>(null);
  const [busy, setBusy] = useState(false);

  const browse = () =>
    open({ directory: true, title: "Restore to" })
      .then((p) => p && setFolder(p))
      .catch(fail);
  const start = async () => {
    setBusy(true);
    setFault(null);
    try {
      await ipc.runRestore(ask.planId, {
        ...ask.request,
        destination: where === "folder" ? folder.trim() : null,
        conflict,
      });
      close();
    } catch (e) {
      setFault(asFault(e));
      setBusy(false);
    }
  };
  const replacing = conflict === "replace";
  return (
    <Dialog
      open
      onClose={close}
      title={`Restore ${ask.what}`}
      footer={
        <>
          <Button onClick={close}>Cancel</Button>
          <Button
            look={replacing ? "danger" : "lamp"}
            busy={busy}
            disabled={where === "folder" && !folder.trim()}
            onClick={start}
          >
            {replacing ? "Restore and replace" : "Restore"}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-5">
        <p>As it was on {stamp(ask.time)}. The backup itself isn't changed.</p>
        <div className="flex flex-col gap-2">
          <h2 className="font-sans font-semibold">Where to</h2>
          <Choice
            label="Where to"
            value={where}
            onChange={setWhere}
            options={[
              { value: "folder", label: "A folder I choose" },
              { value: "original", label: "Where it was before" },
            ]}
          />
          {where === "folder" && (
            <div className="flex gap-2">
              <input
                aria-label="Folder to restore to"
                className={fieldLook}
                placeholder="D:\Restored"
                value={folder}
                spellCheck={false}
                onChange={(e) => setFolder(e.target.value)}
              />
              <Button onClick={browse}>Browse</Button>
            </div>
          )}
        </div>
        <div className="flex flex-col gap-2">
          <h2 className="font-sans font-semibold">If a file is already there</h2>
          <Choice
            label="If a file is already there"
            value={conflict}
            onChange={setConflict}
            options={[
              { value: "keepBoth", label: "Keep both" },
              { value: "skip", label: "Leave it alone" },
              { value: "replace", label: "Replace it" },
            ]}
          />
          <p className="text-dim text-small">
            {conflict === "keepBoth" && "The restored file gets a new name next to the one that's there."}
            {conflict === "skip" && "Files that are already there aren't restored."}
            {replacing && "The files there now are overwritten and can't be brought back unless they're in a backup."}
          </p>
        </div>
        {fault && <Trouble fault={fault} />}
      </div>
    </Dialog>
  );
}
