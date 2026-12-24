// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { AlertDialog } from "@base-ui/react/alert-dialog";
import { Dialog as BDialog } from "@base-ui/react/dialog";
import { XIcon } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import type { Fault } from "@/lib/ipc";
import { Button, cx } from "./controls";

const backdrop =
  "fixed inset-0 z-40 bg-shade transition-opacity duration-[140ms] data-ending-style:opacity-0 data-starting-style:opacity-0";
const popup =
  "pop -translate-x-1/2 fixed top-[12vh] left-1/2 z-40 flex max-h-[80vh] max-w-[calc(100vw-48px)] flex-col rounded-dialog border border-line bg-page shadow-float outline-none";

export function Dialog({
  open,
  onClose,
  title,
  children,
  footer,
  width = 520,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  children: ReactNode;
  footer?: ReactNode;
  width?: number;
}) {
  return (
    <BDialog.Root open={open} onOpenChange={(o) => !o && onClose()}>
      <BDialog.Portal>
        <BDialog.Backdrop className={backdrop} />
        <BDialog.Popup className={popup} style={{ width }}>
          <div className="flex items-start justify-between gap-4 pt-4 pr-3 pl-5">
            <BDialog.Title className="pt-0.5 text-title">{title}</BDialog.Title>
            {/* No tooltip: it would open on focus and take the first Esc. */}
            <BDialog.Close
              aria-label="Close"
              className="inline-flex size-[30px] shrink-0 items-center justify-center rounded-control text-dim hover:bg-hover hover:text-chalk"
            >
              <XIcon size={16} />
            </BDialog.Close>
          </div>
          <div className="min-h-0 flex-1 overflow-auto px-5 pt-2 pb-5">{children}</div>
          {footer && <div className="flex justify-end gap-2 border-line border-t px-5 py-3">{footer}</div>}
        </BDialog.Popup>
      </BDialog.Portal>
    </BDialog.Root>
  );
}

/** For things that can't be undone. Clicking outside does nothing. */
export function Confirm({
  open,
  onClose,
  onConfirm,
  title,
  children,
  action,
  busy,
  ready = true,
}: {
  open: boolean;
  onClose: () => void;
  onConfirm: () => void;
  title: string;
  children: ReactNode;
  action: string;
  busy?: boolean;
  ready?: boolean;
}) {
  return (
    <AlertDialog.Root open={open} onOpenChange={(o) => !o && onClose()}>
      <AlertDialog.Portal>
        <AlertDialog.Backdrop className={backdrop} />
        <AlertDialog.Popup className={popup} style={{ width: 480 }}>
          <AlertDialog.Title className="px-5 pt-5 text-title">{title}</AlertDialog.Title>
          <div className="min-h-0 overflow-auto px-5 pt-2 pb-5">{children}</div>
          <div className="flex justify-end gap-2 border-line border-t px-5 py-3">
            <AlertDialog.Close render={<Button />}>Cancel</AlertDialog.Close>
            <Button look="danger" busy={busy} disabled={!ready} onClick={onConfirm}>
              {action}
            </Button>
          </div>
        </AlertDialog.Popup>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}

export function Trouble({ fault, onRetry, className }: { fault: Fault; onRetry?: () => void; className?: string }) {
  return (
    <div role="alert" className={cx("flex items-start gap-4 border-port border-l-[3px] py-1 pl-3", className)}>
      <div className="selectable min-w-0 flex-1">
        <p className="font-semibold text-port">{fault.message}</p>
        <p>{fault.next}</p>
        {fault.detail && (
          <details className="mt-1 text-dim text-small">
            <summary>Technical detail</summary>
            <p className="break-words">{fault.detail}</p>
          </details>
        )}
      </div>
      {onRetry && <Button onClick={onRetry}>Try again</Button>}
    </div>
  );
}

export function Empty({ title, children, action }: { title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="flex max-w-[56ch] flex-col items-start gap-2 py-8">
      <h2 className="text-title">{title}</h2>
      {children && <div className="text-dim">{children}</div>}
      {action && <div className="mt-2 flex gap-2">{action}</div>}
    </div>
  );
}

/** Appears only when loading takes long enough to notice. */
export function Loading({ children }: { children: string }) {
  return (
    <p role="status" className="wait py-6 text-dim">
      {children}
    </p>
  );
}

export function Progress({ value, label }: { value: number | null; label: string }) {
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={value === null ? undefined : Math.round(value * 100)}
      className="h-[6px] w-full overflow-hidden rounded-full bg-sunk"
    >
      <div
        className={cx("h-full rounded-full bg-chalk", value === null && "drift")}
        style={value === null ? undefined : { width: `${value * 100}%` }}
      />
    </div>
  );
}
