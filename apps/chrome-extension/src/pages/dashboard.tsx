import { createRoot } from "react-dom/client";
import { useMemo, useState } from "react";
import {
  TaskRow, SpeedChart, useSpeedHistory, t, matchesFilter, formatBytes, formatSpeed, IconBolt, type Filter, type Key,
} from "@mda/ui";
import { useBackground } from "../useBackground";
import { ConnBadge } from "./shared";
import "./pages.css";

const MENU: { f: Filter | "home" | "settings"; key: Key }[] = [
  { f: "home", key: "navHome" },
  { f: "all", key: "navAll" },
  { f: "active", key: "navActive" },
  { f: "completed", key: "navCompleted" },
  { f: "paused", key: "navPaused" },
  { f: "failed", key: "navFailed" },
  { f: "queued", key: "navQueue" },
  { f: "settings", key: "navSettings" },
];

function Dashboard() {
  const { state, tasks, settings, send, actions } = useBackground();
  const lang = settings.lang;
  const [view, setView] = useState<Filter | "home">("home");
  const [url, setUrl] = useState("");
  const hist = useSpeedHistory(tasks);
  const active = tasks.filter((x) => matchesFilter(x, "active"));
  const totalSpeed = active.reduce((s, x) => s + x.speed_bps, 0);
  const shown = useMemo(
    () => tasks.filter((x) => (view === "home" ? x.status !== "cancelled" : matchesFilter(x, view))),
    [tasks, view],
  );

  return (
    <div className="dash">
      <aside className="dash__side">
        <div className="brand"><IconBolt size={20} /> <b>{t(lang, "appName")}</b></div>
        <nav>
          {MENU.map((m) => (
            <button key={m.f} className={`nav ${view === m.f ? "nav--on" : ""}`}
                    onClick={() => (m.f === "settings" ? chrome.runtime.openOptionsPage() : setView(m.f as Filter | "home"))}>
              <span>{t(lang, m.key)}</span>
              {m.f !== "home" && m.f !== "settings" && <span className="count">{tasks.filter((x) => matchesFilter(x, m.f as Filter)).length}</span>}
            </button>
          ))}
        </nav>
        <ConnBadge state={state} lang={lang} />
      </aside>
      <main className="dash__main">
        <form className="dash__add" onSubmit={async (e) => {
          e.preventDefault();
          if (url.trim()) { const r = await send({ type: "add", url: url.trim() }); if (r.ok) setUrl(""); }
        }}>
          <input className="mda-input" value={url} onChange={(e) => setUrl(e.target.value)} placeholder={t(lang, "urlPlaceholder")} />
          <button className="mda-btn mda-btn--primary" disabled={state !== "connected"}>{t(lang, "addNew")}</button>
        </form>
        {view === "home" && (
          <>
            <div className="stats">
              <div className="stat"><small>{t(lang, "currentSpeed")}</small><b>{formatSpeed(totalSpeed)}</b></div>
              <div className="stat"><small>{t(lang, "navActive")}</small><b>{active.length}</b></div>
              <div className="stat"><small>{t(lang, "activeConnections")}</small>
                <b>{active.reduce((s, x) => s + x.active_connections, 0)} / {active.reduce((s, x) => s + x.max_connections, 0)}</b></div>
              <div className="stat"><small>{t(lang, "downloaded")}</small>
                <b>{formatBytes(active.reduce((s, x) => s + x.downloaded, 0))} / {formatBytes(active.reduce((s, x) => s + (x.total_size ?? 0), 0))}</b></div>
            </div>
            <SpeedChart data={hist} lang={lang} />
          </>
        )}
        <div className="dash__list">
          {shown.length === 0 && <div className="mda-empty">{t(lang, "noDownloads")}</div>}
          {shown.map((task) => <TaskRow key={task.id} task={task} lang={lang} actions={actions} />)}
        </div>
      </main>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<Dashboard />);
