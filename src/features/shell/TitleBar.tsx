// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { MagnifyingGlassIcon } from "@phosphor-icons/react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { cx } from "@/components/ui/controls";
import { keyWord, os } from "@/lib/os";
import { fail, useApp } from "@/lib/store";

const win = getCurrentWindow();

function Control({ label, d, onClick, close }: { label: string; d: string; onClick: () => void; close?: boolean }) {
  return (
    <button
      type="button"
      tabIndex={-1}
      aria-label={label}
      title={label}
      onClick={onClick}
      className={cx(
        "flex h-full w-[46px] items-center justify-center",
        close ? "hover:bg-port hover:text-page" : "hover:bg-hover",
      )}
    >
      <svg width="10" height="10" viewBox="0 0 10 10" className="fill-none stroke-current" aria-hidden>
        <path d={d} />
      </svg>
    </button>
  );
}

export function TitleBar() {
  const setOverlay = useApp((s) => s.setOverlay);
  const [big, setBig] = useState(false);
  useEffect(() => {
    const read = () => win.isMaximized().then(setBig).catch(fail);
    read();
    const stop = win.onResized(read);
    return () => void stop.then((f) => f());
  }, []);
  return (
    <header data-tauri-drag-region className="flex h-[40px] shrink-0 items-center">
      <div
        data-tauri-drag-region
        // macOS puts its own three buttons here.
        className={cx("w-[224px] shrink-0 font-display font-medium text-[16px]", os === "macos" ? "pl-[84px]" : "pl-4")}
      >
        Holdfast
      </div>
      <div data-tauri-drag-region className="flex flex-1 justify-center">
        <button
          type="button"
          onClick={() => setOverlay("palette")}
          className="flex h-[28px] w-[340px] items-center gap-2 rounded-control border border-edge bg-page px-2.5 text-dim hover:text-chalk"
        >
          <MagnifyingGlassIcon size={14} />
          <span className="flex-1 text-left">Find a file or command</span>
          <kbd className="font-sans text-small">{keyWord("Ctrl K")}</kbd>
        </button>
      </div>
      {os === "macos" ? (
        <div className="w-[138px]" data-tauri-drag-region />
      ) : (
        <div className="flex h-full self-start">
          <Control label="Minimise" d="M0 5.5H10" onClick={() => win.minimize().catch(fail)} />
          <Control
            label={big ? "Restore size" : "Maximise"}
            d={big ? "M2.5 2.5V.5H9.5V7.5H7.5M.5 2.5H7.5V9.5H.5Z" : "M.5.5H9.5V9.5H.5Z"}
            onClick={() => win.toggleMaximize().catch(fail)}
          />
          <Control label="Close" close d="M.5.5 9.5 9.5M9.5.5.5 9.5" onClick={() => win.close().catch(fail)} />
        </div>
      )}
    </header>
  );
}
