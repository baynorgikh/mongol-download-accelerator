//! Chrome Native Messaging Host.
//!
//! Chrome эхлүүлэхдээ: `mda-native-host chrome-extension://<id>/ [--parent-window=N]`
//! Суулгах:            `mda-native-host --install <extension-id> [--app <desktop-app.exe>]`
//! Устгах:             `mda-native-host --uninstall`
//!
//! stdout нь зөвхөн Chrome-ийн протоколд — лог `<data_dir>/logs/native-host.log`-д бичигдэнэ.

use mda_native_messaging::bridge::{self, BridgeOptions, Launcher};
use mda_native_messaging::install::{self, HostConfig};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn init_log(data_dir: &std::path::Path) {
    let dir = data_dir.join("logs");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("native-host.log"))
    {
        let _ = tracing_subscriber::fmt()
            .with_writer(std::sync::Mutex::new(f))
            .with_ansi(false)
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_env("MDA_LOG").unwrap_or_else(|_| "info".into()),
            )
            .try_init();
    }
}

/// Desktop app-ийн замыг олно: тохиргоо → host-ийн хажуудах exe.
fn find_app(cfg: &Option<HostConfig>) -> Option<PathBuf> {
    if let Some(p) = cfg.as_ref().and_then(|c| c.app_path.clone()) {
        let p = PathBuf::from(p);
        if p.exists() {
            return Some(p);
        }
    }
    let me = std::env::current_exe().ok()?;
    let dir = me.parent()?;
    let names: &[&str] = if cfg!(windows) {
        &["Mongol Download Accelerator.exe", "mongol-download-accelerator.exe", "mda-engine.exe"]
    } else {
        &["mongol-download-accelerator", "mda-engine"]
    };
    names.iter().map(|n| dir.join(n)).find(|p| p.exists())
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data_dir = mda_common::data_dir();

    if args.first().map(|s| s.as_str()) == Some("--install") {
        let mut ids: Vec<String> = args.iter().skip(1).take_while(|a| !a.starts_with("--")).cloned().collect();
        if ids.is_empty() {
            ids.push(mda_common::DEFAULT_EXTENSION_ID.to_string());
        }
        let app = args.iter().position(|a| a == "--app").and_then(|i| args.get(i + 1)).map(PathBuf::from);
        let exe = std::env::current_exe().expect("exe path");
        match install::install(&data_dir, &exe, &ids, app.as_deref()) {
            Ok(done) => {
                println!("Native Messaging host бүртгэгдлээ:");
                for d in done {
                    println!("  {d}");
                }
            }
            Err(e) => {
                eprintln!("Алдаа: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.first().map(|s| s.as_str()) == Some("--uninstall") {
        install::uninstall(&data_dir).ok();
        println!("Native Messaging host-ийн бүртгэлийг устгалаа");
        return;
    }

    init_log(&data_dir);
    let origin = args.iter().find(|a| a.starts_with("chrome-extension://")).cloned().unwrap_or_default();
    let cfg = HostConfig::load(&data_dir);
    // Зөвхөн зөвшөөрөгдсөн Extension ID-тай ажиллана (Chrome manifest-ийн allowed_origins-оос гадна давхар шалгалт)
    let allowed = cfg.as_ref().map(|c| c.allowed_origins.clone()).unwrap_or_default();
    if !mda_native_messaging::is_allowed_origin(&origin, &allowed) {
        tracing::error!("зөвшөөрөгдөөгүй origin: {origin}");
        let msg = serde_json::to_vec(&serde_json::json!({
            "type": "response", "id": "", "ok": false,
            "error": {"code": "forbidden_origin", "message": "Энэ extension-д зөвшөөрөл олгогдоогүй байна"}
        }))
        .unwrap();
        let mut out = tokio::io::stdout();
        let _ = mda_native_messaging::framing::write_frame(&mut out, &msg).await;
        std::process::exit(1);
    }
    tracing::info!("native host эхэллээ: {origin}");

    let launcher: Option<Launcher> = find_app(&cfg).map(|p| {
        Arc::new(move || {
            std::process::Command::new(&p).arg("--background").spawn().map(|_| ())
        }) as Launcher
    });
    bridge::run(
        tokio::io::stdin(),
        tokio::io::stdout(),
        BridgeOptions {
            data_dir,
            launcher,
            launch_timeout: Duration::from_secs(15),
            reconnect_interval: Duration::from_secs(1),
        },
    )
    .await;
    tracing::info!("Chrome холболт хаагдлаа — host дуусав (таталтууд engine дээр үргэлжилнэ)");
}
