import { createRoot } from "react-dom/client";
import { useState } from "react";
import { TaskRow, t, IconBolt, IconGear, formatSpeed } from "@mda/ui";
import { useBackground } from "../useBackground";
import { ConnBadge } from "./shared";
import "./pages.css";

function Popup() {
  const { state, tasks, settings, send, actions } = useBackground();
  const lang = settings.lang;
  const [url, setUrl] = useState("");
  const [msg, setMsg] = useState<string | null>(null);
  const total = tasks.reduce((s, x) => s + (x.status === "downloading" ? x.speed_bps : 0), 0);
  const visible = tasks.filter((x) => x.status !== "cancelled").slice(0, 6);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!url.trim()) return;
    const r = await send({ type: "add", url: url.trim() });
    if (r.ok) { setUrl(""); setMsg(t(lang, "extAdded")); }
    else setMsg(r.error?.message ?? t(lang, "errGeneric"));
    setTimeout(() => setMsg(null), 3000);
  };

  return (
    <div className="popup">
      <header className="popup__head">
        <div className="brand"><IconBolt size={18} /> <b>{t(lang, "appName")}</b></div>
        <button className="mda-icon-btn" title={t(lang, "navSettings")} onClick={() => chrome.runtime.openOptionsPage()}>
          <IconGear />
        </button>
      </header>
      <div className="popup__status">
        <ConnBadge state={state} lang={lang} />
        <span className="speed">{t(lang, "totalSpeed")}: <b>{formatSpeed(total)}</b></span>
      </div>
      <form className="popup__add" onSubmit={submit}>
        <input className="mda-input" value={url} onChange={(e) => setUrl(e.target.value)}
               placeholder={t(lang, "urlPlaceholder")} />
        <button className="mda-btn mda-btn--primary" disabled={state !== "connected"}>{t(lang, "add")}</button>
      </form>
      {msg && <div className="popup__msg">{msg}</div>}
      <div className="popup__list">
        {visible.length === 0 && <div className="mda-empty">{t(lang, "noDownloads")}</div>}
        {visible.map((task) => <TaskRow key={task.id} task={task} lang={lang} actions={actions} compact />)}
      </div>
      <footer className="popup__foot">
        <button className="mda-btn" onClick={() => chrome.tabs.create({ url: chrome.runtime.getURL("dashboard.html") })}>
          {t(lang, "openDashboard")}
        </button>
        <button className="mda-btn" disabled={state !== "connected"} onClick={() => send({ type: "open_app" })}>
          {t(lang, "openApp")}
        </button>
      </footer>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<Popup />);
