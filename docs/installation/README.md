# Windows дээр суулгах заавар

## 1. Суулгагч татах

GitHub дээрх **Actions → "Windows build"** workflow-ийн хамгийн сүүлийн амжилттай ажиллалтаас
`mongol-download-accelerator-windows` artifact-ийг татна (tag хийсэн үед **Releases** хэсэгт гарна).
Дотор нь:

| Файл | Зориулалт |
|---|---|
| `Mongol Download Accelerator_<хувилбар>_x64-setup.exe` | NSIS суулгагч (зөвлөж байна, админ эрх шаардахгүй) |
| `Mongol Download Accelerator_<хувилбар>_x64_en-US.msi` | MSI суулгагч (байгууллагын тараалтад) |
| `mongol-download-accelerator-extension-<хувилбар>.zip` | Chrome extension |
| `mda-native-host.exe`, `mda-cli.exe` | Тусдаа хэрэгслүүд (суулгагч дотор аль хэдийн багтсан) |

## 2. Суулгах

1. `..._x64-setup.exe`-г ажиллуулна. Хэрэглэгчийн хавтас руу (`%LOCALAPPDATA%\Programs\...`) суулгана.
2. Суулгагч дуусахдаа Chrome / Edge-д native messaging host-ийг автоматаар бүртгэнэ
   (`HKCU\Software\Google\Chrome\NativeMessagingHosts\com.mongol.download_accelerator`).
   MSI ашигласан бол програм анх нээгдэх үед мөн адил бүртгэнэ.
3. Windows SmartScreen "Unknown publisher" гэж анхааруулж болно: суулгагч код-гарын үсэггүй
   (code signing certificate байхгүй) тул ингэж харагдана. **More info → Run anyway**.
4. Microsoft Edge WebView2 Runtime Windows 10/11 дээр ихэвчлэн суусан байдаг; байхгүй бол
   суулгагч өөрөө татаж суулгана.

## 3. Chrome extension суулгах

[chrome-extension.md](chrome-extension.md)-г үзнэ үү.

## 4. Өгөгдөл хадгалах байршил

| Зүйл | Байршил |
|---|---|
| Таталтын түүх, тохиргоо (SQLite) | `%LOCALAPPDATA%\MongolDownloadAccelerator\mda.sqlite` |
| Native host лог (cookie/нууц үг бичигдэхгүй) | `%LOCALAPPDATA%\MongolDownloadAccelerator\logs\` |
| Engine-ийн IPC токен | `%LOCALAPPDATA%\MongolDownloadAccelerator\ipc.json` |
| Анхдагч татах хавтас | `%USERPROFILE%\Downloads` (Тохиргоо хэсгээс солино) |

Татаж байх үед файл `.<id>.mda-part` нэртэй түр файлд бичигдэнэ; бүрэн баталгаажсаны
(CRC32, хэмжээ, сонгосон бол SHA-256) дараа л жинхэнэ нэрээ авна.

## 5. Устгах

**Settings → Apps → Mongol Download Accelerator → Uninstall**. Устгагч native host-ийн бүртгэлийг
арилгана. Түүх/тохиргоог мөн устгах бол `%LOCALAPPDATA%\MongolDownloadAccelerator` хавтсыг гараар устгана.

## 6. Эх кодоос build хийх (Windows)

```powershell
# Шаардлага: Rust (MSVC), Visual Studio Build Tools (C++), Node.js 20+, pnpm
pnpm install
cargo build --release -p mda-native-messaging --bin mda-native-host
New-Item -ItemType Directory -Force apps\desktop-app\src-tauri\binaries
Copy-Item target\release\mda-native-host.exe apps\desktop-app\src-tauri\binaries\mda-native-host-x86_64-pc-windows-msvc.exe
pnpm --filter chrome-extension build
pnpm --filter desktop-app tauri build
# Үр дүн: target\release\bundle\nsis\*.exe, target\release\bundle\msi\*.msi
```

## 7. Асуудал шийдэх

* **Extension "Програм холбогдоогүй" гэж байвал:** desktop app-ийг нэг удаа нээнэ (бүртгэлийг
  шинэчилнэ). Эсвэл: `"%LOCALAPPDATA%\Programs\Mongol Download Accelerator\mda-native-host.exe" --install`
* **Өөр extension ID ашиглаж байгаа бол** (жишээ нь өөрийн key-гүйгээр unpacked ачаалсан):
  `mda-native-host.exe --install <extension-id>` — зөвхөн энд заасан ID-тай extension холбогдоно.
* Логийг `%LOCALAPPDATA%\MongolDownloadAccelerator\logs\native-host.log`-оос харна.
