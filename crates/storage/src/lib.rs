//! SQLite-д суурилсан байнгын хадгалалт: таталтын түүх, хэсгүүдийн (segment) төлөв,
//! тохиргоо. Програм унтарсан ч progress алдагдахгүй.

use mda_common::{now_unix, SegmentRecord, Settings, TaskId, TaskRecord, TaskStatus};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use std::sync::Mutex;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("Өгөгдлийн сангийн алдаа: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Өгөгдөл буруу: {0}")]
    Corrupt(String),
}

pub type Result<T> = std::result::Result<T, StorageError>;

const SCHEMA_VERSION: i64 = 1;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS tasks (
    id              TEXT PRIMARY KEY,
    url             TEXT NOT NULL,
    final_url       TEXT,
    file_name       TEXT NOT NULL,
    save_dir        TEXT NOT NULL,
    total_size      INTEGER,
    downloaded      INTEGER NOT NULL DEFAULT 0,
    status          TEXT NOT NULL,
    connections     INTEGER NOT NULL,
    resumable       INTEGER NOT NULL DEFAULT 0,
    etag            TEXT,
    last_modified   TEXT,
    content_type    TEXT,
    expected_sha256 TEXT,
    actual_sha256   TEXT,
    error           TEXT,
    headers_json    TEXT NOT NULL DEFAULT '[]',
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    completed_at    INTEGER
);
CREATE INDEX IF NOT EXISTS idx_tasks_status ON tasks(status);
CREATE TABLE IF NOT EXISTS segments (
    task_id  TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    idx      INTEGER NOT NULL,
    start    INTEGER NOT NULL,
    end      INTEGER NOT NULL,
    written  INTEGER NOT NULL,
    crc32    INTEGER NOT NULL,
    PRIMARY KEY (task_id, idx)
);
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

pub struct Storage {
    conn: Mutex<Connection>,
}

impl Storage {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        if let Some(parent) = path.as_ref().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        // WAL: унших/бичих зэрэг явагдана; synchronous=NORMAL нь WAL-тай аюулгүй.
        let _: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        conn.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;")?;
        conn.execute_batch(SCHEMA)?;
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if v < SCHEMA_VERSION {
            conn.execute_batch(&format!("PRAGMA user_version={SCHEMA_VERSION}"))?;
        }
        Ok(Storage {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn upsert_task(&self, t: &TaskRecord) -> Result<()> {
        let headers = serde_json::to_string(&t.headers).unwrap_or_else(|_| "[]".into());
        self.conn().execute(
            r#"INSERT INTO tasks (id,url,final_url,file_name,save_dir,total_size,downloaded,status,
                connections,resumable,etag,last_modified,content_type,expected_sha256,actual_sha256,
                error,headers_json,created_at,updated_at,completed_at)
              VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)
              ON CONFLICT(id) DO UPDATE SET url=excluded.url, final_url=excluded.final_url,
                file_name=excluded.file_name, save_dir=excluded.save_dir, total_size=excluded.total_size,
                downloaded=excluded.downloaded, status=excluded.status, connections=excluded.connections,
                resumable=excluded.resumable, etag=excluded.etag, last_modified=excluded.last_modified,
                content_type=excluded.content_type, expected_sha256=excluded.expected_sha256,
                actual_sha256=excluded.actual_sha256, error=excluded.error,
                headers_json=excluded.headers_json, updated_at=excluded.updated_at,
                completed_at=excluded.completed_at"#,
            params![
                t.id.to_string(),
                t.url,
                t.final_url,
                t.file_name,
                t.save_dir,
                t.total_size.map(|v| v as i64),
                t.downloaded as i64,
                t.status.as_str(),
                t.connections,
                t.resumable,
                t.etag,
                t.last_modified,
                t.content_type,
                t.expected_sha256,
                t.actual_sha256,
                t.error,
                headers,
                t.created_at,
                now_unix(),
                t.completed_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_task(&self, id: TaskId) -> Result<Option<TaskRecord>> {
        let conn = self.conn();
        let mut st = conn.prepare("SELECT * FROM tasks WHERE id=?1")?;
        let r = st
            .query_row(params![id.to_string()], row_to_task)
            .optional()?;
        Ok(r)
    }

    /// Бүх таталт, шинэ нь эхэндээ.
    pub fn list_tasks(&self) -> Result<Vec<TaskRecord>> {
        let conn = self.conn();
        let mut st = conn.prepare("SELECT * FROM tasks ORDER BY created_at DESC, rowid DESC")?;
        let rows = st.query_map([], row_to_task)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn delete_task(&self, id: TaskId) -> Result<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM segments WHERE task_id=?1", params![id.to_string()])?;
        conn.execute("DELETE FROM tasks WHERE id=?1", params![id.to_string()])?;
        Ok(())
    }

    pub fn set_status(&self, id: TaskId, status: TaskStatus, error: Option<&str>) -> Result<()> {
        let completed = if status == TaskStatus::Completed {
            Some(now_unix())
        } else {
            None
        };
        self.conn().execute(
            "UPDATE tasks SET status=?2, error=?3, updated_at=?4, completed_at=COALESCE(?5, completed_at) WHERE id=?1",
            params![id.to_string(), status.as_str(), error, now_unix(), completed],
        )?;
        Ok(())
    }

    /// Хэсгүүдийн төлөв + нийт татсан хэмжээг нэг transaction-д хадгална (checkpoint).
    /// Дуудахаас өмнө өгөгдлийг диск рүү `sync` хийсэн байх ёстой.
    pub fn checkpoint(&self, id: TaskId, segments: &[SegmentRecord]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let tid = id.to_string();
        tx.execute("DELETE FROM segments WHERE task_id=?1", params![tid])?;
        {
            let mut st = tx.prepare(
                "INSERT INTO segments (task_id,idx,start,end,written,crc32) VALUES (?1,?2,?3,?4,?5,?6)",
            )?;
            for s in segments {
                st.execute(params![
                    tid,
                    s.index,
                    s.start as i64,
                    s.end as i64,
                    s.written as i64,
                    s.crc32 as i64
                ])?;
            }
        }
        let downloaded: u64 = segments.iter().map(|s| s.written).sum();
        tx.execute(
            "UPDATE tasks SET downloaded=?2, updated_at=?3 WHERE id=?1",
            params![tid, downloaded as i64, now_unix()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn load_segments(&self, id: TaskId) -> Result<Vec<SegmentRecord>> {
        let conn = self.conn();
        let mut st = conn.prepare(
            "SELECT idx,start,end,written,crc32 FROM segments WHERE task_id=?1 ORDER BY start",
        )?;
        let rows = st.query_map(params![id.to_string()], |r| {
            Ok(SegmentRecord {
                index: r.get::<_, i64>(0)? as u32,
                start: r.get::<_, i64>(1)? as u64,
                end: r.get::<_, i64>(2)? as u64,
                written: r.get::<_, i64>(3)? as u64,
                crc32: r.get::<_, i64>(4)? as u32,
            })
        })?;
        let segs = rows.collect::<std::result::Result<Vec<_>, _>>()?;
        for s in &segs {
            if s.end < s.start || s.written > s.end - s.start {
                return Err(StorageError::Corrupt(format!("segment {} буруу", s.index)));
            }
        }
        Ok(segs)
    }

    pub fn clear_segments(&self, id: TaskId) -> Result<()> {
        self.conn()
            .execute("DELETE FROM segments WHERE task_id=?1", params![id.to_string()])?;
        Ok(())
    }

    pub fn load_settings(&self) -> Result<Settings> {
        let conn = self.conn();
        let v: Option<String> = conn
            .query_row("SELECT value FROM settings WHERE key='app'", [], |r| r.get(0))
            .optional()?;
        Ok(v
            .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
            .unwrap_or_default()
            .normalized())
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        let json = serde_json::to_string(s).map_err(|e| StorageError::Corrupt(e.to_string()))?;
        self.conn().execute(
            "INSERT INTO settings (key,value) VALUES ('app',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![json],
        )?;
        Ok(())
    }
}

fn row_to_task(r: &rusqlite::Row<'_>) -> rusqlite::Result<TaskRecord> {
    let id: String = r.get("id")?;
    let status: String = r.get("status")?;
    let headers_json: String = r.get("headers_json")?;
    Ok(TaskRecord {
        id: TaskId::parse(&id).unwrap_or_default(),
        url: r.get("url")?,
        final_url: r.get("final_url")?,
        file_name: r.get("file_name")?,
        save_dir: r.get("save_dir")?,
        total_size: r.get::<_, Option<i64>>("total_size")?.map(|v| v as u64),
        downloaded: r.get::<_, i64>("downloaded")? as u64,
        status: TaskStatus::parse(&status).unwrap_or(TaskStatus::Failed),
        connections: r.get("connections")?,
        resumable: r.get("resumable")?,
        etag: r.get("etag")?,
        last_modified: r.get("last_modified")?,
        content_type: r.get("content_type")?,
        expected_sha256: r.get("expected_sha256")?,
        actual_sha256: r.get("actual_sha256")?,
        error: r.get("error")?,
        headers: serde_json::from_str(&headers_json).unwrap_or_default(),
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        completed_at: r.get("completed_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> TaskRecord {
        TaskRecord {
            id: TaskId::new(),
            url: "https://example.com/a.iso".into(),
            final_url: None,
            file_name: "a.iso".into(),
            save_dir: "/tmp".into(),
            total_size: Some(1000),
            downloaded: 0,
            status: TaskStatus::Queued,
            connections: 8,
            resumable: true,
            etag: Some("\"abc\"".into()),
            last_modified: None,
            content_type: None,
            expected_sha256: None,
            actual_sha256: None,
            error: None,
            headers: vec![("cookie".into(), "s=1".into())],
            created_at: now_unix(),
            updated_at: now_unix(),
            completed_at: None,
        }
    }

    #[test]
    fn task_roundtrip_and_checkpoint() {
        let s = Storage::open_in_memory().unwrap();
        let t = sample();
        s.upsert_task(&t).unwrap();
        let segs = vec![
            SegmentRecord { index: 0, start: 0, end: 500, written: 100, crc32: 7 },
            SegmentRecord { index: 1, start: 500, end: 1000, written: 50, crc32: 9 },
        ];
        s.checkpoint(t.id, &segs).unwrap();
        let got = s.get_task(t.id).unwrap().unwrap();
        assert_eq!(got.downloaded, 150);
        assert_eq!(got.headers, t.headers);
        assert_eq!(s.load_segments(t.id).unwrap(), segs);
        s.set_status(t.id, TaskStatus::Completed, None).unwrap();
        let got = s.get_task(t.id).unwrap().unwrap();
        assert_eq!(got.status, TaskStatus::Completed);
        assert!(got.completed_at.is_some());
        assert_eq!(s.list_tasks().unwrap().len(), 1);
        s.delete_task(t.id).unwrap();
        assert!(s.get_task(t.id).unwrap().is_none());
        assert!(s.load_segments(t.id).unwrap().is_empty());
    }

    #[test]
    fn settings_roundtrip() {
        let s = Storage::open_in_memory().unwrap();
        assert_eq!(s.load_settings().unwrap(), Settings::default());
        let mut st = Settings::default();
        st.default_connections = 16;
        st.speed_limit_bps = 1_000_000;
        s.save_settings(&st).unwrap();
        assert_eq!(s.load_settings().unwrap(), st);
    }

    #[test]
    fn persists_on_disk() {
        let dir = std::env::temp_dir().join(format!("mda-st-{}", TaskId::new()));
        let path = dir.join("db.sqlite");
        let t = sample();
        {
            let s = Storage::open(&path).unwrap();
            s.upsert_task(&t).unwrap();
        }
        let s = Storage::open(&path).unwrap();
        assert!(s.get_task(t.id).unwrap().is_some());
        drop(s);
        let _ = std::fs::remove_dir_all(dir);
    }
}
