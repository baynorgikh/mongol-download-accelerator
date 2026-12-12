// Background service worker: Native Messaging холболт, context menu, Chrome таталтыг барих,
// popup / dashboard / content script-тэй харилцах.
import { NativeClient, HOST_NAME, type ConnState } from "./native";
import { applyEvent, type TaskSnapshot, type EngineEvent } from "@mda/ui/src/index-core";
import { t } from "@mda/ui/src/i18n";
import { loadSettings, shouldIntercept, type ExtSettings } from "./settings";
import { cookieHeader, isHttpUrl } from "./linkdetect";

const MENU_ID = "mda-accelerate";

let settings: ExtSettings;
let tasks: TaskSnapshot[] = [];
const uiPorts = new Set<chrome.runtime.Port>();
/** "ask" горимд хэрэглэгчийн хариуг хүлээж буй Chrome таталтууд. */
const pendingPrompts = new Map<number, chrome.downloads.DownloadItem>();

const client = new NativeClient({
  connect: () => chrome.runtime.connectNative(HOST_NAME),
  lastError: () => chrome.runtime.lastError?.message,
  extensionVersion: chrome.runtime.getManifest().version,
});

function broadcast(msg: unknown) {
  for (const p of uiPorts) {
    try { p.postMessage(msg); } catch { uiPorts.delete(p); }
  }
}

function updateBadge() {
  const active = tasks.filter((x) => x.status === "downloading" || x.status === "probing").length;
  chrome.action.setBadgeBackgroundColor({ color: "#3d8bfd" });
  chrome.action.setBadgeText({ text: active > 0 ? String(active) : "" });
}

async function refreshList() {
  try {
    const r = await client.request<{ tasks: TaskSnapshot[] }>({ type: "list" });
    tasks = r.tasks;
    broadcast({ type: "tasks", tasks });
    updateBadge();
  } catch { /* холболтгүй */ }
}

client.onState((s: ConnState) => {
  broadcast({ type: "state", state: s });
  if (s === "connected") refreshList(); // дахин холбогдоход одоо ажиллаж буй таталтуудыг харуулна
});
client.onEvent((ev: EngineEvent) => {
  tasks = applyEvent(tasks, ev);
  broadcast({ type: "event", event: ev });
  if (ev.kind !== "progress") updateBadge();
});

/** Cookie-г зөвхөн хэрэглэгч зөвшөөрсөн үед, тухайн URL-д хамаарахыг л авна. Логт бичихгүй. */
async function authHeaders(url: string): Promise<[string, string][]> {
  if (!settings.sendCookies) return [];
  const origin = new URL(url).origin + "/*";
  const ok = await chrome.permissions.contains({ permissions: ["cookies"], origins: [origin] });
  if (!ok || !chrome.cookies) return [];
  const cookies = await chrome.cookies.getAll({ url });
  return cookies.length ? [["cookie", cookieHeader(cookies)]] : [];
}

export async function addDownload(url: string, opts: { referrer?: string; fileName?: string; size?: number } = {}) {
  if (!isHttpUrl(url)) throw { code: "invalid_url", message: "Зөвхөн HTTP/HTTPS холбоос" };
  const headers = await authHeaders(url);
  return client.request<TaskSnapshot>({
    type: "add_download",
    url,
    referrer: opts.referrer && isHttpUrl(opts.referrer) ? opts.referrer : undefined,
    file_name: opts.fileName || undefined,
    file_size: opts.size && opts.size > 0 ? opts.size : undefined,
    connections: settings.connections,
    headers,
  });
}

function setupMenu() {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: MENU_ID,
      title: t(settings.lang, "accelerate"),
      contexts: ["link", "video", "audio"],
      targetUrlPatterns: ["http://*/*", "https://*/*"],
    });
  });
}

chrome.contextMenus.onClicked.addListener((info) => {
  if (info.menuItemId !== MENU_ID) return;
  const url = info.linkUrl || info.srcUrl;
  if (url) addDownload(url, { referrer: info.pageUrl }).catch(() => {});
});

// Chrome-ийн таталтыг барих (хэрэглэгчийн тохиргооны дагуу)
chrome.downloads.onCreated.addListener(async (item) => {
  if (!settings) settings = await loadSettings();
  if (!shouldIntercept(settings, item, client.state === "connected", chrome.runtime.id)) return;
  const url = item.finalUrl || item.url;
  const fileName = item.filename ? item.filename.split(/[\\/]/).pop() : undefined;
  if (settings.intercept === "auto") {
    try {
      await addDownload(url, { referrer: item.referrer, fileName, size: item.totalBytes });
      await chrome.downloads.cancel(item.id);
      await chrome.downloads.erase({ id: item.id });
    } catch { /* алдаа гарвал Chrome өөрөө үргэлжлүүлэн татна */ }
    return;
  }
  // "ask": Chrome-ийн таталтыг түр зогсоож хэрэглэгчээс асууна
  try { await chrome.downloads.pause(item.id); } catch { return; }
  pendingPrompts.set(item.id, item);
  await chrome.windows.create({
    url: chrome.runtime.getURL(`prompt.html?id=${item.id}`),
    type: "popup", width: 460, height: 300, focused: true,
  });
});

async function answerPrompt(id: number, accept: boolean) {
  const item = pendingPrompts.get(id);
  if (!item) return { ok: false };
  pendingPrompts.delete(id);
  if (!accept) {
    await chrome.downloads.resume(id).catch(() => {});
    return { ok: true };
  }
  try {
    const fileName = item.filename ? item.filename.split(/[\\/]/).pop() : undefined;
    const task = await addDownload(item.finalUrl || item.url, { referrer: item.referrer, fileName, size: item.totalBytes });
    await chrome.downloads.cancel(id).catch(() => {});
    await chrome.downloads.erase({ id }).catch(() => {});
    return { ok: true, task };
  } catch (e) {
    await chrome.downloads.resume(id).catch(() => {});
    return { ok: false, error: e };
  }
}

// Popup, dashboard, options, prompt хуудсуудын port
chrome.runtime.onConnect.addListener((port) => {
  if (port.name !== "ui" || port.sender?.id !== chrome.runtime.id) return;
  uiPorts.add(port);
  port.postMessage({ type: "state", state: client.state });
  port.postMessage({ type: "tasks", tasks });
  port.onDisconnect.addListener(() => uiPorts.delete(port));
  port.onMessage.addListener(async (m) => {
    if (!m || typeof m !== "object") return;
    const reply = (data: unknown) => { try { port.postMessage({ type: "reply", rid: m.rid, ...(data as object) }); } catch {} };
    try {
      switch (m.type) {
        case "add": reply({ ok: true, result: await addDownload(String(m.url), { fileName: m.fileName }) }); break;
        case "action": {
          const allowed = ["pause", "resume", "cancel", "retry"];
          if (!allowed.includes(m.action)) throw { code: "invalid_request", message: "?" };
          reply({ ok: true, result: await client.request({ type: m.action, task_id: String(m.taskId), ...(m.action === "cancel" ? { delete_file: true } : {}) }) });
          break;
        }
        case "open_app": reply({ ok: true, result: await client.request({ type: "open_app" }) }); break;
        case "prompt_info": {
          const it = pendingPrompts.get(Number(m.id));
          reply({ ok: !!it, result: it ? { url: it.finalUrl || it.url, filename: it.filename, totalBytes: it.totalBytes, mime: it.mime } : null });
          break;
        }
        case "prompt_answer": reply(await answerPrompt(Number(m.id), !!m.accept)); break;
        case "settings_changed": settings = await loadSettings(); setupMenu(); reply({ ok: true }); break;
        case "refresh": await refreshList(); reply({ ok: true }); break;
      }
    } catch (e) {
      reply({ ok: false, error: e });
    }
  });
});

// Content script → "Хурдасгаж татах" товч
chrome.runtime.onMessage.addListener((m, sender, sendResponse) => {
  if (m?.type !== "content_add" || !sender.tab || sender.id !== chrome.runtime.id) return;
  addDownload(String(m.url), { referrer: sender.tab.url })
    .then((task) => sendResponse({ ok: true, task }))
    .catch((error) => sendResponse({ ok: false, error }));
  return true;
});

async function init() {
  settings = await loadSettings();
  setupMenu();
  client.start();
}
chrome.runtime.onInstalled.addListener(() => setupMenu());
init();
