// Native Messaging client: хүсэлт/хариуг id-гаар холбох, event, автоматаар дахин холбогдох.
import type { EngineEvent } from "@mda/ui/src/types";

export const HOST_NAME = "com.mongol.download_accelerator";
export const PROTOCOL_VERSION = 1;

export type ConnState = "connecting" | "connected" | "engine_down" | "host_missing" | "disconnected";

export interface PortLike {
  postMessage(msg: unknown): void;
  disconnect(): void;
  onMessage: { addListener(cb: (msg: any) => void): void };
  onDisconnect: { addListener(cb: () => void): void };
}

export interface NativeError { code: string; message: string }

interface Pending {
  resolve: (v: any) => void;
  reject: (e: NativeError) => void;
  timer: ReturnType<typeof setTimeout>;
}

export interface ClientOptions {
  connect: () => PortLike;
  lastError?: () => string | undefined;
  requestTimeoutMs?: number;
  minBackoffMs?: number;
  maxBackoffMs?: number;
  extensionVersion?: string;
}

export class NativeClient {
  state: ConnState = "disconnected";
  private port: PortLike | null = null;
  private pending = new Map<string, Pending>();
  private seq = 0;
  private backoff: number;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private eventListeners = new Set<(e: EngineEvent) => void>();
  private stateListeners = new Set<(s: ConnState) => void>();
  private closed = false;

  constructor(private opts: ClientOptions) {
    this.backoff = opts.minBackoffMs ?? 1000;
  }

  onEvent(cb: (e: EngineEvent) => void) { this.eventListeners.add(cb); return () => this.eventListeners.delete(cb); }
  onState(cb: (s: ConnState) => void) { this.stateListeners.add(cb); return () => this.stateListeners.delete(cb); }

  private setState(s: ConnState) {
    if (this.state === s) return;
    this.state = s;
    this.stateListeners.forEach((cb) => cb(s));
  }

  start() {
    this.closed = false;
    this.open();
  }

  stop() {
    this.closed = true;
    if (this.reconnectTimer) clearTimeout(this.reconnectTimer);
    this.port?.disconnect();
    this.port = null;
    this.failAll({ code: "disconnected", message: "Холболт хаагдлаа" });
    this.setState("disconnected");
  }

  private open() {
    this.setState("connecting");
    let port: PortLike;
    try {
      port = this.opts.connect();
    } catch {
      this.scheduleReconnect(true);
      return;
    }
    this.port = port;
    port.onMessage.addListener((m) => this.onMessage(m));
    port.onDisconnect.addListener(() => {
      const err = this.opts.lastError?.() ?? "";
      this.port = null;
      this.failAll({ code: "engine_unavailable", message: "Програмтай холболт тасарлаа" });
      const missing = /not found|not exist|forbidden/i.test(err);
      this.setState(missing ? "host_missing" : "disconnected");
      this.scheduleReconnect(missing);
    });
    // Host эхэлмэгц протоколын хувилбарыг шалгана
    this.request({ type: "hello", protocol_version: PROTOCOL_VERSION, extension_version: this.opts.extensionVersion })
      .catch(() => {});
  }

  private scheduleReconnect(slow: boolean) {
    if (this.closed || this.reconnectTimer) return;
    const max = this.opts.maxBackoffMs ?? 30000;
    const delay = slow ? max : this.backoff;
    this.backoff = Math.min(max, this.backoff * 2);
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      this.open();
    }, delay);
  }

  private onMessage(m: any) {
    if (!m || typeof m !== "object" || typeof m.type !== "string") return; // validation
    if (m.type === "connection") {
      this.setState(m.connected === true ? "connected" : "engine_down");
      if (m.connected) this.backoff = this.opts.minBackoffMs ?? 1000;
      return;
    }
    if (m.type === "response" && typeof m.id === "string") {
      const p = this.pending.get(m.id);
      if (!p) return;
      this.pending.delete(m.id);
      clearTimeout(p.timer);
      if (m.ok === true) p.resolve(m.result ?? {});
      else p.reject({ code: String(m.error?.code ?? "internal"), message: String(m.error?.message ?? "Алдаа") });
      return;
    }
    if (m.type === "event" && m.event && typeof m.event.kind === "string") {
      this.eventListeners.forEach((cb) => cb(m.event as EngineEvent));
    }
  }

  request<T = any>(body: Record<string, unknown>): Promise<T> {
    return new Promise((resolve, reject) => {
      if (!this.port) {
        reject({ code: "engine_unavailable", message: "Програмтай холбогдоогүй байна" });
        return;
      }
      const id = `r${++this.seq}`;
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject({ code: "timeout", message: "Хариу ирсэнгүй (timeout)" });
      }, this.opts.requestTimeoutMs ?? 15000);
      this.pending.set(id, { resolve, reject, timer });
      try {
        this.port.postMessage({ id, ...body });
      } catch {
        clearTimeout(timer);
        this.pending.delete(id);
        reject({ code: "engine_unavailable", message: "Илгээж чадсангүй" });
      }
    });
  }

  private failAll(e: NativeError) {
    for (const [, p] of this.pending) { clearTimeout(p.timer); p.reject(e); }
    this.pending.clear();
  }
}
