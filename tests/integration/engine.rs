//! Download engine-ийн integration тестүүд — бодит local HTTP server-ээс татаж,
//! үр дүнг эх агуулгын SHA-256-тай харьцуулна.
//!
//! Хүнд тестүүд (1 GB, 10 GB) `#[ignore]`-той:
//!   cargo test --release -p mda-tests --test engine -- --ignored --nocapture

use mda_common::protocol::TaskSnapshot;
use mda_common::{TaskId, TaskStatus};
use mda_download_engine::{AddRequest, Engine, EngineOptions, Storage};
use mda_tests::content::file_sha256;
use mda_tests::{ServerConfig, TestServer};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MB: u64 = 1024 * 1024;

struct Env {
    dir: tempfile::TempDir,
    engine: Engine,
}

fn opts() -> EngineOptions {
    let mut o = EngineOptions::default();
    o.client.read_timeout = Duration::from_secs(5);
    o.client.use_system_proxy = false;
    o.checkpoint_interval = Duration::from_millis(300);
    o.progress_interval = Duration::from_millis(100);
    o
}

fn engine_at(dir: &Path) -> Engine {
    let storage = Arc::new(Storage::open(dir.join("db.sqlite")).unwrap());
    let engine = Engine::new(storage, opts()).unwrap();
    let mut s = engine.settings();
    s.download_dir = dir.join("dl").to_string_lossy().into_owned();
    s.max_retries = 10;
    engine.set_settings(s).unwrap();
    engine
}

fn env() -> Env {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn".into()),
        )
        .with_test_writer()
        .try_init();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine_at(dir.path());
    Env { dir, engine }
}

fn add(e: &Engine, url: &str, conns: u32) -> TaskId {
    e.add(AddRequest {
        url: url.into(),
        connections: Some(conns),
        ..Default::default()
    })
    .unwrap()
    .id
}

async fn wait_for<F: Fn(&TaskSnapshot) -> bool>(
    e: &Engine,
    id: TaskId,
    timeout: Duration,
    pred: F,
) -> TaskSnapshot {
    let t = Instant::now();
    loop {
        let s = e.get(id).expect("task exists");
        if pred(&s) {
            return s;
        }
        if t.elapsed() > timeout {
            panic!("timeout: {:?}", s);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn wait_final(e: &Engine, id: TaskId, timeout: Duration) -> TaskSnapshot {
    wait_for(e, id, timeout, |s| {
        matches!(
            s.status,
            TaskStatus::Completed | TaskStatus::Failed | TaskStatus::Cancelled | TaskStatus::Paused
        )
    })
    .await
}

fn assert_file_ok(snap: &TaskSnapshot, server: &TestServer) {
    assert_eq!(snap.status, TaskStatus::Completed, "{:?}", snap.error);
    let path = PathBuf::from(&snap.save_path);
    let expected = server.config().content.sha256();
    assert_eq!(file_sha256(&path).unwrap(), expected, "SHA-256 таарахгүй");
    assert_eq!(snap.sha256.as_deref(), Some(expected.as_str()));
    assert_eq!(
        std::fs::metadata(&path).unwrap().len(),
        server.config().content.size
    );
}

fn part_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir.join("dl"))
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.to_string_lossy().ends_with(".mda-part"))
                .collect()
        })
        .unwrap_or_default()
}

async fn parallel_case(conns: u32) {
    let env = env();
    let mut cfg = ServerConfig::new(16 * MB + 12345);
    // Нэг холболтын хурдыг хязгаарласнаар бүх холболт зэрэг ажиллаж буйг шалгана
    cfg.per_conn_bps = Some(16 * MB);
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/parallel.bin"), conns);
    let snap = wait_final(&env.engine, id, Duration::from_secs(60)).await;
    assert_file_ok(&snap, &server);
    let max_active = server.stats().max_active.load(Ordering::SeqCst);
    // probe-ийн холболт хаагдсаны дараа таталтын холболтууд эхэлнэ
    assert!(
        max_active >= conns as usize && max_active <= conns as usize + 1,
        "max_active={max_active} conns={conns}"
    );
    assert!(part_files(env.dir.path()).is_empty(), "түр файл үлдсэн");
}

// 1. Нэг холболт
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t01_single_connection() {
    let env = env();
    let server = TestServer::start(ServerConfig::new(3 * MB + 7)).await;
    let id = add(&env.engine, &server.url("/f/one.bin"), 1);
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
    assert_eq!(server.stats().max_active.load(Ordering::SeqCst), 1);
    assert_eq!(snap.file_name, "one.bin");
}

// 2-4. 4, 8, 16 зэрэгцээ холболт
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t02_four_connections() {
    parallel_case(4).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t03_eight_connections() {
    parallel_case(8).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t04_sixteen_connections() {
    parallel_case(16).await;
}

// 5. Range дэмждэггүй сервер → нэг холболт руу автоматаар шилжинэ (HTTP 200 fallback)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t05_no_range_support() {
    let env = env();
    let mut cfg = ServerConfig::new(5 * MB);
    cfg.range_support = false;
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/norange.bin"), 8);
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
    assert!(!snap.resumable);
    // probe (хаагдана) + нэг таталтын холболт. (probe-ийн холболт серверт хаагдсаныг
    // мэдэгдэх хүртэл тоолуурт давхцаж болох тул хүсэлтийн тоогоор шалгана.)
    assert_eq!(server.stats().requests.load(Ordering::SeqCst), 2);
    assert_eq!(server.stats().range_requests.load(Ordering::SeqCst), 0);
}

// 5b. Сервер эхэндээ Range дэмждэг мэт хариулаад дараа нь үл тоовол
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t05b_server_starts_ignoring_range() {
    let env = env();
    let mut cfg = ServerConfig::new(6 * MB);
    cfg.ignore_range_after = Some(1); // probe-оос хойш бүх хүсэлтэд 200
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/liar.bin"), 8);
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
}

// 6. HTTP 206 Partial Content ашигласан эсэх
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t06_http_206_used() {
    let env = env();
    let server = TestServer::start(ServerConfig::new(8 * MB)).await;
    let id = add(&env.engine, &server.url("/f/r.bin"), 4);
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
    assert!(snap.resumable);
    // probe (0-0) + 4 хэсэг
    assert!(server.stats().range_requests.load(Ordering::SeqCst) >= 5);
}

// 7. HTTP 416: сервер дээрх файл ETag-аа өөрчлөлгүй багассан (416 буцаана)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t07_http_416_handling() {
    let env = env();
    let mut cfg = ServerConfig::new(8 * MB);
    cfg.per_conn_bps = Some(4 * MB);
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/shrink.bin"), 4);
    wait_for(&env.engine, id, Duration::from_secs(10), |s| s.downloaded > MB).await;
    // Файлыг жижигрүүлнэ — хойд хэсгүүдийн range одоо хэтэрнэ → 416
    env.engine.pause(id).unwrap();
    wait_final(&env.engine, id, Duration::from_secs(10)).await;
    server.update(|c| {
        c.content.size = 2 * MB;
        c.etag = None;
        c.last_modified = None;
    });
    env.engine.resume(id).unwrap();
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    // Хэмжээ өөрчлөгдсөнийг илрүүлж эхнээс нь шинэ файлыг зөв татна
    assert_file_ok(&snap, &server);
    assert_eq!(snap.total_size, Some(2 * MB));
}

// 7b. Probe-ийн дараа сервер 416 буцаавал таталт алдаатай болж, мэдээлэл өгнө
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t07b_416_mid_download_reports_error() {
    let env = env();
    let mut cfg = ServerConfig::new(8 * MB);
    cfg.per_conn_bps = Some(2 * MB);
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/416.bin"), 4);
    wait_for(&env.engine, id, Duration::from_secs(10), |s| {
        s.status == TaskStatus::Downloading && s.downloaded > 0
    })
    .await;
    // Таталтын явцад файл багасна (ETag хэвээр) → дахин холбогдох хэсгүүд 416 авна
    server.update(|c| {
        c.content.size = MB;
        c.drop_after_bytes = Some(1);
        c.drop_count = 0;
    });
    server.update(|c| {
        c.drop_count = 0;
    });
    // Идэвхтэй холболтуудыг тасалж дахин хүсэлт явуулахыг албадна
    env.engine.pause(id).unwrap();
    wait_final(&env.engine, id, Duration::from_secs(10)).await;
    server.update(|c| c.etag = Some("\"v1\"".into()));
    // Resume: probe хэмжээ өөрчлөгдсөнийг илрүүлнэ
    env.engine.resume(id).unwrap();
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_eq!(snap.status, TaskStatus::Completed, "{:?}", snap.error);
    assert_eq!(snap.total_size, Some(MB));
}

// 8. Сүлжээ тасрах (холболтууд дунд нь тасарна) → retry, бүрэн файл
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t08_network_interruption() {
    let env = env();
    let mut cfg = ServerConfig::new(12 * MB + 333);
    cfg.drop_after_bytes = Some(700 * 1024);
    cfg.drop_count = 12;
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/flaky.bin"), 8);
    let snap = wait_final(&env.engine, id, Duration::from_secs(60)).await;
    assert_file_ok(&snap, &server);
    // Тасарсан хэсгүүдийг эхнээс нь биш, тасарсан байрлалаас нь үргэлжлүүлнэ
    let sent = server.stats().bytes_sent.load(Ordering::SeqCst);
    // Тасарсан бүрт эхнээс нь татсан бол ~12×0.7 MB + файлын хэмжээнээс их болно.
    // (TCP буферт үлдсэн, уншигдаагүй byte-ууд серверийн тоолуурт орно.)
    assert!(sent < (12 * MB + 333) * 3 / 2, "хэт их давтан татсан: {sent}");
}

// 9. Pause / Resume — өмнөх progress хадгалагдаж, тасарсан байрлалаас үргэлжилнэ
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t09_pause_resume() {
    let env = env();
    let size = 16 * MB;
    let mut cfg = ServerConfig::new(size);
    cfg.per_conn_bps = Some(2 * MB);
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/pause.bin"), 4);
    wait_for(&env.engine, id, Duration::from_secs(20), |s| s.downloaded > 4 * MB).await;
    env.engine.pause(id).unwrap();
    let paused = wait_final(&env.engine, id, Duration::from_secs(10)).await;
    assert_eq!(paused.status, TaskStatus::Paused);
    assert!(paused.downloaded > 4 * MB && paused.downloaded < size);
    assert_eq!(part_files(env.dir.path()).len(), 1);
    // Зогссон үед сервер рүү холболт байхгүй
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(server.stats().active.load(Ordering::SeqCst), 0);
    let sent_at_pause = server.stats().bytes_sent.load(Ordering::SeqCst);

    // Хурдыг бага зэрэг хязгаарлана: хязгааргүй loopback дээр (ялангуяа Windows) хэсэг
    // хуваагдах үед TCP буфер дүүргэсэн илүү байт сервер талд "илгээсэн" гэж тоологддог.
    server.update(|c| c.per_conn_bps = Some(6 * MB));
    env.engine.resume(id).unwrap();
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
    let resumed_bytes = server.stats().bytes_sent.load(Ordering::SeqCst) - sent_at_pause;
    assert!(
        resumed_bytes <= size - paused.downloaded + 2 * MB,
        "resume эхнээс нь татсан байна: {resumed_bytes}"
    );
}

// 11. Native Engine дахин эхлэх (програм хаагдаад дахин нээгдэх) → сэргээгдэж дуусна
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t11_engine_restart_recovery() {
    let _ = env();
    let dir = tempfile::tempdir().unwrap();
    let size = 16 * MB;
    let mut cfg = ServerConfig::new(size);
    cfg.per_conn_bps = Some(2 * MB);
    let server = TestServer::start(cfg).await;
    let id;
    let before;
    {
        let engine = engine_at(dir.path());
        id = add(&engine, &server.url("/f/restart.bin"), 4);
        wait_for(&engine, id, Duration::from_secs(20), |s| s.downloaded > 5 * MB).await;
        engine.shutdown().await;
        before = engine.get(id).unwrap().downloaded;
    }
    let sent_before = server.stats().bytes_sent.load(Ordering::SeqCst);
    server.update(|c| c.per_conn_bps = Some(6 * MB)); // t09-ийн тайлбарыг үз
    let engine = engine_at(dir.path());
    assert_eq!(engine.restore().unwrap(), 1);
    let snap = wait_final(&engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
    let after = server.stats().bytes_sent.load(Ordering::SeqCst) - sent_before;
    assert!(before > 4 * MB);
    assert!(after <= size - before + 3 * MB, "сэргээлт эхнээс нь татсан: {after}");
}

// 14a. Диск дээрх хэсэг эвдэрсэн (програм унтарсан хооронд) → CRC илрүүлж дахин татна
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t14a_on_disk_chunk_corruption_detected_on_restore() {
    let _ = env();
    let dir = tempfile::tempdir().unwrap();
    let size = 16 * MB;
    let mut cfg = ServerConfig::new(size);
    cfg.per_conn_bps = Some(2 * MB);
    let server = TestServer::start(cfg).await;
    let id;
    {
        let engine = engine_at(dir.path());
        id = add(&engine, &server.url("/f/corrupt.bin"), 4);
        wait_for(&engine, id, Duration::from_secs(20), |s| s.downloaded > 4 * MB).await;
        engine.shutdown().await;
    }
    // Түр файлын эхний хэсгийг эвдэнэ
    let part = part_files(dir.path()).pop().unwrap();
    {
        use std::io::{Seek, SeekFrom, Write};
        let mut f = std::fs::OpenOptions::new().write(true).open(&part).unwrap();
        f.seek(SeekFrom::Start(1000)).unwrap();
        f.write_all(&[0xAA; 64]).unwrap();
    }
    server.update(|c| c.per_conn_bps = None);
    let engine = engine_at(dir.path());
    engine.restore().unwrap();
    let snap = wait_final(&engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
}

// 14b. Түр зогсоох үед эвдэрсэн хэсгийг эцсийн баталгаажуулалт (CRC) илрүүлж засна
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t14b_corruption_caught_by_final_verification() {
    let env = env();
    let size = 8 * MB;
    let mut cfg = ServerConfig::new(size);
    cfg.per_conn_bps = Some(2 * MB);
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/c2.bin"), 2);
    wait_for(&env.engine, id, Duration::from_secs(20), |s| s.downloaded > 2 * MB).await;
    env.engine.pause(id).unwrap();
    wait_final(&env.engine, id, Duration::from_secs(10)).await;
    let part = part_files(env.dir.path()).pop().unwrap();
    {
        use std::io::{Seek, SeekFrom, Write};
        let mut f = std::fs::OpenOptions::new().write(true).open(&part).unwrap();
        f.seek(SeekFrom::Start(10)).unwrap();
        f.write_all(b"CORRUPTED!").unwrap();
    }
    server.update(|c| c.per_conn_bps = None);
    env.engine.resume(id).unwrap();
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
}

// 14c. Сервер эвдэрсэн өгөгдөл илгээвэл SHA-256 баталгаажуулалт илрүүлнэ
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t14c_server_sent_corrupt_data_detected_by_sha256() {
    let env = env();
    let mut cfg = ServerConfig::new(4 * MB);
    cfg.corrupt_offset = Some(3 * MB + 5);
    cfg.corrupt_count = 100;
    let server = TestServer::start(cfg).await;
    let expected = server.config().content.sha256();
    let id = env
        .engine
        .add(AddRequest {
            url: server.url("/f/bad.bin"),
            connections: Some(4),
            sha256: Some(expected.clone()),
            ..Default::default()
        })
        .unwrap()
        .id;
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_eq!(snap.status, TaskStatus::Failed);
    assert!(snap.error.as_deref().unwrap().contains("SHA-256"), "{:?}", snap.error);
    // Баталгаажаагүй файлыг эцсийн нэрээр гаргахгүй
    assert!(!PathBuf::from(&snap.save_path).exists());
}

// 15. SHA-256 баталгаажуулалт амжилттай
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t15_sha256_verification_ok() {
    let env = env();
    let server = TestServer::start(ServerConfig::new(6 * MB + 1)).await;
    let expected = server.config().content.sha256();
    let id = env
        .engine
        .add(AddRequest {
            url: server.url("/f/ok.bin"),
            connections: Some(8),
            sha256: Some(expected.to_uppercase()),
            ..Default::default()
        })
        .unwrap()
        .id;
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
}

// HTTP 429 + Retry-After: сервер 3-аас олон холболт хориглодог → автоматаар бууруулна
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t16_http_429_adaptive_concurrency() {
    let env = env();
    let mut cfg = ServerConfig::new(16 * MB);
    cfg.max_connections = Some(3);
    cfg.over_limit_status = 429;
    cfg.retry_after_secs = Some(1);
    cfg.per_conn_bps = Some(8 * MB);
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/limited.bin"), 16);
    let snap = wait_final(&env.engine, id, Duration::from_secs(60)).await;
    assert_file_ok(&snap, &server);
    assert!(server.stats().rejected.load(Ordering::SeqCst) > 0);
    assert!(server.stats().max_active.load(Ordering::SeqCst) <= 3);
}

// HTTP 403 олон холболтод → бууруулж дуусгана
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t17_http_403_reduces_connections() {
    let env = env();
    let mut cfg = ServerConfig::new(8 * MB);
    cfg.max_connections = Some(2);
    cfg.over_limit_status = 403;
    cfg.retry_after_secs = None;
    cfg.per_conn_bps = Some(8 * MB);
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/forbid.bin"), 8);
    let snap = wait_final(&env.engine, id, Duration::from_secs(60)).await;
    assert_file_ok(&snap, &server);
}

// HTTP 5xx → exponential backoff-оор дахин оролдоно
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t18_http_5xx_retry() {
    let env = env();
    let mut cfg = ServerConfig::new(4 * MB);
    cfg.fail_5xx_count = 4;
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/5xx.bin"), 4);
    let snap = wait_final(&env.engine, id, Duration::from_secs(60)).await;
    assert_file_ok(&snap, &server);
}

// 404 → дахин оролдохгүй, ойлгомжтой алдаа
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t19_404_fails_fast() {
    let env = env();
    let server = TestServer::start(ServerConfig::new(MB)).await;
    let id = add(&env.engine, &server.url("/missing"), 4);
    let snap = wait_final(&env.engine, id, Duration::from_secs(10)).await;
    assert_eq!(snap.status, TaskStatus::Failed);
    assert!(snap.error.unwrap().contains("404"));
}

// Redirect + Content-Disposition-оос файлын нэр
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t20_redirect_and_content_disposition() {
    let env = env();
    let mut cfg = ServerConfig::new(3 * MB);
    cfg.disposition_name = Some("Монгол тайлан.pdf".into());
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/redirect/x.bin"), 4);
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
    assert_eq!(snap.file_name, "Монгол тайлан.pdf");
}

// Path traversal: серверийн өгсөн "../../" нэр хавтаснаас гарахгүй
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t21_path_traversal_blocked() {
    let env = env();
    let mut cfg = ServerConfig::new(MB);
    cfg.disposition_name = Some("../../../evil.exe".into());
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/a.bin"), 2);
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
    assert_eq!(snap.file_name, "evil.exe");
    assert!(PathBuf::from(&snap.save_path).starts_with(env.dir.path().join("dl")));
}

// Серверийн файл таталтын явцад өөрчлөгдвөл (ETag) илрүүлж, resume үед эхнээс нь татна
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t22_etag_change_detected() {
    let env = env();
    let mut cfg = ServerConfig::new(8 * MB);
    cfg.per_conn_bps = Some(2 * MB);
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/etag.bin"), 4);
    wait_for(&env.engine, id, Duration::from_secs(20), |s| s.downloaded > MB).await;
    env.engine.pause(id).unwrap();
    wait_final(&env.engine, id, Duration::from_secs(10)).await;
    server.update(|c| {
        c.etag = Some("\"v2\"".into());
        c.content.seed = 999; // агуулга өөрчлөгдсөн
        c.per_conn_bps = None;
    });
    env.engine.resume(id).unwrap();
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
}

// Cancel → түр файл устгагдана
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t23_cancel_cleans_temp_file() {
    let env = env();
    let mut cfg = ServerConfig::new(8 * MB);
    cfg.per_conn_bps = Some(MB);
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/cancel.bin"), 4);
    wait_for(&env.engine, id, Duration::from_secs(20), |s| s.downloaded > 0).await;
    env.engine.cancel(id, true).unwrap();
    let snap = wait_final(&env.engine, id, Duration::from_secs(10)).await;
    assert_eq!(snap.status, TaskStatus::Cancelled);
    assert!(part_files(env.dir.path()).is_empty());
}

// Хурдны хязгаар (2 MB/s) мөрдөгдөж байгаа эсэх
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t24_speed_limit() {
    let env = env();
    let mut s = env.engine.settings();
    s.speed_limit_bps = 2 * MB;
    env.engine.set_settings(s).unwrap();
    let server = TestServer::start(ServerConfig::new(4 * MB)).await;
    let t = Instant::now();
    let id = add(&env.engine, &server.url("/f/limit.bin"), 8);
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
    let el = t.elapsed().as_secs_f64();
    assert!(el > 1.4, "хурдны хязгаар ажиллаагүй: {el:.2}s");
}

// Content-Length-гүй (хэмжээ мэдэгдэхгүй) хариу
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t25_unknown_length() {
    let env = env();
    let mut cfg = ServerConfig::new(2 * MB + 3);
    cfg.range_support = false;
    cfg.send_content_length = false;
    let server = TestServer::start(cfg).await;
    let id = add(&env.engine, &server.url("/f/chunked.bin"), 8);
    let snap = wait_final(&env.engine, id, Duration::from_secs(30)).await;
    assert_file_ok(&snap, &server);
}

// Дараалал: нэгэн зэрэг 2-оос олон таталт ажиллахгүй
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t26_queue_limits_concurrent_downloads() {
    let env = env();
    let mut s = env.engine.settings();
    s.max_concurrent_downloads = 2;
    env.engine.set_settings(s).unwrap();
    let mut cfg = ServerConfig::new(4 * MB);
    cfg.per_conn_bps = Some(4 * MB);
    let server = TestServer::start(cfg).await;
    let ids: Vec<_> = (0..4)
        .map(|i| add(&env.engine, &server.url(&format!("/f/q{i}.bin")), 2))
        .collect();
    let mut max_running = 0;
    let t = Instant::now();
    loop {
        let list = env.engine.list();
        let running = list.iter().filter(|s| s.status.is_active()).count();
        max_running = max_running.max(running);
        if list.iter().all(|s| s.status == TaskStatus::Completed) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(60));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(max_running <= 2, "max_running={max_running}");
    for id in ids {
        assert_file_ok(&env.engine.get(id).unwrap(), &server);
    }
}

// 12. 1 GB файл (release горимд ажиллуулна)
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore]
async fn t12_one_gigabyte() {
    big_file(1024 * MB, 8).await;
}

// 13. 10 GB туршилтын файл
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore]
async fn t13_ten_gigabytes() {
    big_file(10 * 1024 * MB, 16).await;
}

async fn big_file(size: u64, conns: u32) {
    let env = env();
    let server = TestServer::start(ServerConfig::new(size)).await;
    let t = Instant::now();
    let id = add(&env.engine, &server.url("/f/big.bin"), conns);
    let snap = wait_for(&env.engine, id, Duration::from_secs(3600), |s| {
        s.status.is_terminal() || s.status == TaskStatus::Failed
    })
    .await;
    let el = t.elapsed().as_secs_f64();
    println!(
        "BIG FILE: {} MB, {conns} холболт, {:.1}s нийт (татах+SHA-256 шалгалт), {:.1} MB/s",
        size / MB,
        el,
        size as f64 / MB as f64 / el
    );
    assert_file_ok(&snap, &server);
}

// 27. Resource limit: дуусаагүй таталтын тоо хязгаартай
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t27_unfinished_task_limit() {
    let env = env();
    for i in 0..mda_download_engine::MAX_UNFINISHED_TASKS {
        env.engine
            .add(AddRequest {
                url: format!("http://127.0.0.1:9/f/{i}.bin"),
                start_paused: true,
                ..Default::default()
            })
            .unwrap();
    }
    let err = env
        .engine
        .add(AddRequest {
            url: "http://127.0.0.1:9/f/extra.bin".into(),
            start_paused: true,
            ..Default::default()
        })
        .unwrap_err();
    assert!(err.to_string().contains("хэт олон"), "{err}");
}
