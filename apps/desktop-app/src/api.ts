// Tauri backend-ийн командууд.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { EngineEvent, Settings, TaskSnapshot } from "@mda/ui";

export const api = {
  list: () => invoke<TaskSnapshot[]>("list_tasks"),
  add: (args: { url: string; file_name?: string; connections?: number; sha256?: string; save_dir?: string }) =>
    invoke<TaskSnapshot>("add_download", { args }),
  action: (id: string, action: "pause" | "resume" | "retry" | "cancel" | "remove" | "remove_with_file") =>
    invoke<void>("task_action", { id, action }),
  pauseAll: () => invoke<void>("pause_all"),
  openFile: (id: string) => invoke<void>("open_task_file", { id }),
  openFolder: (id: string) => invoke<void>("open_task_folder", { id }),
  getSettings: () => invoke<Settings>("get_settings"),
  setSettings: (settings: Settings) => invoke<Settings>("set_settings", { settings }),
  extensionStatus: () => invoke<{ connected_clients: number; extension_id: string }>("extension_status"),
  onEvent: (cb: (e: EngineEvent) => void) => listen<EngineEvent>("engine-event", (e) => cb(e.payload)),
};
