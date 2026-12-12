import { describe, expect, it, vi, beforeEach } from "vitest";
import { NativeClient, type PortLike } from "../src/native";
import { looksLikeDownload, extensionOf, cookieHeader, isHttpUrl } from "../src/linkdetect";
import { shouldIntercept, DEFAULT_SETTINGS } from "../src/settings";

class MockPort implements PortLike {
  sent: any[] = [];
  private msgCbs: ((m: any) => void)[] = [];
  private discCbs: (() => void)[] = [];
  onMessage = { addListener: (cb: (m: any) => void) => { this.msgCbs.push(cb); } };
  onDisconnect = { addListener: (cb: () => void) => { this.discCbs.push(cb); } };
  postMessage(m: unknown) { this.sent.push(m); }
  disconnect() {}
  emit(m: unknown) { this.msgCbs.forEach((cb) => cb(m)); }
  drop() { this.discCbs.forEach((cb) => cb()); }
}

describe("NativeClient", () => {
  beforeEach(() => vi.useFakeTimers());

  it("correlates responses by id and sends hello first", async () => {
    const port = new MockPort();
    const c = new NativeClient({ connect: () => port });
    c.start();
    expect(port.sent[0]).toMatchObject({ type: "hello", protocol_version: 1 });
    port.emit({ type: "connection", connected: true });
    expect(c.state).toBe("connected");
    const p = c.request({ type: "list" });
    const id = port.sent[1].id;
    port.emit({ type: "response", id: "other", ok: true, result: { x: 1 } });
    port.emit({ type: "response", id, ok: true, result: { tasks: [] } });
    await expect(p).resolves.toEqual({ tasks: [] });
  });

  it("rejects with engine error and ignores malformed messages", async () => {
    const port = new MockPort();
    const c = new NativeClient({ connect: () => port });
    c.start();
    const p = c.request({ type: "pause", task_id: "x" });
    const id = port.sent[1].id;
    port.emit(null);
    port.emit("garbage");
    port.emit({ type: "response", id, ok: false, error: { code: "not_found", message: "Таталт олдсонгүй" } });
    await expect(p).rejects.toEqual({ code: "not_found", message: "Таталт олдсонгүй" });
  });

  it("times out", async () => {
    const port = new MockPort();
    const c = new NativeClient({ connect: () => port, requestTimeoutMs: 1000 });
    c.start();
    const p = c.request({ type: "ping" });
    vi.advanceTimersByTime(1001);
    await expect(p).rejects.toMatchObject({ code: "timeout" });
  });

  it("reconnects with backoff after disconnect and forwards events", async () => {
    const ports: MockPort[] = [];
    const c = new NativeClient({ connect: () => { const p = new MockPort(); ports.push(p); return p; }, minBackoffMs: 100 });
    const states: string[] = [];
    c.onState((s) => states.push(s));
    const events: any[] = [];
    c.onEvent((e) => events.push(e));
    c.start();
    const pending = c.request({ type: "list" });
    ports[0].drop();
    await expect(pending).rejects.toMatchObject({ code: "engine_unavailable" });
    expect(c.state).toBe("disconnected");
    vi.advanceTimersByTime(100);
    expect(ports).toHaveLength(2);
    ports[1].emit({ type: "connection", connected: true });
    ports[1].emit({ type: "event", event: { kind: "removed", task_id: "1" } });
    expect(events).toEqual([{ kind: "removed", task_id: "1" }]);
    expect(states).toContain("connected");
  });

  it("detects missing host and retries slowly", () => {
    const ports: MockPort[] = [];
    const c = new NativeClient({
      connect: () => { const p = new MockPort(); ports.push(p); return p; },
      lastError: () => "Specified native messaging host not found.",
      maxBackoffMs: 30000,
    });
    c.start();
    ports[0].drop();
    expect(c.state).toBe("host_missing");
    vi.advanceTimersByTime(29000);
    expect(ports).toHaveLength(1);
    vi.advanceTimersByTime(1000);
    expect(ports).toHaveLength(2);
  });

  it("engine_down state when host connected but app closed", () => {
    const port = new MockPort();
    const c = new NativeClient({ connect: () => port });
    c.start();
    port.emit({ type: "connection", connected: false });
    expect(c.state).toBe("engine_down");
  });
});

describe("link detection", () => {
  it("recognises download links", () => {
    expect(looksLikeDownload("https://x.com/a/ubuntu-24.04.iso")).toBe(true);
    expect(looksLikeDownload("https://x.com/file.ZIP?token=1")).toBe(true);
    expect(looksLikeDownload("https://x.com/page.html")).toBe(false);
    expect(looksLikeDownload("https://x.com/get", true)).toBe(true);
    expect(looksLikeDownload("javascript:alert(1)", true)).toBe(false);
    expect(looksLikeDownload("blob:https://x.com/abc", true)).toBe(false);
    expect(extensionOf("https://x.com/%D0%BC.pdf")).toBe("pdf");
    expect(isHttpUrl("ftp://x")).toBe(false);
  });
  it("cookie header", () => {
    expect(cookieHeader([{ name: "a", value: "1" }, { name: "b", value: "2" }])).toBe("a=1; b=2");
  });
});

describe("intercept policy", () => {
  const item = { url: "https://x.com/big.iso", totalBytes: 50 * 1024 * 1024, state: "in_progress" };
  it("asks by default only when engine is connected", () => {
    expect(DEFAULT_SETTINGS.intercept).toBe("ask");
    expect(shouldIntercept(DEFAULT_SETTINGS, item, true, "me")).toBe(true);
    expect(shouldIntercept(DEFAULT_SETTINGS, item, false, "me")).toBe(false);
  });
  it("respects off, min size, own downloads, non-http", () => {
    expect(shouldIntercept({ ...DEFAULT_SETTINGS, intercept: "off" }, item, true, "me")).toBe(false);
    expect(shouldIntercept(DEFAULT_SETTINGS, { ...item, totalBytes: 1000 }, true, "me")).toBe(false);
    expect(shouldIntercept(DEFAULT_SETTINGS, { ...item, byExtensionId: "me" }, true, "me")).toBe(false);
    expect(shouldIntercept(DEFAULT_SETTINGS, { ...item, url: "blob:https://x/1" }, true, "me")).toBe(false);
    expect(shouldIntercept(DEFAULT_SETTINGS, { ...item, totalBytes: -1 }, true, "me")).toBe(true);
  });
});
