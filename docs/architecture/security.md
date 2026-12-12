# Аюулгүй байдал

Шаардлага бүр кодын хаана хэрэгжиж, ямар тестээр шалгагдсаныг доор жагсаав.

| Шаардлага | Хэрэгжилт | Тест |
|---|---|---|
| Native host зөвхөн зөвшөөрөгдсөн Extension ID-тай | Chrome manifest-ийн `allowed_origins` + host өөрөө `host_config.json`-ийн жагсаалттай дахин тулгана (`mda-native-host.rs`) | `install::tests::ext_id` |
| Message payload бүрийг шалгах | `deny_unknown_fields`, төрөл/урт/утгын шалгалт (`protocol.rs::validate_request`), 1 MiB frame хязгаар | nm02 |
| URL validation | Зөвхөн `http`/`https`, host заавал, хэт урт URL татгалзана (`sanitize::validate_url`) | nm02, unit |
| HTTPS тэргүүлэх | TLS: Windows дээр SChannel (native-tls), бусад дээр rustls; redirect 10-аас ихгүй | t20 |
| Cookie/authorization логт бичихгүй | Header-ийг `sensitive` гэж тэмдэглэнэ; лог дээр URL-ийн query/userinfo-г нууна (`redact_url`); DB-д header хадгалахгүй | unit |
| Зөвшөөрөлгүй файл уншихгүй / arbitrary file access хориглох | Extension-ээс ирсэн хүсэлтэд `save_dir` үргэлж хоосон (зөвхөн тохиргооны хавтас); "Нээх" зөвхөн engine-ийн мэддэг, дууссан таталтын файлд | — |
| Path traversal | Файлын нэрийг цэвэрлэнэ (`..`, `/`, `\`, Windows-ийн нөөц нэр, хяналтын тэмдэгт); эцсийн зам хавтас дотор байгааг шалгана (`is_inside`) | t21 |
| Хамгийн бага permission | `cookies` болон сайтын эрх нь *optional*, хэрэгтэй үед л асууна | — |
| Temp file cleanup | Cancel/устгах үед `.mda-part` устгана; эвдэрсэн хэсгийг CRC-ээр илрүүлнэ | t23, t14a |
| Resource limits | Холболт ≤32, зэрэг таталт (дараалал), дуусаагүй таталт ≤1000, IPC клиент ≤64, мөр ≤1 MiB, Retry-After ≤600 с, холболт бүрийн буфер 256 KiB | t26, t27 |
| Local IPC хамгаалалт | Зөвхөн 127.0.0.1, 256-бит санамсаргүй токен (constant-time харьцуулалт), 5 с-д нэвтрэхгүй бол таслана | nm06 |
| Safe shutdown | Shutdown үед бүх холболтыг зогсоож, fsync → SQLite checkpoint хийгээд гарна | t11, nm04 |
| Хэрэглэгчийн зөвшөөрөлгүй таталтыг өөрчлөхгүй | Chrome таталт барих анхдагч горим "Асуух" | extension тест, E2E |
| DRM/paywall тойрохгүй | Зөвхөн хэрэглэгчийн хөтчид аль хэдийн олгогдсон хандалтаар энгийн HTTP татна; DRM/шифрлэлт задлах код байхгүй | — |
