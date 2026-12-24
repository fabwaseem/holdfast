// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import type { Page } from "@playwright/test";
import { calls, expect, shoot, tab, test } from "./app";
import { docs, lab, photo, restored, root, target } from "./global";

test.describe.configure({ mode: "serial" });

function tree(dir: string, base = dir): string[] {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? tree(p, base) : [relative(base, p)];
  });
}

/** Where a drive path ends up inside a full restore. */
const under = (dest: string, original: string) => join(dest, original.replace(/^([A-Za-z]):/, "$1"));

let password = "";
const planId = async (app: Page) => (await calls<{ plan: { id: string } }[]>(app, "list_plans"))[0]?.plan.id ?? "";

// Errors wait to be dismissed, so do that like a person would.
test.afterEach(async ({ app }) => {
  const dismiss = app.getByRole("region", { name: "Messages" }).getByRole("button", { name: "Dismiss" });
  while (await dismiss.count()) await dismiss.first().click();
});

test("starts empty and says so", async ({ app }) => {
  await expect(app.getByRole("heading", { name: "Holdfast isn't looking after anything yet." })).toBeVisible();
  await shoot(app, "01-welcome");
});

test("three questions, then the password", async ({ app }) => {
  await app.getByRole("button", { name: "Set up a backup" }).last().click();
  await expect(app.getByRole("heading", { name: "What should be safe?" })).toBeVisible();
  await expect(app.getByRole("button", { name: "Next" })).toBeDisabled();
  // The usual folders are one click each, and measured honestly.
  await app.getByText("Documents", { exact: true }).click();
  await app.getByText("Pictures", { exact: true }).click();
  await expect(app.getByText(/The first backup copies about 540 kB in 32 files/)).toBeVisible();
  await shoot(app, "30-setup-usual-folders");
  await app.getByText("Documents", { exact: true }).click();
  await app.getByText("Pictures", { exact: true }).click();
  await expect(app.getByRole("button", { name: "Next" })).toBeDisabled();
  await app.getByLabel("Folder path").fill(docs);
  await app.getByRole("button", { name: "Add" }).click();
  await expect(app.getByText(/The first backup copies about 360 kB in 43 files/)).toBeVisible();
  await shoot(app, "02-setup-what");
  await app.getByRole("button", { name: "Next" }).click();

  // A backup inside its own source is refused.
  await app.getByLabel("Folder", { exact: true }).fill(join(docs, "backup"));
  await app.getByRole("button", { name: "Next" }).click();
  await expect(app.getByRole("alert")).toContainText("can't be kept in a folder that is being backed up");
  await app.getByLabel("Folder", { exact: true }).fill(join(target, "Papers"));
  await shoot(app, "03-setup-where");
  await app.getByLabel("Folder", { exact: true }).press("Enter");

  await expect(app.getByRole("heading", { name: "When should it run?" })).toBeVisible();
  await expect(app.getByText("This is the same drive your files are on.")).toBeVisible();
  await app.getByText("Only when I start it").click();
  await app.getByRole("switch", { name: "Also when the drive is connected" }).click();
  await shoot(app, "04-setup-when");
  await app.getByRole("button", { name: "Next" }).click();

  const shown = app.getByRole("status", { name: "Password" });
  await expect(shown).toHaveText(/\S{10,}/);
  password = (await shown.innerText()).trim();
  await expect(app.frameLocator("iframe").getByRole("heading", { name: /Recovery sheet for/ })).toBeVisible();
  await expect(app.frameLocator("iframe").locator("body")).not.toContainText(password);
  await shoot(app, "05-setup-password");
  // Going back a step keeps the password that may be on paper already.
  await app.getByRole("button", { name: /^3\. When/ }).click();
  await app.getByRole("button", { name: "Next" }).click();
  await expect(shown).toHaveText(password);
  await app.getByRole("button", { name: "I've written it down" }).click();

  await app.getByLabel("Password from the sheet").fill("not the password");
  await app.getByRole("checkbox").click();
  await app.getByRole("button", { name: "Create the backup" }).click();
  await expect(app.getByRole("alert")).toContainText("That isn't the password.");
  expect(existsSync(join(target, "Papers", "config"))).toBe(false);

  await app.getByLabel("Password from the sheet").fill(password);
  await app.getByRole("button", { name: "Create the backup" }).click();
  await expect(app.getByRole("heading", { name: "Everything is backed up." })).toBeVisible();
  await expect(app.getByText(/Backed up 43 files/)).toBeVisible();
  // A restore test follows the first backup by itself.
  await expect(app.getByText(/Restore test passed for/)).toBeVisible();
  await expect(app.getByText("All 43 files have been restored and came back right")).toBeVisible();
  // Whoever finds the drive without this computer can read what to do.
  const note = readFileSync(join(target, "Papers", "HOW TO GET THESE FILES BACK.html"), "utf8");
  expect(note).toContain("Recovery sheet");
  expect(note).not.toContain("My papers");
  await shoot(app, "06-log-first");
});

test("a locked file makes the backup incomplete, and it says which", async ({ app }) => {
  const file = join(docs, "Letter.txt");
  writeFileSync(file, "Dear Sam,\nthe roof is fixed.\nThe gate is not.\n");
  const holder: ChildProcess = spawn("powershell", [
    "-NoProfile",
    "-Command",
    `$f=[IO.File]::Open('${file}','Open','Read','None'); 'held'; Start-Sleep 60`,
  ]);
  await new Promise<void>((ok) => holder.stdout?.once("data", () => ok()));
  await app.getByRole("button", { name: "Back up now" }).first().click();
  await expect(app.getByRole("heading", { name: "Backed up, but some files are missing." })).toBeVisible();
  await expect(app.getByText("Backed up 42 files, but 1 file couldn't be read")).toBeVisible();
  await app.getByRole("button", { name: "Details" }).first().click();
  await expect(app.getByText("In use by another program")).toBeVisible();
  await shoot(app, "07-log-locked");
  holder.kill();
  await new Promise((r) => setTimeout(r, 500));
  await app.getByRole("button", { name: "Back up now" }).first().click();
  await expect(app.getByRole("heading", { name: "Everything is backed up." })).toBeVisible();
});

test("browse, look at versions, compare", async ({ app }) => {
  writeFileSync(join(docs, "Letter.txt"), "Dear Sam,\nthe roof is fixed.\nThe gate is fixed too.\n");
  rmSync(join(docs, "Tax", "2025", "Return.csv"));
  await app.keyboard.press("Control+b");
  await expect(app.getByText(/1 file no longer there/)).toBeVisible();
  await tab(app, "Files");
  await app.getByRole("option", { name: /Letter.txt/ }).click();
  await expect(app.getByText("3 versions")).toBeVisible();
  await shoot(app, "08-files");
  await app.getByRole("button", { name: "Compare with older" }).first().click();
  const dialog = app.getByRole("dialog");
  await expect(dialog.getByText("The gate is fixed too.")).toBeVisible();
  await expect(dialog.getByText("The gate is not.")).toBeVisible();
  await expect(dialog.locator(".bg-add")).toHaveCount(1);
  await expect(dialog.locator(".bg-cut")).toHaveCount(1);
  await shoot(app, "09-compare");
  await app.keyboard.press("Escape");

  await app.getByRole("button", { name: "See changes" }).click();
  await expect(app.getByText("0 new, 1 changed, 1 gone")).toBeVisible();
  await shoot(app, "10-changes");
  await app.getByRole("button", { name: "Back to files" }).click();

  // Walk back along the coast with the keyboard: the deleted file is there.
  await app.getByRole("slider").focus();
  await app.keyboard.press("Home");
  await app.getByRole("option", { name: /^.*Tax/ }).dblclick();
  await app.getByRole("option", { name: /2025/ }).dblclick();
  await expect(app.getByRole("option", { name: /Return.csv/ })).toBeVisible();
});

test("search finds what was deleted", async ({ app }) => {
  await app.keyboard.press("Control+k");
  await app.getByRole("combobox").fill("return");
  await shoot(app, "11-palette");
  await app.getByRole("option", { name: /Find files named/ }).click();
  await expect(app.getByText("No longer there")).toBeVisible();
  await shoot(app, "12-search");
  await app.getByText("Return.csv").first().click();
  await app.getByRole("button", { name: "Restore", exact: true }).click();
  await app.getByLabel("Folder to restore to").fill(join(restored, "one"));
  await shoot(app, "13-restore");
  await app.getByRole("dialog").getByRole("button", { name: "Restore", exact: true }).click();
  await expect(app.getByText(/Restored 1 file/).first()).toBeVisible();
  const found = tree(join(restored, "one"));
  expect(found).toHaveLength(1);
  expect(readFileSync(join(restored, "one", found[0] ?? ""), "utf8")).toBe("Item,Amount\nIncome,21000\nTax,1800\n");
});

test("a lost file is found without knowing its name", async ({ app }) => {
  rmSync(join(docs, "Photos", "IMG_1039.jpg"));
  renameSync(join(docs, "Photos", "IMG_1038.jpg"), join(docs, "Photos", "Best one.jpg"));
  await calls(app, "run_backup", { id: await planId(app) });
  await tab(app, "Search");
  await app.getByRole("searchbox").fill("");
  await expect(app.getByRole("heading", { name: /Not on this computer any more/ })).toBeVisible();
  const list = app.getByRole("listitem").filter({ hasText: "No longer there" });
  await expect(list).toHaveCount(2, { timeout: 20_000 });
  await expect(list.first()).toContainText("IMG_1039.jpg");
  await expect(list.last()).toContainText("Return.csv");
  await expect(app.getByText("IMG_1038.jpg")).toHaveCount(0);
  await list.first().getByRole("button").click();
  await shoot(app, "38-lost-files");
  await app.getByRole("button", { name: "Restore", exact: true }).click();
  await app.getByLabel("Folder to restore to").fill(join(restored, "photo"));
  await app.getByRole("dialog").getByRole("button", { name: "Restore", exact: true }).click();
  await expect(app.getByText(/Restored 1 file/).first()).toBeVisible();
  const back = tree(join(restored, "photo"))[0] ?? "";
  expect(readFileSync(join(restored, "photo", back))).toEqual(photo(39));
  // As it was, for the tests that follow.
  renameSync(join(docs, "Photos", "Best one.jpg"), join(docs, "Photos", "IMG_1038.jpg"));
  writeFileSync(join(docs, "Photos", "IMG_1039.jpg"), readFileSync(join(restored, "photo", back)));
  await calls(app, "run_backup", { id: await planId(app) });
  await tab(app, "Log");
  await expect(app.getByText("2 files new or changed").first()).toBeVisible();
});

test("a search with no match, and a restore that can't start", async ({ app }) => {
  await tab(app, "Search");
  await app.getByRole("searchbox").fill("nothing by this name");
  await expect(app.getByRole("heading", { name: "No file by that name" })).toBeVisible();
  await shoot(app, "34-search-empty");
  await tab(app, "Files");
  await app.getByRole("button", { name: "Restore everything" }).click();
  await app.getByLabel("Folder to restore to").fill("Q:\\nowhere");
  await app.getByRole("dialog").getByRole("button", { name: "Restore", exact: true }).click();
  await expect(
    app
      .getByRole("alert")
      .or(app.getByText(/^Restore failed/))
      .first(),
  ).toBeVisible();
  await shoot(app, "35-restore-error");
  await app.keyboard.press("Escape");
});

test("restore everything, byte for byte", async ({ app }) => {
  await tab(app, "Files");
  await app.getByRole("slider").focus();
  await app.keyboard.press("End");
  await app.getByRole("button", { name: "This computer" }).click();
  await app.getByRole("button", { name: "Restore everything" }).click();
  await app.getByLabel("Folder to restore to").fill(join(restored, "all"));
  await app.getByRole("dialog").getByRole("button", { name: "Restore", exact: true }).click();
  await expect(app.getByText(/Restored 42 files/).first()).toBeVisible();
  const back = under(join(restored, "all"), docs);
  expect(tree(back).sort()).toEqual(tree(docs).sort());
  for (const f of tree(docs)) expect(readFileSync(join(back, f)).equals(readFileSync(join(docs, f))), f).toBe(true);
});

test("the repository reads back without any Holdfast code", () => {
  const out = execFileSync("node", [join(root, "scripts", "verify-format.mjs"), join(target, "Papers"), docs], {
    env: { ...process.env, HOLDFAST_PASSWORD: password },
    encoding: "utf8",
  });
  expect(out).toContain("42 files");
});

test("scrambled files raise the alarm, and each good version comes back", async ({ app }) => {
  test.setTimeout(150_000);
  const photos = join(docs, "Photos");
  const before = new Map(readdirSync(photos).map((f) => [f, readFileSync(join(photos, f))]));
  await tab(app, "Log");
  for (const f of before.keys()) {
    const noise = new Uint8Array(9000);
    crypto.getRandomValues(noise);
    noise[0] = 1;
    writeFileSync(join(photos, f), noise);
    // Half of them get a stranger's ending as well.
    if (Number(f.slice(4, 8)) % 2) renameSync(join(photos, f), join(photos, `${f}.x9f`));
  }
  // Nobody pressed anything. Windows said the files changed.
  await expect(app.getByRole("heading", { name: "Files are being scrambled." })).toBeVisible({ timeout: 40_000 });
  await expect(app.getByText(/Unplug the backup drive now/)).toBeVisible();
  await shoot(app, "40-alarm");
  await app.getByRole("button", { name: "See the files" }).first().click();
  await expect(app.getByRole("heading", { name: "40 files on this computer are damaged" })).toBeVisible();
  await expect(app.getByText("Something may still be scrambling files.")).toBeVisible();
  await expect(app.getByRole("option", { name: /IMG_1001\.jpg.*Now called IMG_1001\.jpg\.x9f/ })).toBeVisible();
  await shoot(app, "41-rescue");

  await tab(app, "Log");
  await app.getByRole("button", { name: "Back up now" }).first().click();
  await expect(app.getByText(/look encrypted/)).toBeVisible();
  await shoot(app, "14-unusual");
  await tab(app, "Keep rules");
  await app.getByLabel(/The newest/).fill("1");
  await expect(app.getByText(/Removing is on hold/)).toBeVisible();
  await tab(app, "Log");
  await app.getByRole("button", { name: "I made these changes" }).first().click();
  await expect(app.getByRole("heading", { name: "Backed up, but 40 files are damaged." })).toBeVisible();

  await tab(app, "Rescue");
  await app.getByRole("button", { name: "Bring back 40 good versions" }).click();
  await shoot(app, "42-rescue-dialog");
  await app.getByRole("dialog").getByRole("button", { name: "Bring back", exact: true }).click();
  await expect(app.getByText(/Brought back 40 good versions/).first()).toBeVisible();
  for (const [f, was] of before) expect(readFileSync(join(photos, f)).equals(was), f).toBe(true);
  expect(readdirSync(photos)).toHaveLength(40);
  const aside = join(docs, "Set aside by Holdfast");
  expect(tree(aside)).toHaveLength(40);
  await expect(app.getByRole("heading", { name: "No damaged files on this computer" })).toBeVisible();
  await tab(app, "Log");
  await expect(app.getByText(/Right after good versions were brought back/)).toBeVisible();
  await expect(app.getByRole("heading", { name: "Everything is backed up." })).toBeVisible();
  rmSync(aside, { recursive: true });
  await calls(app, "run_backup", { id: await planId(app) });
  await expect(app.getByRole("heading", { name: "Everything is backed up." })).toBeVisible();
});

test("a rescue works by keyboard, and a file called fine stays quiet", async ({ app }) => {
  const [one, two] = ["IMG_1010.jpg", "IMG_1011.jpg"].map((f) => join(docs, "Photos", f)) as [string, string];
  const was = [readFileSync(one), readFileSync(two)];
  writeFileSync(one, Buffer.alloc(9000));
  writeFileSync(two, "");
  await tab(app, "Rescue");
  await app.getByRole("button", { name: "Look again" }).click();
  await expect(app.getByRole("heading", { name: "2 files on this computer are damaged" })).toBeVisible();
  const list = app.getByRole("listbox", { name: "Damaged files" });
  await list.focus();
  await app.keyboard.press("Space");
  await expect(app.getByText("1 of 2 chosen")).toBeVisible();
  await app.getByRole("button", { name: "This file is fine" }).click();
  await expect(app.getByRole("heading", { name: "1 file on this computer is damaged" })).toBeVisible();
  await app.getByRole("button", { name: "Look again" }).click();
  await expect(app.getByRole("heading", { name: "1 file on this computer is damaged" })).toBeVisible();
  writeFileSync(one, was[0] as Buffer);
  writeFileSync(two, was[1] as Buffer);
  await app.getByRole("button", { name: "Look again" }).click();
  await expect(app.getByRole("heading", { name: "No damaged files on this computer" })).toBeVisible();
  await shoot(app, "43-rescue-none");
});

test("keep rules show what goes, and ask first", async ({ app }) => {
  await tab(app, "Keep rules");
  await app.getByLabel(/The newest/).fill("2");
  await app.getByLabel(/One a day/).fill("0");
  await app.getByLabel(/One a week/).fill("0");
  await app.getByLabel(/One a month/).fill("0");
  await app.getByLabel(/One a year/).fill("0");
  await expect(app.getByText("Keeps 2, would remove 7 snapshots")).toBeVisible();
  await expect(app.getByRole("heading", { name: "These rules would leave only 2 snapshots" })).toBeVisible();
  const go = app.getByRole("button", { name: "Remove 7 snapshots" });
  const enough = app.getByRole("checkbox", { name: "2 snapshots are enough for me" });
  await expect(go).toBeDisabled();
  await shoot(app, "15-keep");
  await enough.click();
  await expect(go).toBeEnabled();
  // Different rules are a different question.
  await app.getByLabel(/The newest/).fill("3");
  await expect(app.getByText("Keeps 3, would remove 6 snapshots")).toBeVisible();
  await expect(app.getByRole("button", { name: "Remove 6 snapshots" })).toBeDisabled();
  await app.getByLabel(/The newest/).fill("2");
  await expect(go).toBeVisible();
  if (!(await enough.isChecked())) await enough.click();
  await app.getByRole("button", { name: "Remove 7 snapshots" }).click();
  const ask = app.getByRole("alertdialog");
  await expect(ask.getByText(/Frees about/)).toBeVisible();
  await expect(ask.getByRole("button", { name: "Remove 7 snapshots" })).toBeDisabled();
  await shoot(app, "16-keep-confirm");
  await ask.getByRole("checkbox").click();
  await ask.getByRole("button", { name: "Remove 7 snapshots" }).click();
  await expect(app.getByText("Keeps all 2 snapshots")).toBeVisible();
});

test("recovery sheet, password check and restore test", async ({ app }) => {
  for (const i of [0, 1, 2]) writeFileSync(join(docs, "Photos", `IMG_100${i}.jpg`), photo(100 + i));
  await calls(app, "run_backup", { id: await planId(app) });
  await tab(app, "Recovery");
  await expect(app.frameLocator("iframe").getByText("restic -r").first()).toBeVisible();
  // Three photos and a letter changed since the last test, and the page says so.
  await expect(
    app.getByRole("heading", { name: "38 of 42 files have been restored and came back right" }),
  ).toBeVisible();
  await shoot(app, "17-recovery");
  await app.getByRole("button", { name: "Test the rest now" }).click();
  await expect(app.getByRole("heading", { name: "All 42 files have been restored and came back right" })).toBeVisible();
  await app.getByRole("button", { name: "Show the proof as a page" }).click();
  const page = app.getByRole("dialog").frameLocator("iframe");
  await expect(page.getByRole("heading", { name: "All 42 files have been restored and checked." })).toBeVisible();
  await expect(page.getByText("check --read-data")).toBeVisible();
  await expect(page.locator("body")).not.toContainText(password);
  await shoot(app, "39-proof-page");
  await app.keyboard.press("Escape");
  await app.getByLabel("Password", { exact: true }).fill("wrong wrong wrong");
  await app.getByRole("button", { name: "Check it" }).click();
  await expect(app.getByRole("alert")).toBeVisible();
  await app.getByLabel("Password", { exact: true }).fill(password);
  await app.getByRole("button", { name: "Check it" }).click();
  await expect(app.getByText("That's the right password")).toBeVisible();
  await app.getByText("Check the stored data without restoring").click();
  await app.getByRole("button", { name: "Read everything back" }).click();
  await expect(app.getByText(/Read back 100% of the stored data, all sound/)).toBeVisible();
});

test("damage in the backup is found and named", async ({ app }) => {
  const plans = await calls<{ plan: { id: string } }[]>(app, "list_plans");
  const id = plans[0]?.plan.id ?? "";
  const data = join(target, "Papers", "data");
  const packs = tree(data).map((f) => join(data, f));
  const originals = packs.map((p) => [p, readFileSync(p)] as const);
  for (const [p, b] of originals) {
    const bad = Buffer.from(b);
    const at = Math.floor(bad.length / 2);
    bad[at] = (bad[at] ?? 0) ^ 0xff;
    writeFileSync(p, bad);
  }
  await calls(app, "run_check", { id, percent: 100 });
  await tab(app, "Log");
  await expect(app.getByRole("heading", { name: "This backup is damaged." })).toBeVisible();
  await shoot(app, "18-damaged");
  for (const [p, b] of originals) writeFileSync(p, b);
  await app.getByRole("button", { name: "Read everything back" }).click();
  await expect(app.getByRole("heading", { name: "Everything is backed up." })).toBeVisible();
});

test("a missing drive is waited for", async ({ app }) => {
  const place = join(target, "Papers");
  const away = join(target, "Away");
  renameSync(place, away);
  await expect(app.getByText(/isn't connected/)).toBeVisible({ timeout: 20_000 });
  await expect(app.getByRole("button", { name: "Back up now" }).first()).toBeDisabled();
  await shoot(app, "19-drive-away");
  renameSync(away, place);
  await expect(app.getByRole("button", { name: "Back up now" }).first()).toBeEnabled({ timeout: 20_000 });
});

test("setup can be changed, and removal undone", async ({ app }) => {
  await tab(app, "Setup");
  await app.getByLabel("Shown in the list").fill("Papers");
  await app.getByText("Every week", { exact: true }).click();
  await shoot(app, "20-setup");
  await app.getByRole("button", { name: "Save changes" }).click();
  await expect(app.getByRole("navigation", { name: "Backups" }).getByText("Papers")).toBeVisible();
  await app.getByRole("button", { name: "Take off the list" }).click();
  await expect(app.getByRole("heading", { name: "Holdfast isn't looking after anything yet." })).toBeVisible();
  expect(existsSync(join(target, "Papers", "config"))).toBe(true);
  await app.getByRole("button", { name: "Undo" }).click();
  await expect(app.getByRole("heading", { name: "Everything is backed up." })).toBeVisible();
});

test("the same backup opens from scratch with only the password", async ({ app }) => {
  await app.keyboard.press("Control+k");
  await app.getByRole("combobox").fill("open an existing");
  await app.keyboard.press("Enter");
  await app.getByLabel("Folder", { exact: true }).fill(join(target, "Papers"));
  await app.getByLabel("Password from the sheet").fill(password);
  await shoot(app, "21-open-existing");
  await app.getByRole("button", { name: "Open the backup" }).click();
  await expect(app.getByRole("tab", { name: "Files" })).toHaveAttribute("aria-selected", "true");
  await expect(app.getByRole("option", { name: /Letter.txt/ })).toBeVisible();
  await tab(app, "Log");
  await expect(app.getByRole("heading", { name: "Open for restoring only." })).toBeVisible();
  // Damage can be looked for on a computer that never had the files.
  await tab(app, "Rescue");
  await app.getByRole("button", { name: "Look now" }).click();
  await expect(app.getByRole("heading", { name: "No damaged files in this backup" })).toBeVisible();
});

test("a running backup can be paused, carried on and stopped", async ({ app }) => {
  const big = join(docs, "Big.bin");
  const part = new Uint8Array(65_536);
  const chunks = Array.from({ length: 4800 }, () => Buffer.from(crypto.getRandomValues(part)));
  writeFileSync(big, Buffer.concat(chunks));
  await app.getByRole("button", { name: /^Papers/ }).click();
  await tab(app, "Log");
  await app.getByRole("button", { name: "Back up now" }).click();
  await app.getByRole("button", { name: "Pause" }).click();
  await expect(app.getByRole("heading", { name: "The backup is paused." })).toBeVisible();
  await shoot(app, "27-paused");
  await app.getByRole("button", { name: "Carry on" }).click();
  await app.getByRole("button", { name: "Stop" }).click();
  await expect(app.getByText("Backup stopped")).toBeVisible();
  await expect(app.getByText("What was already copied is reused next time.")).toBeVisible();
  await app.getByRole("button", { name: "Back up now" }).click();
  await expect(app.getByText("Backed up 43 files, 315 MB")).toBeVisible({ timeout: 40_000 });
  rmSync(big);
});

test("server and storage forms", async ({ app }) => {
  await app.keyboard.press("Control+n");
  await app.getByLabel("Folder path").fill(docs);
  await app.getByRole("button", { name: "Add" }).click();
  await app.getByRole("button", { name: "Next" }).click();
  await app.getByRole("radio", { name: /^A server/ }).click();
  await app.getByLabel("Server", { exact: true }).fill("127.0.0.1");
  await app.getByLabel("Port").fill("9");
  await app.getByRole("button", { name: "Check the server's identity" }).click();
  await expect(app.getByRole("alert")).toBeVisible({ timeout: 25_000 });
  await expect(app.getByRole("button", { name: "Next" })).toBeDisabled();
  await shoot(app, "28-setup-sftp");
  await app.getByRole("radio", { name: /^Online storage/ }).click();
  await shoot(app, "29-setup-s3");
});

test("a network folder works through its share path", async ({ app }) => {
  // This computer's own drive, reached as a share. Still inside the fixtures.
  const share = String.raw`\\localhost\X$`.replace("X", lab.charAt(0).toLowerCase()) + join(lab.slice(2), "Network");
  let reachable = true;
  try {
    mkdirSync(share, { recursive: true });
  } catch {
    reachable = false;
  }
  test.skip(!reachable, "this account can't open its own drive as a share");
  const place = await calls<{ found: string; target: { kind: string } }>(app, "check_place", {
    target: { kind: "network", path: join(share, "Papers") },
    secret: null,
    sources: [docs],
  });
  expect(place).toMatchObject({ found: "free", target: { kind: "network" } });
  const words = "correct horse battery staple";
  const id = await calls<string>(app, "create_plan", {
    draft: {
      name: "Over the network",
      sources: [docs],
      target: place.target,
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
  await app.getByRole("button", { name: /Over the network/ }).click();
  await expect(app.getByRole("heading", { name: "Everything is backed up." })).toBeVisible({ timeout: 40_000 });
  await expect(app.getByText(/Restore test passed for/)).toBeVisible({ timeout: 40_000 });
  await calls(app, "remove_plan", { id });
});

test("settings, export and shortcuts", async ({ app }) => {
  await app.keyboard.press("Control+,");
  await expect(app.getByRole("heading", { name: "Settings" })).toBeVisible();
  await app.getByText("Night").click();
  await expect(app.locator("html")).toHaveAttribute("data-theme", "dark");
  await app.getByText("Day", { exact: true }).click();
  await expect(app.locator("html")).toHaveAttribute("data-theme", "light");
  await app.getByRole("switch", { name: "Start with Windows" }).click();
  await expect(app.getByText("This is a test run, so nothing is registered with Windows.")).toBeVisible();
  await shoot(app, "22-settings");
  // The buttons open Explorer and the browser, so they are only looked at.
  const licences = app.getByRole("button", { name: "Open the licences" });
  await licences.scrollIntoViewIfNeeded();
  await expect(app.getByRole("button", { name: "fabwaseem.com" })).toBeVisible();
  await expect(app.getByText(/GNU Affero General Public License, version 3\./)).toBeVisible();
  await shoot(app, "46-about");
  if (process.env.HOLDFAST_EXE) {
    const beside = join(process.env.HOLDFAST_EXE, "..", "licences");
    expect(readFileSync(join(beside, "LICENSE.txt"), "utf8")).toContain("GNU AFFERO GENERAL PUBLIC LICENSE");
    expect(readFileSync(join(beside, "THIRD-PARTY-NOTICES.txt"), "utf8")).toContain("rustic_core");
  }
  const out = join(lab, "export.json");
  await calls(app, "export_data", { path: out });
  const text = readFileSync(out, "utf8");
  expect(JSON.parse(text).backups).toHaveLength(2);
  expect(text).not.toContain(password);
  await app.keyboard.press("F1");
  await expect(app.getByRole("dialog", { name: "Keyboard shortcuts" })).toBeVisible();
  await shoot(app, "23-shortcuts");
  await app.keyboard.press("Escape");
});

test("sample history draws the coast", async ({ app }) => {
  test.setTimeout(120_000);
  const id = await calls<string>(app, "create_sample");
  mkdirSync(lab, { recursive: true });
  await app.getByRole("button", { name: /Sample documents/ }).click();
  await expect(app.getByText(/Restore test passed for/).first()).toBeVisible({ timeout: 60_000 });
  await expect(app.getByRole("slider")).toBeVisible();
  await shoot(app, "24-sample-log");
  await tab(app, "Files");
  await app.getByRole("slider").focus();
  for (let i = 0; i < 12; i++) await app.keyboard.press("ArrowLeft");
  await expect(app.getByRole("option").first()).toBeVisible();
  await shoot(app, "25-sample-files");
  await tab(app, "Keep rules");
  await expect(app.getByText(/would remove/)).toBeVisible();
  await shoot(app, "26-sample-keep");
  expect(id).toMatch(/^sample/);
});
