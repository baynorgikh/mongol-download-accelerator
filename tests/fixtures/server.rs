//! HTTP Range дэмждэг local test server (axum).
//!
//! Замууд:
//! * `GET /f/<name>`         — файл (Range, If-Range, ETag, Last-Modified, Content-Disposition)
//! * `GET /redirect/<name>`  — 302 → `/f/<name>`
//! * `GET /missing`          — 404

use crate::content::Content;
use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, Response, StatusCode, Uri};
use axum::routing::get;
use axum::Router;
use bytes::Bytes;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub content: Content,
    /// Content-Disposition-д өгөх нэр
    pub disposition_name: Option<String>,
    pub range_support: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub send_content_length: bool,
    /// Нэгэн зэрэг идэвхтэй холболтын дээд хязгаар; хэтэрвэл `over_limit_status`.
    pub max_connections: Option<usize>,
    pub over_limit_status: u16,
    pub retry_after_secs: Option<u64>,
    /// Эхний `drop_count` хариуны холболтыг `drop_after_bytes` byte илгээсний дараа тасална.
    pub drop_after_bytes: Option<u64>,
    pub drop_count: usize,
    /// Эхний `corrupt_count` хариунд `corrupt_offset` дахь byte-ийг эвдэнэ.
    pub corrupt_offset: Option<u64>,
    pub corrupt_count: usize,
    /// Нэг холболтын хурдны хязгаар (byte/сек). Олон серверт ийм хязгаар байдаг.
    pub per_conn_bps: Option<u64>,
    /// Эхний N хүсэлтэд HTTP 500 буцаана.
    pub fail_5xx_count: usize,
    /// N хүсэлтийн дараа Range-ийг үл тоож 200 буцаана (худал хэлдэг сервер).
    pub ignore_range_after: Option<usize>,
}

impl ServerConfig {
    pub fn new(size: u64) -> Self {
        ServerConfig {
            content: Content::new(size, 0xC0FFEE),
            disposition_name: None,
            range_support: true,
            etag: Some("\"v1\"".into()),
            last_modified: Some("Wed, 01 Jan 2025 00:00:00 GMT".into()),
            send_content_length: true,
            max_connections: None,
            over_limit_status: 429,
            retry_after_secs: Some(1),
            drop_after_bytes: None,
            drop_count: 0,
            corrupt_offset: None,
            corrupt_count: 0,
            per_conn_bps: None,
            fail_5xx_count: 0,
            ignore_range_after: None,
        }
    }
}

#[derive(Default, Debug)]
pub struct Stats {
    pub requests: AtomicUsize,
    pub range_requests: AtomicUsize,
    pub active: AtomicUsize,
    pub max_active: AtomicUsize,
    pub bytes_sent: AtomicU64,
    pub rejected: AtomicUsize,
}

struct AppState {
    cfg: Mutex<ServerConfig>,
    stats: Stats,
}

pub struct TestServer {
    pub addr: SocketAddr,
    state: Arc<AppState>,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
}

impl TestServer {
    pub async fn start(cfg: ServerConfig) -> Self {
        Self::start_on("127.0.0.1:0", cfg).await
    }

    pub async fn start_on(bind: &str, cfg: ServerConfig) -> Self {
        let state = Arc::new(AppState {
            cfg: Mutex::new(cfg),
            stats: Stats::default(),
        });
        let app = Router::new()
            .route("/f/{*name}", get(file_handler))
            .route("/redirect/{*name}", get(redirect_handler))
            .route("/missing", get(|| async { StatusCode::NOT_FOUND }))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind(bind).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await
                .ok();
        });
        TestServer {
            addr,
            state,
            shutdown: Some(tx),
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }

    pub fn update<F: FnOnce(&mut ServerConfig)>(&self, f: F) {
        f(&mut self.state.cfg.lock().unwrap());
    }

    pub fn config(&self) -> ServerConfig {
        self.state.cfg.lock().unwrap().clone()
    }

    pub fn stats(&self) -> &Stats {
        &self.state.stats
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

async fn redirect_handler(uri: Uri) -> Response<Body> {
    let target = uri.path().replacen("/redirect/", "/f/", 1);
    Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, target)
        .body(Body::empty())
        .unwrap()
}

/// Идэвхтэй холболтын тоолуур: stream дуусах эсвэл тасрахад буурна.
struct ActiveGuard(Arc<AppState>);
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.stats.active.fetch_sub(1, Ordering::SeqCst);
    }
}

fn parse_range(v: &str, size: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = v.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None; // multi-range дэмжихгүй → 200
    }
    let (a, b) = spec.split_once('-')?;
    let (start, end_incl) = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        (size.saturating_sub(n), size.saturating_sub(1))
    } else {
        let s: u64 = a.parse().ok()?;
        let e: u64 = if b.is_empty() { size.saturating_sub(1) } else { b.parse().ok()? };
        (s, e.min(size.saturating_sub(1)))
    };
    if start >= size || end_incl < start {
        return Some(Err(()));
    }
    Some(Ok((start, end_incl + 1)))
}

async fn file_handler(State(st): State<Arc<AppState>>, headers: HeaderMap) -> Response<Body> {
    let req_no = st.stats.requests.fetch_add(1, Ordering::SeqCst);
    let (cfg, drop_this, corrupt_this) = {
        let mut c = st.cfg.lock().unwrap();
        if c.fail_5xx_count > 0 {
            c.fail_5xx_count -= 1;
            return Response::builder()
                .status(500)
                .body(Body::from("internal error"))
                .unwrap();
        }
        let d = if c.drop_count > 0 && c.drop_after_bytes.is_some() {
            c.drop_count -= 1;
            c.drop_after_bytes
        } else {
            None
        };
        let k = if c.corrupt_count > 0 && c.corrupt_offset.is_some() {
            c.corrupt_count -= 1;
            c.corrupt_offset
        } else {
            None
        };
        (c.clone(), d, k)
    };

    let active = st.stats.active.fetch_add(1, Ordering::SeqCst) + 1;
    let guard = ActiveGuard(st.clone());
    if let Some(max) = cfg.max_connections {
        if active > max {
            st.stats.rejected.fetch_add(1, Ordering::SeqCst);
            let mut b = Response::builder().status(cfg.over_limit_status);
            if let Some(ra) = cfg.retry_after_secs {
                b = b.header(header::RETRY_AFTER, ra.to_string());
            }
            drop(guard);
            return b.body(Body::from("too many connections")).unwrap();
        }
    }
    st.stats.max_active.fetch_max(active, Ordering::SeqCst);

    let size = cfg.content.size;
    let ignoring = cfg.ignore_range_after.is_some_and(|n| req_no >= n);
    let mut range = None;
    if cfg.range_support && !ignoring {
        if let Some(rv) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
            // If-Range: validator таарахгүй бол бүтэн файл (200)
            let if_range_ok = match headers.get(header::IF_RANGE).and_then(|v| v.to_str().ok()) {
                None => true,
                Some(ir) => {
                    cfg.etag.as_deref() == Some(ir) || cfg.last_modified.as_deref() == Some(ir)
                }
            };
            if if_range_ok {
                match parse_range(rv, size) {
                    Some(Ok(r)) => range = Some(r),
                    Some(Err(())) => {
                        drop(guard);
                        return Response::builder()
                            .status(416)
                            .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                            .body(Body::empty())
                            .unwrap();
                    }
                    None => {}
                }
            }
        }
    }

    let (status, start, end) = match range {
        Some((s, e)) => {
            st.stats.range_requests.fetch_add(1, Ordering::SeqCst);
            (StatusCode::PARTIAL_CONTENT, s, e)
        }
        None => (StatusCode::OK, 0, size),
    };
    let mut b = Response::builder().status(status);
    if cfg.range_support {
        b = b.header(header::ACCEPT_RANGES, "bytes");
    }
    if let Some(e) = &cfg.etag {
        b = b.header(header::ETAG, e);
    }
    if let Some(lm) = &cfg.last_modified {
        b = b.header(header::LAST_MODIFIED, lm);
    }
    if let Some(n) = &cfg.disposition_name {
        b = b.header(
            header::CONTENT_DISPOSITION,
            format!(
                "attachment; filename=\"fallback.bin\"; filename*=UTF-8''{}",
                pct(n)
            ),
        );
    }
    b = b.header(header::CONTENT_TYPE, "application/octet-stream");
    if status == StatusCode::PARTIAL_CONTENT {
        b = b.header(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{}", start, end - 1, size),
        );
    }
    if cfg.send_content_length {
        b = b.header(header::CONTENT_LENGTH, (end - start).to_string());
    }

    struct S {
        pos: u64,
        end: u64,
        sent: u64,
        content: Content,
        drop_after: Option<u64>,
        corrupt: Option<u64>,
        bps: Option<u64>,
        st: Arc<AppState>,
        _guard: ActiveGuard,
    }
    let s = S {
        pos: start,
        end,
        sent: 0,
        content: cfg.content,
        drop_after: drop_this,
        corrupt: corrupt_this,
        bps: cfg.per_conn_bps,
        st: st.clone(),
        _guard: guard,
    };
    const CHUNK: u64 = 64 * 1024;
    let stream = futures_util::stream::unfold(s, |mut s| async move {
        if s.pos >= s.end {
            return None;
        }
        if let Some(d) = s.drop_after {
            if s.sent >= d {
                // Холболт тасарлаа (network interruption)
                return Some((Err(std::io::Error::other("injected drop")), s));
            }
        }
        let mut n = CHUNK.min(s.end - s.pos);
        if let Some(d) = s.drop_after {
            n = n.min((d - s.sent).max(1));
        }
        if let Some(bps) = s.bps {
            tokio::time::sleep(Duration::from_secs_f64(n as f64 / bps as f64)).await;
        }
        let mut buf = vec![0u8; n as usize];
        s.content.fill(s.pos, &mut buf);
        if let Some(c) = s.corrupt {
            if c >= s.pos && c < s.pos + n {
                buf[(c - s.pos) as usize] ^= 0xFF;
            }
        }
        s.pos += n;
        s.sent += n;
        s.st.stats.bytes_sent.fetch_add(n, Ordering::Relaxed);
        Some((Ok::<Bytes, std::io::Error>(Bytes::from(buf)), s))
    });
    b.body(Body::from_stream(stream)).unwrap()
}

fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
