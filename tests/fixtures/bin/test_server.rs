//! Гараар туршихад зориулсан test server.
//! `mda-test-server --size 1073741824 --port 8080 [--no-range] [--per-conn-bps N] [--max-conn N]`
use mda_tests::{ServerConfig, TestServer};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let size: u64 = get("--size").and_then(|v| v.parse().ok()).unwrap_or(100 * 1024 * 1024);
    let port = get("--port").unwrap_or_else(|| "8080".into());
    let mut cfg = ServerConfig::new(size);
    cfg.range_support = !args.iter().any(|a| a == "--no-range");
    cfg.per_conn_bps = get("--per-conn-bps").and_then(|v| v.parse().ok());
    cfg.max_connections = get("--max-conn").and_then(|v| v.parse().ok());
    let sha = cfg.content.sha256();
    let s = TestServer::start_on(&format!("127.0.0.1:{port}"), cfg).await;
    println!("Test server: {}  (size={size}, sha256={sha})", s.url("/f/test.bin"));
    tokio::signal::ctrl_c().await.ok();
}
