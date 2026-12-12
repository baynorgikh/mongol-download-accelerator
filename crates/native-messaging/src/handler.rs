//! Протоколын хүсэлтийг engine-ийн үйлдэл рүү хөрвүүлнэ (IPC server-т ашиглана).

use mda_common::protocol::{codes, Outbound, Request, RequestBody, PROTOCOL_VERSION};
use mda_download_engine::{AddRequest, Engine, EngineError};
use serde_json::json;
use std::sync::Arc;

pub type OpenAppHook = Arc<dyn Fn() + Send + Sync>;

fn engine_err(id: &str, e: EngineError) -> Outbound {
    let code = match e {
        EngineError::InvalidUrl(_) => codes::INVALID_URL,
        EngineError::Invalid(_) | EngineError::InvalidState => codes::INVALID_REQUEST,
        EngineError::NotFound => codes::NOT_FOUND,
        EngineError::Storage(_) => codes::INTERNAL,
    };
    Outbound::err(id, code, e.to_string())
}

pub fn handle(engine: &Engine, req: Request, open_app: Option<&OpenAppHook>) -> Outbound {
    let id = req.id.clone();
    let unit = |r: Result<(), EngineError>| match r {
        Ok(()) => Outbound::ok(&id, json!({})),
        Err(e) => engine_err(&id, e),
    };
    match req.body {
        RequestBody::Hello { protocol_version, .. } => {
            if protocol_version != PROTOCOL_VERSION {
                return Outbound::err(
                    &id,
                    codes::UNSUPPORTED_VERSION,
                    format!(
                        "Протоколын хувилбар таарахгүй (extension: {protocol_version}, engine: {PROTOCOL_VERSION}). Шинэчилнэ үү."
                    ),
                );
            }
            Outbound::ok(
                &id,
                json!({ "protocol_version": PROTOCOL_VERSION, "engine_version": env!("CARGO_PKG_VERSION") }),
            )
        }
        RequestBody::Ping => Outbound::ok(&id, json!({ "pong": true })),
        RequestBody::AddDownload {
            url,
            file_name,
            referrer,
            mut headers,
            connections,
            sha256,
            ..
        } => {
            if let Some(r) = referrer.filter(|r| mda_common::sanitize::validate_url(r).is_ok()) {
                if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("referer")) {
                    headers.push(("referer".into(), r));
                }
            }
            match engine.add(AddRequest {
                url,
                file_name,
                headers,
                connections,
                sha256,
                save_dir: None, // аюулгүй байдал: extension хавтас сонгохгүй
                start_paused: false,
            }) {
                Ok(t) => Outbound::ok(&id, serde_json::to_value(t).unwrap()),
                Err(e) => engine_err(&id, e),
            }
        }
        RequestBody::Pause { task_id } => unit(engine.pause(task_id)),
        RequestBody::Resume { task_id } => unit(engine.resume(task_id)),
        RequestBody::Retry { task_id } => unit(engine.retry(task_id)),
        RequestBody::Cancel { task_id, delete_file } => unit(engine.cancel(task_id, delete_file)),
        RequestBody::List => Outbound::ok(&id, json!({ "tasks": engine.list() })),
        RequestBody::GetSettings => Outbound::ok(&id, serde_json::to_value(engine.settings()).unwrap()),
        RequestBody::OpenApp => {
            if let Some(h) = open_app {
                h();
            }
            Outbound::ok(&id, json!({}))
        }
    }
}
