// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import "@/styles/tokens.css";
import { QueryClientProvider } from "@tanstack/react-query";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "@/App";
import { Trouble } from "@/components/ui/feedback";
import { client, connect } from "@/lib/data";
import { followSystemClock } from "@/lib/format";
import { asFault } from "@/lib/ipc";
import { applyTheme, PAGES, type Page, useApp } from "@/lib/store";

const root = document.getElementById("root");
if (!root) throw new Error("no root element");

/** The page that was open last time, if it still makes sense. */
function lastView(v: unknown) {
  if (!v || typeof v !== "object" || !("id" in v) || !("page" in v)) return null;
  const { id, page } = v;
  return typeof id === "string" && PAGES.includes(page as Page)
    ? { at: "plan" as const, id, page: page as Page }
    : null;
}

applyTheme("system");
followSystemClock();
connect()
  .then((start) => {
    applyTheme(start.settings.theme);
    useApp.setState({ start, jobs: start.jobs, screen: lastView(start.settings.view) ?? { at: "home" } });
    createRoot(root).render(
      <StrictMode>
        <QueryClientProvider client={client}>
          <App />
        </QueryClientProvider>
      </StrictMode>,
    );
  })
  .catch((e) => {
    createRoot(root).render(<Trouble className="m-6" fault={asFault(e)} onRetry={() => location.reload()} />);
  })
  // The window stays hidden until there is something to see.
  .finally(() => setTimeout(() => void getCurrentWindow().show(), 0));

// A backup app has no use for the browser's own menu or reload keys.
if (import.meta.env.PROD) {
  window.addEventListener("contextmenu", (e) => {
    if (!(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement)) e.preventDefault();
  });
}
