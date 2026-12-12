//! Chrome Native Messaging host ба engine-ийн local IPC.
//!
//! ```text
//! Chrome ⇄ (stdio, u32 урт + JSON) ⇄ mda-native-host ⇄ (127.0.0.1 TCP + token, NDJSON) ⇄ Engine (desktop app)
//! ```
//! Host нь зөвхөн дамжуулагч: Chrome хаагдахад host процесс дуусна, engine таталтаа үргэлжлүүлнэ.

pub mod bridge;
pub mod framing;
pub mod handler;
pub mod install;
pub mod ipc;

/// Зөвшөөрөгдсөн extension origin-ууд (`chrome-extension://<id>/`).
/// Суулгах үед `allowed_origins.json`-д бичигдэнэ; host эхлэхдээ шалгана.
pub fn is_allowed_origin(origin: &str, allowed: &[String]) -> bool {
    let o = origin.trim_end_matches('/');
    allowed.iter().any(|a| a.trim_end_matches('/') == o)
}
