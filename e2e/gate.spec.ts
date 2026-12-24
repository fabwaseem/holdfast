// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { writeFile } from "node:fs/promises";
import { connect } from "node:net";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { Page } from "@playwright/test";
import { calls, expect, shoot, tab, test } from "./app";
import { lab, root } from "./global";

test.describe.configure({ mode: "serial" });

const words = "correct horse battery staple";
const work = join(lab, "Gate");
const files = join(work, "Accounts");
const data = join(lab, "data");
const tool = (dir: string) => {
  const at = join(root, ".tools", dir);
  const exe = existsSync(at) ? readdirSync(at).find((f) => f.endsWith(".exe")) : undefined;
  return exe ? join(at, exe) : "";
};
const running: ChildProcess[] = [];

function tree(dir: string, base = dir): string[] {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? tree(p, base) : [p.slice(base.length + 1)];
  });
}

function same(a: string, b: string) {
  expect(tree(a).sort()).toEqual(tree(b).sort());
  for (const f of tree(a)) expect(readFileSync(join(a, f)).equals(readFileSync(join(b, f))), f).toBe(true);
}

async function serve(args: string[], port: number) {
  const p = spawn(
    tool("rclone"),
    [...args, "--config", join(work, "rclone.conf"), "--cache-dir", join(work, "rclone")],
    {
      stdio: "ignore",
    },
  );
  running.push(p);
  await expect
    .poll(
      () =>
        new Promise<boolean>((ok) => {
          const s = connect(port, "127.0.0.1", () => ok(!!s.destroy()));
          s.on("error", () => ok(false));
        }),
      { timeout: 90_000 },
    )
    .toBe(true);
}

/** Sets up a backup the way a person does. `place` fills the second step. */
async function setUp(app: Page, name: string, place: () => Promise<void>) {
  await app.keyboard.press("Control+n");
  await app.getByLabel("Folder path").fill(files);
  await app.getByLabel("Folder path").press("Enter");
  await app.getByRole("button", { name: "Next" }).click();
  await place();
  await app.getByRole("button", { name: "Next" }).click();
  await expect(app.getByRole("heading", { name: "When should it run?" })).toBeVisible({ timeout: 25_000 });
  await app.getByText("Only when I start it").click();
  await app.getByLabel("Name", { exact: true }).fill(name);
  await app.getByLabel("Name", { exact: true }).press("Enter");
  await app.getByRole("button", { name: "Use my own" }).click();
  await app.getByLabel("Your password").fill(words);
  await app.getByRole("button", { name: "I've written it down" }).click();
  await app.getByLabel("Password from the sheet").fill(words);
  await app.getByRole("checkbox").click();
  await app.getByRole("button", { name: "Create the backup" }).click();
  await expect(app.getByRole("heading", { name: "Everything is backed up." })).toBeVisible({ timeout: 40_000 });
  await expect(app.getByText(/Restore test passed for/)).toBeVisible({ timeout: 40_000 });
}

async function restoreAll(app: Page, to: string, suggested = false) {
  await tab(app, "Files");
  await app.getByRole("button", { name: "Restore everything" }).click();
  if (suggested) await expect(app.getByLabel("Folder to restore to")).toHaveValue(to);
  else await app.getByLabel("Folder to restore to").fill(to);
  await app.getByRole("dialog").getByRole("button", { name: "Restore", exact: true }).click();
  await expect(app.getByText(to, { exact: true })).toBeVisible({ timeout: 40_000 });
  same(files, join(to, files.replace(":", "")));
}

/** Moves a backup's past, instead of waiting for hours. */
function rewind(id: string, change: Record<string, unknown>) {
  const db = new DatabaseSync(join(data, "holdfast.db"));
  const row = db.prepare("SELECT state FROM plans WHERE id = ?").get(id) as { state: string };
  db.prepare("UPDATE plans SET state = ? WHERE id = ?").run(
    JSON.stringify({ ...JSON.parse(row.state), ...change }),
    id,
  );
  db.close();
}

async function plan(app: Page, name: string, schedule: object, more: object = {}) {
  const path = join(work, "Drive", name);
  return calls<string>(app, "create_plan", {
    draft: {
      name,
      sources: [files],
      target: { kind: "drive", path, volumeSerial: null, volumeLabel: null },
      schedule: { every: "manual", atMinute: 0, weekday: 1, onConnect: false, catchUp: true, ...schedule },
      excludes: { presets: [], patterns: [], skipOnlineOnly: false },
      pauseOnBattery: false,
      pauseOnMetered: false,
      ...more,
    },
    secret: null,
    password: words,
    confirmed: words,
    adopt: false,
  });
}

async function settled(app: Page, name: string) {
  await app
    .getByRole("navigation", { name: "Backups" })
    .getByRole("button", { name: new RegExp(`^${name}`) })
    .click();
  await tab(app, "Log");
  await expect(app.getByRole("heading", { name: "Everything is backed up." })).toBeVisible({ timeout: 40_000 });
  await expect(app.getByText(/Restore test passed for/).first()).toBeVisible({ timeout: 40_000 });
}

test.beforeAll(() => {
  mkdirSync(join(files, "2026", "Receipts"), { recursive: true });
  mkdirSync(join(work, "Drive"), { recursive: true });
  for (let i = 0; i < 20; i++)
    writeFileSync(join(files, "2026", "Receipts", `Receipt ${i}.pdf`), Buffer.alloc(70_000 + i, 1 + i * 7));
  writeFileSync(join(files, "Übersicht.csv"), "Monat,Betrag\nJanuar,120\n");
});

test.afterAll(() => {
  for (const p of running) p.kill();
});

test("a real SFTP server: set up, back up, restore", async ({ app }) => {
  test.setTimeout(150_000);
  const store = join(work, "sftp");
  mkdirSync(store, { recursive: true });
  await serve(
    ["serve", "sftp", store, "--addr", "127.0.0.1:22439", "--user", "keeper", "--pass", "test-only-1"],
    22439,
  );
  await setUp(app, "On a server", async () => {
    await app.getByRole("radio", { name: /^A server/ }).click();
    await app.getByLabel("Server", { exact: true }).fill("127.0.0.1");
    await app.getByLabel("Port").fill("22439");
    await app.getByLabel("User name").fill("keeper");
    await app.getByLabel("Password for the server").fill("test-only-1");
    await app.getByRole("button", { name: "Check the server's identity" }).click();
    await app.getByText("This is my server").click();
    await shoot(app, "31-setup-server-trusted");
  });
  expect(existsSync(join(store, "holdfast", "config"))).toBe(true);
  await restoreAll(app, join(work, "back-sftp"));
});

test("a real S3 server: set up, back up, restore", async ({ app }) => {
  test.setTimeout(150_000);
  const store = join(work, "s3");
  mkdirSync(join(store, "backups"), { recursive: true });
  await serve(["serve", "s3", store, "--addr", "127.0.0.1:29439", "--auth-key", "TESTKEY,test-only-secret"], 29439);
  await setUp(app, "In a bucket", async () => {
    await app.getByRole("radio", { name: /^Online storage/ }).click();
    await app.getByLabel("Address").fill("http://127.0.0.1:29439");
    await app.getByLabel("Bucket", { exact: true }).fill("backups");
    await app.getByLabel("Access key").fill("TESTKEY");
    await app.getByLabel("Secret key").fill("test-only-secret");
  });
  expect(existsSync(join(store, "backups", "holdfast", "config"))).toBe(true);
  // The folder Holdfast suggests is good as it is.
  await restoreAll(app, join(lab, "Home", "Desktop", "Restored files"), true);
});

test("restic opens a backup this app made", async ({ app }) => {
  await plan(app, "For restic", {});
  await settled(app, "For restic");
  const restic = (...args: string[]) =>
    execFileSync(tool("restic"), ["--no-cache", "-r", join(work, "Drive", "For restic"), ...args], {
      env: { ...process.env, RESTIC_PASSWORD: words },
      encoding: "utf8",
    });
  expect(restic("check", "--read-data")).toContain("no errors were found");
  const to = join(work, "back-restic");
  restic("restore", "latest", "--target", to);
  same(files, join(to, files.replace(":", "")));
});

test("a set time starts a backup by itself", async ({ app }) => {
  test.setTimeout(170_000);
  const soon = new Date(Date.now() + 62_000);
  const id = await plan(app, "By the clock", { every: "day", atMinute: soon.getHours() * 60 + soon.getMinutes() });
  await settled(app, "By the clock");
  await expect
    .poll(
      async () =>
        (await calls<{ kind: string; reason: string; outcome: string }[]>(app, "log_entries", { id, before: null }))
          .filter((r) => r.kind === "backup" && r.outcome)
          .map((r) => r.reason),
      {
        timeout: 110_000,
        intervals: [2000],
      },
    )
    .toContain("onTime");
});

test("missed runs catch up, and wait while on battery", async ({ app }) => {
  test.setTimeout(120_000);
  const minute = (new Date().getHours() * 60 + new Date().getMinutes() + 1440 - 40) % 1440;
  const id = await plan(app, "Catches up", { every: "day", atMinute: minute }, { pauseOnBattery: true });
  await settled(app, "Catches up");
  writeFileSync(join(data, "power.txt"), "battery");
  await app.waitForTimeout(16_000);
  const old = Date.now() - 30 * 3_600_000;
  rewind(id, { lastGood: old, lastAttempt: old });
  await expect(app.getByText("The next one waits until the computer is plugged in.")).toBeVisible({ timeout: 40_000 });
  await shoot(app, "32-on-battery");
  await expect(app.getByText("Caught up on a missed backup.")).toHaveCount(0);
  rmSync(join(data, "power.txt"));
  await expect(app.getByText(/Caught up on a missed backup/)).toBeVisible({ timeout: 40_000 });
});

test("connecting the drive starts a backup", async ({ app }) => {
  test.setTimeout(120_000);
  const id = await plan(app, "On connect", { onConnect: true });
  await settled(app, "On connect");
  const at = join(work, "Drive", "On connect");
  renameSync(at, `${at} away`);
  await expect(app.getByText(/isn't connected/)).toBeVisible({ timeout: 25_000 });
  const old = Date.now() - 2 * 3_600_000;
  rewind(id, { lastGood: old, lastAttempt: old });
  renameSync(`${at} away`, at);
  await expect(app.getByText(/Started when the drive was connected/)).toBeVisible({ timeout: 40_000 });
});

test("a turn for the worse is announced once", async ({ app }) => {
  await settled(app, "On connect");
  // An unchanged file needn't be opened, so change it before locking it.
  writeFileSync(join(files, "Übersicht.csv"), "Monat,Betrag\nJanuar,120\nFebruar,90\n");
  const holder = spawn("powershell", [
    "-NoProfile",
    "-Command",
    `$f=[IO.File]::Open('${join(files, "Übersicht.csv")}','Open','Read','None'); 'held'; Start-Sleep 60`,
  ]);
  writeFileSync(join(files, "2026", "New.txt"), "new\n");
  await new Promise<void>((ok) => holder.stdout.once("data", () => ok()));
  await app.getByRole("button", { name: "Back up now" }).first().click();
  await expect(app.getByRole("heading", { name: "Backed up, but some files are missing." })).toBeVisible();
  holder.kill();
  const said = () =>
    readdirSync(join(data, "logs"))
      .map((f) => readFileSync(join(data, "logs", f), "utf8"))
      .join("")
      .split("\n")
      .filter((l) => l.includes("notice") && l.includes("“On connect” is missing some files"));
  await expect.poll(() => said().length).toBe(1);
  rmSync(join(files, "2026", "New.txt"));
});

test("a folder with 20,000 files stays quick", async ({ app }) => {
  test.setTimeout(330_000);
  const many = join(work, "Many");
  mkdirSync(many, { recursive: true });
  for (let i = 0; i < 20_000; i += 200)
    await Promise.all(
      Array.from({ length: 200 }, (_, n) =>
        writeFile(join(many, `Scan ${String(i + n).padStart(5, "0")}.txt`), `page ${i + n}\n`),
      ),
    );
  const path = join(work, "Drive", "Large");
  await calls(app, "create_plan", {
    draft: {
      name: "Large",
      sources: [many],
      target: { kind: "drive", path, volumeSerial: null, volumeLabel: null },
      schedule: { every: "manual", atMinute: 0, weekday: 1, onConnect: false, catchUp: true },
      excludes: { presets: [], patterns: [], skipOnlineOnly: false },
      pauseOnBattery: false,
      pauseOnMetered: false,
    },
    secret: null,
    password: words,
    confirmed: words,
    adopt: false,
  });
  await app
    .getByRole("navigation", { name: "Backups" })
    .getByRole("button", { name: /^Large/ })
    .click();
  await tab(app, "Log");
  // Windows scans every new file the first time it is opened, which is most of this wait.
  await expect(app.getByText(/Backed up 20,000 files/)).toBeVisible({ timeout: 220_000 });
  // A test by itself takes a share, not all of it.
  await expect(app.getByText(/Restore test passed for/)).toBeVisible({ timeout: 100_000 });
  await expect(app.getByText(/^[\d,]+ of 20,000 files have been restored/)).toBeVisible();
  console.log("20,000 files:", await app.getByText(/Restore test passed for/).innerText());
  let from = Date.now();
  await tab(app, "Files");
  await expect(app.getByRole("option", { name: /Scan 00000/ })).toBeVisible();
  const list = Date.now() - from;
  await app.getByRole("option", { name: /Scan 00000/ }).click();
  await app.keyboard.press("End");
  await expect(app.getByRole("option", { name: /Scan 19999/ })).toBeVisible();
  await shoot(app, "33-large-folder");
  await tab(app, "Search");
  from = Date.now();
  await app.getByRole("searchbox").fill("scan 1234");
  await expect(app.getByRole("button", { name: /Scan 12340/ })).toBeVisible();
  const found = Date.now() - from;
  // 500 emptied files among them, spread over the folder.
  for (let i = 0; i < 20_000; i += 40)
    writeFileSync(join(many, `Scan ${String(i).padStart(5, "0")}.txt`), Buffer.alloc(64));
  await tab(app, "Rescue");
  from = Date.now();
  await app.getByRole("button", { name: "Look again" }).click();
  await expect(app.getByRole("heading", { name: "500 files on this computer are damaged" })).toBeVisible({
    timeout: 60_000,
  });
  console.log(`20,000 files: 500 damaged ones found, with good versions, in ${Date.now() - from} ms`);
  await expect(app.getByText("Looked at 20,000 files")).toBeVisible();
  await shoot(app, "45-rescue-many");
  console.log(`20,000 files: folder shown in ${list} ms, search answered in ${found} ms`);
  expect(list).toBeLessThan(3000);
  expect(found).toBeLessThan(3000);
});

/** Text or buttons of a message that touch each other, the edge or the page. */
const overlaps = (app: Page) =>
  app.evaluate(() => {
    const out: string[] = [];
    const hit = (a: DOMRect, b: DOMRect) =>
      a.left < b.right - 0.5 && b.left < a.right - 0.5 && a.top < b.bottom - 0.5 && b.top < a.bottom - 0.5;
    const box = document.querySelector('section[aria-label="Messages"]');
    const page = document.getElementById("page");
    if (!box || !page) return ["no messages"];
    if (hit(box.getBoundingClientRect(), page.getBoundingClientRect())) out.push("covers the page");
    for (const m of box.querySelectorAll("[data-message]")) {
      // What is really painted: the text itself, cut where its box cuts it.
      const parts: [string, DOMRect][] = [...m.querySelectorAll("button")].map((b) => [
        b.textContent || "x",
        b.getBoundingClientRect(),
      ]);
      const walk = document.createTreeWalker(m, NodeFilter.SHOW_TEXT);
      for (let n = walk.nextNode(); n; n = walk.nextNode()) {
        const el = n.parentElement;
        if (!el || el.closest("button")) continue;
        const range = document.createRange();
        range.selectNodeContents(n);
        for (const r of range.getClientRects()) {
          const cut = getComputedStyle(el).overflowX === "hidden" ? el.getBoundingClientRect().right : r.right;
          const right = Math.min(r.right, cut);
          if (right > r.left)
            parts.push([n.textContent ?? "", new DOMRect(r.left, r.top + 2, right - r.left, r.height - 4)]);
        }
      }
      parts.forEach(([a, ra], i) => {
        if (ra.right > m.getBoundingClientRect().right) out.push(`sticks out: ${a}`);
        for (const [b, rb] of parts.slice(i + 1)) if (a !== b && hit(ra, rb)) out.push(`${a} overlaps ${b}`);
      });
    }
    return out;
  });

test("messages keep clear of everything, and leave by themselves", async ({ app }) => {
  test.setTimeout(150_000);
  const id = await plan(app, "Messages", {});
  await settled(app, "Messages");
  const deep = join(work, ...Array.from({ length: 5 }, (_, i) => `Letters and contracts from year ${2019 + i}`), "All");
  const news = app.getByRole("region", { name: "Messages" });
  const restore = async (to: string) => {
    await tab(app, "Files");
    await app.getByRole("button", { name: "Restore everything" }).click();
    await app.getByLabel("Folder to restore to").fill(to);
    await app.getByRole("dialog").getByRole("button", { name: "Restore", exact: true }).click();
  };
  await restore("Q:\\nowhere");
  await expect(news.getByText(/^Restore failed/)).toBeVisible();
  await restore(deep);
  await expect(news.getByText(/^Restored 21 files/)).toBeVisible({ timeout: 40_000 });
  // The pointer rests on it, so it waits.
  await news.getByText(/^Restored 21 files/).hover();
  await app.keyboard.press("Control+5");
  const cdp = await app.context().newCDPSession(app);
  const wrong: string[] = [];
  for (const [w, h, scale] of [
    [1024, 700, 1],
    [1024, 700, 1.5],
    [1440, 900, 1],
  ] as const) {
    const size = { width: w, height: h, deviceScaleFactor: scale, mobile: false };
    await cdp.send("Emulation.setDeviceMetricsOverride", size);
    await news.getByText(/^Restored 21 files/).hover();
    await app.waitForTimeout(250);
    const found = await overlaps(app);
    wrong.push(...found.map((f) => `${w}x${h}@${scale}: ${f}`));
    await shoot(app, `36-messages-${w}x${h}${scale > 1 ? "-150" : ""}`);
  }
  expect(wrong).toEqual([]);
  // Proof that the check would notice: push a button over the path.
  const open = news.getByRole("button", { name: "Open folder" });
  await open.evaluate((b) => b.style.setProperty("margin-left", "-60px"));
  expect((await overlaps(app)).join()).toContain("Open folder overlaps");
  await open.evaluate((b) => b.style.removeProperty("margin-left"));
  // The end of the path stays readable, and the tooltip has all of it.
  await expect(news.getByText("\\All", { exact: true })).toBeVisible();
  await news.getByText(deep, { exact: true }).hover();
  await expect(app.getByText(deep, { exact: true })).toHaveCount(2);
  await shoot(app, "37-message-path");
  await cdp.send("Emulation.clearDeviceMetricsOverride");
  // Held past its ten seconds, then gone once left alone. The error stays.
  await news.getByText(/^Restored 21 files/).hover();
  await app.waitForTimeout(11_000);
  await expect(news.getByText(/^Restored 21 files/)).toBeVisible();
  await app.getByRole("heading", { name: "Which snapshots are worth keeping?" }).hover();
  await expect(news.getByText(/^Restored 21 files/)).toBeHidden({ timeout: 12_000 });
  await expect(news.getByText(/^Restore failed/)).toBeVisible();
  await news.getByRole("button", { name: "Dismiss" }).click();
  await expect(news.locator("[data-message]")).toHaveCount(0);
  await calls(app, "remove_plan", { id });
});

test("every main screen passes an automatic accessibility check", async ({ app }) => {
  test.setTimeout(180_000);
  const axe = readFileSync(join(root, "node_modules", "axe-core", "axe.min.js"), "utf8");
  await expect(app.getByRole("heading").first()).toBeVisible();
  const id = await calls<string>(app, "create_sample");
  await app
    .getByRole("navigation", { name: "Backups" })
    .getByRole("button", { name: /^Sample/ })
    .click();
  await expect(app.getByText(/Restore test passed/)).toBeVisible({ timeout: 60_000 });
  await app.evaluate(axe);
  const wrong: string[] = [];
  const check = async (where: string) => {
    await app.waitForTimeout(500);
    for (const theme of ["light", "dark"]) {
      const found = await app.evaluate(async (t) => {
        document.documentElement.dataset.theme = t;
        await new Promise((r) => setTimeout(r, 250));
        type Result = { violations: { id: string; nodes: { html: string; failureSummary: string }[] }[] };
        const run = (window as never as { axe: { run: (d: Document, o: object) => Promise<Result> } }).axe.run;
        const r = await run(document, {
          runOnly: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"],
          rules: { region: { enabled: false } },
        });
        return r.violations.flatMap((v) => v.nodes.map((n) => `${v.id}: ${n.html.slice(0, 160)} ${n.failureSummary}`));
      }, theme);
      wrong.push(...found.map((f) => `${where} ${theme}: ${f}`));
    }
  };
  for (const page of ["Log", "Files", "Search", "Rescue", "Keep rules", "Recovery", "Setup"]) {
    await tab(app, page);
    await check(page);
  }
  await tab(app, "Rescue");
  await app.getByRole("button", { name: /^Bring back/ }).click();
  await check("Rescue dialog");
  await app.keyboard.press("Escape");
  await app.keyboard.press("Control+k");
  await check("Palette");
  await app.keyboard.press("Escape");
  await app.keyboard.press("Control+n");
  await check("New backup");
  await app.keyboard.press("Control+,");
  await check("Settings");
  await calls(app, "remove_plan", { id });
  expect(wrong).toEqual([]);
});

test("the keyboard alone finds and brings back a file", async ({ app }) => {
  test.setTimeout(90_000);
  await expect(app.getByRole("heading").first()).toBeVisible();
  const id = await calls<string>(app, "create_sample");
  await app
    .getByRole("navigation", { name: "Backups" })
    .getByRole("button", { name: /^Sample/ })
    .focus();
  await app.keyboard.press("Enter");
  await expect(app.getByText(/Restore test passed/)).toBeVisible({ timeout: 60_000 });
  await app.keyboard.press("Control+4");
  await expect(app.getByRole("heading", { name: "2 files on this computer are damaged" })).toBeVisible();
  const on = () =>
    app.evaluate(() => {
      const e = document.activeElement as HTMLElement | null;
      const box = e?.getBoundingClientRect();
      // A radio button shows it on the frame around its label.
      const frame = e?.matches("input[type=radio]") ? e.closest("label") : e;
      const s = frame ? getComputedStyle(frame) : null;
      return {
        name: e?.textContent?.trim() ?? "",
        what: `${e?.outerHTML.slice(0, 300)} ${s?.outlineStyle} ${s?.outlineWidth}`,
        seen: !!box?.width && !!s && s.outlineStyle !== "none" && Number.parseFloat(s.outlineWidth) >= 2,
      };
    });
  const reach = async (name: RegExp) => {
    for (let i = 0; i < 40; i++) {
      await app.keyboard.press("Tab");
      const at = await on();
      expect(at.seen, `focus shows on ${at.what}`).toBe(true);
      if (name.test(at.name)) return;
    }
    throw new Error(`${name} can't be reached with Tab`);
  };
  await reach(/^Bring back 2 good versions$/);
  await app.keyboard.press("Enter");
  await expect(app.getByRole("dialog")).toBeVisible();
  // Focus goes into the dialog, stays there, and comes back.
  for (let i = 0; i < 12; i++) {
    await app.keyboard.press("Tab");
    expect(await app.evaluate(() => !!document.activeElement?.closest('[role="dialog"]'))).toBe(true);
  }
  await app.keyboard.press("Escape");
  await expect(app.getByRole("dialog")).toBeHidden();
  await expect.poll(async () => (await on()).name).toBe("Bring back 2 good versions");
  await app.keyboard.press("Enter");
  await reach(/^Bring back$/);
  await app.keyboard.press("Enter");
  await expect(app.getByText(/Brought back 2 good versions/).first()).toBeVisible();
  await expect(app.getByRole("heading", { name: "No damaged files on this computer" })).toBeVisible();
  await calls(app, "remove_plan", { id });
});

test("high contrast and reduced motion are respected", async ({ app }) => {
  await expect(app.getByRole("heading").first()).toBeVisible();
  const id = await calls<string>(app, "create_sample");
  await app
    .getByRole("navigation", { name: "Backups" })
    .getByRole("button", { name: /^Sample/ })
    .click();
  await expect(app.getByText(/Restore test passed/)).toBeVisible({ timeout: 60_000 });
  await app.emulateMedia({ forcedColors: "active", reducedMotion: "reduce" });
  for (const page of ["Log", "Rescue"]) {
    await tab(app, page);
    await app.waitForTimeout(300);
    await app.screenshot({
      path: join(root, ".fixtures", "screenshots", `44-high-contrast-${page.toLowerCase()}.png`),
    });
  }
  const moving = await app.evaluate(
    () => document.getAnimations().filter((a) => Number(a.effect?.getComputedTiming().duration ?? 0) > 50).length,
  );
  expect(moving).toBe(0);
  await app.emulateMedia({ forcedColors: null, reducedMotion: null });
  await calls(app, "remove_plan", { id });
});

test("nothing clips at the sizes people use", async ({ app }) => {
  test.setTimeout(180_000);
  const long = "Household accounts with contracts and scanned letters 2019 to 2026";
  const id = await plan(app, long, {});
  await settled(app, long.slice(0, 20));
  const cdp = await app.context().newCDPSession(app);
  const wrong: string[] = [];
  for (const [w, h, scale] of [
    [1024, 700, 1],
    [1024, 700, 1.5],
    [1440, 900, 1],
    [2560, 1440, 1],
  ] as const) {
    await cdp.send("Emulation.setDeviceMetricsOverride", {
      width: w,
      height: h,
      deviceScaleFactor: scale,
      mobile: false,
    });
    for (const page of ["Log", "Files", "Search", "Rescue", "Keep rules", "Recovery", "Setup", "New", "Settings"]) {
      if (page === "New") await app.keyboard.press("Control+n");
      else if (page === "Settings") await app.keyboard.press("Control+,");
      else {
        if (page === "Log")
          await app
            .getByRole("navigation", { name: "Backups" })
            .getByRole("button", { name: new RegExp(`^${long.slice(0, 20)}`) })
            .click();
        await tab(app, page);
      }
      await app.waitForTimeout(350);
      const found = await app.evaluate(() => {
        const out: string[] = [];
        const root = document.documentElement;
        if (root.scrollWidth > root.clientWidth) out.push("page scrolls sideways");
        for (const el of document.querySelectorAll<HTMLElement>("button, h1, h2, label, input, main, main > div")) {
          const r = el.getBoundingClientRect();
          if (!r.width || el.closest(".sr-only")) continue;
          if (r.right > innerWidth + 1) out.push(`past the edge: ${el.tagName} ${el.textContent?.slice(0, 40)}`);
          if (el.tagName === "BUTTON" && el.scrollWidth > el.clientWidth + 1 && !el.querySelector(".truncate"))
            out.push(`cut off: ${el.textContent?.slice(0, 40)}`);
        }
        return out;
      });
      wrong.push(...found.map((f) => `${w}x${h}@${scale} ${page}: ${f}`));
      const at = join(root, ".fixtures", "screenshots", "sizes");
      mkdirSync(at, { recursive: true });
      await app.screenshot({
        path: join(at, `${w}x${h}${scale > 1 ? "-150" : ""}-${page.toLowerCase().replace(" ", "-")}.png`),
      });
    }
  }
  await cdp.send("Emulation.clearDeviceMetricsOverride");
  await calls(app, "remove_plan", { id });
  expect(wrong).toEqual([]);
});
