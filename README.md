# Монгол Download Accelerator

Windows-д зориулсан, Монгол хэл дээрх мэргэжлийн download manager. Файлыг HTTP Range ашиглан
олон хэсэгт хувааж, олон холболтоор зэрэг татаж, диск рүү шууд бичиж, тасарсан таталтыг сэргээдэг.

> **Одоогийн төлөв:** Engine, Native Messaging host, Chrome extension, Tauri desktop app
> хэрэгжиж, тестлэгдсэн. Windows суулгагчийг GitHub Actions ("Windows build") үүсгэнэ.

**Суулгах:** [Windows](docs/installation/README.md) · [Chrome extension](docs/installation/chrome-extension.md)

## Бүрэлдэхүүн

```
apps/chrome-extension     Chrome MV3 extension (TS + React + Vite)        — Phase 7
apps/desktop-app          Tauri 2 desktop app (React + TS)                 — Phase 8
crates/common             Нийтлэг төрөл, JSON протокол, аюулгүй байдлын шалгалт
crates/network            HTTP client, probe, header parse, retry/backoff
crates/storage            SQLite: таталтын түүх, хэсгүүдийн төлөв, тохиргоо
crates/download-engine    Олон холболттой таталтын engine + mda-cli
crates/native-messaging   Chrome Native Messaging host                     — Phase 6
tests/fixtures            Range дэмждэг local test server
tests/integration         Integration тест
tests/performance         Benchmark (mda-bench)
docs/                     Архитектур, протокол, тест, суулгах заавар
```

## Engine-ийн боломжууд (хэрэгжсэн, тестлэгдсэн)

* HTTP Range / 206 Partial Content, Range дэмжихгүй бол 200 руу автоматаар шилжих
* 1, 2, 4, 8, 16, 32 холболт (анхны утга 8)
* Content-Length, Content-Disposition (UTF-8 нэр), ETag, Last-Modified, If-Range, redirect
* Dynamic scheduling (work stealing): удаан хэсгийг бусад холболт хувааж авна
* Adaptive concurrency: 429/503/403 үед холболтыг бууруулж, Retry-After-ийг хүндэтгэнэ
* Exponential backoff, timeout, тасарсан байрлалаас дахин татах, 416 / 5xx боловсруулалт
* RAM хязгаартай streaming (холболт бүр ≤256 KiB буфер), offset-оор нэг түр файл руу бичих
* Хэсэг бүрийн CRC32, бүтэн файлын SHA-256, хэмжээний шалгалт; баталгаажсаны дараа л эцсийн нэр
* Pause / Resume / Cancel, SQLite checkpoint (fsync-ийн дараа), програм дахин нээгдэхэд сэргээх
* Дискний сул зайн шалгалт, path traversal хамгаалалт, хурдны хязгаар, таталтын дараалал

Дэлгэрэнгүй: [docs/architecture](docs/architecture/README.md) · [протокол](docs/protocol/README.md) ·
[аюулгүй байдал](docs/architecture/security.md) · [тест](docs/testing/README.md) · [benchmark](docs/testing/benchmark-results.md)

## Хөгжүүлэх орчин

* Rust 1.85+ (`rustup`), Windows дээр MSVC Build Tools (C++)
* Node.js 20+, pnpm (extension, desktop app-д)

```bash
cargo build --release
cargo test --workspace
```

## Engine-ийг командын мөрөөс турших (Windows)

```powershell
cargo build --release -p mda-download-engine
.\target\release\mda-cli.exe https://example.com/file.iso -c 8 -o $HOME\Downloads
# Ctrl+C → progress хадгална; дараа нь:
.\target\release\mda-cli.exe --resume -o $HOME\Downloads
```

## Лиценз

MIT
