// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
const nf = new Intl.NumberFormat("en-GB");
let timeF = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });

/** 12 or 24 hours, as the system is set. */
export function followSystemClock() {
  const { hour12 } = new Intl.DateTimeFormat(undefined, { hour: "numeric" }).resolvedOptions();
  timeF = new Intl.DateTimeFormat("en-GB", { hour: hour12 ? "numeric" : "2-digit", minute: "2-digit", hour12 });
}
const dayF = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });
const dayYearF = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric" });
const longF = new Intl.DateTimeFormat("en-GB", { weekday: "long", day: "numeric", month: "long", year: "numeric" });

export const DAY = 86_400_000;

export const count = (n: number) => nf.format(n);

/** `3 files`, `1 file` */
export function many(n: number, one: string, more = `${one}s`) {
  return `${count(n)} ${n === 1 ? one : more}`;
}

export function bytes(n: number) {
  if (n < 1000) return `${n} B`;
  const units = ["kB", "MB", "GB", "TB", "PB"];
  let v = n;
  let i = -1;
  do {
    v /= 1000;
    i++;
  } while (v >= 999.5 && i < units.length - 1);
  return `${v < 10 ? v.toFixed(1) : nf.format(Math.round(v))} ${units[i]}`;
}

export const clock = (t: number) => timeF.format(t);
export const day = (t: number, now = Date.now()) =>
  (new Date(t).getFullYear() === new Date(now).getFullYear() ? dayF : dayYearF).format(t);
export const longDay = (t: number) => longF.format(t);
export const stamp = (t: number, now = Date.now()) => `${day(t, now)}, ${clock(t)}`;

/** Whole calendar days between two moments. */
export function daysBetween(a: number, b: number) {
  const start = (t: number) => {
    const d = new Date(t);
    return Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  };
  return Math.round((start(b) - start(a)) / DAY);
}

/** `today at 13:02`, `yesterday at 09:00`, `on 3 Dec at 18:30` */
export function when(t: number, now = Date.now()) {
  const d = daysBetween(t, now);
  if (d === 0) return `today at ${clock(t)}`;
  if (d === 1) return `yesterday at ${clock(t)}`;
  if (d === -1) return `tomorrow at ${clock(t)}`;
  return `on ${day(t, now)} at ${clock(t)}`;
}

/** Short age for the side list. */
export function ago(t: number, now = Date.now()) {
  const m = Math.floor((now - t) / 60_000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  if (m < 60 * 24) return `${Math.floor(m / 60)} h ago`;
  return `${many(Math.floor(m / 1440), "day")} ago`;
}

export function seconds(s: number) {
  if (s < 1) return "under 1 s";
  if (s < 60) return `${Math.round(s)} s`;
  if (s < 3600) return `${Math.round(s / 60)} min`;
  return `${Math.floor(s / 3600)} h ${Math.round((s % 3600) / 60)} min`;
}

export const sentence = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

export const minuteToTime = (m: number) =>
  `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;

export function timeToMinute(s: string) {
  const [h, m] = s.split(":").map(Number);
  return h === undefined || m === undefined || Number.isNaN(h) || Number.isNaN(m) ? null : h * 60 + m;
}

export const folderName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

/** `C`, `Users`, `me` as people write it. */
export const pathWord = (parts: string[]) =>
  // The path tells which system the backup came from.
  /^[A-Za-z]$/.test(parts[0] ?? "") ? [`${parts[0]}:`, ...parts.slice(1)].join("\\") : `/${parts.join("/")}`;
