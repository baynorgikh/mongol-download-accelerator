//! Нэг таталтыг гүйцэтгэгч: probe → төлөвлөх → олон холболтоор татах →
//! checkpoint → баталгаажуулах → эцсийн нэр рүү шилжүүлэх.

use crate::file::PartFile;
use crate::limiter::RateLimiter;
use crate::segments::{Assignment, SegmentTable};
use crate::speed::SpeedMeter;
use futures_util::StreamExt;
use mda_common::{sanitize, SegmentRecord, TaskId, TaskRecord, TaskStatus};
use mda_network::error::{classify_status, NetError, NetErrorKind};
use mda_network::headers::{is_weak_etag, parse_content_range, parse_retry_after};
use mda_network::probe::{base_headers, probe, ProbeResult};
use mda_network::Backoff;
use mda_storage::Storage;
use reqwest::header;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

/// Нэг холболтын бичих буфер (RAM хэрэглээ = холболт × BUF).
const WRITE_BUF: usize = 256 * 1024;
const UNKNOWN_END: u64 = u64::MAX;

#[derive(Clone, Debug)]
pub struct RunConfig {
    pub max_retries: u32,
    pub verify_on_complete: bool,
    pub read_timeout: Duration,
    pub checkpoint_interval: Duration,
    pub progress_interval: Duration,
    /// Өмнөх сессийн хэсгүүдийн CRC-г дискнээс шалгах (програм дахин эхэлсэн үед).
    pub verify_existing: bool,
    /// Хэрэглэгч файлын нэрийг өөрөө өгсөн эсэх.
    pub name_locked: bool,
}

/// Гүйцэтгэлийн үеийн бодит үзүүлэлтүүд (UI-д харуулна).
#[derive(Default, Clone, Debug)]
pub struct LiveData {
    pub downloaded: u64,
    pub speed_bps: u64,
    pub avg_speed_bps: u64,
    pub eta_secs: Option<u64>,
    pub active_connections: u32,
    pub max_connections: u32,
}

pub type Notify = Arc<dyn Fn(TaskId, bool) + Send + Sync>;

pub struct TaskContext {
    pub id: TaskId,
    pub client: reqwest::Client,
    pub storage: Arc<Storage>,
    pub limiter: Arc<RateLimiter>,
    pub record: Arc<Mutex<TaskRecord>>,
    pub live: Arc<Mutex<LiveData>>,
    pub stop: CancellationToken,
    pub cfg: RunConfig,
    /// `notify(id, status_changed)` — progress эсвэл төлөв өөрчлөгдсөнийг engine-д мэдэгдэнэ.
    pub notify: Notify,
}

#[derive(Debug)]
pub enum Outcome {
    Completed(PathBuf),
    /// Pause / Cancel / Shutdown — шалтгааныг engine мэднэ.
    Stopped,
    Failed(String),
}

impl TaskContext {
    fn rec(&self) -> TaskRecord {
        self.record.lock().unwrap().clone()
    }
    fn update<F: FnOnce(&mut TaskRecord)>(&self, f: F) {
        let mut r = self.record.lock().unwrap();
        f(&mut r);
    }
    fn persist(&self) {
        let r = self.rec();
        if let Err(e) = self.storage.upsert_task(&r) {
            warn!("task {} хадгалж чадсангүй: {e}", self.id);
        }
    }
    fn set_status(&self, s: TaskStatus) {
        self.update(|r| {
            r.status = s;
            r.error = None;
        });
        self.persist();
        (self.notify)(self.id, true);
    }
    pub fn part_path(&self) -> PathBuf {
        let r = self.rec();
        part_path(Path::new(&r.save_dir), self.id)
    }
}

pub fn part_path(dir: &Path, id: TaskId) -> PathBuf {
    dir.join(format!(".{}.mda-part", id))
}

/// Холболт хоорондын хуваалцсан төлөв.
struct Shared {
    table: SegmentTable,
    file: PartFile,
    url: String,
    headers: Vec<(String, String)>,
    etag: Option<String>,
    last_modified: Option<String>,
    total: Option<u64>,
    resumable: bool,
    single: bool,
    /// Одоогийн холболтын хязгаар (adaptive)
    limit: AtomicU32,
    user_max: u32,
    active: AtomicU32,
    fatal: Mutex<Option<String>>,
    /// Сервер Range-ийг үл тоосон: нэг холболтын горимд шилжих хэрэгтэй.
    need_single: AtomicBool,
    last_throttle: Mutex<Option<Instant>>,
    cancel: Mutex<CancellationToken>,
    max_retries: u32,
    read_timeout: Duration,
}

impl Shared {
    fn set_fatal(&self, msg: String) {
        let mut f = self.fatal.lock().unwrap();
        if f.is_none() {
            *f = Some(msg);
        }
        self.token().cancel();
    }
    fn token(&self) -> CancellationToken {
        self.cancel.lock().unwrap().clone()
    }
    /// Сервер хязгаарласан (429/503/403): холболтын тоог хоёр дахин бууруулна (AIMD).
    fn throttle(&self) {
        let active = self.active.load(Ordering::Relaxed).max(1);
        let new = (active / 2).max(1);
        let old = self.limit.fetch_min(new, Ordering::Relaxed);
        *self.last_throttle.lock().unwrap() = Some(Instant::now());
        if new < old {
            info!("Сервер хязгаарласан тул холболтыг {old} → {new} болгож бууруулав");
        }
    }
}

enum Fetch {
    Done,
    Stopped,
}

/// Таталтыг бүрэн гүйцэтгэнэ.
pub async fn run(ctx: Arc<TaskContext>) -> Outcome {
    match run_inner(&ctx).await {
        Ok(o) => o,
        Err(msg) => Outcome::Failed(msg),
    }
}

async fn run_inner(ctx: &Arc<TaskContext>) -> Result<Outcome, String> {
    ctx.set_status(TaskStatus::Probing);
    let backoff = Backoff::default();

    // 1. Probe (retry-тэй)
    let rec = ctx.rec();
    let mut attempt = 0;
    let p: ProbeResult = loop {
        let fut = probe(&ctx.client, &rec.url, &rec.headers);
        let r = tokio::select! {
            _ = ctx.stop.cancelled() => return Ok(Outcome::Stopped),
            r = fut => r,
        };
        match r {
            Ok(p) => break p,
            Err(e) if e.is_retryable() && attempt < ctx.cfg.max_retries => {
                let d = backoff.delay(attempt, e.retry_after);
                warn!("probe алдаа ({}), {:?} дараа дахин оролдоно", e.message, d);
                attempt += 1;
                tokio::select! {
                    _ = ctx.stop.cancelled() => return Ok(Outcome::Stopped),
                    _ = tokio::time::sleep(d) => {}
                }
            }
            Err(e) => return Err(e.message),
        }
    };
    let resumable = p.range_supported && p.total_size.is_some();
    info!(
        "task {}: {} — хэмжээ {:?}, range={}, etag={:?}",
        ctx.id,
        sanitize::redact_url(&p.final_url),
        p.total_size,
        p.range_supported,
        p.etag.is_some()
    );

    // 2. Өмнөх progress-ийг шалгах (сервер дээрх файл өөрчлөгдсөн эсэх)
    let dir = PathBuf::from(&rec.save_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Хадгалах хавтас үүсгэж чадсангүй: {e}"))?;
    let part = part_path(&dir, ctx.id);
    let mut segments = ctx.storage.load_segments(ctx.id).unwrap_or_default();
    let had_progress = segments.iter().any(|s| s.written > 0) && part.exists();
    let mut reset = !had_progress;
    if had_progress {
        let changed = rec.total_size != p.total_size
            || (rec.etag.is_some() && p.etag.is_some() && rec.etag != p.etag)
            || (rec.etag.is_none()
                && rec.last_modified.is_some()
                && p.last_modified.is_some()
                && rec.last_modified != p.last_modified);
        if changed {
            warn!("task {}: серверийн файл өөрчлөгдсөн тул эхнээс нь татна", ctx.id);
            reset = true;
        } else if !resumable {
            info!("task {}: сервер Range дэмждэггүй тул эхнээс нь татна", ctx.id);
            reset = true;
        }
    }

    // 3. Файлын нэр, метадата
    ctx.update(|r| {
        r.final_url = Some(p.final_url.clone());
        r.total_size = p.total_size;
        r.resumable = resumable;
        r.etag = p.etag.clone();
        r.last_modified = p.last_modified.clone();
        r.content_type = p.content_type.clone();
        if !ctx.cfg.name_locked && (reset || r.downloaded == 0) {
            if let Some(n) = &p.file_name {
                r.file_name = sanitize::sanitize_file_name(n);
            }
        }
    });

    // 4. Дискний сул зай
    if let Some(total) = p.total_size {
        let already: u64 = if reset { 0 } else { segments.iter().map(|s| s.written).sum() };
        let need = total.saturating_sub(already);
        if let Ok(avail) = fs4::available_space(&dir) {
            if avail < need + 16 * 1024 * 1024 {
                return Err(format!(
                    "Дискний сул зай хүрэлцэхгүй: {} хэрэгтэй, {} байна",
                    mda_common::format_bytes(need),
                    mda_common::format_bytes(avail)
                ));
            }
        }
    }

    // 5. Хэсгүүд төлөвлөх
    let connections = mda_common::normalize_connections(rec.connections);
    if reset {
        segments = if resumable {
            SegmentTable::plan(p.total_size.unwrap(), connections)
        } else {
            vec![SegmentRecord {
                index: 0,
                start: 0,
                end: p.total_size.unwrap_or(UNKNOWN_END),
                written: 0,
                crc32: 0,
            }]
        };
        let _ = ctx.storage.clear_segments(ctx.id);
    }
    let file = PartFile::open(&part, p.total_size, reset)
        .map_err(|e| format!("Түр файл үүсгэж чадсангүй: {e}"))?;
    let table = SegmentTable::from_records(segments);
    if let Some(total) = p.total_size {
        if !table.is_consistent(total) {
            return Err("Хадгалсан хэсгүүдийн мэдээлэл буруу байна".into());
        }
    }

    // 6. Өмнөх сессийн өгөгдлийг CRC-ээр шалгах
    if !reset && ctx.cfg.verify_existing {
        let bad = verify_segments(&file, &table.snapshot(), false)
            .await
            .map_err(|e| format!("Түр файл уншиж чадсангүй: {e}"))?
            .0;
        for i in &bad {
            warn!("task {}: хэсэг {i}-ийн CRC таарахгүй — дахин татна", ctx.id);
            table.reset_segment(*i);
        }
    }
    ctx.persist();
    let _ = ctx.storage.checkpoint(ctx.id, &table.snapshot());

    let rec = ctx.rec();
    let shared = Arc::new(Shared {
        table,
        file,
        url: rec.final_url.clone().unwrap_or(rec.url.clone()),
        headers: rec.headers.clone(),
        etag: rec.etag.clone(),
        last_modified: rec.last_modified.clone(),
        total: p.total_size,
        resumable,
        single: !resumable,
        limit: AtomicU32::new(if resumable { connections } else { 1 }),
        user_max: if resumable { connections } else { 1 },
        active: AtomicU32::new(0),
        fatal: Mutex::new(None),
        need_single: AtomicBool::new(false),
        last_throttle: Mutex::new(None),
        cancel: Mutex::new(ctx.stop.child_token()),
        max_retries: ctx.cfg.max_retries,
        read_timeout: ctx.cfg.read_timeout,
    });

    let mut shared = shared;
    let mut verify_rounds = 0;
    loop {
        // 7. Татах
        ctx.set_status(TaskStatus::Downloading);
        let res = download_phase(ctx, &shared).await;
        if shared.need_single.load(Ordering::Relaxed) && !ctx.stop.is_cancelled() {
            // Сервер Range-ийг үл тоосон: эхний хэсгийн өгөгдлийг хадгалан нэг холболт руу шилжинэ
            warn!("task {}: сервер Range-ийг үл тоосон — нэг холболтын горимд шилжлээ", ctx.id);
            let snap = shared.table.snapshot();
            let first = snap.iter().find(|s| s.start == 0).cloned();
            let total = shared.total.unwrap_or(UNKNOWN_END);
            let seg0 = SegmentRecord {
                index: 0,
                start: 0,
                end: total,
                written: first.as_ref().map(|s| s.written).unwrap_or(0),
                crc32: first.as_ref().map(|s| s.crc32).unwrap_or(0),
            };
            ctx.update(|r| r.resumable = false);
            shared = Arc::new(Shared {
                table: SegmentTable::from_records(vec![seg0]),
                file: shared.file.clone(),
                url: shared.url.clone(),
                headers: shared.headers.clone(),
                etag: shared.etag.clone(),
                last_modified: shared.last_modified.clone(),
                total: shared.total,
                resumable: false,
                single: true,
                limit: AtomicU32::new(1),
                user_max: 1,
                active: AtomicU32::new(0),
                fatal: Mutex::new(None),
                need_single: AtomicBool::new(false),
                last_throttle: Mutex::new(None),
                cancel: Mutex::new(ctx.stop.child_token()),
                max_retries: shared.max_retries,
                read_timeout: shared.read_timeout,
            });
            continue;
        }
        // Checkpoint (sync → DB)
        checkpoint(ctx, &shared).await;
        if let Err(msg) = res {
            return Err(msg);
        }
        if ctx.stop.is_cancelled() {
            return Ok(Outcome::Stopped);
        }
        if !shared.table.all_done() {
            return Err("Таталт бүрэн дуусаагүй байна".into());
        }

        // 8. Баталгаажуулалт
        let expected = ctx.rec().expected_sha256.map(|s| s.to_ascii_lowercase());
        let want_sha = ctx.cfg.verify_on_complete || expected.is_some();
        ctx.set_status(TaskStatus::Verifying);
        let snap = shared.table.snapshot();
        let (bad, sha) = if ctx.cfg.verify_on_complete || expected.is_some() {
            verify_segments(&shared.file, &snap, want_sha)
                .await
                .map_err(|e| format!("Файл шалгах үед алдаа: {e}"))?
        } else {
            (vec![], None)
        };
        if !bad.is_empty() {
            verify_rounds += 1;
            if verify_rounds > 3 {
                return Err("Хэсгүүдийн бүрэн бүтэн байдал баталгаажсангүй (CRC)".into());
            }
            for i in &bad {
                warn!("task {}: хэсэг {i} эвдэрсэн (CRC) — дахин татна", ctx.id);
                shared.table.reset_segment(*i);
            }
            continue;
        }
        if let (Some(exp), Some(act)) = (&expected, &sha) {
            if exp != act {
                ctx.update(|r| r.actual_sha256 = sha.clone());
                return Err(format!(
                    "SHA-256 таарахгүй байна: хүлээгдсэн {exp}, бодит {act}"
                ));
            }
        }
        ctx.update(|r| r.actual_sha256 = sha.clone());

        // 9. Хэмжээ шалгах
        let written = shared.table.written_total();
        match shared.total {
            Some(total) => {
                let len = shared.file.len().map_err(|e| e.to_string())?;
                if written != total || len != total {
                    return Err(format!(
                        "Файлын хэмжээ таарахгүй: хүлээгдсэн {total}, татсан {written}"
                    ));
                }
            }
            None => {
                shared.file.set_len(written).map_err(|e| e.to_string())?;
                ctx.update(|r| r.total_size = Some(written));
            }
        }
        shared.file.sync().map_err(|e| e.to_string())?;
        break;
    }

    // 10. Эцсийн нэр
    let rec = ctx.rec();
    let file_path = shared.file.path.clone();
    drop(shared);
    let name = sanitize::sanitize_file_name(&rec.file_name);
    let final_path = crate::file::finalize(&file_path, &dir, &name)
        .map_err(|e| format!("Файлыг эцсийн нэр рүү шилжүүлж чадсангүй: {e}"))?;
    if !crate::file::is_inside(&dir, &final_path) {
        return Err("Файлын зам хадгалах хавтаснаас гадуур байна".into());
    }
    let final_name = final_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or(name);
    ctx.update(|r| {
        r.file_name = final_name;
        r.downloaded = r.total_size.unwrap_or(r.downloaded);
    });
    let _ = ctx.storage.clear_segments(ctx.id);
    Ok(Outcome::Completed(final_path))
}

async fn checkpoint(ctx: &TaskContext, sh: &Shared) {
    // Эхлээд snapshot, дараа нь sync: snapshot-д байгаа бүх byte диск дээр байх баталгаатай.
    let snap = sh.table.snapshot();
    let f = sh.file.clone();
    let synced = tokio::task::spawn_blocking(move || f.sync())
        .await
        .map(|r| r.is_ok())
        .unwrap_or(false);
    if synced {
        if let Err(e) = ctx.storage.checkpoint(ctx.id, &snap) {
            warn!("checkpoint алдаа: {e}");
        }
        let d: u64 = snap.iter().map(|s| s.written).sum();
        ctx.update(|r| r.downloaded = d);
    }
}

/// Холболтуудыг ажиллуулж, хяналт (progress, checkpoint, adaptive concurrency) хийнэ.
async fn download_phase(ctx: &Arc<TaskContext>, sh: &Arc<Shared>) -> Result<(), String> {
    // Phase бүр шинэ token (баталгаажуулалтын дараа дахин татах үед өмнөх нь цуцлагдсан байна)
    let tok = ctx.stop.child_token();
    *sh.cancel.lock().unwrap() = tok.clone();
    *sh.fatal.lock().unwrap() = None;
    let mut workers = JoinSet::new();
    let mut meter = SpeedMeter::new(sh.table.written_total());
    let mut last_ckpt = Instant::now();
    let mut last_progress = Instant::now();
    let mut last_increase = Instant::now();
    let tick = Duration::from_millis(100);

    loop {
        if tok.is_cancelled() || sh.table.all_done() && sh.active.load(Ordering::Relaxed) == 0 {
            break;
        }
        // Adaptive concurrency: хязгаарлалт сүүлийн 20 секундэд гараагүй бол 1-ээр нэмнэ.
        if last_increase.elapsed() > Duration::from_secs(20) {
            last_increase = Instant::now();
            let throttled_recently = sh
                .last_throttle
                .lock()
                .unwrap()
                .map(|t| t.elapsed() < Duration::from_secs(20))
                .unwrap_or(false);
            let cur = sh.limit.load(Ordering::Relaxed);
            if !throttled_recently && cur < sh.user_max {
                sh.limit.store(cur + 1, Ordering::Relaxed);
                debug!("холболтын хязгаар {} → {}", cur, cur + 1);
            }
        }
        // Шаардлагатай бол шинэ холболт нээнэ
        while sh.active.load(Ordering::Relaxed) < sh.limit.load(Ordering::Relaxed)
            && sh.table.has_available_work()
            && !tok.is_cancelled()
        {
            sh.active.fetch_add(1, Ordering::Relaxed);
            let s = sh.clone();
            let lim = ctx.limiter.clone();
            let client = ctx.client.clone();
            let t = tok.clone();
            workers.spawn(async move {
                worker(s.clone(), client, lim, t).await;
                s.active.fetch_sub(1, Ordering::Relaxed);
            });
        }
        while workers.try_join_next().is_some() {}

        // Progress
        if last_progress.elapsed() >= ctx.cfg.progress_interval {
            last_progress = Instant::now();
            let d = sh.table.written_total();
            let (cur, avg) = meter.sample(d);
            let remaining = sh.total.map(|t| t.saturating_sub(d));
            let mut l = ctx.live.lock().unwrap();
            l.downloaded = d;
            l.speed_bps = cur;
            l.avg_speed_bps = avg;
            l.eta_secs = remaining.and_then(|r| meter.eta(r));
            l.active_connections = sh.active.load(Ordering::Relaxed);
            l.max_connections = sh.user_max;
            drop(l);
            (ctx.notify)(ctx.id, false);
        }
        if last_ckpt.elapsed() >= ctx.cfg.checkpoint_interval {
            last_ckpt = Instant::now();
            checkpoint(ctx, sh).await;
        }
        tokio::select! {
            _ = tok.cancelled() => {}
            _ = tokio::time::sleep(tick) => {}
        }
    }
    tok.cancel();
    while workers.join_next().await.is_some() {}
    {
        let mut l = ctx.live.lock().unwrap();
        l.active_connections = 0;
        l.speed_bps = 0;
        l.eta_secs = None;
        l.downloaded = sh.table.written_total();
    }
    if let Some(msg) = sh.fatal.lock().unwrap().clone() {
        if !sh.need_single.load(Ordering::Relaxed) {
            return Err(msg);
        }
    }
    Ok(())
}

async fn worker(
    sh: Arc<Shared>,
    client: reqwest::Client,
    limiter: Arc<RateLimiter>,
    tok: CancellationToken,
) {
    let backoff = Backoff::default();
    loop {
        if tok.is_cancelled() {
            return;
        }
        // Хязгаар буурсан бол илүү холболт гарна
        if sh.active.load(Ordering::Relaxed) > sh.limit.load(Ordering::Relaxed) {
            return;
        }
        let Some(a) = sh.table.next_assignment(!sh.single) else {
            return;
        };
        let res = fetch_segment(&sh, &client, &limiter, a, &tok).await;
        match res {
            Ok(Fetch::Done) => {
                sh.table.release(a.index, false);
            }
            Ok(Fetch::Stopped) => {
                sh.table.release(a.index, false);
                return;
            }
            Err(e) => {
                let failures = sh.table.release(a.index, true);
                if tok.is_cancelled() {
                    return;
                }
                debug!("хэсэг {} алдаа: {} ({failures}-р удаа)", a.index, e.message);
                match e.kind {
                    NetErrorKind::RateLimited => sh.throttle(),
                    NetErrorKind::Forbidden => {
                        if sh.active.load(Ordering::Relaxed) > 1 {
                            sh.throttle();
                        } else if failures >= 3 {
                            sh.set_fatal(format!(
                                "{} — холбоосын хугацаа дууссан эсвэл эрх хүрэхгүй байж магадгүй",
                                e.message
                            ));
                            return;
                        }
                    }
                    NetErrorKind::Transient => {}
                    NetErrorKind::RangeIgnored => {
                        sh.need_single.store(true, Ordering::Relaxed);
                        sh.set_fatal(e.message);
                        return;
                    }
                    NetErrorKind::RangeNotSatisfiable
                    | NetErrorKind::ResourceChanged
                    | NetErrorKind::Fatal => {
                        sh.set_fatal(e.message);
                        return;
                    }
                }
                if failures > sh.max_retries {
                    sh.set_fatal(format!(
                        "{} ({} удаа оролдоод амжилтгүй)",
                        e.message, failures
                    ));
                    return;
                }
                let d = backoff.delay(failures.saturating_sub(1), e.retry_after);
                tokio::select! {
                    _ = tok.cancelled() => return,
                    _ = tokio::time::sleep(d) => {}
                }
            }
        }
    }
}

fn hval(h: &header::HeaderMap, n: header::HeaderName) -> Option<String> {
    h.get(n).and_then(|v| v.to_str().ok()).map(|s| s.trim().to_string())
}

/// Нэг хэсгийг татна. Хэсгийн төгсгөлд хүрэх, эсвэл хэсэг хуваагдаж богиносвол зогсоно.
async fn fetch_segment(
    sh: &Shared,
    client: &reqwest::Client,
    limiter: &RateLimiter,
    a: Assignment,
    tok: &CancellationToken,
) -> Result<Fetch, NetError> {
    let mut req = client.get(&sh.url).headers(base_headers(&sh.headers));
    let ranged = sh.resumable;
    if ranged {
        let end_incl = a.end - 1;
        req = req.header(header::RANGE, format!("bytes={}-{}", a.pos, end_incl));
        // If-Range: файл өөрчлөгдсөн бол сервер 200 буцааж бид илрүүлнэ.
        if let Some(et) = sh.etag.as_ref().filter(|e| !is_weak_etag(e)) {
            req = req.header(header::IF_RANGE, et);
        } else if let Some(lm) = &sh.last_modified {
            req = req.header(header::IF_RANGE, lm);
        }
    }
    let resp = tokio::select! {
        _ = tok.cancelled() => return Ok(Fetch::Stopped),
        r = req.send() => r.map_err(|e| NetError::from_reqwest(&e))?,
    };
    let status = resp.status().as_u16();
    let h = resp.headers().clone();
    let resp_etag = hval(&h, header::ETAG);
    let etag_changed = matches!((&sh.etag, &resp_etag), (Some(a), Some(b)) if a != b);

    let mut skip: u64 = 0;
    match status {
        206 if ranged => {
            let cr = hval(&h, header::CONTENT_RANGE)
                .and_then(|v| parse_content_range(&v))
                .ok_or_else(|| NetError::new(NetErrorKind::Transient, "Content-Range header алга"))?;
            if etag_changed || (cr.total.is_some() && cr.total != sh.total) {
                return Err(NetError::new(
                    NetErrorKind::ResourceChanged,
                    "Серверийн файл таталтын явцад өөрчлөгдсөн",
                ));
            }
            if cr.start != Some(a.pos) {
                return Err(NetError::new(
                    NetErrorKind::Transient,
                    "Сервер буруу byte range буцаалаа",
                ));
            }
        }
        200 => {
            if etag_changed {
                return Err(NetError::new(
                    NetErrorKind::ResourceChanged,
                    "Серверийн файл таталтын явцад өөрчлөгдсөн",
                ));
            }
            if ranged {
                return Err(NetError::new(
                    NetErrorKind::RangeIgnored,
                    "Сервер Range хүсэлтийг дэмжсэнгүй",
                ));
            }
            // Нэг холболтын горим: эхнээс нь ирнэ, өмнө бичсэн хэсгийг алгасна.
            skip = a.pos;
            if let (Some(t), Some(len)) = (
                sh.total,
                hval(&h, header::CONTENT_LENGTH).and_then(|v| v.parse::<u64>().ok()),
            ) {
                if len != t {
                    return Err(NetError::new(
                        NetErrorKind::ResourceChanged,
                        "Серверийн файлын хэмжээ өөрчлөгдсөн",
                    ));
                }
            }
        }
        s => {
            let ra = hval(&h, header::RETRY_AFTER).and_then(|v| parse_retry_after(&v));
            return Err(classify_status(s, ra));
        }
    }

    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::with_capacity(WRITE_BUF);
    loop {
        let next = tokio::select! {
            _ = tok.cancelled() => {
                flush(sh, limiter, a.index, &mut buf).await?;
                return Ok(Fetch::Stopped);
            }
            r = tokio::time::timeout(sh.read_timeout, stream.next()) => r,
        };
        let chunk = match next {
            Err(_) => {
                flush(sh, limiter, a.index, &mut buf).await?;
                return Err(NetError::new(
                    NetErrorKind::Transient,
                    "Өгөгдөл ирэхгүй удсан (read timeout)",
                ));
            }
            Ok(None) => break,
            Ok(Some(Err(e))) => {
                flush(sh, limiter, a.index, &mut buf).await?;
                return Err(NetError::from_reqwest(&e));
            }
            Ok(Some(Ok(c))) => c,
        };
        let mut c: &[u8] = &chunk;
        if skip > 0 {
            let k = (skip as usize).min(c.len());
            c = &c[k..];
            skip -= k as u64;
        }
        buf.extend_from_slice(c);
        if buf.len() >= WRITE_BUF && flush(sh, limiter, a.index, &mut buf).await? {
            return Ok(Fetch::Done);
        }
    }
    if flush(sh, limiter, a.index, &mut buf).await? {
        return Ok(Fetch::Done);
    }
    // Stream дууссан
    if sh.table.current_end(a.index) == UNKNOWN_END {
        sh.table.truncate_unknown(a.index);
        return Ok(Fetch::Done);
    }
    if sh.table.snapshot().iter().any(|s| s.index == a.index && s.is_done()) {
        return Ok(Fetch::Done);
    }
    Err(NetError::new(
        NetErrorKind::Transient,
        "Холболт эрт тасарсан (дутуу өгөгдөл)",
    ))
}

/// Буферийг диск рүү бичнэ. `true` = хэсэг дууссан эсвэл хуваагдсан тул зогсох.
async fn flush(
    sh: &Shared,
    limiter: &RateLimiter,
    index: u32,
    buf: &mut Vec<u8>,
) -> Result<bool, NetError> {
    if buf.is_empty() {
        return Ok(false);
    }
    limiter.acquire(buf.len()).await;
    let len = buf.len() as u64;
    let (off, allowed) = sh.table.reserve(index, len);
    let mut done = false;
    if allowed > 0 {
        let f = sh.file.clone();
        let data = std::mem::take(buf);
        let n = allowed as usize;
        let data = tokio::task::spawn_blocking(move || f.write_all_at(off, &data[..n]).map(|_| data))
            .await
            .map_err(|e| NetError::new(NetErrorKind::Fatal, format!("Дотоод алдаа: {e}")))?
            .map_err(|e| {
                NetError::new(
                    NetErrorKind::Fatal,
                    format!("Диск рүү бичих үед алдаа гарлаа: {e}"),
                )
            })?;
        *buf = data;
        done = sh.table.commit(index, &buf[..n]);
    } else {
        sh.table.commit(index, &[]);
    }
    buf.clear();
    Ok(done || allowed < len)
}

/// Дискэн дээрх файлыг уншиж хэсэг бүрийн CRC32-г шалгана; `sha`=true бол бүтэн
/// файлын SHA-256-г зэрэг тооцно. Буцаах утга: (эвдэрсэн хэсгүүдийн index, sha hex).
pub async fn verify_segments(
    file: &PartFile,
    segs: &[SegmentRecord],
    sha: bool,
) -> std::io::Result<(Vec<u32>, Option<String>)> {
    let f = file.clone();
    let mut segs = segs.to_vec();
    segs.sort_by_key(|s| s.start);
    tokio::task::spawn_blocking(move || {
        let mut bad = Vec::new();
        let mut hasher = if sha { Some(Sha256::new()) } else { None };
        let mut buf = vec![0u8; 4 * 1024 * 1024];
        for s in &segs {
            let mut crc = crc32fast::Hasher::new();
            let mut pos = s.start;
            let end = s.start + s.written;
            while pos < end {
                let n = ((end - pos) as usize).min(buf.len());
                f.read_exact_at(pos, &mut buf[..n])?;
                crc.update(&buf[..n]);
                if let Some(h) = hasher.as_mut() {
                    h.update(&buf[..n]);
                }
                pos += n as u64;
            }
            if crc.finalize() != s.crc32 {
                bad.push(s.index);
            }
        }
        Ok((bad, hasher.map(|h| hex::encode(h.finalize()))))
    })
    .await
    .map_err(|e| std::io::Error::other(e.to_string()))?
}
