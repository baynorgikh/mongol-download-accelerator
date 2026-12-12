//! Download engine-ийн гүйцэтгэлийн benchmark.
//!
//! 1, 2, 4, 8, 16, 32 холболтоор ижил файлыг ижил нөхцөлд татаж, хугацаа, дундаж хурд,
//! RAM (engine процессын RSS оргил), CPU хэрэглээг *бодитоор хэмжиж* Markdown хүснэгт гаргана.
//!
//! Test server тусдаа процесс (child) дээр ажилладаг тул RAM/CPU хэмжилтэд орохгүй.
//!
//! Жишээ:
//!   mda-bench --size-mb 512                       # loopback, хязгааргүй
//!   mda-bench --size-mb 512 --per-conn-mbps 10    # сервер нэг холболтыг 10 MB/s-ээр хязгаарладаг нөхцөл
//!   mda-bench --url https://example.com/file.iso  # бодит интернет URL (өөрийн сүлжээнд)
//!   mda-bench ... --out docs/testing/benchmark-results.md

use mda_common::TaskStatus;
use mda_download_engine::{AddRequest, Engine, EngineOptions, Storage};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MB: f64 = 1024.0 * 1024.0;

fn arg(args: &[String], k: &str) -> Option<String> {
    args.iter()
        .position(|a| a == k)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

/// Одоогийн процессын RSS (byte). Linux: /proc, бусад үйлдлийн системд None.
fn rss_bytes() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = s.lines().find(|l| l.starts_with("VmRSS:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

/// Процессын нийт CPU хугацаа (user+sys), секунд. Linux-д /proc/self/stat.
fn cpu_seconds() -> Option<f64> {
    let s = std::fs::read_to_string("/proc/self/stat").ok()?;
    let rest = &s[s.rfind(')')? + 2..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    let utime: f64 = f.get(11)?.parse().ok()?;
    let stime: f64 = f.get(12)?.parse().ok()?;
    Some((utime + stime) / 100.0) // USER_HZ = 100
}

struct Row {
    conns: u32,
    secs: f64,
    mbps: f64,
    peak_rss_mb: Option<f64>,
    cpu_pct: Option<f64>,
    ok: bool,
    note: String,
}

fn spawn_server(size: u64, per_conn_bps: Option<u64>, port: u16) -> Child {
    let exe = std::env::current_exe().unwrap();
    let server = exe.with_file_name(if cfg!(windows) {
        "mda-test-server.exe"
    } else {
        "mda-test-server"
    });
    let mut cmd = Command::new(server);
    cmd.args(["--size", &size.to_string(), "--port", &port.to_string()]);
    if let Some(b) = per_conn_bps {
        cmd.args(["--per-conn-bps", &b.to_string()]);
    }
    cmd.stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("mda-test-server ажиллуулж чадсангүй (cargo build --release -p mda-tests)")
}

async fn run_one(url: &str, conns: u32, expected_sha: Option<&str>) -> Row {
    let dir = tempfile_dir();
    let storage = Arc::new(Storage::open(dir.join("bench.sqlite")).unwrap());
    let mut opts = EngineOptions::default();
    opts.client.use_system_proxy = false;
    let engine = Engine::new(storage, opts).unwrap();
    let mut s = engine.settings();
    s.download_dir = dir.join("dl").to_string_lossy().into_owned();
    // Хугацааг зөвхөн татах үйлдлээр хэмжинэ; SHA-256-г дараа нь тусад нь шалгана.
    s.verify_on_complete = false;
    engine.set_settings(s).unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let peak = Arc::new(AtomicU64::new(rss_bytes().unwrap_or(0)));
    let sampler = {
        let stop = stop.clone();
        let peak = peak.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if let Some(r) = rss_bytes() {
                    peak.fetch_max(r, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        })
    };
    let cpu0 = cpu_seconds();
    let t = Instant::now();
    let id = engine
        .add(AddRequest {
            url: url.into(),
            connections: Some(conns),
            ..Default::default()
        })
        .unwrap()
        .id;
    let snap = loop {
        let s = engine.get(id).unwrap();
        if matches!(s.status, TaskStatus::Completed | TaskStatus::Failed) {
            break s;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    let secs = t.elapsed().as_secs_f64();
    let cpu = cpu_seconds().zip(cpu0).map(|(a, b)| (a - b) / secs * 100.0);
    stop.store(true, Ordering::Relaxed);
    sampler.join().ok();
    let size = snap.total_size.unwrap_or(snap.downloaded) as f64;
    let mut ok = snap.status == TaskStatus::Completed;
    let mut note = snap.error.clone().unwrap_or_default();
    if ok {
        if let Some(exp) = expected_sha {
            let act = mda_tests::content::file_sha256(std::path::Path::new(&snap.save_path))
                .unwrap_or_default();
            if act != exp {
                ok = false;
                note = "SHA-256 таарахгүй".into();
            } else {
                note = "SHA-256 ✓".into();
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    Row {
        conns,
        secs,
        mbps: size / MB / secs,
        peak_rss_mb: rss_bytes().map(|_| peak.load(Ordering::Relaxed) as f64 / MB),
        cpu_pct: cpu,
        ok,
        note,
    }
}

fn tempfile_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("mda-bench-{}", mda_common::TaskId::new()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let size_mb: u64 = arg(&args, "--size-mb").and_then(|v| v.parse().ok()).unwrap_or(512);
    let per_conn_mbps: Option<f64> = arg(&args, "--per-conn-mbps").and_then(|v| v.parse().ok());
    let ext_url = arg(&args, "--url");
    let out = arg(&args, "--out");
    let conns_list: Vec<u32> = arg(&args, "--conns")
        .map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect())
        .unwrap_or_else(|| vec![1, 2, 4, 8, 16, 32]);
    let repeat: usize = arg(&args, "--repeat").and_then(|v| v.parse().ok()).unwrap_or(1);

    let size = size_mb * 1024 * 1024;
    let mut child = None;
    let (url, expected, scenario) = match &ext_url {
        Some(u) => (u.clone(), None, format!("Гадаад URL: {u}")),
        None => {
            let port = 18000 + (std::process::id() % 1000) as u16;
            let per = per_conn_mbps.map(|m| (m * MB) as u64);
            child = Some(spawn_server(size, per, port));
            std::thread::sleep(Duration::from_millis(500));
            let sha = mda_tests::Content::new(size, 0xC0FFEE).sha256();
            let sc = match per_conn_mbps {
                Some(m) => format!(
                    "Local test server (loopback), {size_mb} MB файл, сервер нэг холболтыг {m} MB/s-ээр хязгаарласан (симуляц)"
                ),
                None => format!("Local test server (loopback), {size_mb} MB файл, хязгааргүй"),
            };
            (format!("http://127.0.0.1:{port}/f/bench.bin"), Some(sha), sc)
        }
    };

    let mut rows = Vec::new();
    for &c in &conns_list {
        for _ in 0..repeat {
            let r = run_one(&url, c, expected.as_deref()).await;
            eprintln!(
                "{:>2} холболт: {:>7.2} s  {:>8.1} MB/s  RAM {:?} MB  CPU {:?}%  {}",
                r.conns, r.secs, r.mbps, r.peak_rss_mb.map(|v| v.round()), r.cpu_pct.map(|v| v.round()), r.note
            );
            rows.push(r);
        }
    }
    if let Some(mut c) = child {
        let _ = c.kill();
        let _ = c.wait();
    }

    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0);
    let mut md = String::new();
    md.push_str(&format!("### {scenario}\n\n"));
    md.push_str(&format!(
        "Орчин: {} {} , {cpus} CPU core, {} build. Огноо (UNIX): {}\n\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        if cfg!(debug_assertions) { "debug" } else { "release" },
        mda_common::now_unix()
    ));
    md.push_str("| Холболт | Хугацаа (s) | Дундаж хурд (MB/s) | RAM оргил (MB, engine процесс) | CPU (% нэг core) | Үр дүн |\n");
    md.push_str("|---:|---:|---:|---:|---:|---|\n");
    for r in &rows {
        md.push_str(&format!(
            "| {} | {:.2} | {:.1} | {} | {} | {} {} |\n",
            r.conns,
            r.secs,
            r.mbps,
            r.peak_rss_mb.map(|v| format!("{v:.0}")).unwrap_or("—".into()),
            r.cpu_pct.map(|v| format!("{v:.0}")).unwrap_or("—".into()),
            if r.ok { "✓" } else { "✗" },
            r.note
        ));
    }
    md.push('\n');
    println!("{md}");
    if let Some(path) = out {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        f.write_all(md.as_bytes()).unwrap();
    }
}
