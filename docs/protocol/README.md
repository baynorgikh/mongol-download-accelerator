# Native Messaging JSON протокол (v1)

Chrome Native Messaging: мессеж бүр `uint32` (native byte order) урт + UTF-8 JSON.
Host → Chrome мессеж ≤ 1 MB, Chrome → host мессежийг бид 1 MiB-ээр хязгаарлана.
Төрлүүд: `crates/common/src/protocol.rs`.

## Хүсэлт (Extension → Host)

```json
{ "id": "req-42", "type": "add_download",
  "url": "https://example.com/file.iso",
  "file_name": "file.iso", "referrer": "https://example.com/",
  "headers": [["cookie", "session=..."]],
  "connections": 8, "sha256": null, "file_size": 123456 }
```

| `type` | Талбарууд | Үр дүн |
|---|---|---|
| `hello` | `protocol_version`, `extension_version?` | `{ protocol_version, engine_version }` |
| `ping` | — | `{ pong: true }` |
| `add_download` | дээрх | `TaskSnapshot` |
| `pause` / `resume` / `retry` | `task_id` | `{}` |
| `cancel` | `task_id`, `delete_file?` | `{}` |
| `list` | — | `{ tasks: TaskSnapshot[] }` |
| `get_settings` | — | `Settings` |
| `open_app` | — | `{}` |

Шалгалт (хоёр талд): мэдэгдэхгүй `type` эсвэл талбар (`deny_unknown_fields`) → `invalid_request`;
`id` 1–128 тэмдэгт; URL зөвхөн `http`/`https`, ≤8192, URL дотор нууц үг хориотой;
`connections` ∈ {1,2,4,8,16,32}; `sha256` 64 hex; header зөвхөн whitelist
(`cookie, referer, user-agent, authorization, accept, accept-language, origin`), CR/LF хориотой.
**Хадгалах хавтасыг extension тодорхойлж чадахгүй** — зөвхөн desktop app-ийн тохиргоо.

## Хариу ба event (Host → Extension)

```json
{ "type": "response", "id": "req-42", "ok": true, "result": { ... } }
{ "type": "response", "id": "req-43", "ok": false,
  "error": { "code": "invalid_url", "message": "Зөвхөн HTTP болон HTTPS холбоос дэмжигдэнэ" } }
{ "type": "event", "event": { "kind": "progress", "task": { ...TaskSnapshot } } }
```

`event.kind`: `added`, `progress` (≈500 ms тутам), `status_changed`, `removed`.

Алдааны код: `invalid_request`, `invalid_url`, `not_found`, `engine_unavailable`, `internal`,
`unsupported_version`, `too_large`.

## TaskSnapshot

```json
{ "id": "uuid", "url": "...", "file_name": "file.iso", "save_path": "C:\\Users\\...\\file.iso",
  "content_type": "application/octet-stream", "total_size": 10737418240, "downloaded": 4509715660,
  "status": "downloading", "speed_bps": 89548390, "avg_speed_bps": 76336947, "eta_secs": 78,
  "active_connections": 8, "max_connections": 16, "resumable": true, "error": null,
  "sha256": null, "created_at": 1765500000, "completed_at": null }
```

`status`: `queued | probing | downloading | verifying | paused | completed | failed | cancelled`.
Бүх хурд, хэмжээ нь бодит таталтын өгөгдлөөс тооцогдоно.
