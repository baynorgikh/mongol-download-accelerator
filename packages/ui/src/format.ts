import type { Lang } from "./i18n";

const UNITS = ["B", "KB", "MB", "GB", "TB"];

export function formatBytes(b: number | null | undefined): string {
  if (b == null) return "—";
  let v = b;
  let i = 0;
  while (v >= 1024 && i < UNITS.length - 1) { v /= 1024; i++; }
  return i === 0 ? `${b} B` : `${v.toFixed(1)} ${UNITS[i]}`;
}

/** Хурд: 1 MB/s-ээс бага бол KB/s. */
export function formatSpeed(bps: number): string {
  if (bps <= 0) return "0 KB/s";
  if (bps < 1024 * 1024) return `${(bps / 1024).toFixed(1)} KB/s`;
  return `${(bps / 1024 / 1024).toFixed(1)} MB/s`;
}

export function formatEta(secs: number | null | undefined, lang: Lang = "mn"): string {
  if (secs == null || !isFinite(secs)) return "—";
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = Math.floor(secs % 60);
  if (lang === "mn") {
    if (h > 0) return `${h} цаг ${m} минут`;
    if (m > 0) return `${m} минут ${s} секунд`;
    return `${s} секунд`;
  }
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}

export function percent(downloaded: number, total: number | null): number | null {
  if (total == null) return null;
  if (total === 0) return 100;
  return Math.min(100, (downloaded / total) * 100);
}

export function fileKind(name: string, contentType?: string | null): string {
  const ext = name.includes(".") ? name.split(".").pop()!.toLowerCase() : "";
  const map: Record<string, string> = {
    zip: "archive", rar: "archive", "7z": "archive", gz: "archive", tar: "archive", xz: "archive",
    exe: "program", msi: "program", dmg: "program", apk: "program", deb: "program",
    iso: "disk", img: "disk",
    mp4: "video", mkv: "video", avi: "video", mov: "video", webm: "video",
    mp3: "audio", flac: "audio", wav: "audio", m4a: "audio",
    pdf: "document", doc: "document", docx: "document", xls: "document", xlsx: "document", ppt: "document", pptx: "document", txt: "document",
    jpg: "image", jpeg: "image", png: "image", gif: "image", webp: "image",
  };
  if (map[ext]) return map[ext];
  if (contentType?.startsWith("video/")) return "video";
  if (contentType?.startsWith("audio/")) return "audio";
  if (contentType?.startsWith("image/")) return "image";
  return "other";
}
