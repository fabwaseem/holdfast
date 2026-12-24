// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { beforeEach, expect, it, vi } from "vitest";

vi.stubGlobal("window", { matchMedia: () => ({ matches: false, addEventListener: () => {} }) });
const { useApp } = await import("./store");
const say = (tone: "plain" | "trouble", title: string) => useApp.getState().toast({ tone, title });
const titles = () => useApp.getState().toasts.map((t) => t.title);

beforeEach(() => useApp.getState().clearToasts());

it("lets good news make room, oldest first", () => {
  for (const t of ["a", "b", "c", "d"]) say("plain", t);
  expect(titles()).toEqual(["b", "c", "d"]);
});
it("never drops an error to make room", () => {
  say("trouble", "e1");
  say("plain", "a");
  for (const t of ["e2", "e3", "e4"]) say("trouble", t);
  expect(titles()).toEqual(["e1", "e2", "e3", "e4"]);
});
it("shows the same news once", () => {
  say("trouble", "e1");
  say("trouble", "e1");
  expect(titles()).toEqual(["e1"]);
});
