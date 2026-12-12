//! Серверийн чадварыг шалгах: файлын хэмжээ, Range дэмжлэг, ETag, Last-Modified,
//! файлын нэр, redirect-ийн дараах эцсийн URL.

use crate::client::header_map;
use crate::error::{classify_status, NetError, NetErrorKind};
use crate::headers::*;
use reqwest::header::{self, HeaderMap};
use reqwest::StatusCode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeResult {
    pub final_url: String,
    pub total_size: Option<u64>,
    /// Сервер `Range` хүсэлтийг 206-аар хариулсан эсэх.
    pub range_supported: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub content_type: Option<String>,
    /// Content-Disposition эсвэл URL-аас олсон нэр (цэвэрлээгүй).
    pub file_name: Option<String>,
}

/// Бүх хүсэлтэд нэмэх header: шахалтгүй (identity) байх ёстой, эс бөгөөс byte range
/// болон Content-Length нь шахсан өгөгдлийнх болно.
pub fn base_headers(extra: &[(String, String)]) -> HeaderMap {
    let mut h = header_map(extra);
    h.insert(header::ACCEPT_ENCODING, "identity".parse().unwrap());
    h
}

/// `GET` + `Range: bytes=0-0` ашиглан шалгана (HEAD-ийг зарим сервер буруу хариулдаг).
pub async fn probe(
    client: &reqwest::Client,
    url: &str,
    extra_headers: &[(String, String)],
) -> Result<ProbeResult, NetError> {
    let resp = client
        .get(url)
        .headers(base_headers(extra_headers))
        .header(header::RANGE, "bytes=0-0")
        .send()
        .await
        .map_err(|e| NetError::from_reqwest(&e))?;

    let status = resp.status();
    let final_url = resp.url().to_string();
    let h = resp.headers().clone();
    // Body-г уншихгүй: 200 хариу бол бүтэн файл ирж эхэлнэ, холболтыг хаана.
    drop(resp);

    let hstr = |name: header::HeaderName| -> Option<String> {
        h.get(name)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let etag = hstr(header::ETAG);
    let last_modified = hstr(header::LAST_MODIFIED);
    let content_type = hstr(header::CONTENT_TYPE);
    let file_name = hstr(header::CONTENT_DISPOSITION)
        .and_then(|v| parse_content_disposition(&v))
        .or_else(|| file_name_from_url(&final_url));
    let content_encoding = hstr(header::CONTENT_ENCODING)
        .filter(|e| !e.eq_ignore_ascii_case("identity"));

    match status {
        StatusCode::PARTIAL_CONTENT => {
            let cr = hstr(header::CONTENT_RANGE).and_then(|v| parse_content_range(&v));
            let total = cr.as_ref().and_then(|c| c.total);
            let starts_at_zero = cr.as_ref().and_then(|c| c.start) == Some(0);
            Ok(ProbeResult {
                final_url,
                total_size: total,
                // Нийт хэмжээ мэдэгдэхгүй бол зэрэгцээ хуваах боломжгүй.
                range_supported: total.is_some() && starts_at_zero && content_encoding.is_none(),
                etag,
                last_modified,
                content_type,
                file_name,
            })
        }
        StatusCode::OK => {
            let len = if content_encoding.is_some() {
                None
            } else {
                hstr(header::CONTENT_LENGTH).and_then(|v| v.parse().ok())
            };
            Ok(ProbeResult {
                final_url,
                total_size: len,
                range_supported: false,
                etag,
                last_modified,
                content_type,
                file_name,
            })
        }
        StatusCode::RANGE_NOT_SATISFIABLE => {
            // Хоосон (0 byte) файл: `Content-Range: bytes */0`
            let total = hstr(header::CONTENT_RANGE)
                .and_then(|v| parse_content_range(&v))
                .and_then(|c| c.total);
            if total == Some(0) {
                Ok(ProbeResult {
                    final_url,
                    total_size: Some(0),
                    range_supported: false,
                    etag,
                    last_modified,
                    content_type,
                    file_name,
                })
            } else {
                Err(classify_status(416, None))
            }
        }
        s => {
            let ra = hstr(header::RETRY_AFTER).and_then(|v| parse_retry_after(&v));
            let mut e = classify_status(s.as_u16(), ra);
            if s.is_redirection() {
                e = NetError::new(NetErrorKind::Fatal, "Redirect-ийг дагаж чадсангүй");
            }
            Err(e)
        }
    }
}
