// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { defineConfig } from "@playwright/test";

/** Drives the real app over CDP. `global.ts` starts and stops it. */
export default defineConfig({
  testDir: "e2e",
  testMatch: "*.spec.ts",
  workers: 1,
  fullyParallel: false,
  timeout: 60_000,
  expect: { timeout: 10_000 },
  globalSetup: "./e2e/global.ts",
  outputDir: ".fixtures/playwright",
  reporter: [["list"]],
});
