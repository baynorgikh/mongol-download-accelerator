//! Engine ↔ native host хоорондын local IPC.
//!
//! * Зөвхөн `127.0.0.1` дээр сонсоно (гаднаас хандах боломжгүй).
//! * Санамсаргүй 256-bit token: `ipc.json` файлд (хэрэглэгчийн LocalAppData) бичигдэнэ;
//!   холбогдсон client эхний мөрөнд token илгээхгүй бол холболтыг таслана.
//! * Мөр бүр нэг JSON (NDJSON), мөрийн урт ≤ 1 MiB.

use crate::handler::{handle, OpenAppHook};
/// Зэрэг холбогдох IPC клиентийн дээд тоо (extension-ий цонх бүр нэг bridge үүсгэнэ).
pub const MAX_IPC_CLIENTS: usize = 64;

use mda_common::protocol::{codes, parse_request, EngineEvent, Outbound, MAX_INBOUND_MESSAGE};
use mda_download_engine::Engine;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc};
use tracing::{debug, warn};

pub const IPC_FILE: &str = "ipc.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcInfo {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

#[derive(Serialize, Deserialize)]
struct Auth {
    auth: String,
}

fn random_token() -> String {
    // uuid v4 нь OS-ийн CSPRNG (getrandom)-оос авна: 2 × 122 bit
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn ipc_path(data_dir: &Path) -> PathBuf {
    data_dir.join(IPC_FILE)
}

pub fn read_info(data_dir: &Path) -> std::io::Result<IpcInfo> {
    let s = std::fs::read_to_string(ipc_path(data_dir))?;
    serde_json::from_str(&s).map_err(std::io::Error::other)
}

fn write_info(data_dir: &Path, info: &IpcInfo) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let tmp = data_dir.join(format!("{IPC_FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec(info)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(tmp, ipc_path(data_dir))
}

/// Нэг мөр уншина (урт хязгаартай). `None` = EOF.
pub async fn read_line_limited<R: AsyncRead + Unpin>(
    r: &mut BufReader<R>,
) -> std::io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::new();
    let n = (&mut *r)
        .take(MAX_INBOUND_MESSAGE as u64 + 1)
        .read_until(b'\n', &mut buf)
        .await?;
    if n == 0 {
        return Ok(None);
    }
    if buf.last() != Some(&b'\n') {
        if buf.len() > MAX_INBOUND_MESSAGE {
            return Err(std::io::Error::other("line too long"));
        }
        // EOF-ийн өмнөх бүтэн бус мөр
    } else {
        buf.pop();
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
    }
    Ok(Some(buf))
}

pub struct IpcServer {
    pub info: IpcInfo,
    data_dir: PathBuf,
    task: tokio::task::JoinHandle<()>,
    stop: tokio::sync::watch::Sender<bool>,
    clients: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl IpcServer {
    pub fn port(&self) -> u16 {
        self.info.port
    }
    /// Одоо холбогдсон client (Chrome extension host)-ийн тоо.
    pub fn client_count(&self) -> usize {
        self.clients.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn client_counter(&self) -> std::sync::Arc<std::sync::atomic::AtomicUsize> {
        self.clients.clone()
    }
    /// Server-ийг зогсоож, бүх идэвхтэй холболтыг хаана.
    pub fn shutdown(self) {
        self.task.abort();
        let _ = self.stop.send(true);
        if read_info(&self.data_dir).map(|i| i.token == self.info.token).unwrap_or(false) {
            let _ = std::fs::remove_file(ipc_path(&self.data_dir));
        }
    }
}

/// IPC server эхлүүлнэ.
pub async fn serve(
    engine: Engine,
    data_dir: &Path,
    open_app: Option<OpenAppHook>,
) -> std::io::Result<IpcServer> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let info = IpcInfo {
        port: listener.local_addr()?.port(),
        token: random_token(),
        pid: std::process::id(),
    };
    write_info(data_dir, &info)?;
    let token = info.token.clone();
    let (stop, stop_rx) = tokio::sync::watch::channel(false);
    let clients = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let clients2 = clients.clone();
    let task = tokio::spawn(async move {
        loop {
            let Ok((sock, peer)) = listener.accept().await else {
                continue;
            };
            if !peer.ip().is_loopback() {
                continue;
            }
            // Resource limit: зэрэг холбогдох IPC клиентийн тоо
            if clients2.load(std::sync::atomic::Ordering::Relaxed) >= MAX_IPC_CLIENTS {
                warn!("IPC клиент хэт олон — холболтыг татгалзлаа");
                drop(sock);
                continue;
            }
            let engine = engine.clone();
            let token = token.clone();
            let hook = open_app.clone();
            let mut stop_rx = stop_rx.clone();
            let counter = clients2.clone();
            tokio::spawn(async move {
                counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let r = tokio::select! {
                    r = serve_conn(sock, engine, token, hook) => r,
                    _ = stop_rx.wait_for(|v| *v) => Ok(()),
                };
                counter.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                if let Err(e) = r {
                    debug!("IPC холболт хаагдлаа: {e}");
                }
            });
        }
    });
    Ok(IpcServer {
        info,
        data_dir: data_dir.to_path_buf(),
        task,
        stop,
        clients,
    })
}

/// Future цуцлагдахад (server зогсоход) дагалдах task-уудыг зогсооно.
struct AbortOnDrop(Vec<tokio::task::AbortHandle>);
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        for h in &self.0 {
            h.abort();
        }
    }
}

async fn serve_conn(
    sock: TcpStream,
    engine: Engine,
    token: String,
    hook: Option<OpenAppHook>,
) -> std::io::Result<()> {
    sock.set_nodelay(true)?;
    let (r, mut w) = sock.into_split();
    let mut r = BufReader::new(r);
    // Эхний мөр: {"auth":"<token>"} — 5 секундэд
    let first = tokio::time::timeout(Duration::from_secs(5), read_line_limited(&mut r))
        .await
        .map_err(|_| std::io::Error::other("auth timeout"))??
        .ok_or_else(|| std::io::Error::other("eof"))?;
    let ok = serde_json::from_slice::<Auth>(&first)
        .map(|a| ct_eq(&a.auth, &token))
        .unwrap_or(false);
    if !ok {
        warn!("IPC: буруу token-той холболтыг татгалзлаа");
        return Err(std::io::Error::other("bad token"));
    }

    let (tx, mut rx) = mpsc::channel::<Outbound>(256);
    let writer = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            let mut line = serde_json::to_vec(&msg).unwrap_or_default();
            line.push(b'\n');
            if w.write_all(&line).await.is_err() {
                break;
            }
        }
    });
    // Event дамжуулах
    let mut events = engine.subscribe();
    let tx_ev = tx.clone();
    let ev_task = tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(ev) => {
                    if tx_ev.send(Outbound::Event { event: ev }).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });
    let _guard = AbortOnDrop(vec![writer.abort_handle(), ev_task.abort_handle()]);
    loop {
        let line = match read_line_limited(&mut r).await {
            Ok(Some(l)) => l,
            Ok(None) => break,
            Err(e) => {
                let _ = tx
                    .send(Outbound::err("", codes::TOO_LARGE, "Мессеж хэт том байна"))
                    .await;
                return Err(e);
            }
        };
        if line.is_empty() {
            continue;
        }
        let out = match parse_request(&line) {
            Ok(req) => handle(&engine, req, hook.as_ref()),
            Err(e) => {
                let id = serde_json::from_slice::<serde_json::Value>(&line)
                    .ok()
                    .and_then(|v| v.get("id").and_then(|i| i.as_str()).map(String::from))
                    .unwrap_or_default();
                Outbound::err(id, &e.code, e.message)
            }
        };
        if tx.send(out).await.is_err() {
            break;
        }
    }
    ev_task.abort();
    drop(tx);
    let _ = writer.await;
    Ok(())
}

/// Engine рүү холбогдсон client.
pub struct IpcClient {
    pub reader: BufReader<OwnedReadHalf>,
    pub writer: OwnedWriteHalf,
}

impl IpcClient {
    pub async fn connect(data_dir: &Path) -> std::io::Result<Self> {
        let info = read_info(data_dir)?;
        let sock = tokio::time::timeout(
            Duration::from_secs(3),
            TcpStream::connect(("127.0.0.1", info.port)),
        )
        .await
        .map_err(|_| std::io::Error::other("connect timeout"))??;
        sock.set_nodelay(true)?;
        let (r, mut w) = sock.into_split();
        let mut auth = serde_json::to_vec(&Auth { auth: info.token })?;
        auth.push(b'\n');
        w.write_all(&auth).await?;
        Ok(IpcClient {
            reader: BufReader::new(r),
            writer: w,
        })
    }

    pub async fn send_line(&mut self, json: &[u8]) -> std::io::Result<()> {
        let mut v = json.to_vec();
        v.push(b'\n');
        self.writer.write_all(&v).await
    }

    pub async fn recv_line(&mut self) -> std::io::Result<Option<Vec<u8>>> {
        read_line_limited(&mut self.reader).await
    }

    /// Engine ажиллаж байгаа эсэхийг ping-ээр шалгана.
    pub async fn is_alive(data_dir: &Path) -> bool {
        let Ok(mut c) = Self::connect(data_dir).await else {
            return false;
        };
        if c.send_line(br#"{"id":"alive","type":"ping"}"#).await.is_err() {
            return false;
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        while let Ok(Ok(Some(l))) = tokio::time::timeout_at(deadline, c.recv_line()).await {
            if let Ok(Outbound::Response { id, ok, .. }) = serde_json::from_slice::<Outbound>(&l) {
                if id == "alive" {
                    return ok;
                }
            }
        }
        false
    }
}

/// `EngineEvent`-ийг шууд ашиглах шаардлагагүй тул re-export.
pub type Event = EngineEvent;
