// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** Fails when a hand-written source file lacks the two copyright lines. */
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const skip = new Set(["node_modules", "target", "dist", "release", "gen", "licences"]);
const missing = [];
function walk(dir) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, e.name);
    if (e.isDirectory()) {
      if (!skip.has(e.name) && !e.name.startsWith(".")) walk(path);
    } else if (/\.(rs|tsx?|m?js|css)$/.test(e.name)) {
      const head = readFileSync(path, "utf8").split(/\r?\n/).slice(0, 3).join("\n");
      if (!head.includes("SPDX-License-Identifier: AGPL-3.0-only") || !head.includes("Copyright (C) 2026 Waseem Anjum"))
        missing.push(path);
    }
  }
}
walk(".");
if (missing.length) {
  console.error(`No licence header:\n${missing.join("\n")}`);
  process.exit(1);
}
console.log("Every source file has its licence header.");
