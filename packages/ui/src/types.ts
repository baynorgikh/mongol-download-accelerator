// crates/common/src/protocol.rs-тэй ижил бүтэц.
export type TaskStatus =
  | "queued" | "probing" | "downloading" | "verifying"
  | "paused" | "completed" | "failed" | "cancelled";

export interface TaskSnapshot {
  id: string;
  url: string;
  file_name: string;
  save_path: string;
  content_type: string | null;
  total_size: number | null;
  downloaded: number;
  status: TaskStatus;
  speed_bps: number;
  avg_speed_bps: number;
  eta_secs: number | null;
  active_connections: number;
  max_connections: number;
  resumable: boolean;
  error: string | null;
  sha256: string | null;
  created_at: number;
  completed_at: number | null;
}

export interface Settings {
  default_connections: number;
  max_concurrent_downloads: number;
  speed_limit_bps: number;
  download_dir: string;
  auto_resume: boolean;
  max_retries: number;
  auto_start: boolean;
  chrome_integration: boolean;
  notifications: boolean;
  theme: "dark" | "light" | "system";
  language: "mn" | "en";
  verify_on_complete: boolean;
  launch_on_startup: boolean;
}

export type EngineEvent =
  | { kind: "added"; task: TaskSnapshot }
  | { kind: "progress"; task: TaskSnapshot }
  | { kind: "status_changed"; task: TaskSnapshot }
  | { kind: "removed"; task_id: string };

export const CONNECTION_CHOICES = [1, 2, 4, 8, 16, 32] as const;

export type Filter = "all" | "active" | "completed" | "paused" | "failed" | "queued";

export function matchesFilter(t: TaskSnapshot, f: Filter): boolean {
  switch (f) {
    case "all": return true;
    case "active": return t.status === "downloading" || t.status === "probing" || t.status === "verifying";
    case "completed": return t.status === "completed";
    case "paused": return t.status === "paused";
    case "failed": return t.status === "failed";
    case "queued": return t.status === "queued";
  }
}

/** Event-ийг жагсаалтад хэрэгжүүлнэ (шинэ нь эхэндээ). */
export function applyEvent(list: TaskSnapshot[], ev: EngineEvent): TaskSnapshot[] {
  if (ev.kind === "removed") return list.filter((t) => t.id !== ev.task_id);
  const i = list.findIndex((t) => t.id === ev.task.id);
  if (i === -1) return [ev.task, ...list];
  const next = list.slice();
  next[i] = ev.task;
  return next;
}
