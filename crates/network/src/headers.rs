//! HTTP header parse хийх туслах функцууд.

use percent_encoding::percent_decode_str;
use std::time::{Duration, SystemTime};

/// `Content-Range: bytes 0-0/12345` → (start, end_inclusive, Some(total)).
/// `bytes */12345` (416 хариунд) → total-г буцаана.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentRange {
    pub start: Option<u64>,
    pub end_inclusive: Option<u64>,
    pub total: Option<u64>,
}

pub fn parse_content_range(v: &str) -> Option<ContentRange> {
    let v = v.trim();
    let rest = v.strip_prefix("bytes")?.trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest).trim();
    let (range, total) = rest.split_once('/')?;
    let total = match total.trim() {
        "*" => None,
        t => Some(t.parse().ok()?),
    };
    if range.trim() == "*" {
        return Some(ContentRange {
            start: None,
            end_inclusive: None,
            total,
        });
    }
    let (s, e) = range.split_once('-')?;
    let start: u64 = s.trim().parse().ok()?;
    let end: u64 = e.trim().parse().ok()?;
    if end < start {
        return None;
    }
    Some(ContentRange {
        start: Some(start),
        end_inclusive: Some(end),
        total,
    })
}

/// Content-Disposition header-ээс файлын нэр гаргана. RFC 6266 / RFC 5987 (`filename*=UTF-8''...`)
/// хэлбэрийг тэргүүнд авна.
pub fn parse_content_disposition(v: &str) -> Option<String> {
    let mut plain: Option<String> = None;
    let mut extended: Option<String> = None;
    for part in split_params(v) {
        let part = part.trim();
        let Some((k, val)) = part.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = val.trim();
        if key == "filename*" {
            // charset'lang'value
            let mut it = val.splitn(3, '\'');
            let charset = it.next().unwrap_or("").to_ascii_lowercase();
            let _lang = it.next();
            if let Some(enc) = it.next() {
                let bytes: Vec<u8> = percent_decode_str(enc.trim_matches('"')).collect();
                let s = if charset == "utf-8" || charset.is_empty() {
                    String::from_utf8_lossy(&bytes).into_owned()
                } else {
                    // ISO-8859-1 г.м.: byte бүрийг char болгон хөрвүүлнэ
                    bytes.iter().map(|&b| b as char).collect()
                };
                if !s.is_empty() {
                    extended = Some(s);
                }
            }
        } else if key == "filename" {
            let s = unquote(val);
            // Зарим сервер UTF-8-ийг percent-encode хийж илгээдэг
            let s = if s.contains('%') {
                percent_decode_str(&s).decode_utf8_lossy().into_owned()
            } else {
                s
            };
            if !s.is_empty() {
                plain = Some(s);
            }
        }
    }
    extended.or(plain)
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        let inner = &v[1..v.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut esc = false;
        for c in inner.chars() {
            if esc {
                out.push(c);
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else {
                out.push(c);
            }
        }
        out
    } else {
        v.to_string()
    }
}

/// `;`-ээр хуваана, гэхдээ quote дотор байгаа `;`-г тоохгүй.
fn split_params(v: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_q = false;
    let mut esc = false;
    for c in v.chars() {
        if esc {
            cur.push(c);
            esc = false;
            continue;
        }
        match c {
            '\\' if in_q => {
                esc = true;
                cur.push(c);
            }
            '"' => {
                in_q = !in_q;
                cur.push(c);
            }
            ';' if !in_q => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    parts.push(cur);
    parts
}

/// URL-ийн замаас файлын нэр гаргана.
pub fn file_name_from_url(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let seg = u.path_segments()?.rev().find(|s| !s.is_empty())?;
    let name = percent_decode_str(seg).decode_utf8_lossy().into_owned();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// `Retry-After` — секунд эсвэл HTTP огноо. Дээд хязгаар 10 минут.
pub fn parse_retry_after(v: &str) -> Option<Duration> {
    let v = v.trim();
    let d = if let Ok(secs) = v.parse::<u64>() {
        Duration::from_secs(secs)
    } else {
        let t = httpdate::parse_http_date(v).ok()?;
        t.duration_since(SystemTime::now()).unwrap_or(Duration::ZERO)
    };
    Some(d.min(Duration::from_secs(600)))
}

/// ETag weak эсэх (`W/"..."`). Weak ETag нь byte-түвшний харьцуулалтад тохирохгүй.
pub fn is_weak_etag(etag: &str) -> bool {
    etag.trim_start().starts_with("W/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range() {
        assert_eq!(
            parse_content_range("bytes 0-0/1000"),
            Some(ContentRange {
                start: Some(0),
                end_inclusive: Some(0),
                total: Some(1000)
            })
        );
        assert_eq!(parse_content_range("bytes */1000").unwrap().total, Some(1000));
        assert_eq!(parse_content_range("bytes 10-20/*").unwrap().total, None);
        assert!(parse_content_range("bytes 20-10/100").is_none());
        assert!(parse_content_range("items 0-1/2").is_none());
    }

    #[test]
    fn disposition() {
        assert_eq!(
            parse_content_disposition(r#"attachment; filename="report.pdf""#).as_deref(),
            Some("report.pdf")
        );
        assert_eq!(
            parse_content_disposition(
                r#"attachment; filename="fallback.txt"; filename*=UTF-8''%D0%9C%D0%BE%D0%BD%D0%B3%D0%BE%D0%BB.txt"#
            )
            .as_deref(),
            Some("Монгол.txt")
        );
        assert_eq!(
            parse_content_disposition(r#"attachment; filename="a;b.zip""#).as_deref(),
            Some("a;b.zip")
        );
        assert_eq!(
            parse_content_disposition("attachment; filename=plain.bin").as_deref(),
            Some("plain.bin")
        );
        assert_eq!(parse_content_disposition("inline").as_deref(), None);
    }

    #[test]
    fn url_name() {
        assert_eq!(
            file_name_from_url("https://x.com/dir/file%20name.iso?x=1").as_deref(),
            Some("file name.iso")
        );
        assert_eq!(file_name_from_url("https://x.com/").as_deref(), None);
    }

    #[test]
    fn retry_after() {
        assert_eq!(parse_retry_after("5"), Some(Duration::from_secs(5)));
        assert_eq!(parse_retry_after("99999"), Some(Duration::from_secs(600)));
        assert_eq!(
            parse_retry_after("Wed, 21 Oct 2015 07:28:00 GMT"),
            Some(Duration::ZERO)
        );
        assert!(parse_retry_after("soon").is_none());
    }
}
