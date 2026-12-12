import type { TaskStatus } from "./types";

export type Lang = "mn" | "en";

const mn = {
  appName: "Монгол Download Accelerator",
  // Цэс
  navHome: "Нүүр хуудас",
  navAll: "Бүх таталт",
  navActive: "Татаж байна",
  navCompleted: "Дууссан",
  navPaused: "Түр зогсоосон",
  navFailed: "Алдаатай",
  navQueue: "Таталтын дараалал",
  navSettings: "Тохиргоо",
  // Үйлдэл
  pause: "Түр зогсоох",
  resume: "Үргэлжлүүлэх",
  cancel: "Цуцлах",
  retry: "Дахин оролдох",
  remove: "Жагсаалтаас хасах",
  open: "Нээх",
  openFolder: "Хавтас нээх",
  add: "Татах",
  addNew: "Шинэ таталт",
  accelerate: "Хурдасгаж татах",
  useChrome: "Chrome-оор татах",
  openApp: "Програм нээх",
  openDashboard: "Самбар нээх",
  save: "Хадгалах",
  browse: "Сонгох",
  close: "Хаах",
  // Талбар
  fileName: "Файлын нэр",
  fileType: "Төрөл",
  fileSize: "Хэмжээ",
  downloaded: "Татсан",
  progress: "Явц",
  currentSpeed: "Одоогийн хурд",
  avgSpeed: "Дундаж хурд",
  remaining: "Үлдсэн хугацаа",
  connections: "Холболт",
  activeConnections: "Идэвхтэй холболт",
  status: "Төлөв",
  urlPlaceholder: "Татах холбоосоо энд буулгана уу (https://...)",
  speedHistory: "Хурдны түүх (сүүлийн 60 секунд)",
  totalSpeed: "Нийт хурд",
  noDownloads: "Таталт алга байна",
  unknownSize: "Тодорхойгүй",
  // Холболт
  connected: "Програмтай холбогдсон",
  disconnected: "Програмтай холбогдоогүй",
  connecting: "Холбогдож байна…",
  hostMissing:
    "Native Messaging host олдсонгүй. Монгол Download Accelerator програмыг суулгасан эсэхээ шалгана уу.",
  // Тохиргоо
  setDefaultConnections: "Анхны холболтын тоо",
  setMaxConcurrent: "Нэгэн зэрэг татах файлын тоо",
  setSpeedLimit: "Таталтын хурдны хязгаар (MB/s, 0 = хязгааргүй)",
  setDownloadDir: "Файл хадгалах үндсэн хавтас",
  setAutoResume: "Програм нээгдэхэд таталтыг автоматаар үргэлжлүүлэх",
  setMaxRetries: "Алдааны дараа дахин оролдох тоо",
  setAutoStart: "Нэмсэн таталтыг шууд эхлүүлэх",
  setChrome: "Chrome-той холбох",
  setNotifications: "Мэдэгдэл харуулах",
  setTheme: "Харагдах байдал",
  themeDark: "Харанхуй",
  themeLight: "Цайвар",
  themeSystem: "Системийн дагуу",
  setLanguage: "Хэл",
  setVerify: "Дууссаны дараа SHA-256 шалгах",
  setStartup: "Windows эхлэхэд асаах",
  saved: "Хадгалагдлаа",
  // Extension
  extIntercept: "Chrome-ийн таталтыг барих",
  extInterceptOff: "Үгүй",
  extInterceptAsk: "Асууж байх",
  extInterceptAuto: "Автоматаар шилжүүлэх",
  extMinSize: "Хамгийн бага хэмжээ (MB) — үүнээс жижиг файлыг Chrome татна",
  extLinkDetect: "Хуудсан дээрх таталтын холбоосыг илрүүлж санал болгох",
  extCookies: "Нэвтрэлт шаардсан сайтад cookie дамжуулах (зөвшөөрөл асууна)",
  extPromptTitle: "Энэ файлыг хурдасгаж татах уу?",
  extPromptBody: "Монгол Download Accelerator олон холболтоор татаж, тасарвал үргэлжлүүлнэ.",
  extAdded: "Таталт нэмэгдлээ",
  // Алдаа
  errGeneric: "Алдаа гарлаа",
  sha256: "SHA-256",
};

export type Key = keyof typeof mn;

const en: Record<Key, string> = {
  appName: "Mongol Download Accelerator",
  navHome: "Home",
  navAll: "All downloads",
  navActive: "Downloading",
  navCompleted: "Completed",
  navPaused: "Paused",
  navFailed: "Failed",
  navQueue: "Queue",
  navSettings: "Settings",
  pause: "Pause",
  resume: "Resume",
  cancel: "Cancel",
  retry: "Retry",
  remove: "Remove from list",
  open: "Open",
  openFolder: "Open folder",
  add: "Download",
  addNew: "New download",
  accelerate: "Download with accelerator",
  useChrome: "Download with Chrome",
  openApp: "Open app",
  openDashboard: "Open dashboard",
  save: "Save",
  browse: "Browse",
  close: "Close",
  fileName: "File name",
  fileType: "Type",
  fileSize: "Size",
  downloaded: "Downloaded",
  progress: "Progress",
  currentSpeed: "Current speed",
  avgSpeed: "Average speed",
  remaining: "Time left",
  connections: "Connections",
  activeConnections: "Active connections",
  status: "Status",
  urlPlaceholder: "Paste a download link (https://...)",
  speedHistory: "Speed history (last 60 seconds)",
  totalSpeed: "Total speed",
  noDownloads: "No downloads",
  unknownSize: "Unknown",
  connected: "Connected to app",
  disconnected: "Not connected to app",
  connecting: "Connecting…",
  hostMissing: "Native messaging host not found. Please make sure the app is installed.",
  setDefaultConnections: "Default connections",
  setMaxConcurrent: "Simultaneous downloads",
  setSpeedLimit: "Speed limit (MB/s, 0 = unlimited)",
  setDownloadDir: "Default download folder",
  setAutoResume: "Resume downloads when the app starts",
  setMaxRetries: "Retries after an error",
  setAutoStart: "Start added downloads immediately",
  setChrome: "Chrome integration",
  setNotifications: "Show notifications",
  setTheme: "Appearance",
  themeDark: "Dark",
  themeLight: "Light",
  themeSystem: "System",
  setLanguage: "Language",
  setVerify: "Verify SHA-256 after download",
  setStartup: "Launch at Windows startup",
  saved: "Saved",
  extIntercept: "Catch Chrome downloads",
  extInterceptOff: "No",
  extInterceptAsk: "Ask me",
  extInterceptAuto: "Automatically",
  extMinSize: "Minimum size (MB) — smaller files stay in Chrome",
  extLinkDetect: "Detect download links on pages",
  extCookies: "Send cookies to sites that require login (asks permission)",
  extPromptTitle: "Download this file with the accelerator?",
  extPromptBody: "Mongol Download Accelerator uses multiple connections and resumes after interruptions.",
  extAdded: "Download added",
  errGeneric: "Something went wrong",
  sha256: "SHA-256",
};

const dicts: Record<Lang, Record<Key, string>> = { mn, en };

export function t(lang: Lang, key: Key): string {
  return dicts[lang][key] ?? dicts.mn[key];
}

const statusMn: Record<TaskStatus, string> = {
  queued: "Дараалалд",
  probing: "Шалгаж байна",
  downloading: "Татаж байна",
  verifying: "Баталгаажуулж байна",
  paused: "Түр зогсоосон",
  completed: "Дууссан",
  failed: "Алдаатай",
  cancelled: "Цуцалсан",
};
const statusEn: Record<TaskStatus, string> = {
  queued: "Queued",
  probing: "Checking",
  downloading: "Downloading",
  verifying: "Verifying",
  paused: "Paused",
  completed: "Completed",
  failed: "Failed",
  cancelled: "Cancelled",
};

export function statusLabel(lang: Lang, s: TaskStatus): string {
  return (lang === "en" ? statusEn : statusMn)[s];
}

const kindMn: Record<string, string> = {
  archive: "Архив", program: "Програм", disk: "Дискний дүрс", video: "Видео", audio: "Аудио",
  document: "Баримт бичиг", image: "Зураг", other: "Бусад",
};
const kindEn: Record<string, string> = {
  archive: "Archive", program: "Program", disk: "Disk image", video: "Video", audio: "Audio",
  document: "Document", image: "Image", other: "Other",
};
export function kindLabel(lang: Lang, k: string): string {
  return (lang === "en" ? kindEn : kindMn)[k] ?? k;
}

/** Бүх түлхүүрийн орчуулга байгаа эсэх (тестэд). */
export function missingKeys(): Key[] {
  return (Object.keys(mn) as Key[]).filter((k) => !en[k]);
}

// Протоколын алдааны кодыг хэлээр орчуулна (engine-ийн мессеж Монгол хэл дээр ирдэг).
const errEn: Record<string, string> = {
  invalid_request: "Invalid request",
  invalid_url: "Invalid URL (only HTTP/HTTPS links are allowed)",
  not_found: "Download not found",
  engine_unavailable: "The desktop app is not running or not reachable",
  internal: "Internal error",
  unsupported_version: "Version mismatch: update the extension and the app",
  too_large: "Message is too large",
  forbidden_origin: "This extension is not allowed to connect",
  disconnected: "Connection closed",
  timeout: "No response (timeout)",
};

export function errorText(lang: Lang, err?: { code?: string; message?: string } | null): string {
  if (!err) return t(lang, "errGeneric");
  if (lang === "en") return (err.code && errEn[err.code]) || t(lang, "errGeneric");
  return err.message || t(lang, "errGeneric");
}
