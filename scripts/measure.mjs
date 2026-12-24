// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/**
 * Cold start, idle memory and closing to the tray, for a built exe.
 *   node scripts/measure.mjs src-tauri/target/release/holdfast.exe
 */
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";
import { chromium } from "@playwright/test";

const exe = resolve(process.argv[2] ?? "src-tauri/target/release/holdfast.exe");
const lab = resolve(".fixtures/measure");
rmSync(lab, { recursive: true, force: true });
mkdirSync(lab, { recursive: true });
const env = {
  ...process.env,
  HOLDFAST_DATA_DIR: join(lab, "data"),
  WEBVIEW2_USER_DATA_FOLDER: join(lab, "webview"),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=9339",
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function attach() {
  for (;;) {
    try {
      const b = await chromium.connectOverCDP("http://127.0.0.1:9339");
      const p = b.contexts()[0]?.pages()[0];
      if (p) return { b, p };
      await b.close();
    } catch {
      // Not up yet.
    }
    await sleep(20);
  }
}

/** Private memory of the app and every WebView2 process under it, in MB. */
function memory(pid) {
  const script = `$all=Get-CimInstance Win32_Process|Select ProcessId,ParentProcessId; $ids=@(${pid}); do{$n=$ids.Count; $ids=@($ids)+@($all|?{$ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId}|%{$_.ProcessId})}while($ids.Count -ne $n); $p=Get-Process -Id $ids -EA SilentlyContinue; '{0} {1} {2}' -f $p.Count,[int](($p|Measure PrivateMemorySize64 -Sum).Sum/1MB),[int](($p|Measure WorkingSet64 -Sum).Sum/1MB)`;
  const [n, priv, ws] = execFileSync("powershell", ["-NoProfile", "-Command", script], { encoding: "utf8" })
    .trim()
    .split(" ");
  return `${priv} MB private, ${ws} MB working set, ${n} processes`;
}

const starts = [];
let app;
for (let i = 0; i < 4; i++) {
  const t = performance.now();
  app = spawn(exe, [], { env, stdio: "ignore" });
  const { b, p } = await attach();
  await p.getByRole("heading").first().waitFor();
  starts.push(Math.round(performance.now() - t));
  if (i < 3) {
    await b.close();
    execFileSync("taskkill", ["/PID", String(app.pid), "/T", "/F"], { stdio: "ignore" });
    await sleep(1500);
  } else {
    const t2 = performance.now();
    await p.evaluate(() => window.__TAURI_INTERNALS__.invoke("create_sample"));
    console.log(`Sample history made in ${Math.round(performance.now() - t2)} ms`);
    await sleep(12_000);
    console.log(`Idle with the window open: ${memory(app.pid)}`);
    await p.getByRole("button", { name: "Close", exact: true }).click();
    await b.close().catch(() => {});
    await sleep(6000);
    console.log(`Still running after closing the window: ${app.exitCode === null}`);
    console.log(`In the tray: ${memory(app.pid)}`);
    const second = spawn(exe, [], { env, stdio: "ignore" });
    const again = await attach();
    await again.p.getByRole("tab", { name: "Log" }).waitFor({ timeout: 15_000 });
    await sleep(500);
    console.log(`A second start reopened the first one's window and left: ${second.exitCode !== null}`);
    await again.b.close();
  }
}
execFileSync("taskkill", ["/PID", String(app.pid), "/T", "/F"], { stdio: "ignore" });
console.log(`Start to first screen: ${starts[0]} ms with a new profile, then ${starts.slice(1).join(", ")} ms`);
process.exit(0);
