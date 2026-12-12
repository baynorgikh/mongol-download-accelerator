//! Headless engine (UI-гүй): таталтуудыг ажиллуулж, native host-д IPC-ээр үйлчилнэ.
//! Desktop app (Tauri) мөн ижил engine + IPC server-ийг өөр дотроо ажиллуулна.

use mda_download_engine::{Engine, EngineOptions, Storage};
use mda_native_messaging::ipc::{self, IpcClient};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("MDA_LOG").unwrap_or_else(|_| "info".into()))
        .try_init();
    let data_dir = mda_common::data_dir();
    if IpcClient::is_alive(&data_dir).await {
        eprintln!("Engine аль хэдийн ажиллаж байна");
        return;
    }
    let storage = Arc::new(Storage::open(data_dir.join("mda.sqlite")).expect("database нээж чадсангүй"));
    let engine = Engine::new(storage, EngineOptions::default()).expect("engine");
    let n = engine.restore().unwrap_or(0);
    let server = ipc::serve(engine.clone(), &data_dir, None).await.expect("IPC");
    tracing::info!("engine ажиллаж байна (IPC порт {}), {n} таталт сэргээгдлээ", server.port());
    tokio::signal::ctrl_c().await.ok();
    tracing::info!("зогсож байна — progress хадгалж байна");
    engine.shutdown().await;
    server.shutdown();
}
