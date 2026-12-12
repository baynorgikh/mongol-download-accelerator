use std::time::Duration;

/// Сүлжээний алдааны ангилал. Scheduler үүнийг ашиглан retry хийх, холболт бууруулах,
/// эсвэл таталтыг зогсоох шийдвэр гаргана.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetErrorKind {
    /// Timeout, connection reset, 5xx г.м. — дахин оролдож болно.
    Transient,
    /// HTTP 429 / 503 + Retry-After — сервер ачаалал ихтэй, холболт бууруулна.
    RateLimited,
    /// HTTP 403 — олон холболт хориглосон байж магадгүй.
    Forbidden,
    /// HTTP 416 — хүссэн range буруу (файл өөрчлөгдсөн байж магадгүй).
    RangeNotSatisfiable,
    /// Сервер Range-ийг үл тоосон (206 биш 200 буцаасан).
    RangeIgnored,
    /// Серверийн файл өөрчлөгдсөн (ETag/хэмжээ таарахгүй).
    ResourceChanged,
    /// 404, 410, 401 г.м. — дахин оролдох утгагүй.
    Fatal,
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct NetError {
    pub kind: NetErrorKind,
    pub status: Option<u16>,
    pub retry_after: Option<Duration>,
    /// Монгол хэл дээрх тайлбар.
    pub message: String,
}

impl NetError {
    pub fn new(kind: NetErrorKind, message: impl Into<String>) -> Self {
        NetError {
            kind,
            status: None,
            retry_after: None,
            message: message.into(),
        }
    }

    pub fn from_reqwest(e: &reqwest::Error) -> Self {
        let msg = if e.is_timeout() {
            "Сүлжээний хугацаа хэтэрсэн (timeout)".to_string()
        } else if e.is_connect() {
            "Сервертэй холбогдож чадсангүй".to_string()
        } else if e.is_redirect() {
            "Хэт олон redirect".to_string()
        } else if e.is_body() || e.is_decode() {
            "Өгөгдөл хүлээн авах үед холболт тасарсан".to_string()
        } else {
            "Сүлжээний алдаа".to_string()
        };
        let kind = if e.is_redirect() || e.is_builder() {
            NetErrorKind::Fatal
        } else {
            NetErrorKind::Transient
        };
        NetError::new(kind, msg)
    }

    pub fn is_retryable(&self) -> bool {
        matches!(
            self.kind,
            NetErrorKind::Transient | NetErrorKind::RateLimited | NetErrorKind::Forbidden
        )
    }
}

/// HTTP статус кодыг ангилна.
pub fn classify_status(status: u16, retry_after: Option<Duration>) -> NetError {
    let (kind, msg) = match status {
        429 => (NetErrorKind::RateLimited, "Сервер хэт олон хүсэлт хүлээн авлаа (HTTP 429)".to_string()),
        503 if retry_after.is_some() => (
            NetErrorKind::RateLimited,
            "Сервер түр ачаалалтай байна (HTTP 503)".to_string(),
        ),
        403 => (NetErrorKind::Forbidden, "Хандах эрхгүй (HTTP 403)".to_string()),
        416 => (
            NetErrorKind::RangeNotSatisfiable,
            "Хүссэн byte range буруу (HTTP 416)".to_string(),
        ),
        408 | 425 | 500..=599 => (
            NetErrorKind::Transient,
            format!("Серверийн алдаа (HTTP {status})"),
        ),
        401 | 407 => (NetErrorKind::Fatal, format!("Нэвтрэх шаардлагатай (HTTP {status})")),
        404 | 410 => (NetErrorKind::Fatal, format!("Файл олдсонгүй (HTTP {status})")),
        _ => (NetErrorKind::Fatal, format!("Хүлээгдээгүй хариу (HTTP {status})")),
    };
    NetError {
        kind,
        status: Some(status),
        retry_after,
        message: msg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classify() {
        assert_eq!(classify_status(429, None).kind, NetErrorKind::RateLimited);
        assert_eq!(classify_status(503, None).kind, NetErrorKind::Transient);
        assert_eq!(
            classify_status(503, Some(Duration::from_secs(1))).kind,
            NetErrorKind::RateLimited
        );
        assert_eq!(classify_status(502, None).kind, NetErrorKind::Transient);
        assert_eq!(classify_status(403, None).kind, NetErrorKind::Forbidden);
        assert_eq!(classify_status(416, None).kind, NetErrorKind::RangeNotSatisfiable);
        assert_eq!(classify_status(404, None).kind, NetErrorKind::Fatal);
        assert!(!classify_status(404, None).is_retryable());
    }
}
