import { useEffect, useRef, useState } from "react";
import type { TaskSnapshot } from "./types";
import type { Lang } from "./i18n";
import { t, statusLabel, kindLabel } from "./i18n";
import { formatBytes, formatEta, formatSpeed, percent, fileKind } from "./format";
import { IconFile, IconFolder, IconPause, IconPlay, IconRetry, IconX } from "./icons";

export function ProgressBar({ value, status }: { value: number | null; status: string }) {
  return (
    <div className={`mda-progress mda-progress--${status}`} role="progressbar"
         aria-valuemin={0} aria-valuemax={100} aria-valuenow={value ?? undefined}>
      <div className={value == null ? "mda-progress__bar mda-progress__bar--indeterminate" : "mda-progress__bar"}
           style={value == null ? undefined : { width: `${value}%` }} />
    </div>
  );
}

export interface TaskActions {
  pause?: (id: string) => void;
  resume?: (id: string) => void;
  cancel?: (id: string) => void;
  retry?: (id: string) => void;
  remove?: (id: string) => void;
  open?: (t: TaskSnapshot) => void;
  openFolder?: (t: TaskSnapshot) => void;
}

export function TaskRow({ task, lang, actions, compact }: {
  task: TaskSnapshot; lang: Lang; actions: TaskActions; compact?: boolean;
}) {
  const pct = percent(task.downloaded, task.total_size);
  const running = task.status === "downloading" || task.status === "probing" || task.status === "verifying";
  const kind = fileKind(task.file_name, task.content_type);
  return (
    <div className={`mda-task mda-task--${task.status}${compact ? " mda-task--compact" : ""}`}>
      <div className="mda-task__icon" data-kind={kind}><IconFile size={compact ? 18 : 22} /></div>
      <div className="mda-task__main">
        <div className="mda-task__top">
          <span className="mda-task__name" title={task.save_path}>{task.file_name}</span>
          <span className={`mda-badge mda-badge--${task.status}`}>{statusLabel(lang, task.status)}</span>
        </div>
        <ProgressBar value={pct} status={task.status} />
        <div className="mda-task__meta">
          <span>{formatBytes(task.downloaded)} / {task.total_size == null ? t(lang, "unknownSize") : formatBytes(task.total_size)}
            {pct != null && ` · ${pct.toFixed(1)}%`}</span>
          {running && <span>{formatSpeed(task.speed_bps)}</span>}
          {running && !compact && <span>{t(lang, "avgSpeed")}: {formatSpeed(task.avg_speed_bps)}</span>}
          {running && <span>{t(lang, "remaining")}: {formatEta(task.eta_secs, lang)}</span>}
          {running && <span>{t(lang, "connections")}: {task.active_connections} / {task.max_connections}</span>}
          {!compact && <span>{kindLabel(lang, kind)}</span>}
          {task.status === "completed" && task.sha256 && !compact &&
            <span className="mda-mono" title={task.sha256}>SHA-256: {task.sha256.slice(0, 16)}…</span>}
        </div>
        {task.error && <div className="mda-task__error">{task.error}</div>}
      </div>
      <div className="mda-task__actions">
        {running && actions.pause && <button className="mda-icon-btn" title={t(lang, "pause")} onClick={() => actions.pause!(task.id)}><IconPause /></button>}
        {(task.status === "paused" || task.status === "queued") && actions.resume &&
          <button className="mda-icon-btn" title={t(lang, "resume")} onClick={() => actions.resume!(task.id)}><IconPlay /></button>}
        {task.status === "failed" && actions.retry &&
          <button className="mda-icon-btn" title={t(lang, "retry")} onClick={() => actions.retry!(task.id)}><IconRetry /></button>}
        {task.status === "completed" && actions.open &&
          <button className="mda-icon-btn" title={t(lang, "open")} onClick={() => actions.open!(task)}><IconFile /></button>}
        {task.status === "completed" && actions.openFolder &&
          <button className="mda-icon-btn" title={t(lang, "openFolder")} onClick={() => actions.openFolder!(task)}><IconFolder /></button>}
        {!["completed", "cancelled"].includes(task.status) && actions.cancel &&
          <button className="mda-icon-btn mda-icon-btn--danger" title={t(lang, "cancel")} onClick={() => actions.cancel!(task.id)}><IconX /></button>}
        {["completed", "cancelled", "failed"].includes(task.status) && actions.remove &&
          <button className="mda-icon-btn" title={t(lang, "remove")} onClick={() => actions.remove!(task.id)}><IconX /></button>}
      </div>
    </div>
  );
}

/** Нийт хурдыг секунд тутам бүртгэнэ (сүүлийн `seconds`). Бодит task өгөгдлөөс тооцно. */
export function useSpeedHistory(tasks: TaskSnapshot[], seconds = 60): number[] {
  const ref = useRef(tasks);
  ref.current = tasks;
  const [hist, setHist] = useState<number[]>(() => Array(seconds).fill(0));
  useEffect(() => {
    const iv = setInterval(() => {
      const total = ref.current.reduce((s, x) => s + (x.status === "downloading" ? x.speed_bps : 0), 0);
      setHist((h) => [...h.slice(1 - seconds), total]);
    }, 1000);
    return () => clearInterval(iv);
  }, [seconds]);
  return hist;
}

export function SpeedChart({ data, lang, height = 120 }: { data: number[]; lang: Lang; height?: number }) {
  const w = 600;
  const max = Math.max(1024 * 1024, ...data) * 1.1;
  const pts = data.map((v, i) => `${(i / Math.max(1, data.length - 1)) * w},${height - (v / max) * height}`);
  const current = data[data.length - 1] ?? 0;
  const peak = Math.max(0, ...data);
  return (
    <div className="mda-chart">
      <div className="mda-chart__head">
        <span>{t(lang, "speedHistory")}</span>
        <span className="mda-chart__now">{formatSpeed(current)} <small>max {formatSpeed(peak)}</small></span>
      </div>
      <svg viewBox={`0 0 ${w} ${height}`} preserveAspectRatio="none" className="mda-chart__svg" role="img"
           aria-label={t(lang, "speedHistory")}>
        {[0.25, 0.5, 0.75].map((f) => <line key={f} x1={0} x2={w} y1={height * f} y2={height * f} className="mda-chart__grid" />)}
        <polygon points={`0,${height} ${pts.join(" ")} ${w},${height}`} className="mda-chart__area" />
        <polyline points={pts.join(" ")} className="mda-chart__line" />
      </svg>
    </div>
  );
}
