// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/**
 * Reads a Holdfast repository without any Holdfast, rustic or restic code,
 * following the published restic repository format, and compares the newest
 * snapshot with the original folder byte for byte.
 *
 *   HOLDFAST_PASSWORD=... node scripts/verify-format.mjs <repository> <original folder>
 */
import { createCipheriv, createDecipheriv, createHash, scryptSync } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { zstdDecompressSync } from "node:zlib";

const [repo, original] = process.argv.slice(2).map((p) => resolve(p));
const password = process.env.HOLDFAST_PASSWORD;
if (!repo || !original || !password) {
  console.error("Usage: HOLDFAST_PASSWORD=... node scripts/verify-format.mjs <repository> <original folder>");
  process.exit(2);
}

const little = (b) => BigInt(`0x${Buffer.from(b).reverse().toString("hex") || "0"}`);
const P = (1n << 130n) - 5n;

function poly1305(r, s, data) {
  const rr = little(r) & 0x0ffffffc0ffffffc0ffffffc0fffffffn;
  let a = 0n;
  for (let i = 0; i < data.length; i += 16) {
    const block = data.subarray(i, i + 16);
    a = ((a + little(block) + (1n << BigInt(8 * block.length))) * rr) % P;
  }
  const tag = (a + little(s)) & ((1n << 128n) - 1n);
  return Buffer.from(tag.toString(16).padStart(32, "0"), "hex").reverse();
}

function decrypt(key, data) {
  const iv = data.subarray(0, 16);
  const body = data.subarray(16, -16);
  const aes = createCipheriv("aes-128-ecb", key.k, null).setAutoPadding(false);
  if (!poly1305(key.r, aes.update(iv), body).equals(data.subarray(-16))) throw new Error("authentication failed");
  return createDecipheriv("aes-256-ctr", key.encrypt, iv).update(body);
}

const sha = (b) => createHash("sha256").update(b).digest("hex");
const files = (dir) => readdirSync(join(repo, dir)).map((f) => join(repo, dir, f));

let master;
for (const f of files("keys")) {
  const k = JSON.parse(readFileSync(f, "utf8"));
  const d = scryptSync(password, Buffer.from(k.salt, "base64"), 64, {
    N: k.N,
    r: k.r,
    p: k.p,
    maxmem: 256 * k.N * k.r,
  });
  const user = { encrypt: d.subarray(0, 32), k: d.subarray(32, 48), r: d.subarray(48, 64) };
  try {
    const m = JSON.parse(decrypt(user, Buffer.from(k.data, "base64")));
    master = {
      encrypt: Buffer.from(m.encrypt, "base64"),
      k: Buffer.from(m.mac.k, "base64"),
      r: Buffer.from(m.mac.r, "base64"),
    };
    break;
  } catch {
    // Another key file may fit this password.
  }
}
if (!master) throw new Error("the password opens none of the key files");

function readJson(path) {
  const raw = readFileSync(path);
  if (!path.endsWith("config") && sha(raw) !== path.slice(-64)) throw new Error(`${path} doesn't match its name`);
  const plain = decrypt(master, raw);
  return JSON.parse(plain[0] === 2 ? zstdDecompressSync(plain.subarray(1)) : plain);
}

const config = readJson(join(repo, "config"));
const blobs = new Map();
for (const f of files("index"))
  for (const pack of readJson(f).packs) for (const b of pack.blobs) blobs.set(b.id, { ...b, pack: pack.id });

function blob(id) {
  const b = blobs.get(id);
  if (!b) throw new Error(`blob ${id} isn't in the index`);
  const pack = readFileSync(join(repo, "data", b.pack.slice(0, 2), b.pack));
  let plain = decrypt(master, pack.subarray(b.offset, b.offset + b.length));
  if (b.uncompressed_length) plain = zstdDecompressSync(plain);
  if (sha(plain) !== id) throw new Error(`blob ${id} has the wrong contents`);
  return plain;
}

const snaps = files("snapshots").map(readJson);
snaps.sort((a, b) => Date.parse(a.time) - Date.parse(b.time));
const snap = snaps.at(-1);
if (!snap) throw new Error("no snapshots");

const seen = new Map();
function walk(tree, at) {
  for (const n of JSON.parse(blob(tree)).nodes) {
    const path = [...at, n.name];
    if (n.type === "dir") walk(n.subtree, path);
    else if (n.type === "file") seen.set(path.join("/").toLowerCase(), Buffer.concat((n.content ?? []).map(blob)));
  }
}
walk(snap.tree, []);

let same = 0;
let bytes = 0;
const wrong = [];
function compare(dir) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) {
      compare(p);
      continue;
    }
    const key = p
      .replace(/^([a-z]):/i, "$1")
      .replaceAll("\\", "/")
      .toLowerCase();
    const got = seen.get(key);
    if (got?.equals(readFileSync(p))) {
      same++;
      bytes += got.length;
    } else wrong.push(got ? `${p} differs` : `${p} is missing`);
  }
}
if (!existsSync(original)) throw new Error(`${original} doesn't exist`);
compare(original);
console.log(`Repository version ${config.version}, ${snaps.length} snapshots, ${blobs.size} blobs`);
console.log(`Newest snapshot ${snap.time}: ${same} files and ${bytes} bytes match the originals`);
for (const w of wrong) console.log(w);
process.exit(wrong.length || !same ? 1 : 0);
