import { describe, expect, it } from "vitest";
import { applyEvent, formatBytes, formatEta, formatSpeed, matchesFilter, missingKeys, percent, statusLabel, fileKind } from "../src/index-core";
import type { TaskSnapshot } from "../src/types";

const task = (over: Partial<TaskSnapshot> = {}): TaskSnapshot => ({
  id: "1", url: "https://x/a.zip", file_name: "a.zip", save_path: "C:/a.zip", content_type: null,
  total_size: 100, downloaded: 50, status: "downloading", speed_bps: 1, avg_speed_bps: 1,
  eta_secs: 5, active_connections: 8, max_connections: 8, resumable: true, error: null,
  sha256: null, created_at: 1, completed_at: null, ...over,
});

describe("format", () => {
  it("bytes", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(10 * 1024 ** 3)).toBe("10.0 GB");
    expect(formatBytes(null)).toBe("—");
  });
  it("speed uses KB/s below 1 MB/s", () => {
    expect(formatSpeed(512 * 1024)).toBe("512.0 KB/s");
    expect(formatSpeed(85.4 * 1024 * 1024)).toBe("85.4 MB/s");
  });
  it("eta in Mongolian", () => {
    expect(formatEta(78, "mn")).toBe("1 минут 18 секунд");
    expect(formatEta(3700, "mn")).toBe("1 цаг 1 минут");
    expect(formatEta(null)).toBe("—");
  });
  it("percent", () => {
    expect(percent(50, 200)).toBe(25);
    expect(percent(0, 0)).toBe(100);
    expect(percent(5, null)).toBeNull();
  });
  it("kind", () => {
    expect(fileKind("x.ISO")).toBe("disk");
    expect(fileKind("noext", "video/mp4")).toBe("video");
  });
});

describe("i18n", () => {
  it("every key has English", () => expect(missingKeys()).toEqual([]));
  it("status labels", () => {
    expect(statusLabel("mn", "paused")).toBe("Түр зогсоосон");
    expect(statusLabel("en", "failed")).toBe("Failed");
  });
});

describe("events", () => {
  it("applyEvent add/update/remove", () => {
    let l: TaskSnapshot[] = [];
    l = applyEvent(l, { kind: "added", task: task() });
    l = applyEvent(l, { kind: "progress", task: task({ downloaded: 90 }) });
    expect(l).toHaveLength(1);
    expect(l[0].downloaded).toBe(90);
    l = applyEvent(l, { kind: "removed", task_id: "1" });
    expect(l).toHaveLength(0);
  });
  it("filters", () => {
    expect(matchesFilter(task(), "active")).toBe(true);
    expect(matchesFilter(task({ status: "completed" }), "active")).toBe(false);
  });
});

import { errorText } from "../src/i18n";
describe("errorText", () => {
  it("translates codes in English, keeps engine message in Mongolian", () => {
    expect(errorText("en", { code: "invalid_url", message: "URL буруу" })).toMatch(/Invalid URL/);
    expect(errorText("mn", { code: "invalid_url", message: "URL буруу" })).toBe("URL буруу");
    expect(errorText("en", { code: "weird" })).toBe("Something went wrong");
    expect(errorText("mn", null)).toBe("Алдаа гарлаа");
  });
});
