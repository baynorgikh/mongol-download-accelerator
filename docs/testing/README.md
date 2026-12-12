# Тест

## Ажиллуулах

```bash
cargo test --workspace                                   # бүх unit + integration тест (~15 s)
cargo test --release -p mda-tests --test engine -- --ignored --nocapture   # 1 GB, 10 GB
cargo build --release -p mda-tests
./target/release/mda-bench --size-mb 512                 # benchmark (1..32 холболт)
./target/release/mda-bench --size-mb 256 --per-conn-mbps 10
./target/release/mda-bench --url https://.../file.iso    # өөрийн сүлжээнд
./target/release/mda-test-server --size 1073741824 --port 8080   # гараар туршихад
```

## Local Test Server (`tests/fixtures`)

Бодит HTTP/1.1 сервер (axum): `Range`, `206`, `416`, `If-Range`, `ETag`, `Last-Modified`,
`Content-Disposition` (RFC 5987), 302 redirect. Агуулгыг offset-оос томьёогоор үүсгэдэг тул
10 GB файлыг ч диск, RAM зарцуулалгүй serve хийнэ, SHA-256 нь тодорхой.
Fault injection: холболт тасалгах, byte эвдэх, 5xx, 429/403 + холболтын хязгаар, нэг холболтын
хурдны хязгаар, Range-ийг гэнэт үл тоох, Content-Length-гүй хариу.

## Тестийн жагсаалт (`tests/integration/engine.rs`)

| # | Шаардлага | Тест | Төлөв |
|---|---|---|---|
| 1 | Нэг холболт | `t01_single_connection` | ✓ |
| 2 | 4 холболт (сервер дээр 4 зэрэг холболт ажигласан) | `t02_four_connections` | ✓ |
| 3 | 8 холболт | `t03_eight_connections` | ✓ |
| 4 | 16 холболт | `t04_sixteen_connections` | ✓ |
| 5 | Range дэмждэггүй сервер | `t05_no_range_support`, `t05b_server_starts_ignoring_range` | ✓ |
| 6 | HTTP 206 | `t06_http_206_used` | ✓ |
| 7 | HTTP 416 | `t07_http_416_handling`, `t07b_416_mid_download_reports_error` | ✓ |
| 8 | Network interruption | `t08_network_interruption` (12 холболт дунд нь тасарна) | ✓ |
| 9 | Pause/Resume (тасарсан байрлалаас) | `t09_pause_resume` | ✓ |
| 10 | Browser restart | `nm03_browser_restart_download_continues` + extension E2E (жинхэнэ Chrome хаагаад дахин нээх) | ✓ |
| 11 | Native Engine restart | `t11_engine_restart_recovery` | ✓ |
| 12 | 1 GB | `t12_one_gigabyte` (`--ignored`) | ✓ |
| 13 | 10 GB | `t13_ten_gigabytes` (`--ignored`) | ✓ |
| 14 | Chunk corruption | `t14a` (диск, restore), `t14b` (диск, эцсийн CRC), `t14c` (серверээс, SHA-256) | ✓ |
| 15 | SHA-256 | `t15_sha256_verification_ok`, `t14c` | ✓ |
| + | 429 + Retry-After, adaptive | `t16_http_429_adaptive_concurrency` | ✓ |
| + | 403 | `t17_http_403_reduces_connections` | ✓ |
| + | 5xx retry | `t18_http_5xx_retry` | ✓ |
| + | 404 | `t19_404_fails_fast` | ✓ |
| + | Redirect, Content-Disposition (Монгол нэр) | `t20_redirect_and_content_disposition` | ✓ |
| + | Path traversal | `t21_path_traversal_blocked` | ✓ |
| + | ETag өөрчлөлт | `t22_etag_change_detected` | ✓ |
| + | Cancel → түр файл устгах | `t23_cancel_cleans_temp_file` | ✓ |
| + | Хурдны хязгаар | `t24_speed_limit` | ✓ |
| + | Content-Length-гүй | `t25_unknown_length` | ✓ |
| + | Таталтын дараалал | `t26_queue_limits_concurrent_downloads` | ✓ |
| + | Resource limit (дуусаагүй таталт ≤1000) | `t27_unfinished_task_limit` | ✓ |
| + | Native messaging: event, validation, reconnect, app асаах, IPC токен | `nm01`–`nm06` | ✓ |

Benchmark: [benchmark-results.md](benchmark-results.md)
