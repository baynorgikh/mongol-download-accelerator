//! Бүх crate-ийн хооронд хуваалцдаг төрөл, тогтмол, тохиргоо.
//! Shared types used by the engine, storage, native messaging host and desktop app.

pub mod protocol;
pub mod sanitize;

use serde::{Deserialize, Serialize};
use std::fmt;

/// Зөвшөөрөгдсөн холболтын тоонууд (allowed connection counts).
pub const ALLOWED_CONNECTIONS: [u32; 6] = [1, 2, 4, 8, 16, 32];
/// Анхны холболтын тоо (default connections per download).
pub const DEFAULT_CONNECTIONS: u32 = 8;

/// Таталт бүрийн давтагдашгүй ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TaskId(pub uuid::Uuid);

impl TaskId {
    pub fn new() -> Self {
        TaskId(uuid::Uuid::new_v4())
    }
    pub fn parse(s: &str) -> Option<Self> {
        uuid::Uuid::parse_str(s).ok().map(TaskId)
    }
}

impl Default for TaskId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Таталтын төлөв (download status).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// Дараалалд хүлээж байна
    Queued,
    /// Серверийг шалгаж байна
    Probing,
    /// Татаж байна
    Downloading,
    /// Баталгаажуулж байна (checksum)
    Verifying,
    /// Түр зогсоосон
    Paused,
    /// Дууссан
    Completed,
    /// Алдаатай
    Failed,
    /// Цуцалсан
    Cancelled,
}

impl TaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskStatus::Queued => "queued",
            TaskStatus::Probing => "probing",
            TaskStatus::Downloading => "downloading",
            TaskStatus::Verifying => "verifying",
            TaskStatus::Paused => "paused",
            TaskStatus::Completed => "completed",
            TaskStatus::Failed => "failed",
            TaskStatus::Cancelled => "cancelled",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "queued" => TaskStatus::Queued,
            "probing" => TaskStatus::Probing,
            "downloading" => TaskStatus::Downloading,
            "verifying" => TaskStatus::Verifying,
            "paused" => TaskStatus::Paused,
            "completed" => TaskStatus::Completed,
            "failed" => TaskStatus::Failed,
            "cancelled" => TaskStatus::Cancelled,
            _ => return None,
        })
    }
    /// Идэвхтэй (ажиллаж буй) төлөв мөн эсэх.
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            TaskStatus::Probing | TaskStatus::Downloading | TaskStatus::Verifying
        )
    }
    pub fn is_terminal(&self) -> bool {
        matches!(self, TaskStatus::Completed | TaskStatus::Cancelled)
    }
}

/// Монгол хэл дээрх төлөвийн нэр.
pub fn status_label_mn(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Queued => "Дараалалд",
        TaskStatus::Probing => "Шалгаж байна",
        TaskStatus::Downloading => "Татаж байна",
        TaskStatus::Verifying => "Баталгаажуулж байна",
        TaskStatus::Paused => "Түр зогсоосон",
        TaskStatus::Completed => "Дууссан",
        TaskStatus::Failed => "Алдаатай",
        TaskStatus::Cancelled => "Цуцалсан",
    }
}

/// Нэг byte range хэсэг (segment). `end` нь exclusive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentRecord {
    pub index: u32,
    pub start: u64,
    pub end: u64,
    /// Диск рүү баталгаатай бичигдсэн byte-ийн тоо (start-аас эхлэн).
    pub written: u64,
    /// `start..start+written` хэсгийн CRC32 checksum.
    pub crc32: u32,
}

impl SegmentRecord {
    pub fn len(&self) -> u64 {
        self.end - self.start
    }
    pub fn is_empty(&self) -> bool {
        self.end == self.start
    }
    pub fn remaining(&self) -> u64 {
        self.len().saturating_sub(self.written)
    }
    pub fn is_done(&self) -> bool {
        self.written >= self.len()
    }
}

/// Таталтын бүрэн мэдээлэл (database-д хадгалагдана).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaskRecord {
    pub id: TaskId,
    pub url: String,
    /// Redirect-ийн дараах эцсийн URL.
    pub final_url: Option<String>,
    pub file_name: String,
    pub save_dir: String,
    pub total_size: Option<u64>,
    pub downloaded: u64,
    pub status: TaskStatus,
    pub connections: u32,
    pub resumable: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub content_type: Option<String>,
    pub expected_sha256: Option<String>,
    pub actual_sha256: Option<String>,
    pub error: Option<String>,
    /// Нэмэлт HTTP header (cookie, referer г.м.). Логт хэзээ ч бичихгүй.
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    pub created_at: i64,
    pub updated_at: i64,
    pub completed_at: Option<i64>,
}

/// Хэрэглэгчийн тохиргоо.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub default_connections: u32,
    pub max_concurrent_downloads: u32,
    /// Byte/сек, 0 = хязгааргүй
    pub speed_limit_bps: u64,
    pub download_dir: String,
    pub auto_resume: bool,
    pub max_retries: u32,
    pub auto_start: bool,
    pub chrome_integration: bool,
    pub notifications: bool,
    /// "dark" | "light" | "system"
    pub theme: String,
    /// "mn" | "en"
    pub language: String,
    /// Дууссаны дараа бүтэн файлыг шалгах (CRC + SHA-256)
    pub verify_on_complete: bool,
    pub launch_on_startup: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            default_connections: DEFAULT_CONNECTIONS,
            max_concurrent_downloads: 3,
            speed_limit_bps: 0,
            download_dir: default_download_dir(),
            auto_resume: true,
            max_retries: 8,
            auto_start: true,
            chrome_integration: true,
            notifications: true,
            theme: "dark".into(),
            language: "mn".into(),
            verify_on_complete: true,
            launch_on_startup: false,
        }
    }
}

impl Settings {
    /// Утгуудыг зөвшөөрөгдсөн хязгаарт оруулна.
    pub fn normalized(mut self) -> Self {
        self.default_connections = normalize_connections(self.default_connections);
        self.max_concurrent_downloads = self.max_concurrent_downloads.clamp(1, 16);
        self.max_retries = self.max_retries.min(50);
        if self.theme != "light" && self.theme != "system" {
            self.theme = "dark".into();
        }
        if self.language != "en" {
            self.language = "mn".into();
        }
        self
    }
}

/// Холболтын тоог хамгийн ойрын зөвшөөрөгдсөн утга руу бууруулна.
pub fn normalize_connections(n: u32) -> u32 {
    let mut best = 1;
    for c in ALLOWED_CONNECTIONS {
        if c <= n {
            best = c;
        }
    }
    best
}

fn default_download_dir() -> String {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".into());
    let p = std::path::Path::new(&home).join("Downloads");
    p.to_string_lossy().into_owned()
}

/// Одоогийн UNIX цаг (секунд).
pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Хүний уншихад ойлгомжтой хэмжээ (KB/MB/GB).
pub fn format_bytes(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{} {}", b, UNITS[0])
    } else {
        format!("{:.1} {}", v, UNITS[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connections_normalize() {
        assert_eq!(normalize_connections(0), 1);
        assert_eq!(normalize_connections(3), 2);
        assert_eq!(normalize_connections(8), 8);
        assert_eq!(normalize_connections(100), 32);
    }
    #[test]
    fn status_roundtrip() {
        for s in [
            TaskStatus::Queued,
            TaskStatus::Downloading,
            TaskStatus::Paused,
            TaskStatus::Completed,
            TaskStatus::Failed,
        ] {
            assert_eq!(TaskStatus::parse(s.as_str()), Some(s));
        }
    }
    #[test]
    fn bytes_fmt() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(10 * 1024 * 1024 * 1024), "10.0 GB");
    }
}

/// Програмын өгөгдлийн хавтас (database, IPC тохиргоо, лог).
/// Windows: `%LOCALAPPDATA%\MongolDownloadAccelerator`. `MDA_DATA_DIR` орчны хувьсагчаар өөрчилж болно.
pub fn data_dir() -> std::path::PathBuf {
    if let Ok(d) = std::env::var("MDA_DATA_DIR") {
        return d.into();
    }
    if cfg!(windows) {
        if let Ok(d) = std::env::var("LOCALAPPDATA") {
            return std::path::Path::new(&d).join("MongolDownloadAccelerator");
        }
    }
    if let Ok(d) = std::env::var("XDG_DATA_HOME") {
        return std::path::Path::new(&d).join("mongol-download-accelerator");
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    std::path::Path::new(&home).join(".local/share/mongol-download-accelerator")
}

/// Native messaging host-ийн нэр (Chrome manifest).
pub const NATIVE_HOST_NAME: &str = "com.mongol.download_accelerator";

/// Extension-ий тогтмол ID (manifest.json-ийн `key`-ээс гаралтай).
pub const DEFAULT_EXTENSION_ID: &str = "dkapmkafafhnombedlcknebkdecjnhai";
