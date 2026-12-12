//! Chrome Extension ↔ Native Messaging Host ↔ Engine хоорондын JSON протокол.
//! Дэлгэрэнгүй: docs/protocol/README.md
//!
//! Extension → Host:  `{"id":"<req id>","type":"add_download", ...}`
//! Host → Extension:  `{"type":"response","id":"<req id>","ok":true,"result":{...}}`
//!                    `{"type":"response","id":"<req id>","ok":false,"error":{"code":"...","message":"..."}}`
//!                    `{"type":"event","event":{"kind":"progress", ...}}`

use crate::{TaskId, TaskStatus};
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;
/// Chrome-оос host руу ирэх мессежийн дээд хэмжээ (бид өөрсдөө 1 MiB-ээр хязгаарлана).
pub const MAX_INBOUND_MESSAGE: usize = 1024 * 1024;
/// Host-оос Chrome руу илгээх мессежийн дээд хэмжээ (Chrome-ийн хязгаар 1 MB).
pub const MAX_OUTBOUND_MESSAGE: usize = 1024 * 1024;

/// Extension-ээс ирэх хүсэлт.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Request {
    pub id: String,
    #[serde(flatten)]
    pub body: RequestBody,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum RequestBody {
    /// Холболт эхлэхэд илгээнэ.
    Hello {
        protocol_version: u32,
        #[serde(default)]
        extension_version: Option<String>,
    },
    Ping,
    /// Шинэ таталт нэмэх. Хадгалах хавтасыг extension сонгож чадахгүй (аюулгүй байдал):
    /// зөвхөн desktop app-ийн тохиргоонд байгаа хавтас ашиглагдана.
    AddDownload {
        url: String,
        #[serde(default)]
        file_name: Option<String>,
        #[serde(default)]
        referrer: Option<String>,
        #[serde(default)]
        headers: Vec<(String, String)>,
        #[serde(default)]
        connections: Option<u32>,
        #[serde(default)]
        sha256: Option<String>,
        #[serde(default)]
        file_size: Option<u64>,
    },
    Pause { task_id: TaskId },
    Resume { task_id: TaskId },
    Cancel {
        task_id: TaskId,
        #[serde(default)]
        delete_file: bool,
    },
    Retry { task_id: TaskId },
    List,
    GetSettings,
    /// Desktop app-ийн цонхыг нээх.
    OpenApp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
}

/// Host-оос гарах мессеж.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Outbound {
    Response {
        id: String,
        ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        result: Option<serde_json::Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<ErrorBody>,
    },
    Event { event: EngineEvent },
}

impl Outbound {
    pub fn ok(id: impl Into<String>, result: serde_json::Value) -> Self {
        Outbound::Response {
            id: id.into(),
            ok: true,
            result: Some(result),
            error: None,
        }
    }
    pub fn err(id: impl Into<String>, code: &str, message: impl Into<String>) -> Self {
        Outbound::Response {
            id: id.into(),
            ok: false,
            result: None,
            error: Some(ErrorBody {
                code: code.into(),
                message: message.into(),
            }),
        }
    }
}

/// UI-д харуулах таталтын агшин зуурын мэдээлэл.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskSnapshot {
    pub id: TaskId,
    pub url: String,
    pub file_name: String,
    pub save_path: String,
    pub content_type: Option<String>,
    pub total_size: Option<u64>,
    pub downloaded: u64,
    pub status: TaskStatus,
    /// Byte/сек, сүүлийн ~1 секундын
    pub speed_bps: u64,
    /// Byte/сек, эхэлснээс хойших дундаж (идэвхтэй хугацаагаар)
    pub avg_speed_bps: u64,
    pub eta_secs: Option<u64>,
    pub active_connections: u32,
    pub max_connections: u32,
    pub resumable: bool,
    pub error: Option<String>,
    pub sha256: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EngineEvent {
    Added { task: TaskSnapshot },
    Progress { task: TaskSnapshot },
    StatusChanged { task: TaskSnapshot },
    Removed { task_id: TaskId },
}

/// Алдааны кодууд.
pub mod codes {
    pub const INVALID_REQUEST: &str = "invalid_request";
    pub const INVALID_URL: &str = "invalid_url";
    pub const NOT_FOUND: &str = "not_found";
    pub const ENGINE_UNAVAILABLE: &str = "engine_unavailable";
    pub const INTERNAL: &str = "internal";
    pub const UNSUPPORTED_VERSION: &str = "unsupported_version";
    pub const TOO_LARGE: &str = "too_large";
}

/// JSON мессежийг parse хийж, бүтэц болон утгуудыг шалгана.
pub fn parse_request(raw: &[u8]) -> Result<Request, ErrorBody> {
    if raw.len() > MAX_INBOUND_MESSAGE {
        return Err(ErrorBody {
            code: codes::TOO_LARGE.into(),
            message: "Мессеж хэт том байна".into(),
        });
    }
    let req: Request = serde_json::from_slice(raw).map_err(|e| ErrorBody {
        code: codes::INVALID_REQUEST.into(),
        message: format!("Хүсэлтийн бүтэц буруу: {e}"),
    })?;
    validate_request(&req)?;
    Ok(req)
}

pub fn validate_request(req: &Request) -> Result<(), ErrorBody> {
    let bad = |m: &str| ErrorBody {
        code: codes::INVALID_REQUEST.into(),
        message: m.into(),
    };
    if req.id.is_empty() || req.id.len() > 128 {
        return Err(bad("Хүсэлтийн id буруу байна"));
    }
    if let RequestBody::AddDownload {
        url,
        file_name,
        headers,
        connections,
        sha256,
        referrer,
        ..
    } = &req.body
    {
        crate::sanitize::validate_url(url).map_err(|e| ErrorBody {
            code: codes::INVALID_URL.into(),
            message: e.message_mn().into(),
        })?;
        if let Some(r) = referrer {
            if r.len() > crate::sanitize::MAX_URL_LEN {
                return Err(bad("Referrer хэт урт байна"));
            }
        }
        if let Some(f) = file_name {
            if f.len() > 1024 {
                return Err(bad("Файлын нэр хэт урт байна"));
            }
        }
        if headers.len() > crate::sanitize::MAX_HEADERS {
            return Err(bad("Header хэт олон байна"));
        }
        if let Some(c) = connections {
            if !crate::ALLOWED_CONNECTIONS.contains(c) {
                return Err(bad("Холболтын тоо 1, 2, 4, 8, 16, 32-ын аль нэг байх ёстой"));
            }
        }
        if let Some(h) = sha256 {
            if h.len() != 64 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(bad("SHA-256 утга 64 тэмдэгттэй hex байх ёстой"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_add_download() {
        let raw = br#"{"id":"1","type":"add_download","url":"https://example.com/f.iso","connections":16}"#;
        let r = parse_request(raw).unwrap();
        match r.body {
            RequestBody::AddDownload { connections, .. } => assert_eq!(connections, Some(16)),
            _ => panic!(),
        }
    }

    #[test]
    fn rejects_bad() {
        assert!(parse_request(br#"{"id":"1","type":"add_download","url":"file:///c:/x"}"#).is_err());
        assert!(parse_request(br#"{"id":"1","type":"add_download","url":"https://a/b","connections":7}"#).is_err());
        assert!(parse_request(br#"{"id":"1","type":"nope"}"#).is_err());
        assert!(parse_request(br#"{"id":"","type":"ping"}"#).is_err());
        // Мэдэгдэхгүй талбар (жишээ нь save_dir) хориотой
        assert!(parse_request(br#"{"id":"1","type":"add_download","url":"https://a/b","save_dir":"C:\\Windows"}"#).is_err());
        assert!(parse_request(b"not json").is_err());
    }

    #[test]
    fn outbound_serialize() {
        let s = serde_json::to_string(&Outbound::err("5", codes::NOT_FOUND, "Олдсонгүй")).unwrap();
        assert!(s.contains(r#""type":"response""#) && s.contains(r#""ok":false"#));
    }
}
