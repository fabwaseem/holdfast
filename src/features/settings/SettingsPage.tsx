// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { save } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { Button, Choice, Switch } from "@/components/ui/controls";
import { Section } from "@/features/setup/SetupPage";
import { ipc, type Theme } from "@/lib/ipc";
import { os, passwordStore, system } from "@/lib/os";
import { fail, useApp } from "@/lib/store";

export function SettingsPage() {
  const { start, setTheme, saveSettings, toast, setOverlay } = useApp();
  const [auto, setAuto] = useState(start?.startsWithWindows ?? false);
  const [update, setUpdate] = useState<string | null>(null);
  if (!start) return null;
  const { settings } = start;

  const exportAll = async () => {
    try {
      const path = await save({
        title: "Export Holdfast's data",
        defaultPath: "holdfast-export.json",
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
      if (!path) return;
      await ipc.exportData(path);
      toast({ tone: "plain", title: "Exported", body: "Passwords aren't in the file." });
    } catch (e) {
      fail(e);
    }
  };

  return (
    <div className="max-w-[860px] px-6 pt-6 min-[1600px]:mx-auto min-[1600px]:pt-12 pb-10">
      <h1 className="pb-4 text-status">Settings</h1>
      <Section title="Look">
        <Choice<Theme>
          label="Theme"
          value={settings.theme}
          onChange={setTheme}
          options={[
            { value: "system", label: `Same as ${system}` },
            { value: "light", label: "Day" },
            { value: "dark", label: "Night" },
          ]}
        />
      </Section>
      <Section title="Running">
        <Switch
          label="Keep running when the window is closed"
          hint="Scheduled backups only run while Holdfast is running. It waits by the clock, as a small lamp."
          checked={settings.keepInTray}
          onChange={(keepInTray) => saveSettings({ keepInTray })}
        />
        <Switch
          label="Tell me when a backup needs attention"
          hint="A notification, once each time something gets worse. An unplugged drive isn't worth one until the backup is out of date."
          checked={settings.notify}
          onChange={(notify) => saveSettings({ notify })}
        />
        <Switch
          label="Notice files being scrambled as it happens"
          hint="The system tells Holdfast which backed-up files change. When many change within minutes, it looks at a few of them. Drives you can unplug are only looked at with each backup."
          checked={settings.watch}
          onChange={(watch) => saveSettings({ watch })}
        />
        <Switch
          label={os === "windows" ? "Start with Windows" : "Start when I log in"}
          hint="Without this, start Holdfast yourself after a restart. A missed backup then catches up."
          checked={auto}
          onChange={(on) => {
            setAuto(on);
            ipc.startWithWindows(on).catch((e) => {
              setAuto(!on);
              fail(e);
            });
          }}
        />
      </Section>
      <Section title="Your data">
        <p>
          Holdfast's own records are in <span className="selectable break-all">{start.dataDir}</span>. Passwords are in
          {passwordStore}.
        </p>
        <div className="flex gap-2">
          <Button onClick={() => ipc.openFolder({ kind: "data" }).catch(fail)}>Open the folder</Button>
          <Button onClick={() => ipc.openFolder({ kind: "logs" }).catch(fail)}>Open the log files</Button>
          <Button onClick={exportAll}>Export everything</Button>
        </div>
      </Section>
      <Section title="Keyboard">
        <Button className="self-start" onClick={() => setOverlay("shortcuts")}>
          Show the shortcuts
        </Button>
      </Section>
      <Section title="About">
        <p>
          Holdfast {start.version}. Free software under the GNU Affero General Public License, version 3. Backups are in
          the open restic format, made with the rustic_core library.
        </p>
        <p>
          Made by Waseem Anjum, <PageLink page="author">fabwaseem.com</PageLink>. The source code is at{" "}
          <PageLink page="source">github.com/fabwaseem/holdfast</PageLink>.
        </p>
        <Button className="self-start" onClick={() => ipc.openFolder({ kind: "licences" }).catch(fail)}>
          Open the licences
        </Button>
        <p>
          It only connects to the server or storage you set up for a backup
          {start.updatesConfigured ? ", and to look for updates when you ask" : ""}. Nothing is reported to anyone.
        </p>
        {start.updatesConfigured ? (
          <div className="flex items-center gap-3">
            <Button
              onClick={() =>
                ipc
                  .checkUpdate()
                  .then((v) => setUpdate(v ?? ""))
                  .catch(fail)
              }
            >
              Look for updates
            </Button>
            {update === "" && "This is the newest version."}
            {update && (
              <Button look="lamp" onClick={() => ipc.installUpdate().catch(fail)}>
                Install {update}
              </Button>
            )}
          </div>
        ) : (
          <p className="text-dim">This build can't update itself. Look for new versions where you got it.</p>
        )}
        {start.test && <p className="font-semibold">This is a test run with its own data folder.</p>}
      </Section>
    </div>
  );
}

function PageLink({ page, children }: { page: "author" | "source"; children: string }) {
  return (
    <button
      type="button"
      className="rounded-control underline underline-offset-2 hover:bg-hover"
      onClick={() => ipc.openPage(page).catch(fail)}
    >
      {children}
    </button>
  );
}
