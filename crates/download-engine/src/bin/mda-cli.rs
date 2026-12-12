//! Командын мөрийн таталт (engine-ийг UI-гүйгээр туршихад).
//!
//!   mda-cli <URL> [-c 8] [-o ХАВТАС] [--sha256 HEX] [--limit-mbps N]
//!   mda-cli --resume        # өмнө тасарсан таталтуудыг үргэлжлүүлэх
//!
//! Database: <ХАВТАС>/.mda-cli.sqlite

use mda_common::protocol::EngineEvent;
use mda_common::{format_bytes, status_label_mn, TaskStatus};
use mda_download_engine::{AddRequest, Engine, EngineOptions, Storage};
use std::sync::Arc;

fn arg(args: &[String], k: &str) -> Option<String> {
    args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned()
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        eprintln!("Хэрэглээ: mda-cli <URL> [-c 1|2|4|8|16|32] [-o ХАВТАС] [--sha256 HEX] [--limit-mbps N]");
        eprintln!("          mda-cli --resume [-o ХАВТАС]");
        std::process::exit(2);
    }
    let out = arg(&args, "-o").unwrap_or_else(|| ".".into());
    let out = std::path::absolute(&out).unwrap_or(out.into());
    std::fs::create_dir_all(&out).expect("хавтас үүсгэж чадсангүй");
    let storage = Arc::new(Storage::open(out.join(".mda-cli.sqlite")).expect("database"));
    let engine = Engine::new(storage, EngineOptions::default()).expect("engine");
    let mut s = engine.settings();
    s.download_dir = out.to_string_lossy().into_owned();
    s.speed_limit_bps = arg(&args, "--limit-mbps")
        .and_then(|v| v.parse::<f64>().ok())
        .map(|m| (m * 1024.0 * 1024.0) as u64)
        .unwrap_or(0);
    engine.set_settings(s).unwrap();

    let mut rx = engine.subscribe();
    if args.iter().any(|a| a == "--resume") {
        let n = engine.restore().unwrap();
        eprintln!("{n} таталтыг үргэлжлүүлж байна");
    } else {
        let url = args.iter().find(|a| !a.starts_with('-') && a.contains("://")).cloned().unwrap_or_default();
        let conns = arg(&args, "-c").and_then(|v| v.parse().ok());
        match engine.add(AddRequest {
            url,
            connections: conns,
            sha256: arg(&args, "--sha256"),
            ..Default::default()
        }) {
            Ok(t) => eprintln!("Нэмэгдлээ: {} ({} холболт)", t.file_name, t.max_connections),
            Err(e) => {
                eprintln!("Алдаа: {e}");
                std::process::exit(1);
            }
        }
    }

    let e2 = engine.clone();
    tokio::spawn(async move {
        tokio::signal::ctrl_c().await.ok();
        eprintln!("\nЗогсоож, progress хадгалж байна… (дараа нь `mda-cli --resume`)");
        e2.shutdown().await;
        std::process::exit(130);
    });

    let mut exit = 0;
    loop {
        tokio::select! {
            ev = rx.recv() => {
                if let Ok(EngineEvent::Progress { task } | EngineEvent::StatusChanged { task }) = ev {
                    let pct = task.total_size.map(|t| if t == 0 { 100.0 } else { task.downloaded as f64 * 100.0 / t as f64 });
                    eprint!(
                        "\r{:<28} {:>6} {:>10} / {:<10} {:>10}/s  {:>2}/{} холболт  ҮХ {:<8}   ",
                        status_label_mn(task.status),
                        pct.map(|p| format!("{p:.1}%")).unwrap_or("—".into()),
                        format_bytes(task.downloaded),
                        task.total_size.map(format_bytes).unwrap_or("?".into()),
                        format_bytes(task.speed_bps),
                        task.active_connections,
                        task.max_connections,
                        task.eta_secs.map(|s| format!("{}:{:02}", s / 60, s % 60)).unwrap_or("—".into()),
                    );
                    match task.status {
                        TaskStatus::Completed => eprintln!("\n✓ Дууслаа: {}  SHA-256: {}", task.save_path, task.sha256.unwrap_or_default()),
                        TaskStatus::Failed => { eprintln!("\n✗ Алдаа: {}", task.error.unwrap_or_default()); exit = 1; }
                        _ => {}
                    }
                }
            }
            _ = engine.wait_idle() => break,
        }
    }
    std::process::exit(exit);
}
