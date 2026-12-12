//! HTTP сүлжээний давхарга: client тохиргоо, сервер шалгах (probe), header parse,
//! алдааны ангилал ба retry/backoff бодлого.

pub mod client;
pub mod error;
pub mod headers;
pub mod probe;
pub mod retry;

pub use client::{build_client, ClientOptions};
pub use error::{classify_status, NetError, NetErrorKind};
pub use probe::{probe, ProbeResult};
pub use retry::Backoff;
