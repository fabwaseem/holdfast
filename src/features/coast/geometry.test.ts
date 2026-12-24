// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { describe, expect, it } from "vitest";
import { DAY } from "@/lib/format";
import type { SnapInfo } from "@/lib/ipc";
import { coast, nearest, walk } from "./geometry";

const T = Date.UTC(2026, 8, 1, 12);
const snap = (day: number, bytes = 100, missed = 0) =>
  ({ id: `s${day}`, time: T + day * DAY, bytes, missed }) as SnapInfo;
const days = (n: number) => Array.from({ length: n }, (_, i) => snap(i, 100 + i));

describe("coast", () => {
  it("is the same for the same history", () => {
    expect(coast(days(30), T + 30 * DAY, 132, 800)).toEqual(coast(days(30), T + 30 * DAY, 132, 800));
  });
  it("fits a short history to the window and puts now at the right", () => {
    const c = coast(days(10), T + 9 * DAY, 132, 800);
    expect(c.width).toBe(800);
    expect(c.now).toBe(800 - 74);
    expect(c.land).toHaveLength(1);
  });
  it("draws a long gap as water", () => {
    const c = coast(
      [...days(10), ...days(10).map((s) => ({ ...s, id: `b${s.id}`, time: s.time + 40 * DAY }))],
      T + 50 * DAY,
      132,
      800,
    );
    expect(c.land).toHaveLength(2);
    expect(c.water).toHaveLength(1);
    expect(c.water[0]?.days).toBe(31);
  });
  it("leaves water in front of the lighthouse when backups stopped", () => {
    const c = coast(days(10), T + 60 * DAY, 132, 800);
    expect(c.water.at(-1)?.days).toBe(51);
  });
  it("keeps posts apart and in order, whatever the times", () => {
    const burst = Array.from({ length: 300 }, (_, i) => ({ ...snap(0), id: `${i}`, time: T + i * 60_000 }));
    const xs = coast(burst, T + DAY, 132, 800).posts.map((p) => p.x);
    for (let i = 1; i < xs.length; i++) expect((xs[i] ?? 0) - (xs[i - 1] ?? 0)).toBeGreaterThanOrEqual(12.99);
  });
  it("copes with nothing and with empty snapshots", () => {
    expect(coast([], T, 132, 800).posts).toEqual([]);
    expect(coast([snap(0, 0)], T, 132, 800).posts[0]?.y).not.toBeNaN();
  });
});

it("finds the nearest post", () => {
  const { posts } = coast(days(20), T + 19 * DAY, 132, 900);
  posts.forEach((p, i) => {
    expect(nearest(posts, p.x + 2)).toBe(i);
  });
  expect(nearest(posts, -50)).toBe(0);
  expect(nearest(posts, 9999)).toBe(19);
});

it("walks with the keyboard and stops at the ends", () => {
  expect([
    walk("ArrowLeft", 0, 5),
    walk("ArrowRight", 4, 5),
    walk("Home", 3, 5),
    walk("End", 0, 5),
    walk("x", 2, 5),
  ]).toEqual([0, 4, 0, 4, null]);
});
