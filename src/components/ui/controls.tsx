// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Checkbox as BCheckbox } from "@base-ui/react/checkbox";
import { Select as BSelect } from "@base-ui/react/select";
import { Switch as BSwitch } from "@base-ui/react/switch";
import { Tooltip } from "@base-ui/react/tooltip";
import { CaretDownIcon, CheckIcon, MinusIcon } from "@phosphor-icons/react";
import { type ComponentProps, type ReactElement, type ReactNode, useId } from "react";
import { keyWord, os } from "@/lib/os";

export const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(" ");

type ButtonProps = ComponentProps<"button"> & { look?: "lamp" | "plain" | "bare" | "danger"; busy?: boolean };

const looks = {
  lamp: "bg-lamp text-lamp-text font-semibold enabled:hover:bg-lamp-hover enabled:active:bg-lamp-press",
  plain: "border border-edge text-chalk enabled:hover:bg-hover enabled:active:bg-press",
  bare: "text-chalk enabled:hover:bg-hover enabled:active:bg-press",
  danger: "border border-port text-port font-semibold enabled:hover:bg-hover enabled:active:bg-press",
};

export function Button({ look = "plain", busy, className, children, disabled, ...rest }: ButtonProps) {
  return (
    <button
      type="button"
      {...rest}
      disabled={disabled || busy}
      aria-busy={busy || undefined}
      className={cx(
        "inline-flex h-[30px] shrink-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-control px-3 transition-colors duration-[120ms] disabled:opacity-50",
        looks[look],
        className,
      )}
    >
      {busy && (
        <svg width="12" height="12" viewBox="0 0 12 12" className="turn -ml-0.5" aria-hidden>
          <path d="M6 1a5 5 0 1 1-5 5" className="fill-none stroke-current" strokeWidth="2" />
        </svg>
      )}
      {children}
    </button>
  );
}

export function IconButton({ label, className, children, ...rest }: ComponentProps<"button"> & { label: string }) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger
        {...rest}
        type="button"
        aria-label={label}
        className={cx(
          "inline-flex size-[30px] shrink-0 items-center justify-center rounded-control text-dim transition-colors duration-[120ms] enabled:active:bg-press enabled:hover:bg-hover enabled:hover:text-chalk disabled:opacity-50",
          className,
        )}
      >
        {children}
      </Tooltip.Trigger>
      <TipText>{label}</TipText>
    </Tooltip.Root>
  );
}

function TipText({ children, side = "bottom" }: { children: ReactNode; side?: "bottom" | "right" }) {
  return (
    <Tooltip.Portal>
      <Tooltip.Positioner side={side} sideOffset={6} className="z-50">
        <Tooltip.Popup className="pop rounded-control bg-chalk px-2 py-1 text-page text-small max-w-[min(640px,calc(100vw-32px))] [overflow-wrap:anywhere]">
          {children}
        </Tooltip.Popup>
      </Tooltip.Positioner>
    </Tooltip.Portal>
  );
}

/** A path on one line. Too long, it loses its middle and keeps its end. */
export function PathText({ path, className }: { path: string; className?: string }) {
  const cut = Math.max(path.replace(/[\\/]+$/, "").search(/[\\/][^\\/]*$/), 0);
  return (
    <Tooltip.Root>
      <Tooltip.Trigger
        render={
          // biome-ignore lint/a11y/noNoninteractiveTabindex: the keyboard needs a way to the full path
          <span tabIndex={0} />
        }
        className={cx("flex min-w-0 whitespace-pre rounded-control", className)}
      >
        <span className="min-w-[4ch] truncate">{path.slice(0, cut)}</span>
        <span className="max-w-[75%] shrink-0 truncate">{path.slice(cut)}</span>
      </Tooltip.Trigger>
      <TipText>{path}</TipText>
    </Tooltip.Root>
  );
}

/** Shows the shortcut of the button inside it. */
export function Keys({
  keys,
  children,
  side,
}: {
  keys: string;
  children: ReactElement<Record<string, unknown>>;
  side?: "right";
}) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger
        render={children}
        aria-keyshortcuts={keys.replace("Ctrl ", os === "macos" ? "Meta+" : "Control+")}
      />
      <TipText side={side}>{keyWord(keys)}</TipText>
    </Tooltip.Root>
  );
}

export const fieldLook =
  "h-[30px] w-full min-w-0 rounded-control border border-edge bg-raised px-2.5 text-chalk placeholder:text-dim aria-invalid:border-port";

export function Field({
  label,
  hint,
  error,
  className,
  ...rest
}: ComponentProps<"input"> & { label: string; hint?: ReactNode; error?: string | null }) {
  const id = useId();
  return (
    <div className={cx("flex flex-col gap-1", className)}>
      <label htmlFor={id} className="font-medium">
        {label}
      </label>
      <input
        spellCheck={false}
        autoComplete="off"
        {...rest}
        id={id}
        aria-invalid={error ? true : undefined}
        aria-describedby={hint || error ? `${id}-hint` : undefined}
        className={fieldLook}
      />
      {(error || hint) && (
        <p id={`${id}-hint`} className={cx("text-small", error ? "text-port" : "text-dim")}>
          {error || hint}
        </p>
      )}
    </div>
  );
}

export function Select<T extends string>({
  label,
  value,
  onChange,
  options,
  className,
}: {
  label: string;
  value: T;
  onChange: (v: T) => void;
  options: { value: T; label: string }[];
  className?: string;
}) {
  return (
    <BSelect.Root items={options} value={value} onValueChange={(v) => v !== null && onChange(v as T)}>
      <BSelect.Trigger
        aria-label={label}
        className={cx(
          "inline-flex h-[30px] items-center justify-between gap-2 rounded-control border border-edge bg-raised pr-2 pl-2.5",
          className,
        )}
      >
        <BSelect.Value />
        <BSelect.Icon>
          <CaretDownIcon className="text-dim" />
        </BSelect.Icon>
      </BSelect.Trigger>
      <BSelect.Portal>
        <BSelect.Positioner sideOffset={4} alignItemWithTrigger={false} className="z-50 outline-none">
          <BSelect.Popup className="pop max-h-[320px] min-w-[var(--anchor-width)] overflow-auto rounded-control border border-line bg-raised p-1 shadow-float outline-none">
            {options.map((o) => (
              <BSelect.Item
                key={o.value}
                value={o.value}
                className="flex h-[28px] items-center gap-2 rounded-[2px] pr-3 pl-1.5 outline-none data-highlighted:bg-hover"
              >
                <span className="inline-flex w-4">
                  <BSelect.ItemIndicator>
                    <CheckIcon weight="bold" />
                  </BSelect.ItemIndicator>
                </span>
                <BSelect.ItemText>{o.label}</BSelect.ItemText>
              </BSelect.Item>
            ))}
          </BSelect.Popup>
        </BSelect.Positioner>
      </BSelect.Portal>
    </BSelect.Root>
  );
}

export function Switch({
  checked,
  onChange,
  label,
  hint,
  disabled,
}: {
  checked: boolean;
  onChange: (on: boolean) => void;
  label: string;
  hint?: ReactNode;
  disabled?: boolean;
}) {
  const id = useId();
  return (
    // biome-ignore lint/a11y/noLabelWithoutControl: the switch below is the control
    <label className="flex w-fit items-start gap-3">
      <BSwitch.Root
        checked={checked}
        onCheckedChange={onChange}
        disabled={disabled}
        aria-labelledby={id}
        className="mt-px flex h-[18px] w-[32px] shrink-0 items-center rounded-full border border-edge bg-sunk p-[2px] transition-colors duration-[140ms] data-checked:border-chalk data-checked:bg-chalk data-disabled:opacity-50"
      >
        <BSwitch.Thumb className="size-[12px] rounded-full bg-edge transition-transform duration-[140ms] data-checked:translate-x-[14px] data-checked:bg-page" />
      </BSwitch.Root>
      <div>
        <div id={id}>{label}</div>
        {hint && <p className="text-dim text-small">{hint}</p>}
      </div>
    </label>
  );
}

/** Shows whether a row in a list is chosen. The row itself tells screen
 * readers, so this is only a picture of a box. */
export function Tick({ on, onClick }: { on: boolean; onClick?: () => void }) {
  return (
    <span aria-hidden onClick={onClick} className="-m-2 flex size-[32px] shrink-0 items-center justify-center">
      <span
        className={cx(
          "flex size-[16px] items-center justify-center rounded-[2px] border text-page",
          on ? "border-chalk bg-chalk" : "border-edge bg-raised",
        )}
      >
        {on && <CheckIcon size={12} weight="bold" />}
      </span>
    </span>
  );
}

export function Check({
  checked,
  mixed,
  onChange,
  label,
  hidden,
  children,
  tabIndex,
}: {
  checked: boolean;
  mixed?: boolean;
  onChange: (on: boolean) => void;
  label: string;
  /** Keep the label for screen readers only. */
  hidden?: boolean;
  children?: ReactNode;
  tabIndex?: number;
}) {
  const id = useId();
  // Its text is part of the target. A hidden one sits in a larger label already.
  const Box = hidden ? "div" : "label";
  return (
    <Box className="flex items-start gap-2.5">
      <BCheckbox.Root
        checked={checked}
        indeterminate={mixed}
        onCheckedChange={(v) => onChange(v)}
        tabIndex={tabIndex}
        aria-labelledby={hidden ? undefined : id}
        aria-label={hidden ? label : undefined}
        className="mt-[2px] flex size-[16px] shrink-0 items-center justify-center rounded-[2px] border border-edge bg-raised data-checked:border-chalk data-checked:bg-chalk data-indeterminate:border-chalk data-indeterminate:bg-chalk"
      >
        <BCheckbox.Indicator className="text-page">
          {mixed ? <MinusIcon size={12} weight="bold" /> : <CheckIcon size={12} weight="bold" />}
        </BCheckbox.Indicator>
      </BCheckbox.Root>
      {!hidden && (
        <div className="min-w-0 flex-1">
          <span id={id}>{label}</span>
          {children}
        </div>
      )}
    </Box>
  );
}

/** One of a few, shown side by side. */
export function Choice<T extends string>({
  label,
  value,
  onChange,
  options,
  columns,
}: {
  label: string;
  value: T;
  onChange: (v: T) => void;
  options: { value: T; label: string; hint?: string }[];
  /** Equal widths, for options with an explanation. */
  columns?: 2;
}) {
  const name = useId();
  return (
    <fieldset className={columns ? "grid grid-cols-2 gap-2" : "flex flex-wrap gap-2"}>
      <legend className="sr-only">{label}</legend>
      {options.map((o) => (
        <label
          key={o.value}
          className="flex min-h-[30px] cursor-default items-center gap-2.5 rounded-control border border-line px-2.5 py-1 hover:bg-hover active:bg-press has-checked:border-chalk has-focus-visible:outline-2 has-focus-visible:outline-lamp-ink has-focus-visible:outline-offset-1"
        >
          <input
            type="radio"
            name={name}
            checked={value === o.value}
            onChange={() => onChange(o.value)}
            className="outline-none"
          />
          <span>
            {o.label}
            {o.hint && <span className="block text-dim text-small">{o.hint}</span>}
          </span>
        </label>
      ))}
    </fieldset>
  );
}
