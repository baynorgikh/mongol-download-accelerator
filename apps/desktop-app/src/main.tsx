import { createRoot } from "react-dom/client";
import { useEffect, useMemo, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  TaskRow, SpeedChart, useSpeedHistory, applyEvent, matchesFilter, t, formatBytes, formatSpeed, formatEta,
  CONNECTION_CHOICES, IconBolt, IconDownload, IconPause,
  type Filter, type Key, type Lang, type Settings, type TaskSnapshot,
} from "@mda/ui";
import { api } from "./api";
import "./app.css";

type View = Filter | "home" | "settings";
const MENU: { v: View; key: Key }[] = [
  { v: "home", key: "navHome" },
  { v: "all", key: "navAll" },
  { v: "active", key: "navActive" },
  { v: "completed", key: "navCompleted" },
  { v: "paused", key: "navPaused" },
  { v: "failed", key: "navFailed" },
  { v: "queued", key: "navQueue" },
  { v: "settings", key: "navSettings" },
];

function applyTheme(theme: string) {
  const dark = theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}

function App() {
  const [tasks, setTasks] = useState<TaskSnapshot[]>([]);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [view, setView] = useState<View>("home");
  const [adding, setAdding] = useState(false);
  const [ext, setExt] = useState(0);
  const [toast, setToast] = useState<string | null>(null);
  const lang: Lang = settings?.language ?? "mn";
  const hist = useSpeedHistory(tasks);

  useEffect(() => {
    api.list().then(setTasks);
    api.getSettings().then((s) => { setSettings(s); applyTheme(s.theme); document.documentElement.lang = s.language; });
    const un = api.onEvent((ev) => setTasks((l) => applyEvent(l, ev)));
    const poll = () => api.extensionStatus().then((s) => setExt(s.connected_clients)).catch(() => {});
    poll();
    const iv = setInterval(poll, 3000);
    return () => { un.then((f) => f()); clearInterval(iv); };
  }, []);

  const flash = (m: string) => { setToast(m); setTimeout(() => setToast(null), 3500); };
  const run = (p: Promise<unknown>) => p.catch((e) => flash(String(e)));
  const actions = {
    pause: (id: string) => run(api.action(id, "pause")),
    resume: (id: string) => run(api.action(id, "resume")),
    cancel: (id: string) => run(api.action(id, "cancel")),
    retry: (id: string) => run(api.action(id, "retry")),
    remove: (id: string) => run(api.action(id, "remove")),
    open: (x: TaskSnapshot) => run(api.openFile(x.id)),
    openFolder: (x: TaskSnapshot) => run(api.openFolder(x.id)),
  };

  const active = tasks.filter((x) => matchesFilter(x, "active"));
  const speed = active.reduce((s, x) => s + x.speed_bps, 0);
  const avg = active.reduce((s, x) => s + x.avg_speed_bps, 0);
  const dl = active.reduce((s, x) => s + x.downloaded, 0);
  const total = active.reduce((s, x) => s + (x.total_size ?? 0), 0);
  const conns = active.reduce((s, x) => s + x.active_connections, 0);
  const maxConns = active.reduce((s, x) => s + x.max_connections, 0);
  const eta = speed > 0 && total > 0 ? (total - dl) / speed : null;

  const shown = useMemo(
    () => tasks.filter((x) => (view === "home" ? x.status !== "cancelled" : view === "settings" ? false : matchesFilter(x, view))),
    [tasks, view],
  );

  return (
    <div className="app">
      <aside className="side">
        <div className="brand"><IconBolt size={22} /><div><b>Монгол</b><small>Download Accelerator</small></div></div>
        <button className="mda-btn mda-btn--primary add-btn" onClick={() => setAdding(true)}><IconDownload /> {t(lang, "addNew")}</button>
        <nav>
          {MENU.map((m) => (
            <button key={m.v} className={`nav ${view === m.v ? "nav--on" : ""}`} onClick={() => setView(m.v)}>
              <span>{t(lang, m.key)}</span>
              {m.v !== "home" && m.v !== "settings" && <span className="count">{tasks.filter((x) => matchesFilter(x, m.v as Filter)).length}</span>}
            </button>
          ))}
        </nav>
        <div className="conn">
          <span className={`mda-dot ${ext > 0 ? "mda-dot--on" : ""}`} />
          <span>Chrome: {ext > 0 ? (lang === "en" ? "connected" : "холбогдсон") : (lang === "en" ? "not connected" : "холбогдоогүй")}</span>
        </div>
      </aside>

      <main className="main">
        <header className="top">
          <h1>{t(lang, MENU.find((m) => m.v === view)!.key)}</h1>
          {view !== "settings" && active.length > 0 &&
            <button className="mda-btn" onClick={() => run(api.pauseAll())}><IconPause /> {lang === "en" ? "Pause all" : "Бүгдийг зогсоох"}</button>}
        </header>

        {view === "settings" && settings && (
          <SettingsPage lang={lang} settings={settings} onSave={async (s) => {
            try { const saved = await api.setSettings(s); setSettings(saved); applyTheme(saved.theme); flash(t(saved.language, "saved")); }
            catch (e) { flash(String(e)); }
          }} />
        )}

        {view === "home" && (
          <>
            <section className="stats">
              <Stat label={t(lang, "currentSpeed")} value={formatSpeed(speed)} big />
              <Stat label={t(lang, "avgSpeed")} value={formatSpeed(avg)} />
              <Stat label={t(lang, "downloaded")} value={`${formatBytes(dl)} / ${formatBytes(total)}`} />
              <Stat label={t(lang, "remaining")} value={formatEta(eta, lang)} />
              <Stat label={t(lang, "activeConnections")} value={`${conns} / ${maxConns}`} />
            </section>
            <SpeedChart data={hist} lang={lang} height={140} />
          </>
        )}

        {view !== "settings" && (
          <section className="list">
            {shown.length === 0 && <div className="mda-empty">{t(lang, "noDownloads")}</div>}
            {shown.map((x) => <TaskRow key={x.id} task={x} lang={lang} actions={actions} />)}
          </section>
        )}
      </main>

      {adding && settings && <AddDialog lang={lang} settings={settings} onClose={() => setAdding(false)}
        onAdd={async (a) => {
          try { await api.add(a); setAdding(false); flash(t(lang, "extAdded")); setView("home"); }
          catch (e) { flash(String(e)); }
        }} />}
      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}

function Stat({ label, value, big }: { label: string; value: string; big?: boolean }) {
  return <div className={`stat ${big ? "stat--big" : ""}`}><small>{label}</small><b>{value}</b></div>;
}

function AddDialog({ lang, settings, onClose, onAdd }: {
  lang: Lang; settings: Settings; onClose: () => void;
  onAdd: (a: { url: string; file_name?: string; connections?: number; sha256?: string; save_dir?: string }) => void;
}) {
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const [conns, setConns] = useState(settings.default_connections);
  const [sha, setSha] = useState("");
  const [dir, setDir] = useState(settings.download_dir);
  return (
    <div className="modal-bg" onClick={onClose}>
      <form className="modal" onClick={(e) => e.stopPropagation()}
            onSubmit={(e) => { e.preventDefault(); onAdd({ url, file_name: name || undefined, connections: conns, sha256: sha || undefined, save_dir: dir }); }}>
        <h2>{t(lang, "addNew")}</h2>
        <div className="mda-field"><label>URL</label>
          <input className="mda-input" autoFocus required value={url} onChange={(e) => setUrl(e.target.value)} placeholder={t(lang, "urlPlaceholder")} /></div>
        <div className="mda-field"><label>{t(lang, "fileName")} ({lang === "en" ? "optional" : "заавал биш"})</label>
          <input className="mda-input" value={name} onChange={(e) => setName(e.target.value)} /></div>
        <div className="row">
          <div className="mda-field"><label>{t(lang, "connections")}</label>
            <select className="mda-input" value={conns} onChange={(e) => setConns(Number(e.target.value))}>
              {CONNECTION_CHOICES.map((c) => <option key={c} value={c}>{c}</option>)}
            </select></div>
          <div className="mda-field grow"><label>SHA-256 ({lang === "en" ? "optional" : "заавал биш"})</label>
            <input className="mda-input mda-mono" value={sha} onChange={(e) => setSha(e.target.value)} pattern="[0-9a-fA-F]{64}" /></div>
        </div>
        <div className="mda-field"><label>{t(lang, "setDownloadDir")}</label>
          <div className="row">
            <input className="mda-input" value={dir} onChange={(e) => setDir(e.target.value)} />
            <button type="button" className="mda-btn" onClick={async () => {
              const d = await openDialog({ directory: true, defaultPath: dir });
              if (typeof d === "string") setDir(d);
            }}>{t(lang, "browse")}</button>
          </div></div>
        <div className="modal-btns">
          <button type="button" className="mda-btn" onClick={onClose}>{t(lang, "close")}</button>
          <button className="mda-btn mda-btn--primary">{t(lang, "add")}</button>
        </div>
      </form>
    </div>
  );
}

function SettingsPage({ lang, settings, onSave }: { lang: Lang; settings: Settings; onSave: (s: Settings) => void }) {
  const [s, setS] = useState(settings);
  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => setS((p) => ({ ...p, [k]: v }));
  const check = (k: keyof Settings, key: Key) => (
    <label className="mda-check"><input type="checkbox" checked={s[k] as boolean} onChange={(e) => set(k, e.target.checked as never)} />{t(lang, key)}</label>
  );
  return (
    <section className="settings">
      <div className="grid2">
        <div className="mda-field"><label>{t(lang, "setDefaultConnections")}</label>
          <select className="mda-input" value={s.default_connections} onChange={(e) => set("default_connections", Number(e.target.value))}>
            {CONNECTION_CHOICES.map((c) => <option key={c} value={c}>{c}</option>)}</select></div>
        <div className="mda-field"><label>{t(lang, "setMaxConcurrent")}</label>
          <input className="mda-input" type="number" min={1} max={16} value={s.max_concurrent_downloads}
                 onChange={(e) => set("max_concurrent_downloads", Number(e.target.value))} /></div>
        <div className="mda-field"><label>{t(lang, "setSpeedLimit")}</label>
          <input className="mda-input" type="number" min={0} step={0.5} value={s.speed_limit_bps / 1024 / 1024}
                 onChange={(e) => set("speed_limit_bps", Math.round(Number(e.target.value) * 1024 * 1024))} /></div>
        <div className="mda-field"><label>{t(lang, "setMaxRetries")}</label>
          <input className="mda-input" type="number" min={0} max={50} value={s.max_retries}
                 onChange={(e) => set("max_retries", Number(e.target.value))} /></div>
      </div>
      <div className="mda-field"><label>{t(lang, "setDownloadDir")}</label>
        <div className="row">
          <input className="mda-input" value={s.download_dir} onChange={(e) => set("download_dir", e.target.value)} />
          <button className="mda-btn" onClick={async () => {
            const d = await openDialog({ directory: true, defaultPath: s.download_dir });
            if (typeof d === "string") set("download_dir", d);
          }}>{t(lang, "browse")}</button>
        </div></div>
      {check("auto_resume", "setAutoResume")}
      {check("auto_start", "setAutoStart")}
      {check("chrome_integration", "setChrome")}
      {check("notifications", "setNotifications")}
      {check("verify_on_complete", "setVerify")}
      {check("launch_on_startup", "setStartup")}
      <div className="grid2">
        <div className="mda-field"><label>{t(lang, "setTheme")}</label>
          <select className="mda-input" value={s.theme} onChange={(e) => set("theme", e.target.value as Settings["theme"])}>
            <option value="dark">{t(lang, "themeDark")}</option>
            <option value="light">{t(lang, "themeLight")}</option>
            <option value="system">{t(lang, "themeSystem")}</option></select></div>
        <div className="mda-field"><label>{t(lang, "setLanguage")}</label>
          <select className="mda-input" value={s.language} onChange={(e) => set("language", e.target.value as Lang)}>
            <option value="mn">Монгол</option><option value="en">English</option></select></div>
      </div>
      <button className="mda-btn mda-btn--primary" onClick={() => onSave(s)}>{t(lang, "save")}</button>
    </section>
  );
}

createRoot(document.getElementById("root")!).render(<App />);
