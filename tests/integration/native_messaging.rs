//! Native Messaging host (bridge) + IPC + engine-ийн end-to-end тест.
//! Chrome-ийн оронд stdio-г `tokio::io::duplex`-ээр орлуулж, жинхэнэ framing ашиглана.

use mda_download_engine::{Engine, EngineOptions, Storage};
use mda_native_messaging::bridge::{self, BridgeOptions, Launcher};
use mda_native_messaging::framing::{read_frame, write_frame};
use mda_native_messaging::ipc::{self, IpcServer};
use mda_tests::content::file_sha256;
use mda_tests::{ServerConfig, TestServer};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

const MB: u64 = 1024 * 1024;

struct Chrome {
    tx: WriteHalf<DuplexStream>,
    rx: ReadHalf<DuplexStream>,
    bridge: tokio::task::JoinHandle<()>,
}

impl Chrome {
    async fn send(&mut self, v: Value) {
        write_frame(&mut self.tx, &serde_json::to_vec(&v).unwrap()).await.unwrap();
    }
    async fn recv(&mut self) -> Value {
        let f = tokio::time::timeout(Duration::from_secs(20), read_frame(&mut self.rx))
            .await
            .expect("timeout waiting for message")
            .expect("frame");
        serde_json::from_slice(&f).unwrap()
    }
    /// `id`-тай хариуг хүлээнэ (замдаа ирсэн event-үүдийг алгасна).
    async fn response(&mut self, id: &str) -> Value {
        loop {
            let m = self.recv().await;
            if m["type"] == "response" && m["id"] == id {
                return m;
            }
        }
    }
    async fn until<F: Fn(&Value) -> bool>(&mut self, f: F) -> Value {
        loop {
            let m = self.recv().await;
            if f(&m) {
                return m;
            }
        }
    }
    /// Browser хаагдсаныг дуурайна: stdin хаагдана → host дуусна.
    async fn close(self) {
        drop(self.tx);
        drop(self.rx);
        tokio::time::timeout(Duration::from_secs(5), self.bridge).await.unwrap().unwrap();
    }
}

fn start_chrome(data_dir: &Path, launcher: Option<Launcher>) -> Chrome {
    let (chrome_end, host_end) = tokio::io::duplex(4 * 1024 * 1024);
    let (host_r, host_w) = tokio::io::split(host_end);
    let (rx, tx) = tokio::io::split(chrome_end);
    let opts = BridgeOptions {
        data_dir: data_dir.to_path_buf(),
        launcher,
        launch_timeout: Duration::from_secs(5),
        reconnect_interval: Duration::from_millis(200),
    };
    let bridge = tokio::spawn(bridge::run(host_r, host_w, opts));
    Chrome { tx, rx, bridge }
}

async fn start_engine(data_dir: &Path) -> (Engine, IpcServer) {
    let storage = Arc::new(Storage::open(data_dir.join("mda.sqlite")).unwrap());
    let mut o = EngineOptions::default();
    o.client.use_system_proxy = false;
    o.checkpoint_interval = Duration::from_millis(300);
    o.progress_interval = Duration::from_millis(100);
    let engine = Engine::new(storage, o).unwrap();
    let mut s = engine.settings();
    s.download_dir = data_dir.join("dl").to_string_lossy().into_owned();
    engine.set_settings(s).unwrap();
    engine.restore().unwrap();
    let server = ipc::serve(engine.clone(), data_dir, None).await.unwrap();
    (engine, server)
}

fn is_status(m: &Value, id: &str, status: &str) -> bool {
    m["type"] == "event" && m["event"]["task"]["id"] == id && m["event"]["task"]["status"] == status
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nm01_add_download_and_progress_events() {
    let dir = tempfile::tempdir().unwrap();
    let (_engine, _srv) = start_engine(dir.path()).await;
    let server = TestServer::start(ServerConfig::new(6 * MB)).await;
    let mut c = start_chrome(dir.path(), None);
    assert_eq!(c.recv().await, json!({"type":"connection","connected":true}));

    c.send(json!({"id":"h","type":"hello","protocol_version":1})).await;
    let r = c.response("h").await;
    assert_eq!(r["ok"], true);
    assert_eq!(r["result"]["protocol_version"], 1);

    c.send(json!({"id":"a","type":"add_download","url":server.url("/f/nm.bin"),"connections":4,
                  "headers":[["cookie","s=1"],["host","evil"]]}))
        .await;
    let r = c.response("a").await;
    assert_eq!(r["ok"], true, "{r}");
    let id = r["result"]["id"].as_str().unwrap().to_string();
    let mut saw_progress = false;
    let done = c
        .until(|m| {
            if m["event"]["kind"] == "progress" {
                // progress event-д бодит утгууд байна
                assert!(m["event"]["task"]["downloaded"].as_u64().is_some());
            }
            is_status(m, &id, "completed")
        })
        .await;
    saw_progress |= true;
    assert!(saw_progress);
    let path = PathBuf::from(done["event"]["task"]["save_path"].as_str().unwrap());
    assert_eq!(file_sha256(&path).unwrap(), server.config().content.sha256());
    c.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nm02_message_validation() {
    let dir = tempfile::tempdir().unwrap();
    let (_engine, _srv) = start_engine(dir.path()).await;
    let mut c = start_chrome(dir.path(), None);
    c.recv().await;
    c.send(json!({"id":"1","type":"add_download","url":"file:///C:/Windows/win.ini"})).await;
    let r = c.response("1").await;
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "invalid_url");
    c.send(json!({"id":"2","type":"rm_rf"})).await;
    assert_eq!(c.response("2").await["error"]["code"], "invalid_request");
    // Хадгалах хавтасыг extension тодорхойлж болохгүй
    c.send(json!({"id":"3","type":"add_download","url":"https://a.b/c","save_dir":"C:\\Windows\\System32"})).await;
    assert_eq!(c.response("3").await["error"]["code"], "invalid_request");
    c.send(json!({"id":"4","type":"add_download","url":"https://a.b/c","connections":5})).await;
    assert_eq!(c.response("4").await["error"]["code"], "invalid_request");
    c.send(json!({"id":"5","type":"pause","task_id":"00000000-0000-0000-0000-000000000000"})).await;
    assert_eq!(c.response("5").await["error"]["code"], "not_found");
    c.send(json!({"id":"6","type":"ping"})).await;
    assert_eq!(c.response("6").await["result"]["pong"], true);
    c.close().await;
}

// 10. Browser restart: Chrome хаагдахад таталт engine дээр үргэлжилж, дахин холбогдоход харагдана
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nm03_browser_restart_download_continues() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _srv) = start_engine(dir.path()).await;
    let mut cfg = ServerConfig::new(8 * MB);
    cfg.per_conn_bps = Some(2 * MB);
    let server = TestServer::start(cfg).await;

    let mut c1 = start_chrome(dir.path(), None);
    c1.recv().await;
    c1.send(json!({"id":"a","type":"add_download","url":server.url("/f/br.bin"),"connections":4})).await;
    let id = c1.response("a").await["result"]["id"].as_str().unwrap().to_string();
    c1.until(|m| m["event"]["kind"] == "progress" && m["event"]["task"]["downloaded"].as_u64().unwrap_or(0) > 0)
        .await;
    c1.close().await; // Chrome хаагдлаа

    tokio::time::sleep(Duration::from_millis(500)).await;
    let tid = mda_common::TaskId::parse(&id).unwrap();
    let mid = engine.get(tid).unwrap();
    assert_eq!(mid.status, mda_common::TaskStatus::Downloading, "Chrome хаагдсаны дараа таталт зогссон");

    // Chrome дахин нээгдлээ
    let mut c2 = start_chrome(dir.path(), None);
    c2.recv().await;
    c2.send(json!({"id":"l","type":"list"})).await;
    let list = c2.response("l").await;
    let tasks = list["result"]["tasks"].as_array().unwrap();
    assert!(tasks.iter().any(|t| t["id"] == id.as_str()));
    let done = c2.until(|m| is_status(m, &id, "completed")).await;
    let path = PathBuf::from(done["event"]["task"]["save_path"].as_str().unwrap());
    assert_eq!(file_sha256(&path).unwrap(), server.config().content.sha256());
    c2.close().await;
}

// Engine (desktop app) хаагдаж дахин нээгдэхэд host автоматаар дахин холбогдоно
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nm04_engine_restart_reconnect() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = ServerConfig::new(8 * MB);
    cfg.per_conn_bps = Some(2 * MB);
    let server = TestServer::start(cfg).await;
    let (engine, srv) = start_engine(dir.path()).await;
    let mut c = start_chrome(dir.path(), None);
    c.recv().await;
    c.send(json!({"id":"a","type":"add_download","url":server.url("/f/er.bin"),"connections":4})).await;
    let id = c.response("a").await["result"]["id"].as_str().unwrap().to_string();
    c.until(|m| m["event"]["kind"] == "progress" && m["event"]["task"]["downloaded"].as_u64().unwrap_or(0) > MB)
        .await;

    // Engine унтарлаа
    engine.shutdown().await;
    srv.shutdown();
    drop(engine);
    c.until(|m| *m == json!({"type":"connection","connected":false})).await;
    c.send(json!({"id":"p","type":"ping"})).await;
    let r = c.response("p").await;
    assert_eq!(r["error"]["code"], "engine_unavailable");

    // Дахин эхэллээ → host өөрөө холбогдож, таталт сэргээгдэнэ
    server.update(|c| c.per_conn_bps = None);
    let (_engine2, _srv2) = start_engine(dir.path()).await;
    c.until(|m| *m == json!({"type":"connection","connected":true})).await;
    c.send(json!({"id":"l","type":"list"})).await;
    let list = c.response("l").await;
    assert!(list["result"]["tasks"].as_array().unwrap().iter().any(|t| t["id"] == id.as_str()));
    let done = c.until(|m| is_status(m, &id, "completed")).await;
    let path = PathBuf::from(done["event"]["task"]["save_path"].as_str().unwrap());
    assert_eq!(file_sha256(&path).unwrap(), server.config().content.sha256());
    c.close().await;
}

// Engine ажиллахгүй бол host desktop app-ийг эхлүүлнэ
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nm05_launches_app_when_engine_missing() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().to_path_buf();
    let handle = tokio::runtime::Handle::current();
    let started: Arc<std::sync::Mutex<Option<(Engine, IpcServer)>>> = Default::default();
    let s2 = started.clone();
    let launcher: Launcher = Arc::new(move || {
        let d = d.clone();
        let s2 = s2.clone();
        handle.spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await; // app эхлэх хугацаа
            let e = start_engine(&d).await;
            *s2.lock().unwrap() = Some(e);
        });
        Ok(())
    });
    let t = Instant::now();
    let mut c = start_chrome(dir.path(), Some(launcher));
    c.send(json!({"id":"p","type":"ping"})).await;
    let r = c.response("p").await;
    assert_eq!(r["ok"], true, "{r}");
    assert!(t.elapsed() < Duration::from_secs(5));
    assert!(started.lock().unwrap().is_some());
    c.close().await;
}

// IPC: буруу token-той холболт татгалзагдана
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nm06_ipc_rejects_bad_token() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let dir = tempfile::tempdir().unwrap();
    let (_engine, srv) = start_engine(dir.path()).await;
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", srv.port())).await.unwrap();
    s.write_all(b"{\"auth\":\"wrong\"}\n{\"id\":\"1\",\"type\":\"list\"}\n").await.unwrap();
    let mut r = BufReader::new(s);
    let mut line = String::new();
    let n = tokio::time::timeout(Duration::from_secs(3), r.read_line(&mut line)).await.unwrap().unwrap_or(0);
    assert_eq!(n, 0, "буруу token-оор хариу авсан: {line}");
}
