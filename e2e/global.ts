// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/**
 * Starts the app with generated files, its own data folder and its own
 * WebView2 profile. Nothing outside `.fixtures` is read or written, apart
 * from "Holdfast (test data)" entries in Credential Manager.
 */
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, openSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

export const root = resolve(import.meta.dirname, "..");
export const lab = join(root, ".fixtures", "e2e");
export const docs = join(lab, "My papers");
export const home = join(lab, "Home");
export const target = join(lab, "Backup drive");
export const restored = join(lab, "Restored");
const PORT = 9339;

/** Begins and ends like a picture. */
export const photo = (i: number) => {
  const b = Buffer.from(Array.from({ length: 9000 }, (_, n) => (n * (i + 7) * 31) % 251));
  b.set([0xff, 0xd8, 0xff, 0xe0]);
  b.set([0xff, 0xd9], 8998);
  return b;
};

export function fill() {
  rmSync(lab, { recursive: true, force: true });
  for (const d of [docs, join(docs, "Tax", "2025"), join(docs, "Photos"), target, restored, join(lab, "data")])
    mkdirSync(d, { recursive: true });
  writeFileSync(join(docs, "Letter.txt"), "Dear Sam,\nthe roof is fixed.\n");
  writeFileSync(join(docs, "Tax", "2025", "Return.csv"), "Item,Amount\nIncome,21000\nTax,1800\n");
  writeFileSync(join(docs, "Ünïcode 日本.txt"), "names in any script\n");
  for (let i = 0; i < 40; i++) writeFileSync(join(docs, "Photos", `IMG_${1000 + i}.jpg`), photo(i));
  mkdirSync(join(home, "Desktop"), { recursive: true });
  // Stand-ins for the usual personal folders.
  for (const [folder, name, size] of [
    ["Documents", "Note", 5000],
    ["Pictures", "Holiday", 40_000],
  ] as const) {
    mkdirSync(join(home, folder), { recursive: true });
    for (let i = 0; i < (folder === "Documents" ? 21 : 11); i++)
      writeFileSync(join(home, folder, `${name} ${i}.dat`), Buffer.alloc(folder === "Documents" ? 4762 : size, i));
  }
}

async function up() {
  try {
    return (await fetch(`http://127.0.0.1:${PORT}/json/version`)).ok;
  } catch {
    return false;
  }
}

export default async function start() {
  if (await up()) throw new Error(`Port ${PORT} is already in use. Stop the app that uses it first.`);
  fill();
  const log = openSync(join(lab, "app.log"), "w");
  const release = process.env.HOLDFAST_EXE;
  const [cmd, args] = release
    ? [release, []]
    : ["node", [join(root, "node_modules", "@tauri-apps", "cli", "tauri.js"), "dev", "--no-watch"]];
  if (release && !existsSync(release)) throw new Error(`${release} doesn't exist`);
  const app = spawn(cmd, args, {
    cwd: root,
    stdio: ["ignore", log, log],
    env: {
      ...process.env,
      // Shows up on the recovery sheet, and so in the screenshots.
      COMPUTERNAME: "STUDY-PC",
      HOLDFAST_DATA_DIR: join(lab, "data"),
      WEBVIEW2_USER_DATA_FOLDER: join(lab, "webview"),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
    },
  });
  const until = Date.now() + 9 * 60_000;
  while (!(await up())) {
    if (app.exitCode !== null) throw new Error(`The app stopped. See ${join(lab, "app.log")}`);
    if (Date.now() > until) throw new Error("The app didn't start in time.");
    await new Promise((r) => setTimeout(r, 300));
  }
  return () => {
    // Only the process tree started here.
    try {
      execFileSync("taskkill", ["/PID", String(app.pid), "/T", "/F"], { stdio: "ignore" });
    } catch {
      // Already gone.
    }
  };
}
