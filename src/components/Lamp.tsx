// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import type { Level } from "@/lib/ipc";
import { levelWord } from "@/lib/words";

/** Lit is a filled square lamp, attention an empty one, trouble a red
 * triangle, waiting a half-filled lamp. Shape carries it without colour. */
export function Lamp({ level, size = 14, quiet }: { level: Level; size?: number; quiet?: boolean }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 14 14"
      className="shrink-0"
      role={quiet ? undefined : "img"}
      aria-hidden={quiet}
      aria-label={quiet ? undefined : levelWord[level]}
    >
      {level === "trouble" ? (
        <path d="M7 1.5 13 12.5H1Z" className="fill-port" />
      ) : (
        <>
          <rect x="2" y="2" width="10" height="10" rx="1" className="fill-none stroke-lamp-ink" strokeWidth="1.6" />
          {level === "good" && <rect x="1.2" y="1.2" width="11.6" height="11.6" rx="1.6" className="fill-lamp" />}
          {level === "waiting" && <rect x="2" y="7" width="10" height="5" className="fill-lamp-ink" />}
        </>
      )}
    </svg>
  );
}
