//! Монгол Download Accelerator — Windows desktop app (Tauri 2).
//!
//! Engine нь энэ процесс дотор ажиллана. Chrome extension нь native host-оор дамжин
//! local IPC-ээр холбогдоно. Цонхыг хаахад програм system tray-д үлдэж таталт үргэлжилнэ.

use mda_common::protocol::{EngineEvent, TaskSnapshot};
use mda_common::{Settings, TaskId, TaskStatus};
use mda_download_engine::{AddRequest, Engine, EngineOptions, Storage};
use mda_native_messaging::ipc::{self, IpcServer};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

struct AppState {
    engine: Engine,
    ipc: Mutex<Option<IpcServer>>,
    clients: Arc<AtomicUsize>,
}

type CmdResult<T> = Result<T, String>;

fn parse_id(id: &str) -> CmdResult<TaskId> {
    TaskId::parse(id).ok_or_else(|| "Таталтын ID буруу".to_string())
}

#[tauri::command]
fn list_tasks(st: State<'_, AppState>) -> Vec<TaskSnapshot> {
    st.engine.list()
}

#[derive(Deserialize)]
struct AddArgs {
    url: String,
    file_name: Option<String>,
    connections: Option<u32>,
    sha256: Option<String>,
    save_dir: Option<String>,
}

#[tauri::command]
fn add_download(st: State<'_, AppState>, args: AddArgs) -> CmdResult<TaskSnapshot> {
    let sha = args.sha256.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    st.engine
        .add(AddRequest {
            url: args.url.trim().to_string(),
            file_name: args.file_name.filter(|s| !s.trim().is_empty()),
            connections: args.connections,
            sha256: sha,
            save_dir: args.save_dir.filter(|s| !s.trim().is_empty()),
            headers: vec![],
            start_paused: !st.engine.settings().auto_start,
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn task_action(st: State<'_, AppState>, id: String, action: String) -> CmdResult<()> {
    let id = parse_id(&id)?;
    let r = match action.as_str() {
        "pause" => st.engine.pause(id),
        "resume" => st.engine.resume(id),
        "retry" => st.engine.retry(id),
        "cancel" => st.engine.cancel(id, true),
        "remove" => st.engine.remove(id, false),
        "remove_with_file" => st.engine.remove(id, true),
        _ => return Err("Үйлдэл буруу".into()),
    };
    r.map_err(|e| e.to_string())
}

#[tauri::command]
fn pause_all(st: State<'_, AppState>) {
    for t in st.engine.list() {
        if t.status.is_active() || t.status == TaskStatus::Queued {
            let _ = st.engine.pause(t.id);
        }
    }
}

/// Зөвхөн engine-ийн мэдэх, дууссан таталтын файлыг нээнэ (дурын файл нээхгүй).
fn completed_path(st: &AppState, id: &str) -> CmdResult<PathBuf> {
    let t = st.engine.get(parse_id(id)?).ok_or("Таталт олдсонгүй")?;
    if t.status != TaskStatus::Completed {
        return Err("Таталт дуусаагүй байна".into());
    }
    let p = PathBuf::from(&t.save_path);
    if !p.exists() {
        return Err("Файл олдсонгүй (зөөсөн эсвэл устгасан байж магадгүй)".into());
    }
    Ok(p)
}

#[tauri::command]
fn open_task_file(app: AppHandle, st: State<'_, AppState>, id: String) -> CmdResult<()> {
    let p = completed_path(&st, &id)?;
    app.opener()
        .open_path(p.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_task_folder(app: AppHandle, st: State<'_, AppState>, id: String) -> CmdResult<()> {
    let p = completed_path(&st, &id)?;
    app.opener().reveal_item_in_dir(p).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_settings(st: State<'_, AppState>) -> Settings {
    st.engine.settings()
}

#[tauri::command]
fn set_settings(app: AppHandle, st: State<'_, AppState>, settings: Settings) -> CmdResult<Settings> {
    let s = st.engine.set_settings(settings).map_err(|e| e.to_string())?;
    let al = app.autolaunch();
    let _ = if s.launch_on_startup { al.enable() } else { al.disable() };
    Ok(s)
}

/// Chrome extension-ий холболтын төлөв: native host холбогдсон эсэх.
#[tauri::command]
fn extension_status(st: State<'_, AppState>) -> serde_json::Value {
    serde_json::json!({
        "connected_clients": st.clients.load(Ordering::Relaxed),
        "extension_id": mda_common::DEFAULT_EXTENSION_ID,
    })
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Native messaging host-ийг Chrome/Edge-д бүртгэнэ (програм эхлэх бүрт, idempotent).
fn register_native_host(data_dir: &std::path::Path) {
    let Ok(exe) = std::env::current_exe() else { return };
    let host = exe.with_file_name(if cfg!(windows) { "mda-native-host.exe" } else { "mda-native-host" });
    if !host.exists() {
        tracing::warn!("native host олдсонгүй: {}", host.display());
        return;
    }
    let ids = vec![mda_common::DEFAULT_EXTENSION_ID.to_string()];
    match mda_native_messaging::install::install(data_dir, &host, &ids, Some(&exe)) {
        Ok(_) => tracing::info!("native host бүртгэгдлээ"),
        Err(e) => tracing::warn!("native host бүртгэж чадсангүй: {e}"),
    }
}

fn notify_event(app: &AppHandle, engine: &Engine, ev: &EngineEvent) {
    let EngineEvent::StatusChanged { task } = ev else { return };
    let s = engine.settings();
    if !s.notifications {
        return;
    }
    let en = s.language == "en";
    let (title, body) = match task.status {
        TaskStatus::Completed => (
            if en { "Download complete" } else { "Таталт дууслаа" },
            task.file_name.clone(),
        ),
        TaskStatus::Failed => (
            if en { "Download failed" } else { "Таталт амжилтгүй" },
            format!("{}: {}", task.file_name, task.error.clone().unwrap_or_default()),
        ),
        _ => return,
    };
    let _ = app.notification().builder().title(title).body(body).show();
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Нээх", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause_all", "Бүх таталтыг түр зогсоох", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Гарах", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &pause, &sep, &quit])?;
    let mut b = TrayIconBuilder::with_id("main")
        .tooltip("Монгол Download Accelerator")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "open" => show_main(app),
            "pause_all" => pause_all(app.state::<AppState>()),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let data_dir = mda_common::data_dir();
    init_logging(&data_dir);
    let background = std::env::args().any(|a| a == "--background");

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|a| a == "--background") {
                show_main(app);
            }
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .invoke_handler(tauri::generate_handler![
            list_tasks,
            add_download,
            task_action,
            pause_all,
            open_task_file,
            open_task_folder,
            get_settings,
            set_settings,
            extension_status
        ])
        .setup(move |app| {
            let storage = Arc::new(
                Storage::open(data_dir.join("mda.sqlite"))
                    .map_err(|e| format!("Өгөгдлийн сан нээж чадсангүй: {e}"))?,
            );
            // Engine, IPC нь Tauri-ийн tokio runtime дээр ажиллана
            let handle = app.handle().clone();
            let dd = data_dir.clone();
            let (engine, server) = tauri::async_runtime::block_on(async move {
                let engine = Engine::new(storage, EngineOptions::default())?;
                let n = engine.restore()?;
                tracing::info!("{n} таталт сэргээгдлээ");
                let h2 = handle.clone();
                let open_hook: mda_native_messaging::handler::OpenAppHook =
                    Arc::new(move || show_main(&h2));
                let server = ipc::serve(engine.clone(), &dd, Some(open_hook))
                    .await
                    .map_err(|e| mda_download_engine::EngineError::Invalid(e.to_string()))?;
                Ok::<_, mda_download_engine::EngineError>((engine, server))
            })
            .map_err(|e| e.to_string())?;
            register_native_host(&data_dir);

            let clients = server.client_counter();
            // Engine event → frontend + Windows notification
            let mut rx = engine.subscribe();
            let h = app.handle().clone();
            let e2 = engine.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(ev) => {
                            notify_event(&h, &e2, &ev);
                            let _ = h.emit("engine-event", &ev);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            });
            app.manage(AppState {
                engine,
                ipc: Mutex::new(Some(server)),
                clients,
            });
            build_tray(app)?;
            if background {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            // Цонх хаахад tray-д үлдэнэ (таталт үргэлжилнэ)
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("Tauri програм эхлүүлэхэд алдаа гарлаа");

    app.run(|app, ev| {
        if let RunEvent::Exit = ev {
            // Аюулгүй унтраалт: progress-ийг диск рүү хадгална
            let st = app.state::<AppState>();
            let engine = st.engine.clone();
            tauri::async_runtime::block_on(engine.shutdown());
            let server = st.ipc.lock().unwrap().take();
            if let Some(s) = server {
                s.shutdown();
            }
        }
    });
}

fn init_logging(data_dir: &std::path::Path) {
    let dir = data_dir.join("logs");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("app.log"))
    {
        let _ = tracing_subscriber::fmt()
            .with_writer(Mutex::new(f))
            .with_ansi(false)
            .try_init();
    }
}
