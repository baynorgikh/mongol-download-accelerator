//! Таталтын менежер: дараалал (queue), нэгэн зэрэг татах файлын хязгаар,
//! pause/resume/cancel, програм дахин эхлэхэд сэргээх, event дамжуулах.

use crate::limiter::RateLimiter;
use crate::task::{self, LiveData, Outcome, RunConfig, TaskContext};
use mda_common::protocol::{EngineEvent, TaskSnapshot};
use mda_common::{now_unix, sanitize, Settings, TaskId, TaskRecord, TaskStatus};
use mda_network::ClientOptions;
use mda_storage::Storage;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::Duration;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

/// Нэг дор хадгалах дуусаагүй таталтын дээд тоо.
pub const MAX_UNFINISHED_TASKS: usize = 1000;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("{0}")]
    InvalidUrl(&'static str),
    #[error("{0}")]
    Invalid(String),
    #[error("Таталт олдсонгүй")]
    NotFound,
    #[error("{0}")]
    Storage(#[from] mda_storage::StorageError),
    #[error("Энэ төлөвт тухайн үйлдлийг хийх боломжгүй")]
    InvalidState,
}

#[derive(Clone, Debug)]
pub struct EngineOptions {
    pub client: ClientOptions,
    pub checkpoint_interval: Duration,
    pub progress_interval: Duration,
}

impl Default for EngineOptions {
    fn default() -> Self {
        EngineOptions {
            client: ClientOptions::default(),
            checkpoint_interval: Duration::from_secs(2),
            progress_interval: Duration::from_millis(500),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AddRequest {
    pub url: String,
    pub file_name: Option<String>,
    pub headers: Vec<(String, String)>,
    pub connections: Option<u32>,
    pub sha256: Option<String>,
    /// `None` бол тохиргооны үндсэн хавтас. Native Messaging-ээс ирсэн хүсэлтэд
    /// үргэлж `None` байна (extension дурын хавтас руу бичүүлж болохгүй).
    pub save_dir: Option<String>,
    pub start_paused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StopReason {
    None,
    Pause,
    Cancel { delete_file: bool },
    Remove { delete_file: bool },
    Shutdown,
}

struct Running {
    stop: CancellationToken,
    reason: Arc<Mutex<StopReason>>,
    join: tokio::task::JoinHandle<()>,
}

struct Entry {
    record: Arc<Mutex<TaskRecord>>,
    live: Arc<Mutex<LiveData>>,
    running: Option<Running>,
    name_locked: bool,
    verify_existing: bool,
}

struct Inner {
    storage: Arc<Storage>,
    client: reqwest::Client,
    limiter: Arc<RateLimiter>,
    settings: RwLock<Settings>,
    opts: EngineOptions,
    tasks: Mutex<HashMap<TaskId, Entry>>,
    events: broadcast::Sender<EngineEvent>,
    shutting_down: std::sync::atomic::AtomicBool,
}

#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

fn snapshot_of(rec: &TaskRecord, live: &LiveData, running: bool) -> TaskSnapshot {
    let downloaded = if running { live.downloaded } else { rec.downloaded };
    TaskSnapshot {
        id: rec.id,
        url: rec.url.clone(),
        file_name: rec.file_name.clone(),
        save_path: PathBuf::from(&rec.save_dir)
            .join(&rec.file_name)
            .to_string_lossy()
            .into_owned(),
        content_type: rec.content_type.clone(),
        total_size: rec.total_size,
        downloaded,
        status: rec.status,
        speed_bps: if running { live.speed_bps } else { 0 },
        avg_speed_bps: live.avg_speed_bps,
        eta_secs: if running { live.eta_secs } else { None },
        active_connections: if running { live.active_connections } else { 0 },
        max_connections: if live.max_connections > 0 {
            live.max_connections
        } else {
            rec.connections
        },
        resumable: rec.resumable,
        error: rec.error.clone(),
        sha256: rec.actual_sha256.clone(),
        created_at: rec.created_at,
        completed_at: rec.completed_at,
    }
}

impl Engine {
    /// Tokio runtime дотор дуудна.
    pub fn new(storage: Arc<Storage>, opts: EngineOptions) -> Result<Self, EngineError> {
        let settings = storage.load_settings()?;
        let client = mda_network::build_client(&opts.client)
            .map_err(|e| EngineError::Invalid(format!("HTTP client үүсгэж чадсангүй: {e}")))?;
        let (tx, _) = broadcast::channel(1024);
        Ok(Engine {
            inner: Arc::new(Inner {
                storage,
                client,
                limiter: Arc::new(RateLimiter::new(settings.speed_limit_bps)),
                settings: RwLock::new(settings),
                opts,
                tasks: Mutex::new(HashMap::new()),
                events: tx,
                shutting_down: Default::default(),
            }),
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.inner.events.subscribe()
    }

    pub fn settings(&self) -> Settings {
        self.inner.settings.read().unwrap().clone()
    }

    pub fn set_settings(&self, s: Settings) -> Result<Settings, EngineError> {
        let s = s.normalized();
        self.inner.storage.save_settings(&s)?;
        self.inner.limiter.set_rate(s.speed_limit_bps);
        *self.inner.settings.write().unwrap() = s.clone();
        Inner::schedule(&self.inner);
        Ok(s)
    }

    /// Өмнөх сессийн таталтуудыг database-ээс сэргээнэ.
    pub fn restore(&self) -> Result<usize, EngineError> {
        let auto = self.settings().auto_resume;
        let records = self.inner.storage.list_tasks()?;
        let mut resumed = 0;
        {
            let mut tasks = self.inner.tasks.lock().unwrap();
            for mut r in records {
                if tasks.contains_key(&r.id) {
                    continue;
                }
                if r.status.is_active() || r.status == TaskStatus::Queued {
                    r.status = if auto { TaskStatus::Queued } else { TaskStatus::Paused };
                    resumed += auto as usize;
                    let _ = self.inner.storage.upsert_task(&r);
                }
                tasks.insert(
                    r.id,
                    Entry {
                        live: Arc::new(Mutex::new(LiveData {
                            downloaded: r.downloaded,
                            max_connections: r.connections,
                            ..Default::default()
                        })),
                        record: Arc::new(Mutex::new(r)),
                        running: None,
                        name_locked: true,
                        verify_existing: true,
                    },
                );
            }
        }
        info!("{resumed} таталтыг сэргээлээ");
        Inner::schedule(&self.inner);
        Ok(resumed)
    }

    pub fn add(&self, req: AddRequest) -> Result<TaskSnapshot, EngineError> {
        sanitize::validate_url(&req.url).map_err(|e| EngineError::InvalidUrl(e.message_mn()))?;
        // Resource limit: дуусаагүй таталтын тоог хязгаарлана (санамсаргүй/хорлонтой үерээс хамгаална)
        let unfinished = {
            let tasks = self.inner.tasks.lock().unwrap();
            tasks
                .values()
                .filter(|e| {
                    !matches!(
                        e.record.lock().unwrap().status,
                        TaskStatus::Completed | TaskStatus::Cancelled
                    )
                })
                .count()
        };
        if unfinished >= MAX_UNFINISHED_TASKS {
            return Err(EngineError::Invalid(format!(
                "Дуусаагүй таталт хэт олон байна (дээд хязгаар {MAX_UNFINISHED_TASKS})"
            )));
        }
        let settings = self.settings();
        let connections = mda_common::normalize_connections(
            req.connections.unwrap_or(settings.default_connections),
        );
        if let Some(h) = &req.sha256 {
            if h.len() != 64 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(EngineError::Invalid("SHA-256 утга буруу байна".into()));
            }
        }
        let name_locked = req.file_name.as_ref().is_some_and(|n| !n.trim().is_empty());
        let file_name = sanitize::sanitize_file_name(
            &req.file_name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .or_else(|| mda_network::headers::file_name_from_url(&req.url))
                .unwrap_or_else(|| "download".into()),
        );
        let save_dir = req.save_dir.clone().unwrap_or(settings.download_dir.clone());
        let now = now_unix();
        let rec = TaskRecord {
            id: TaskId::new(),
            url: req.url.clone(),
            final_url: None,
            file_name,
            save_dir,
            total_size: None,
            downloaded: 0,
            status: if req.start_paused { TaskStatus::Paused } else { TaskStatus::Queued },
            connections,
            resumable: false,
            etag: None,
            last_modified: None,
            content_type: None,
            expected_sha256: req.sha256.map(|s| s.to_ascii_lowercase()),
            actual_sha256: None,
            error: None,
            headers: sanitize::filter_headers(&req.headers),
            created_at: now,
            updated_at: now,
            completed_at: None,
        };
        self.inner.storage.upsert_task(&rec)?;
        let snap = snapshot_of(&rec, &LiveData::default(), false);
        self.inner.tasks.lock().unwrap().insert(
            rec.id,
            Entry {
                record: Arc::new(Mutex::new(rec)),
                live: Arc::new(Mutex::new(LiveData {
                    max_connections: connections,
                    ..Default::default()
                })),
                running: None,
                name_locked,
                verify_existing: false,
            },
        );
        let _ = self.inner.events.send(EngineEvent::Added { task: snap.clone() });
        Inner::schedule(&self.inner);
        Ok(snap)
    }

    pub fn list(&self) -> Vec<TaskSnapshot> {
        let tasks = self.inner.tasks.lock().unwrap();
        let mut v: Vec<_> = tasks
            .values()
            .map(|e| {
                snapshot_of(
                    &e.record.lock().unwrap(),
                    &e.live.lock().unwrap(),
                    e.running.is_some(),
                )
            })
            .collect();
        v.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        v
    }

    pub fn get(&self, id: TaskId) -> Option<TaskSnapshot> {
        self.inner.snapshot(id)
    }

    pub fn pause(&self, id: TaskId) -> Result<(), EngineError> {
        let mut tasks = self.inner.tasks.lock().unwrap();
        let e = tasks.get_mut(&id).ok_or(EngineError::NotFound)?;
        if let Some(r) = &e.running {
            *r.reason.lock().unwrap() = StopReason::Pause;
            r.stop.cancel();
            return Ok(());
        }
        let status = e.record.lock().unwrap().status;
        if status == TaskStatus::Queued {
            drop(tasks);
            self.inner.set_status(id, TaskStatus::Paused, None);
            Ok(())
        } else if status == TaskStatus::Paused {
            Ok(())
        } else {
            Err(EngineError::InvalidState)
        }
    }

    /// Түр зогсоосон эсвэл алдаатай таталтыг үргэлжлүүлнэ.
    pub fn resume(&self, id: TaskId) -> Result<(), EngineError> {
        {
            let tasks = self.inner.tasks.lock().unwrap();
            let e = tasks.get(&id).ok_or(EngineError::NotFound)?;
            if e.running.is_some() {
                return Ok(());
            }
            let st = e.record.lock().unwrap().status;
            if !matches!(st, TaskStatus::Paused | TaskStatus::Failed | TaskStatus::Queued) {
                return Err(EngineError::InvalidState);
            }
        }
        self.inner.set_status(id, TaskStatus::Queued, None);
        Inner::schedule(&self.inner);
        Ok(())
    }

    pub fn retry(&self, id: TaskId) -> Result<(), EngineError> {
        self.resume(id)
    }

    pub fn cancel(&self, id: TaskId, delete_file: bool) -> Result<(), EngineError> {
        self.stop_with(id, StopReason::Cancel { delete_file })
    }

    /// Таталтыг жагсаалтаас (түүхээс) устгана.
    pub fn remove(&self, id: TaskId, delete_file: bool) -> Result<(), EngineError> {
        self.stop_with(id, StopReason::Remove { delete_file })
    }

    fn stop_with(&self, id: TaskId, reason: StopReason) -> Result<(), EngineError> {
        let tasks = self.inner.tasks.lock().unwrap();
        let e = tasks.get(&id).ok_or(EngineError::NotFound)?;
        if let Some(r) = &e.running {
            *r.reason.lock().unwrap() = reason;
            r.stop.cancel();
            return Ok(());
        }
        drop(tasks);
        Inner::finish_stop(&self.inner, id, reason);
        Ok(())
    }

    /// Програм хаагдахад: бүх идэвхтэй таталтыг зогсоож, progress-ийг диск рүү хадгална.
    /// Database дахь төлөв хэвээр үлдэх тул дараа нээхэд автоматаар үргэлжилнэ.
    pub async fn shutdown(&self) {
        self.inner
            .shutting_down
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let joins: Vec<_> = {
            let mut tasks = self.inner.tasks.lock().unwrap();
            tasks
                .values_mut()
                .filter_map(|e| e.running.take())
                .map(|r| {
                    *r.reason.lock().unwrap() = StopReason::Shutdown;
                    r.stop.cancel();
                    r.join
                })
                .collect()
        };
        for j in joins {
            let _ = j.await;
        }
    }

    /// Бүх таталт дуустал (эсвэл идэвхгүй болтол) хүлээнэ — тест, CLI-д.
    pub async fn wait_idle(&self) {
        loop {
            let busy = {
                let tasks = self.inner.tasks.lock().unwrap();
                tasks.values().any(|e| {
                    e.running.is_some() || e.record.lock().unwrap().status == TaskStatus::Queued
                })
            };
            if !busy {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

impl Inner {
    fn snapshot(&self, id: TaskId) -> Option<TaskSnapshot> {
        let tasks = self.tasks.lock().unwrap();
        let e = tasks.get(&id)?;
        let s = snapshot_of(
            &e.record.lock().unwrap(),
            &e.live.lock().unwrap(),
            e.running.is_some(),
        );
        Some(s)
    }

    fn set_status(&self, id: TaskId, status: TaskStatus, error: Option<String>) {
        let rec = {
            let tasks = self.tasks.lock().unwrap();
            let Some(e) = tasks.get(&id) else { return };
            let mut r = e.record.lock().unwrap();
            r.status = status;
            r.error = error;
            if status == TaskStatus::Completed {
                r.completed_at = Some(now_unix());
            }
            r.clone()
        };
        if let Err(e) = self.storage.upsert_task(&rec) {
            warn!("төлөв хадгалж чадсангүй: {e}");
        }
        if let Some(s) = self.snapshot(id) {
            let _ = self.events.send(EngineEvent::StatusChanged { task: s });
        }
    }

    /// Дараалалд байгаа таталтуудыг хязгаарын дагуу эхлүүлнэ.
    fn schedule(this: &Arc<Inner>) {
        if this.shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let max = this.settings.read().unwrap().max_concurrent_downloads as usize;
        let mut tasks = this.tasks.lock().unwrap();
        let running = tasks.values().filter(|e| e.running.is_some()).count();
        if running >= max {
            return;
        }
        let mut queued: Vec<(i64, TaskId)> = tasks
            .iter()
            .filter(|(_, e)| e.running.is_none() && e.record.lock().unwrap().status == TaskStatus::Queued)
            .map(|(id, e)| (e.record.lock().unwrap().created_at, *id))
            .collect();
        queued.sort();
        for (_, id) in queued.into_iter().take(max - running) {
            let e = tasks.get_mut(&id).unwrap();
            Self::start(this, id, e);
        }
    }

    fn start(this: &Arc<Inner>, id: TaskId, e: &mut Entry) {
        let settings = this.settings.read().unwrap().clone();
        let stop = CancellationToken::new();
        let reason = Arc::new(Mutex::new(StopReason::None));
        let weak: Weak<Inner> = Arc::downgrade(this);
        let notify: task::Notify = Arc::new(move |id, status_changed| {
            if let Some(inner) = weak.upgrade() {
                if let Some(s) = inner.snapshot(id) {
                    let ev = if status_changed {
                        EngineEvent::StatusChanged { task: s }
                    } else {
                        EngineEvent::Progress { task: s }
                    };
                    let _ = inner.events.send(ev);
                }
            }
        });
        let ctx = Arc::new(TaskContext {
            id,
            client: this.client.clone(),
            storage: this.storage.clone(),
            limiter: this.limiter.clone(),
            record: e.record.clone(),
            live: e.live.clone(),
            stop: stop.clone(),
            cfg: RunConfig {
                max_retries: settings.max_retries,
                verify_on_complete: settings.verify_on_complete,
                read_timeout: this.opts.client.read_timeout,
                checkpoint_interval: this.opts.checkpoint_interval,
                progress_interval: this.opts.progress_interval,
                verify_existing: e.verify_existing,
                name_locked: e.name_locked,
            },
            notify,
        });
        e.verify_existing = false;
        let inner = this.clone();
        let reason2 = reason.clone();
        let join = tokio::spawn(async move {
            let outcome = task::run(ctx).await;
            let reason = *reason2.lock().unwrap();
            Inner::on_finished(&inner, id, outcome, reason);
        });
        e.running = Some(Running { stop, reason, join });
    }

    fn on_finished(this: &Arc<Inner>, id: TaskId, outcome: Outcome, reason: StopReason) {
        {
            let mut tasks = this.tasks.lock().unwrap();
            if let Some(e) = tasks.get_mut(&id) {
                e.running = None;
            }
        }
        match (outcome, reason) {
            (_, StopReason::Shutdown) => {}
            (Outcome::Completed(path), _) => {
                info!("task {id} дууслаа: {}", path.display());
                this.set_status(id, TaskStatus::Completed, None);
            }
            (_, r @ (StopReason::Cancel { .. } | StopReason::Remove { .. })) => {
                Self::finish_stop(this, id, r)
            }
            (_, StopReason::Pause) => this.set_status(id, TaskStatus::Paused, None),
            (Outcome::Failed(msg), StopReason::None) => {
                warn!("task {id} алдаа: {msg}");
                this.set_status(id, TaskStatus::Failed, Some(msg));
            }
            (Outcome::Stopped, StopReason::None) => {
                this.set_status(id, TaskStatus::Paused, None);
            }
        }
        Self::schedule(this);
    }

    fn finish_stop(this: &Arc<Inner>, id: TaskId, reason: StopReason) {
        let rec = {
            let tasks = this.tasks.lock().unwrap();
            match tasks.get(&id) {
                Some(e) => e.record.lock().unwrap().clone(),
                None => return,
            }
        };
        let dir = PathBuf::from(&rec.save_dir);
        let part = task::part_path(&dir, id);
        match reason {
            StopReason::Cancel { delete_file } => {
                if rec.status != TaskStatus::Completed {
                    let _ = std::fs::remove_file(&part);
                    let _ = this.storage.clear_segments(id);
                    {
                        let tasks = this.tasks.lock().unwrap();
                        if let Some(e) = tasks.get(&id) {
                            e.record.lock().unwrap().downloaded = 0;
                            e.live.lock().unwrap().downloaded = 0;
                        }
                    }
                    this.set_status(id, TaskStatus::Cancelled, None);
                } else if delete_file {
                    remove_completed(&dir, &rec.file_name);
                }
            }
            StopReason::Remove { delete_file } => {
                let _ = std::fs::remove_file(&part);
                if delete_file && rec.status == TaskStatus::Completed {
                    remove_completed(&dir, &rec.file_name);
                }
                let _ = this.storage.delete_task(id);
                this.tasks.lock().unwrap().remove(&id);
                let _ = this.events.send(EngineEvent::Removed { task_id: id });
            }
            _ => {}
        }
    }
}

/// Дууссан файлыг устгана — зөвхөн хадгалах хавтас доторх, бидний үүсгэсэн нэртэй файл.
fn remove_completed(dir: &std::path::Path, name: &str) {
    let clean = sanitize::sanitize_file_name(name);
    let p = dir.join(&clean);
    if crate::file::is_inside(dir, &p) {
        let _ = std::fs::remove_file(p);
    }
}
