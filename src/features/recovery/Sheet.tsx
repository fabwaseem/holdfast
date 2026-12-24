// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { save } from "@tauri-apps/plugin-dialog";
import { useRef } from "react";
import { Button } from "@/components/ui/controls";
import { ipc } from "@/lib/ipc";
import { fail, useApp } from "@/lib/store";

/** A page such as the recovery sheet, with its print and save buttons. */
export function Sheet({
  html,
  name,
  onTaken,
  what = "Recovery sheet",
  saved = "Print it, or keep it somewhere other than this computer.",
}: {
  html: string;
  name: string;
  onTaken?: () => void;
  what?: string;
  saved?: string;
}) {
  const frame = useRef<HTMLIFrameElement>(null);
  const keep = async () => {
    try {
      const path = await save({
        title: `Save the ${what.toLowerCase()}`,
        defaultPath: `${what} ${name.replace(/[<>:"/\\|?*]/g, " ")}.html`,
        filters: [{ name: "Web page", extensions: ["html"] }],
      });
      if (!path) return;
      await ipc.saveRecoveryKit(html, path);
      useApp.getState().toast({
        tone: "plain",
        title: `${what} saved`,
        body: saved,
      });
      onTaken?.();
    } catch (e) {
      fail(e);
    }
  };
  return (
    <div className="flex flex-col gap-3">
      <div className="flex gap-2">
        <Button
          onClick={() => {
            frame.current?.contentWindow?.print();
            onTaken?.();
          }}
        >
          Print
        </Button>
        <Button onClick={keep}>Save as a file</Button>
      </div>
      <iframe
        ref={frame}
        title={what}
        // No scripts can run inside. Same origin and modals are what printing needs.
        sandbox="allow-same-origin allow-modals"
        srcDoc={html.replace("<body>", '<body style="padding:24px">')}
        className="h-[420px] w-full border border-line bg-[#fff]"
      />
    </div>
  );
}
