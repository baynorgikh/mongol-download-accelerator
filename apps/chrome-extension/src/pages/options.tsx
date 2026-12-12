import { createRoot } from "react-dom/client";
import { useEffect, useState } from "react";
import { t, CONNECTION_CHOICES } from "@mda/ui";
import { loadSettings, saveSettings, DEFAULT_SETTINGS, type ExtSettings } from "../settings";
import "./pages.css";

function Options() {
  const [s, setS] = useState<ExtSettings>(DEFAULT_SETTINGS);
  const [saved, setSaved] = useState(false);
  useEffect(() => { loadSettings().then((v) => { setS(v); document.documentElement.dataset.theme = v.theme; }); }, []);
  const lang = s.lang;
  const set = <K extends keyof ExtSettings>(k: K, v: ExtSettings[K]) => setS((p) => ({ ...p, [k]: v }));

  const save = async () => {
    let next = s;
    if (s.sendCookies) {
      // Cookie дамжуулахад хэрэглэгчийн тодорхой зөвшөөрөл шаардлагатай
      const ok = await chrome.permissions.request({ permissions: ["cookies"], origins: ["http://*/*", "https://*/*"] });
      if (!ok) next = { ...s, sendCookies: false };
    } else {
      await chrome.permissions.remove({ permissions: ["cookies"] }).catch(() => {});
    }
    setS(next);
    await saveSettings(next);
    document.documentElement.dataset.theme = next.theme;
    const port = chrome.runtime.connect({ name: "ui" });
    port.postMessage({ type: "settings_changed", rid: 0 });
    setTimeout(() => port.disconnect(), 200);
    setSaved(true);
    setTimeout(() => setSaved(false), 2000);
  };

  return (
    <div className="options">
      <h1>{t(lang, "appName")} — {t(lang, "navSettings")}</h1>
      <div className="mda-field">
        <label>{t(lang, "extIntercept")}</label>
        <select className="mda-input" value={s.intercept} onChange={(e) => set("intercept", e.target.value as ExtSettings["intercept"])}>
          <option value="ask">{t(lang, "extInterceptAsk")}</option>
          <option value="auto">{t(lang, "extInterceptAuto")}</option>
          <option value="off">{t(lang, "extInterceptOff")}</option>
        </select>
      </div>
      <div className="mda-field">
        <label>{t(lang, "extMinSize")}</label>
        <input className="mda-input" type="number" min={0} value={s.minSizeMb} onChange={(e) => set("minSizeMb", Math.max(0, Number(e.target.value)))} />
      </div>
      <div className="mda-field">
        <label>{t(lang, "setDefaultConnections")}</label>
        <select className="mda-input" value={s.connections} onChange={(e) => set("connections", Number(e.target.value))}>
          {CONNECTION_CHOICES.map((c) => <option key={c} value={c}>{c}</option>)}
        </select>
      </div>
      <label className="mda-check"><input type="checkbox" checked={s.linkDetect} onChange={(e) => set("linkDetect", e.target.checked)} />{t(lang, "extLinkDetect")}</label>
      <label className="mda-check"><input type="checkbox" checked={s.sendCookies} onChange={(e) => set("sendCookies", e.target.checked)} />{t(lang, "extCookies")}</label>
      <div className="mda-field">
        <label>{t(lang, "setTheme")}</label>
        <select className="mda-input" value={s.theme} onChange={(e) => set("theme", e.target.value as ExtSettings["theme"])}>
          <option value="dark">{t(lang, "themeDark")}</option>
          <option value="light">{t(lang, "themeLight")}</option>
        </select>
      </div>
      <div className="mda-field">
        <label>{t(lang, "setLanguage")}</label>
        <select className="mda-input" value={s.lang} onChange={(e) => set("lang", e.target.value as ExtSettings["lang"])}>
          <option value="mn">Монгол</option>
          <option value="en">English</option>
        </select>
      </div>
      <button className="mda-btn mda-btn--primary" onClick={save}>{t(lang, "save")}</button>
      {saved && <span className="saved">✓ {t(lang, "saved")}</span>}
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<Options />);
