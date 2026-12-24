// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** How well a command fits what was typed. 0 means it doesn't. */
export function rank(text: string, typed: string): number {
  const t = text.toLowerCase();
  const q = typed.toLowerCase().trim();
  if (!q) return 1;
  const words = q.split(/\s+/);
  if (words.every((w) => t.split(/[\s:]+/).some((x) => x.startsWith(w)))) return 3;
  return words.every((w) => t.includes(w)) ? 2 : 0;
}
