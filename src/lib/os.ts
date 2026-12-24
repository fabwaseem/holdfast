// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** What differs between Windows, macOS and Linux in the window. */
const agent = navigator.userAgent;
export const os = agent.includes("Windows") ? "windows" : agent.includes("Mac") ? "macos" : "linux";

export const system = { windows: "Windows", macos: "macOS", linux: "Linux" }[os];

/** Where passwords are kept, as it reads after "in". */
export const passwordStore = {
  windows: "Windows Credential Manager",
  macos: "your macOS keychain",
  linux: "your system's password store",
}[os];

/** The key held down for shortcuts: Command on a Mac, Ctrl elsewhere. */
export const held = (e: { ctrlKey: boolean; metaKey: boolean }) =>
  os === "macos" ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;

/** `Ctrl K` as this system writes it. */
export const keyWord = (keys: string) => (os === "macos" ? keys.replace("Ctrl ", "\u2318") : keys);

export const slash = os === "windows" ? "\\" : "/";
