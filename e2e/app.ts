// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { test as base, chromium, expect, type Page } from "@playwright/test";
import { root } from "./global";

const shots = join(root, ".fixtures", "screenshots");

export const test = base.extend<object, { app: Page }>({
  app: [
    // biome-ignore lint/correctness/noEmptyPattern: Playwright needs the braces
    async ({}, use) => {
      const browser = await chromium.connectOverCDP("http://127.0.0.1:9339");
      const context = browser.contexts()[0];
      const page = context?.pages()[0] ?? (await context?.waitForEvent("page"));
      if (!page) throw new Error("no window");
      page.on("console", (m) => m.type() === "error" && console.log("console:", m.text()));
      page.on("pageerror", (e) => console.log("page error:", e.message));
      page.setDefaultTimeout(15_000);
      await use(page);
      await browser.close();
    },
    { scope: "worker" },
  ],
});

export { expect };

/** One picture in each theme. */
export async function shoot(page: Page, name: string) {
  mkdirSync(shots, { recursive: true });
  const before = await page.evaluate(() => document.documentElement.dataset.theme);
  for (const theme of ["light", "dark"]) {
    await page.evaluate((t) => {
      document.documentElement.dataset.theme = t;
    }, theme);
    await page.waitForTimeout(220);
    await page.screenshot({ path: join(shots, `${name}-${theme === "light" ? "day" : "night"}.png`) });
  }
  await page.evaluate((t) => {
    document.documentElement.dataset.theme = t;
  }, before);
}

export const tab = (page: Page, name: string) => page.getByRole("tab", { name, exact: true }).click();
export const calls = <T>(page: Page, cmd: string, args: Record<string, unknown> = {}) =>
  page.evaluate(
    ([c, a]) =>
      (
        window as never as { __TAURI_INTERNALS__: { invoke: (c: string, a: object) => Promise<unknown> } }
      ).__TAURI_INTERNALS__.invoke(c, a),
    [cmd, args] as const,
  ) as Promise<T>;
