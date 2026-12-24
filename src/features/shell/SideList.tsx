// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { GearSixIcon, PlusIcon } from "@phosphor-icons/react";
import { Lamp } from "@/components/Lamp";
import { cx, Keys } from "@/components/ui/controls";
import { ago } from "@/lib/format";
import type { PlanView } from "@/lib/ipc";
import { useApp } from "@/lib/store";
import { levelWord } from "@/lib/words";

const row =
  "flex w-full items-center gap-2.5 rounded-control px-2.5 text-left hover:bg-hover active:bg-press aria-current:bg-page";

function under(v: PlanView, busy: boolean) {
  if (busy) return "Working now";
  if (!v.plan.sources.length && v.health.level !== "trouble") return "For restoring only";
  if (v.health.level === "good" && v.state.lastGood) return ago(v.state.lastGood);
  if (v.health.concerns[0] === "alarm") return "Act now";
  return levelWord[v.health.level];
}

export function SideList({ plans }: { plans: PlanView[] }) {
  const { screen, go, jobs } = useApp();
  return (
    <nav aria-label="Backups" className="flex w-[224px] shrink-0 flex-col gap-0.5 px-2 pb-3">
      <ul className="flex min-h-0 flex-col gap-0.5 overflow-y-auto">
        {plans.map((v) => {
          const here = screen.at === "plan" && screen.id === v.plan.id;
          return (
            <li key={v.plan.id}>
              <button
                type="button"
                aria-current={here ? "page" : undefined}
                onClick={() => go({ at: "plan", id: v.plan.id, page: screen.at === "plan" ? screen.page : "log" })}
                className={cx(row, "h-[48px]")}
              >
                <Lamp level={v.health.level} quiet />
                <span className="min-w-0 flex-1">
                  <span className="flex items-baseline gap-2">
                    <span className="truncate font-semibold" title={v.plan.name}>
                      {v.plan.name}
                    </span>
                    {v.state.sample && <span className="shrink-0 text-dim text-small">Sample</span>}
                  </span>
                  <span className="block truncate text-dim text-small">
                    {under(
                      v,
                      jobs.some((j) => j.planId === v.plan.id && j.running),
                    )}
                  </span>
                </span>
              </button>
            </li>
          );
        })}
      </ul>
      <Keys keys="Ctrl N" side="right">
        <button
          type="button"
          aria-current={screen.at === "new" ? "page" : undefined}
          onClick={() => go({ at: "new", mode: "create" })}
          className={cx(row, "h-[32px] shrink-0")}
        >
          <PlusIcon size={14} />
          {plans.length ? "Set up another backup" : "Set up a backup"}
        </button>
      </Keys>
      <div className="flex-1" />
      <Keys keys="Ctrl ," side="right">
        <button
          type="button"
          aria-current={screen.at === "settings" ? "page" : undefined}
          onClick={() => go({ at: "settings" })}
          className={cx(row, "h-[32px] shrink-0")}
        >
          <GearSixIcon size={14} />
          Settings
        </button>
      </Keys>
    </nav>
  );
}
