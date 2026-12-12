//! Монгол Download Accelerator — олон холболттой таталтын engine.
//!
//! * HTTP Range (206) ашиглан файлыг хэсэгт хувааж зэрэг татна; Range дэмжихгүй бол
//!   нэг холболт руу автоматаар шилжинэ (200 fallback).
//! * Өгөгдлийг RAM-д хуримтлуулахгүй: холболт бүр ≤256 KiB буфертэй, шууд offset-оор
//!   нэг түр файл руу бичнэ.
//! * Progress (хэсэг бүрийн byte range + CRC32) SQLite-д checkpoint хийгдэнэ.

pub mod engine;
pub mod file;
pub mod limiter;
pub mod segments;
pub mod speed;
pub mod task;

pub use engine::{AddRequest, Engine, EngineError, EngineOptions, MAX_UNFINISHED_TASKS};
pub use mda_common as common;
pub use mda_storage::Storage;
