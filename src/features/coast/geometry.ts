// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** Turns a list of snapshots into the coastline. Pure, so the same history
 * always gives the same shore. */
import { DAY } from "@/lib/format";
import type { SnapInfo } from "@/lib/ipc";

export type Post = { x: number; y: number; snap: SnapInfo };
export type Coast = {
  posts: Post[];
  /** One closed outline for each stretch of land. */
  land: string[];
  /** Stretches of open water worth a label. */
  water: { from: number; to: number; days: number }[];
  months: { x: number; label: string }[];
  /** Where the lighthouse stands. */
  now: number;
  width: number;
};

const LEFT = 28;
const RIGHT = 74;
const MIN_STEP = 13;
const MAX_STEP = 150;
const LOW = 14;
const HIGH = 70;
const SHORE = 11;

const monthF = new Intl.DateTimeFormat("en-GB", { month: "short" });

/** Gaps this long count as nobody keeping watch. */
export function openWaterAfter(snaps: SnapInfo[]): number {
  const gaps = snaps
    .slice(1)
    .map((s, i) => s.time - (snaps[i]?.time ?? s.time))
    .sort((a, b) => a - b);
  const median = gaps[Math.floor(gaps.length / 2)] ?? DAY;
  return Math.max(2.5 * DAY, median * 4);
}

export function coast(snaps: SnapInfo[], now: number, height: number, minWidth: number): Coast {
  const sea = height - 26;
  const last = snaps.at(-1);
  const first = snaps[0];
  if (!first || !last) {
    return { posts: [], land: [], water: [], months: [], now: minWidth - RIGHT, width: minWidth };
  }
  const end = Math.max(now, last.time);
  const spanDays = Math.max((end - first.time) / DAY, 1);
  // Short histories are spread over the window, long ones scroll.
  const perDay = Math.max((minWidth - LEFT - RIGHT - 40) / spanDays, 9);
  const step = (ms: number, min: number) => Math.min(Math.max((ms / DAY) * perDay, min), Math.max(MAX_STEP, 6 * min));

  const biggest = Math.max(...snaps.map((s) => s.bytes), 1);
  const tall = Math.max(Math.min(HIGH, sea - 34), sea * 0.66);
  const xs: number[] = [];
  let x = LEFT;
  snaps.forEach((s, i) => {
    const before = snaps[i - 1];
    if (before) x += step(s.time - before.time, MIN_STEP);
    xs.push(x);
  });
  const lighthouse = x + step(end - last.time, 40);
  // Anything left over goes in front, so today sits at the right edge.
  const shift = Math.max(0, minWidth - RIGHT - lighthouse);
  const posts: Post[] = snaps.map((snap, i) => ({
    snap,
    x: (xs[i] ?? 0) + shift,
    y: sea - (LOW + (tall - LOW) * (snap.bytes / biggest)),
  }));
  const nowX = lighthouse + shift;

  const limit = openWaterAfter(snaps);
  const groups: Post[][] = [];
  const water: Coast["water"] = [];
  posts.forEach((p, i) => {
    const before = posts[i - 1];
    const gap = before ? p.snap.time - before.snap.time : 0;
    if (!before || gap > limit) {
      if (before) water.push({ from: before.x + SHORE, to: p.x - SHORE, days: Math.round(gap / DAY) });
      groups.push([]);
    }
    groups.at(-1)?.push(p);
  });
  const adrift = end - last.time > limit;
  if (adrift) water.push({ from: nowX - 0, to: nowX, days: Math.round((end - last.time) / DAY) });
  const tail = water.at(-1);
  const lastPost = posts.at(-1);
  if (adrift && tail && lastPost) {
    tail.from = lastPost.x + SHORE;
    tail.to = nowX - 26;
  }

  const land = groups.map((g, i) => outline(g, sea, i === groups.length - 1 && !adrift ? nowX : null));

  const months: Coast["months"] = [];
  let seen = "";
  for (const p of posts) {
    const d = new Date(p.snap.time);
    const key = `${d.getFullYear()}-${d.getMonth()}`;
    if (key === seen) continue;
    seen = key;
    if (p.x - (months.at(-1)?.x ?? -99) < 44) continue;
    months.push({ x: p.x, label: d.getMonth() === 0 ? `${monthF.format(d)} ${d.getFullYear()}` : monthF.format(d) });
  }
  return { posts, land, water, months, now: nowX, width: Math.max(minWidth, nowX + RIGHT) };
}

const r = (n: number) => Math.round(n * 10) / 10;

function outline(group: Post[], sea: number, lighthouse: number | null): string {
  const a = group[0];
  const z = group.at(-1);
  if (!a || !z) return "";
  let d = `M${r(a.x - SHORE)} ${sea}C${r(a.x - SHORE / 2)} ${sea} ${r(a.x - SHORE / 2)} ${r(a.y)} ${r(a.x)} ${r(a.y)}`;
  let from: { x: number; y: number } = a;
  const to = (x: number, y: number) => {
    const mid = r((from.x + x) / 2);
    d += `C${mid} ${r(from.y)} ${mid} ${r(y)} ${r(x)} ${r(y)}`;
    from = { x, y };
  };
  for (const p of group.slice(1)) to(p.x, p.y);
  if (lighthouse !== null) {
    to(lighthouse - 16, sea - 16);
    to(lighthouse + 16, sea - 16);
    to(lighthouse + 34, sea);
  } else {
    to(z.x + SHORE, sea);
  }
  return `${d}Z`;
}

/** Where an arrow, Home or End key leads. */
export function walk(key: string, index: number, length: number): number | null {
  const last = length - 1;
  const at = {
    ArrowLeft: index - 1,
    ArrowRight: index + 1,
    Home: 0,
    End: last,
    PageUp: index - 10,
    PageDown: index + 10,
  }[key];
  return at === undefined || length === 0 ? null : Math.min(Math.max(at, 0), last);
}

export function nearest(posts: Post[], x: number): number {
  let lo = 0;
  let hi = posts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if ((posts[mid]?.x ?? 0) < x) lo = mid + 1;
    else hi = mid;
  }
  const a = posts[lo - 1];
  const b = posts[lo];
  return a && b && x - a.x < b.x - x ? lo - 1 : lo;
}
