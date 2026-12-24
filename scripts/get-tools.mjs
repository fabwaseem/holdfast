// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/**
 * Fetches the two programs the tests check Holdfast against, into .tools.
 * Neither is part of Holdfast or its installer.
 */
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const tools = [
  {
    name: "restic",
    url: "https://github.com/restic/restic/releases/download/v0.20.0/restic_0.20.0_windows_amd64.zip",
    sha256: "bba9061c3dce081701ab353ec8cb73a78be73b71a538aad560f2d1067602b7fe",
  },
  {
    name: "rclone",
    url: "https://downloads.rclone.org/v1.76.1/rclone-v1.76.1-windows-amd64.zip",
    sha256: "dd427474e0cdb8bf1461c742340c893f153ec7bede92e5c1c80659248ec1dfa8",
  },
];

for (const { name, url, sha256 } of tools) {
  const dir = resolve(import.meta.dirname, "..", ".tools", name);
  mkdirSync(dir, { recursive: true });
  const body = Buffer.from(await (await fetch(url)).arrayBuffer());
  const got = createHash("sha256").update(body).digest("hex");
  if (got !== sha256) throw new Error(`${name}: the download doesn't match its published hash (${got})`);
  const zip = join(dir, "download.zip");
  writeFileSync(zip, body);
  // Windows' own tar reads zip files. --strip-components flattens rclone's folder.
  execFileSync("C:/Windows/System32/tar.exe", [
    "-xf",
    zip,
    "-C",
    dir,
    ...(name === "rclone" ? ["--strip-components=1"] : []),
  ]);
  console.log(`${name} is ready in ${dir}`);
}
