// Extension-ий тохиргоо (chrome.storage.local).
import type { Lang } from "@mda/ui/src/i18n";

export type InterceptMode = "off" | "ask" | "auto";

export interface ExtSettings {
  intercept: InterceptMode;
  minSizeMb: number;
  linkDetect: boolean;
  sendCookies: boolean;
  connections: number;
  lang: Lang;
  theme: "dark" | "light";
}

export const DEFAULT_SETTINGS: ExtSettings = {
  // Хэрэглэгчийн зөвшөөрөлгүйгээр таталтыг өөрчлөхгүй: анхдагч нь "асуух"
  intercept: "ask",
  minSizeMb: 2,
  linkDetect: true,
  sendCookies: false,
  connections: 8,
  lang: "mn",
  theme: "dark",
};

export async function loadSettings(): Promise<ExtSettings> {
  const r = await chrome.storage.local.get("settings");
  return { ...DEFAULT_SETTINGS, ...((r.settings as Partial<ExtSettings>) ?? {}) };
}

export async function saveSettings(s: ExtSettings): Promise<void> {
  await chrome.storage.local.set({ settings: s });
}

/** Chrome-ийн таталтыг барих эсэхийг шийднэ. */
export function shouldIntercept(
  s: ExtSettings,
  item: { url: string; finalUrl?: string; totalBytes?: number; byExtensionId?: string; state?: string },
  engineConnected: boolean,
  ownId: string,
): boolean {
  if (s.intercept === "off" || !engineConnected) return false;
  if (item.byExtensionId && item.byExtensionId === ownId) return false;
  if (item.state && item.state !== "in_progress") return false;
  const url = item.finalUrl || item.url;
  if (!/^https?:\/\//i.test(url)) return false; // blob:, data:, file: — үгүй
  if (item.totalBytes && item.totalBytes > 0 && item.totalBytes < s.minSizeMb * 1024 * 1024) return false;
  return true;
}
