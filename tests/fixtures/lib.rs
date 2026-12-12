//! Тестийн хэрэгслүүд: бодит HTTP Range дэмждэг local test server, тодорхойлогдсон
//! (deterministic) агуулга үүсгэгч, алдаа оруулах (fault injection) тохиргоо.
//!
//! Агуулгыг RAM эсвэл дискэнд хадгалахгүй — offset бүрийн byte-ийг томьёогоор
//! үүсгэдэг тул 10 GB файлыг ч диск зарцуулалгүйгээр serve хийнэ.

pub mod content;
pub mod server;

pub use content::Content;
pub use server::{ServerConfig, TestServer};
