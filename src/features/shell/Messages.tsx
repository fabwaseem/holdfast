// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { XIcon } from "@phosphor-icons/react";
import { useEffect, useRef, useState } from "react";
import { Button, cx, IconButton, PathText } from "@/components/ui/controls";
import { many } from "@/lib/format";
import { type Toast, useApp } from "@/lib/store";

const SHOWN = 3;

/** Short news, in its own space under the page so it never covers anything. */
export function Messages() {
  const { toasts, dropToast, clearToasts } = useApp();
  const [held, setHeld] = useState({ pointer: false, focus: false });
  const box = useRef<HTMLElement>(null);
  // A dismissed message takes its focus along without telling, so look again.
  useEffect(() => {
    setHeld((h) => ({
      pointer: h.pointer && toasts.length > 0,
      focus: !!box.current?.contains(document.activeElement),
    }));
  }, [toasts]);
  const waiting = Math.max(toasts.length - SHOWN, 0);
  return (
    <section
      ref={box}
      aria-label="Messages"
      aria-live="polite"
      className="shrink-0 bg-ground"
      onPointerEnter={() => setHeld((h) => ({ ...h, pointer: true }))}
      onPointerLeave={() => setHeld((h) => ({ ...h, pointer: false }))}
      onFocus={() => setHeld((h) => ({ ...h, focus: true }))}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) setHeld((h) => ({ ...h, focus: false }));
      }}
    >
      {waiting > 0 && (
        <div className="flex items-center justify-between gap-3 border-line border-t py-1 pr-4 pl-6 text-small">
          <span className="text-dim">{many(waiting, "older message")} not shown</span>
          <Button look="bare" onClick={clearToasts}>
            Dismiss all
          </Button>
        </div>
      )}
      {toasts.slice(-SHOWN).map((t) => (
        <Message key={t.id} t={t} paused={held.pointer || held.focus} onDrop={() => dropToast(t.id)} />
      ))}
    </section>
  );
}

function Message({ t, paused, onDrop }: { t: Toast; paused: boolean; onDrop: () => void }) {
  const left = useRef(t.action ? 10_000 : 6_000);
  const drop = useRef(onDrop);
  drop.current = onDrop;
  const stays = t.tone === "trouble";
  useEffect(() => {
    if (stays || paused) return;
    const from = Date.now();
    const timer = setTimeout(() => drop.current(), left.current);
    return () => {
      clearTimeout(timer);
      // Never gone the moment the pointer leaves.
      left.current = Math.max(left.current - (Date.now() - from), 2_000);
    };
  }, [stays, paused]);
  return (
    <div
      data-message={t.tone}
      className={cx(
        "arrive flex items-center gap-3 border-t border-l-[3px] py-1.5 pr-4 pl-[21px]",
        stays ? "border-t-line border-l-port" : "border-t-line border-l-transparent",
      )}
    >
      <div className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-3">
        <p className={cx("max-w-full break-words font-semibold", stays && "text-port")}>{t.title}</p>
        {t.path && <PathText path={t.path} className="min-w-[200px] flex-1 text-small" />}
        {t.body && <p className={cx("min-w-0 break-words text-small", t.path && "basis-full")}>{t.body}</p>}
      </div>
      {t.action && (
        <Button
          onClick={() => {
            t.action?.run();
            onDrop();
          }}
        >
          {t.action.label}
        </Button>
      )}
      <IconButton label="Dismiss" onClick={onDrop}>
        <XIcon size={14} />
      </IconButton>
    </div>
  );
}
