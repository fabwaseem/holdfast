// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { QueryClient, useQuery } from "@tanstack/react-query";
import { asFault, type Fault, ipc } from "./ipc";
import { fail, useApp } from "./store";
import { logLine } from "./words";

export const client = new QueryClient({
  defaultOptions: { queries: { retry: false, staleTime: 30_000, refetchOnWindowFocus: false } },
});

declare module "@tanstack/react-query" {
  interface Register {
    defaultError: Fault;
  }
}

/** Rejections arrive as plain objects; this makes sure they always fit. */
const wrap = <T>(p: Promise<T>) =>
  p.catch((e) => {
    throw asFault(e);
  });

export const usePlans = () =>
  useQuery({ queryKey: ["plans"], queryFn: () => wrap(ipc.listPlans()), refetchInterval: 60_000 });
export const useHistory = (id: string) =>
  useQuery({ queryKey: ["history", id], queryFn: () => wrap(ipc.history(id)), staleTime: Number.POSITIVE_INFINITY });
export const usePresets = () =>
  useQuery({ queryKey: ["presets"], queryFn: () => wrap(ipc.exclusionPresets()), staleTime: Number.POSITIVE_INFINITY });

export const query = wrap;

export async function connect() {
  const start = await ipc.bootstrap();
  await ipc.subscribe((e) => {
    if (e.type === "jobs") {
      useApp.setState({ jobs: e.jobs });
      return;
    }
    const id = e.planId;
    void client.invalidateQueries({ queryKey: ["plans"] });
    void client.invalidateQueries({ queryKey: id ? ["history", id] : ["history"] });
    void client.invalidateQueries({ queryKey: id ? ["log", id] : ["log"] });
    void client.invalidateQueries({ queryKey: id ? ["damage", id] : ["damage"] });
    if (e.type === "finished" && e.kind !== "backup") void announce(e.planId, e.run);
  });
  return start;
}

/** Tells about finished work the person asked for. Backups show on the page. */
async function announce(planId: string, run: number) {
  try {
    const r = (await ipc.logEntries(planId, null)).find((x) => x.id === run);
    if (r?.reason !== "asked") return;
    const at = useApp.getState().screen;
    // The Rescue page shows what was found.
    if (r.kind === "look" && at.at === "plan" && at.id === planId && at.page === "rescue") return;
    const line = logLine(r);
    const { destination, aside } = r.kind === "restore" || r.kind === "rescue" ? r.summary : {};
    const folder = aside?.[0] ?? destination;
    useApp.getState().toast({
      tone: line.tone === "trouble" || line.tone === "attention" ? "trouble" : "plain",
      title: destination ? line.text.replace(`, to ${destination}`, "") : line.text,
      path: destination,
      body: line.more || undefined,
      action:
        folder && r.outcome !== "failed" && /^([a-z]:|\\\\|\/)/i.test(folder)
          ? {
              label: aside?.length ? "Show the damaged ones" : "Open folder",
              run: () => ipc.openFolder({ kind: "restored", path: folder }).catch(fail),
            }
          : undefined,
    });
  } catch (e) {
    fail(e);
  }
}
