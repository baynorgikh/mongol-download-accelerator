// Хуудсан дээрх таталтын холбоосыг таних.
export const DOWNLOAD_EXTENSIONS = [
  "zip", "rar", "7z", "gz", "tgz", "bz2", "xz", "tar", "iso", "img", "dmg",
  "exe", "msi", "msix", "apk", "deb", "rpm", "appimage",
  "mp4", "mkv", "avi", "mov", "webm", "m4v", "flv", "wmv",
  "mp3", "flac", "wav", "m4a", "aac", "ogg",
  "pdf", "epub", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "csv",
  "bin", "torrent",
];

export function isHttpUrl(u: string): boolean {
  try {
    const p = new URL(u);
    return p.protocol === "http:" || p.protocol === "https:";
  } catch {
    return false;
  }
}

/** URL-ийн замын өргөтгөл (query-г тооцохгүй). */
export function extensionOf(u: string): string | null {
  try {
    const path = new URL(u).pathname;
    const last = decodeURIComponent(path.split("/").pop() ?? "");
    const i = last.lastIndexOf(".");
    return i > 0 ? last.slice(i + 1).toLowerCase() : null;
  } catch {
    return null;
  }
}

export function looksLikeDownload(href: string, hasDownloadAttr = false): boolean {
  if (!isHttpUrl(href)) return false;
  if (hasDownloadAttr) return true;
  const ext = extensionOf(href);
  return ext != null && DOWNLOAD_EXTENSIONS.includes(ext);
}

/** Cookie жагсаалтаас `Cookie` header үүсгэнэ. */
export function cookieHeader(cookies: { name: string; value: string }[]): string {
  return cookies.map((c) => `${c.name}=${c.value}`).join("; ");
}
