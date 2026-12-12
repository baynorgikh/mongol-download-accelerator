// Content script: хуудсан дээрх таталтын холбоос дээр хулгана аваачихад
// "Хурдасгаж татах" товч санал болгоно. Shadow DOM ашиглаж сайтын CSS-тэй холилдохгүй.
import { looksLikeDownload } from "./linkdetect";

(async () => {
  const { settings } = await chrome.storage.local.get("settings");
  if (settings && (settings as { linkDetect?: boolean }).linkDetect === false) return;
  const lang = (settings as { lang?: string } | undefined)?.lang === "en" ? "en" : "mn";
  const label = lang === "en" ? "Download with accelerator" : "Хурдасгаж татах";

  const host = document.createElement("div");
  host.style.cssText = "position:absolute;z-index:2147483647;top:0;left:0;display:none";
  const root = host.attachShadow({ mode: "closed" });
  root.innerHTML = `<style>
    button{all:initial;font:600 12px "Segoe UI",system-ui,sans-serif;color:#fff;background:#3d8bfd;
      padding:5px 10px;border-radius:7px;cursor:pointer;box-shadow:0 4px 14px rgba(0,0,0,.3);
      display:flex;gap:6px;align-items:center;white-space:nowrap}
    button:hover{background:#2f78e6}
  </style><button type="button">⚡ ${label}</button>`;
  const btn = root.querySelector("button")!;
  document.documentElement.appendChild(host);

  let current: HTMLAnchorElement | null = null;
  let hideTimer: number | undefined;

  const show = (a: HTMLAnchorElement) => {
    current = a;
    const r = a.getBoundingClientRect();
    host.style.left = `${window.scrollX + r.right + 6}px`;
    host.style.top = `${window.scrollY + r.top - 2}px`;
    host.style.display = "block";
  };
  const hide = () => { host.style.display = "none"; current = null; };

  document.addEventListener("mouseover", (e) => {
    const a = (e.target as Element | null)?.closest?.("a[href]") as HTMLAnchorElement | null;
    if (!a) return;
    if (looksLikeDownload(a.href, a.hasAttribute("download"))) {
      clearTimeout(hideTimer);
      show(a);
    }
  }, { passive: true });
  document.addEventListener("mouseout", (e) => {
    const a = (e.target as Element | null)?.closest?.("a[href]");
    if (a && a === current) hideTimer = window.setTimeout(hide, 600);
  }, { passive: true });
  host.addEventListener("mouseenter", () => clearTimeout(hideTimer));
  host.addEventListener("mouseleave", () => { hideTimer = window.setTimeout(hide, 300); });

  btn.addEventListener("click", async (e) => {
    e.preventDefault();
    e.stopPropagation();
    if (!current) return;
    const url = current.href;
    btn.textContent = "…";
    const r = await chrome.runtime.sendMessage({ type: "content_add", url }).catch(() => null);
    btn.textContent = r?.ok ? (lang === "en" ? "✓ Added" : "✓ Нэмэгдлээ") : (lang === "en" ? "✗ App not running" : "✗ Програм ажиллахгүй");
    setTimeout(() => { btn.textContent = `⚡ ${label}`; hide(); }, 1500);
  });
})();
