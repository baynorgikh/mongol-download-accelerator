import { createRoot } from "react-dom/client";
import { useEffect, useState } from "react";
import { t, formatBytes, IconBolt, errorText } from "@mda/ui";
import { loadSettings } from "../settings";
import "./pages.css";

const id = Number(new URLSearchParams(location.search).get("id"));

function Prompt() {
  const [lang, setLang] = useState<"mn" | "en">("mn");
  const [info, setInfo] = useState<{ url: string; filename: string; totalBytes: number } | null>(null);
  const [port] = useState(() => chrome.runtime.connect({ name: "ui" }));
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<{ code?: string; message?: string } | null>(null);

  useEffect(() => {
    loadSettings().then((s) => { setLang(s.lang); document.documentElement.dataset.theme = s.theme; });
    port.onMessage.addListener((m) => {
      if (m.type !== "reply") return;
      if (m.rid === 1) setInfo(m.result);
      if (m.rid === 2) { if (m.ok) window.close(); else { setBusy(false); setErr(m.error ?? {}); } }
    });
    port.postMessage({ type: "prompt_info", id, rid: 1 });
  }, [port]);

  const answer = (accept: boolean) => { setBusy(true); port.postMessage({ type: "prompt_answer", id, accept, rid: 2 }); };
  const name = info?.filename?.split(/[\\/]/).pop() || (info ? new URL(info.url).pathname.split("/").pop() : "");

  return (
    <div className="prompt">
      <h2><IconBolt size={18} /> {t(lang, "extPromptTitle")}</h2>
      {info && <div className="prompt__file"><b>{name}</b><span>{info.totalBytes > 0 ? formatBytes(info.totalBytes) : t(lang, "unknownSize")}</span>
        <small title={info.url}>{new URL(info.url).host}</small></div>}
      <p>{t(lang, "extPromptBody")}</p>
      {err && <div className="mda-task__error">{errorText(lang, err)}</div>}
      <div className="prompt__btns">
        <button className="mda-btn" disabled={busy} onClick={() => answer(false)}>{t(lang, "useChrome")}</button>
        <button className="mda-btn mda-btn--primary" disabled={busy || !info} onClick={() => answer(true)}>{t(lang, "accelerate")}</button>
      </div>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<Prompt />);
