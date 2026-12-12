import { useEffect, useRef, useState, useCallback } from "react";
import { applyEvent, type TaskSnapshot } from "@mda/ui/src/index-core";
import type { ConnState } from "./native";
import { loadSettings, type ExtSettings, DEFAULT_SETTINGS } from "./settings";

/** Background service worker-тэй port-оор холбогдож бодит цагийн төлөв авна. */
export function useBackground() {
  const [state, setState] = useState<ConnState>("connecting");
  const [tasks, setTasks] = useState<TaskSnapshot[]>([]);
  const [settings, setSettings] = useState<ExtSettings>(DEFAULT_SETTINGS);
  const portRef = useRef<chrome.runtime.Port | null>(null);
  const waiters = useRef(new Map<number, (v: any) => void>());
  const rid = useRef(0);

  useEffect(() => {
    loadSettings().then((s) => {
      setSettings(s);
      document.documentElement.dataset.theme = s.theme;
      document.documentElement.lang = s.lang;
    });
    let port: chrome.runtime.Port;
    const connect = () => {
      port = chrome.runtime.connect({ name: "ui" });
      portRef.current = port;
      port.onMessage.addListener((m) => {
        if (m.type === "state") setState(m.state);
        else if (m.type === "tasks") setTasks(m.tasks);
        else if (m.type === "event") setTasks((l) => applyEvent(l, m.event));
        else if (m.type === "reply") { waiters.current.get(m.rid)?.(m); waiters.current.delete(m.rid); }
      });
      // Service worker унтарвал дахин холбогдоно
      port.onDisconnect.addListener(() => setTimeout(connect, 500));
    };
    connect();
    return () => port?.disconnect();
  }, []);

  const send = useCallback((msg: Record<string, unknown>): Promise<any> => {
    const id = ++rid.current;
    return new Promise((resolve) => {
      waiters.current.set(id, resolve);
      portRef.current?.postMessage({ ...msg, rid: id });
    });
  }, []);

  const actions = {
    pause: (id: string) => send({ type: "action", action: "pause", taskId: id }),
    resume: (id: string) => send({ type: "action", action: "resume", taskId: id }),
    cancel: (id: string) => send({ type: "action", action: "cancel", taskId: id }),
    retry: (id: string) => send({ type: "action", action: "retry", taskId: id }),
  };
  return { state, tasks, settings, setSettings, send, actions };
}
