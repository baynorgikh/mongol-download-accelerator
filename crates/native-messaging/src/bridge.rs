//! Chrome stdio ⇄ engine IPC гүүр. Engine ажиллахгүй бол desktop app-ийг эхлүүлж,
//! холболт тасарвал автоматаар дахин холбогдоно.

use crate::framing::{read_frame, write_frame, FrameError};
use crate::ipc::IpcClient;
use mda_common::protocol::{codes, parse_request, Outbound, MAX_OUTBOUND_MESSAGE};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::sync::{mpsc, Mutex};
use tracing::{debug, info, warn};

pub type Launcher = Arc<dyn Fn() -> std::io::Result<()> + Send + Sync>;

pub struct BridgeOptions {
    pub data_dir: PathBuf,
    /// Engine олдохгүй бол desktop app-ийг эхлүүлэх.
    pub launcher: Option<Launcher>,
    /// Эхлүүлсний дараа хүлээх хугацаа.
    pub launch_timeout: Duration,
    pub reconnect_interval: Duration,
}

fn connection_msg(connected: bool) -> Vec<u8> {
    serde_json::to_vec(&json!({ "type": "connection", "connected": connected })).unwrap()
}

/// Chrome-оос stdin хаагдах (browser хаагдах) хүртэл ажиллана.
pub async fn run<R, W>(mut stdin: R, stdout: W, opts: BridgeOptions)
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(512);
    // stdout writer
    let writer = tokio::spawn(async move {
        let mut stdout = stdout;
        while let Some(m) = out_rx.recv().await {
            if write_frame(&mut stdout, &m).await.is_err() {
                break;
            }
        }
    });

    let ipc_w: Arc<Mutex<Option<OwnedWriteHalf>>> = Arc::new(Mutex::new(None));
    let (ready_tx, ready_rx) = tokio::sync::watch::channel(false);

    // Холболт хянагч: холбогдох, дахин холбогдох, IPC → stdout дамжуулах
    let sup = {
        let ipc_w = ipc_w.clone();
        let out_tx = out_tx.clone();
        let data_dir = opts.data_dir.clone();
        let launcher = opts.launcher.clone();
        let launch_timeout = opts.launch_timeout;
        let interval = opts.reconnect_interval;
        tokio::spawn(async move {
            let mut launched = false;
            let mut launch_deadline = None;
            let mut was_connected = false;
            loop {
                match IpcClient::connect(&data_dir).await {
                    Ok(client) => {
                        info!("engine-тэй холбогдлоо");
                        let IpcClient { mut reader, writer } = client;
                        *ipc_w.lock().await = Some(writer);
                        let _ = ready_tx.send(true);
                        let _ = out_tx.send(connection_msg(true)).await;
                        was_connected = true;
                        loop {
                            match crate::ipc::read_line_limited(&mut reader).await {
                                Ok(Some(line)) => {
                                    if line.is_empty() || line.len() > MAX_OUTBOUND_MESSAGE {
                                        continue;
                                    }
                                    // Зөвхөн хүчинтэй JSON-ийг дамжуулна
                                    if serde_json::from_slice::<serde_json::Value>(&line).is_ok()
                                        && out_tx.send(line).await.is_err()
                                    {
                                        return;
                                    }
                                }
                                _ => break,
                            }
                        }
                        warn!("engine-тэй холболт тасарлаа — дахин холбогдоно");
                        *ipc_w.lock().await = None;
                        let _ = ready_tx.send(false);
                        let _ = out_tx.send(connection_msg(false)).await;
                    }
                    Err(e) => {
                        debug!("engine-тэй холбогдож чадсангүй: {e}");
                        if !launched && !was_connected {
                            if let Some(l) = &launcher {
                                launched = true;
                                match l() {
                                    Ok(()) => {
                                        info!("desktop app-ийг эхлүүллээ");
                                        launch_deadline =
                                            Some(tokio::time::Instant::now() + launch_timeout);
                                    }
                                    Err(e) => warn!("desktop app эхлүүлж чадсангүй: {e}"),
                                }
                            }
                        }
                        let fast = launch_deadline.is_some_and(|d| tokio::time::Instant::now() < d);
                        tokio::time::sleep(if fast { Duration::from_millis(200) } else { interval })
                            .await;
                    }
                }
            }
        })
    };

    // stdin (Chrome) → IPC
    loop {
        let frame = match read_frame(&mut stdin).await {
            Ok(f) => f,
            Err(FrameError::Eof) => break, // Chrome порт хаагдлаа
            Err(FrameError::TooLarge(n)) => {
                warn!("хэт том мессеж ({n} byte) — хаалаа");
                break;
            }
            Err(FrameError::Io(e)) => {
                warn!("stdin алдаа: {e}");
                break;
            }
        };
        let req = match parse_request(&frame) {
            Ok(r) => r,
            Err(e) => {
                let id = serde_json::from_slice::<serde_json::Value>(&frame)
                    .ok()
                    .and_then(|v| v.get("id").and_then(|i| i.as_str()).map(String::from))
                    .unwrap_or_default();
                let _ = out_tx
                    .send(serde_json::to_vec(&Outbound::err(id, &e.code, e.message)).unwrap())
                    .await;
                continue;
            }
        };
        // Engine эхэлж байгаа бол богино хугацаанд хүлээнэ
        if !*ready_rx.borrow() {
            let mut rx = ready_rx.clone();
            let _ = tokio::time::timeout(opts.launch_timeout, rx.wait_for(|v| *v)).await;
        }
        let line = serde_json::to_vec(&req).unwrap();
        let sent = {
            let mut g = ipc_w.lock().await;
            match g.as_mut() {
                Some(w) => {
                    use tokio::io::AsyncWriteExt;
                    let mut l = line.clone();
                    l.push(b'\n');
                    w.write_all(&l).await.is_ok()
                }
                None => false,
            }
        };
        if !sent {
            let _ = out_tx
                .send(
                    serde_json::to_vec(&Outbound::err(
                        req.id,
                        codes::ENGINE_UNAVAILABLE,
                        "Монгол Download Accelerator програм ажиллахгүй байна. Програмаа нээнэ үү.",
                    ))
                    .unwrap(),
                )
                .await;
        }
    }
    sup.abort();
    drop(out_tx);
    let _ = writer.await;
}
