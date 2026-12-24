// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { describe, expect, it } from "vitest";
import { ago, bytes, many, minuteToTime, timeToMinute, when } from "./format";

const now = new Date(2026, 11, 24, 15, 0).getTime();

describe("format", () => {
  it("sizes", () => {
    expect([0, 999, 1000, 1500, 999_600, 12_400_000, 3.2e12].map(bytes)).toEqual([
      "0 B",
      "999 B",
      "1.0 kB",
      "1.5 kB",
      "1.0 MB",
      "12 MB",
      "3.2 TB",
    ]);
  });
  it("counts", () => {
    expect(many(1, "file")).toBe("1 file");
    expect(many(1204, "file")).toBe("1,204 files");
    expect(many(2, "match", "matches")).toBe("2 matches");
  });
  it("days by the calendar, not by 24 hours", () => {
    expect(when(new Date(2026, 11, 23, 23, 50).getTime(), now)).toBe("yesterday at 23:50");
    expect(when(new Date(2026, 11, 25, 9, 0).getTime(), now)).toBe("tomorrow at 09:00");
    expect(when(new Date(2025, 0, 2, 9, 5).getTime(), now)).toBe("on 2 Jan 2025 at 09:05");
  });
  it("ages", () => {
    expect(ago(now - 30_000, now)).toBe("just now");
    expect(ago(now - 3 * 3_600_000, now)).toBe("3 h ago");
    expect(ago(now - 86_400_000, now)).toBe("1 day ago");
  });
  it("times of day", () => {
    expect(minuteToTime(780)).toBe("13:00");
    expect(timeToMinute("09:05")).toBe(545);
    expect(timeToMinute("")).toBeNull();
  });
});
