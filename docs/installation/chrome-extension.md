# Chrome extension суулгах заавар

Extension-ийн ID тогтмол: **`dkapmkafafhnombedlcknebkdecjnhai`** (manifest-ийн `key`-ээр тогтоосон).
Native host зөвхөн энэ ID-тай extension-тэй холбогдоно.

## Суулгах (Developer mode)

1. `mongol-download-accelerator-extension-<хувилбар>.zip`-ийг задална (жишээ нь `C:\MDA\extension`).
   Эсвэл эх кодоос: `pnpm --filter chrome-extension build` → `apps/chrome-extension/dist`.
2. Chrome-д `chrome://extensions` нээнэ → баруун дээд буланд **Developer mode**-г асаана.
3. **Load unpacked** → задалсан хавтсыг сонгоно.
4. ID нь `dkapmkafafhnombedlcknebkdecjnhai` байгааг шалгана.
5. Toolbar дээрх extension-ийн дүрс дээр дарахад "Холбогдсон" гэж харагдвал бэлэн.
   Desktop app нээгдээгүй бол extension автоматаар асаана.

Edge: `edge://extensions` → **Developer mode** → **Load unpacked** (алхам адил).

> Chrome Web Store-д нийтлээгүй тул Developer mode шаардлагатай. Chrome эхлэх бүрт
> "Disable developer mode extensions" гэж санал болговол **Cancel** дарна.

## Ашиглах

* **Холбоос дээр баруун товч → "Хурдасгаж татах"** — тухайн файлыг олон холболтоор татна.
* **Popup** — URL оруулж татах, идэвхтэй таталтуудын хурд/явц, Pause/Resume/Cancel.
* **Dashboard** — бүх таталт 8 цэсээр (Нүүр хуудас, Бүх таталт, Татаж байна, Дууссан,
  Түр зогсоосон, Алдаатай, Таталтын дараалал, Тохиргоо).
* **Chrome-ийн таталтыг барих** — анхдагчаар "Асуух": Chrome файл татаж эхлэхэд хүлээн авах эсэхийг
  асууна. Тохиргооноос "Үргэлж" / "Хэзээ ч үгүй", файлын төрөл ба хамгийн бага хэмжээг сонгоно.
  Таны зөвшөөрөлгүйгээр таталтыг хүчээр шилжүүлэхгүй.

## Зөвшөөрлүүд (permissions)

| Permission | Яагаад |
|---|---|
| `nativeMessaging` | Windows engine-тэй холбогдох |
| `contextMenus` | "Хурдасгаж татах" цэс |
| `downloads` | Таны зөвшөөрснөөр Chrome-ийн таталтыг engine руу шилжүүлэх |
| `storage` | Extension-ийн тохиргоо |
| `cookies` + сайтын эрх (*optional*) | Нэвтрэх шаардлагатай сайтаас татахад л асууж авна |

Cookie болон authorization мэдээлэл зөвхөн тухайн таталтын хүсэлтэд дамжих ба лог, түүхэнд
бичигдэхгүй. DRM, paywall, сайтын хандалтын хязгаарлалтыг тойрохгүй.
