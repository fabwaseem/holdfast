// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Tooltip } from "@base-ui/react/tooltip";
import { useEffect } from "react";
import { cx, Keys } from "@/components/ui/controls";
import { Loading, Trouble } from "@/components/ui/feedback";
import { FilesPage } from "@/features/files/FilesPage";
import { RestoreDialog } from "@/features/files/RestoreDialog";
import { KeepPage } from "@/features/keep/KeepPage";
import { LogPage } from "@/features/log/LogPage";
import { Palette, Shortcuts } from "@/features/palette/Palette";
import { RecoveryPage } from "@/features/recovery/RecoveryPage";
import { RescuePage } from "@/features/rescue/RescuePage";
import { SearchPage } from "@/features/search/SearchPage";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { SetupPage } from "@/features/setup/SetupPage";
import { OpenExisting, Wizard } from "@/features/setup/Wizard";
import { JobStrip } from "@/features/shell/JobStrip";
import { Messages } from "@/features/shell/Messages";
import { SideList } from "@/features/shell/SideList";
import { TitleBar } from "@/features/shell/TitleBar";
import { Welcome } from "@/features/welcome/Welcome";
import { usePlans } from "@/lib/data";
import { ipc, type PlanView } from "@/lib/ipc";
import { held } from "@/lib/os";
import { fail, PAGES, type Page, pageName, type Screen, useApp } from "@/lib/store";

const bodies: Record<Page, (p: { view: PlanView }) => React.ReactNode> = {
  log: LogPage,
  files: FilesPage,
  search: SearchPage,
  rescue: RescuePage,
  keep: KeepPage,
  recovery: RecoveryPage,
  setup: SetupPage,
};

/** Pages whose tab is title enough for those who see it. */
const headless: Page[] = ["files", "search", "setup"];
/** Pages that manage their own scrolling. */
const fixed: Page[] = ["files", "search", "rescue", "keep", "setup"];

export function App() {
  const { screen, overlay, restoring, go } = useApp();
  const plans = usePlans();
  useShortcuts(plans.data ?? []);
  // "Home" is whatever makes sense right now.
  const shown: Screen =
    screen.at === "home" || (screen.at === "plan" && plans.data && !plans.data.some((p) => p.plan.id === screen.id))
      ? plans.data?.[0]
        ? { at: "plan", id: plans.data[0].plan.id, page: "log" }
        : { at: "home" }
      : screen;
  const view = shown.at === "plan" ? plans.data?.find((p) => p.plan.id === shown.id) : undefined;
  // biome-ignore lint/correctness/useExhaustiveDependencies: settle on the page that was worked out
  useEffect(() => {
    if (plans.data && shown !== screen && shown.at === "plan") go(shown);
  }, [plans.data, screen]);

  return (
    <Tooltip.Provider delay={500}>
      <div className="flex h-full flex-col">
        <TitleBar />
        <div className="flex min-h-0 flex-1">
          <SideList plans={plans.data ?? []} />
          <main className="flex min-w-0 flex-1 flex-col border-line border-t border-l bg-page">
            {plans.isPending && (
              <div className="px-6">
                <Loading>Opening your backups</Loading>
              </div>
            )}
            {plans.isError && <Trouble className="m-6" fault={plans.error} onRetry={() => plans.refetch()} />}
            {plans.data && shown.at === "home" && <Welcome />}
            {shown.at === "new" && (
              <div className="min-h-0 flex-1 overflow-auto">
                {shown.mode === "create" ? <Wizard key="new" /> : <OpenExisting />}
              </div>
            )}
            {shown.at === "settings" && (
              <div className="min-h-0 flex-1 overflow-auto">
                <SettingsPage />
              </div>
            )}
            {shown.at === "plan" && view && <PlanScreen key={view.plan.id} view={view} page={shown.page} />}
            <Messages />
          </main>
        </div>
      </div>
      {overlay === "palette" && <Palette />}
      {overlay === "shortcuts" && <Shortcuts />}
      {restoring && <RestoreDialog key={restoring.request.snapshot} ask={restoring} />}
    </Tooltip.Provider>
  );
}

function PlanScreen({ view, page }: { view: PlanView; page: Page }) {
  const go = useApp((s) => s.go);
  const Body = bodies[page];
  const id = view.plan.id;
  return (
    <>
      <div
        role="tablist"
        aria-label={view.plan.name}
        className="flex h-[40px] shrink-0 items-end gap-1 border-line border-b px-4"
        onKeyDown={(e) => {
          const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
          if (!step) return;
          const next = PAGES[(PAGES.indexOf(page) + step + PAGES.length) % PAGES.length] ?? "log";
          go({ at: "plan", id, page: next });
          document.getElementById(`tab-${next}`)?.focus();
        }}
      >
        {PAGES.map((p, i) => (
          <Keys key={p} keys={`Ctrl ${i + 1}`}>
            <button
              id={`tab-${p}`}
              type="button"
              role="tab"
              aria-selected={p === page}
              aria-controls="page"
              tabIndex={p === page ? 0 : -1}
              onClick={() => go({ at: "plan", id, page: p })}
              className={cx(
                "-mb-px h-[34px] border-b-2 px-2.5",
                p === page ? "border-chalk font-semibold" : "border-transparent text-dim hover:text-chalk",
              )}
            >
              {pageName[p]}
            </button>
          </Keys>
        ))}
      </div>
      <div
        key={page}
        id="page"
        role="tabpanel"
        aria-labelledby={`tab-${page}`}
        className={cx("min-h-0 flex-1", fixed.includes(page) ? "overflow-hidden" : "overflow-auto")}
      >
        {headless.includes(page) && (
          <h1 className="sr-only">
            {pageName[page]} of {view.plan.name}
          </h1>
        )}
        <Body view={view} />
      </div>
      <JobStrip planId={id} />
    </>
  );
}

function useShortcuts(plans: PlanView[]) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const s = useApp.getState();
      if (e.key === "F1") {
        e.preventDefault();
        s.setOverlay("shortcuts");
        return;
      }
      if (!held(e) || e.altKey || e.shiftKey) return;
      const id = s.screen.at === "plan" ? s.screen.id : plans[0]?.plan.id;
      const page = PAGES[Number(e.key) - 1];
      if (e.key === "k") s.setOverlay(s.overlay === "palette" ? null : "palette");
      // Nothing else reaches past an open dialog.
      else if (s.overlay || s.restoring) return;
      else if (e.key === "n") s.go({ at: "new", mode: "create" });
      else if (e.key === ",") s.go({ at: "settings" });
      else if (e.key === "f" && id) s.go({ at: "plan", id, page: "search" });
      else if (e.key === "b" && id) ipc.runBackup(id).catch(fail);
      else if (page && id) s.go({ at: "plan", id, page });
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [plans]);
}
