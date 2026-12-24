// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/**
 * Writes THIRD-PARTY-NOTICES.txt: everything that ends up in the installed
 * program on Windows, with its licence text. Stops on a licence that isn't on the list.
 *   node scripts/notices.mjs
 */
import { execSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

/** Licences that may be combined with AGPL-3.0-only. */
const fine = new Set([
  "MIT",
  "MIT-0",
  "Apache-2.0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "0BSD",
  "ISC",
  "Zlib",
  "BSL-1.0",
  "CC0-1.0",
  "Unlicense",
  "Unicode-3.0",
  "MPL-2.0",
  "OFL-1.1",
]);
const run = (cmd) => execSync(cmd, { encoding: "utf8", maxBuffer: 1 << 28 });
const texts = (dir) =>
  readdirSync(dir, { withFileTypes: true })
    .filter((f) => f.isFile() && /^(licen[cs]e|copying|notice|unlicense|copyright)/i.test(f.name))
    .map((f) => readFileSync(join(dir, f.name), "utf8").replaceAll("\r\n", "\n").trim());

const parts = [];
const meta = JSON.parse(
  run(
    "cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc --manifest-path src-tauri/Cargo.toml",
  ),
);
const used = new Set(meta.resolve.nodes.map((n) => n.id));
for (const p of meta.packages) {
  if (!used.has(p.id) || !p.source) continue;
  parts.push({
    name: `${p.name} ${p.version}`,
    licence: p.license ?? "",
    by: p.authors.map((a) => a.replace(/\s*<[^>]*>/, "")).join(", "),
    from: p.repository ?? `https://crates.io/crates/${p.name}`,
    texts: texts(dirname(p.manifest_path)),
  });
}
for (const list of Object.values(JSON.parse(run("pnpm licenses list --prod --json"))))
  for (const p of list)
    parts.push({
      name: `${p.name} ${p.versions.join(", ")}`,
      licence: p.license,
      by: p.author ?? "",
      from: p.homepage ?? `https://www.npmjs.com/package/${p.name}`,
      texts: texts(p.paths[0]),
    });

// One allowed choice is enough for "A OR B"; "A AND B" needs both.
const allowed = (s) =>
  s
    .replaceAll("/", " OR ")
    .replaceAll(/[()]/g, "")
    .split(" AND ")
    .every((all) => all.split(" OR ").some((one) => fine.has(one.trim())));
const wrong = parts.filter((p) => !allowed(p.licence));
if (wrong.length) {
  console.error("Not known to be compatible with AGPL-3.0-only:");
  for (const p of wrong) console.error(`  ${p.name}: ${p.licence || "no licence given"}`);
  process.exit(1);
}

const line = "=".repeat(78);
const groups = new Map();
const bare = [];
for (const p of parts) {
  if (!p.texts.length) bare.push(p);
  for (const t of p.texts) groups.set(t, [...(groups.get(t) ?? []), p]);
}
const label = (p) => `${p.name} (${p.licence})${p.by ? `, by ${p.by}` : ""}\n  ${p.from}`;
const standard = (id) => readFileSync(join("scripts", "licences", `${id}.txt`), "utf8").trim();
const out = [
  "THIRD-PARTY NOTICES",
  "",
  "Holdfast is made with the work below. Each part keeps its own licence. The",
  "source code of every part is at the address given with it.",
  "",
];
for (const [text, who] of groups) out.push(line, ...who.map(label), line, "", text, "");
out.push(line, "These parts came without a licence file. The standard texts follow.", ...bare.map(label), line, "");
for (const id of ["MIT", "Apache-2.0", "MPL-2.0", "BSD-3-Clause"]) out.push(standard(id), "", line, "");
writeFileSync("THIRD-PARTY-NOTICES.txt", `${out.join("\n").trim()}\n`);
console.log(`${parts.length} parts, all compatible. ${bare.length} without their own licence file.`);
