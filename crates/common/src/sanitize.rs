//! Аюулгүй байдлын шалгалтууд: URL validation, файлын нэр цэвэрлэх (path traversal хамгаалалт),
//! header whitelist.

/// URL-ийн хамгийн их урт.
pub const MAX_URL_LEN: usize = 8192;
/// Extension-ээс ирэх header-ийн хамгийн их тоо.
pub const MAX_HEADERS: usize = 32;
/// Нэг header утгын хамгийн их урт (cookie урт байж болно).
pub const MAX_HEADER_VALUE_LEN: usize = 16 * 1024;

/// Extension-ээс дамжуулахыг зөвшөөрсөн header-үүд (бусад нь хаягдана).
pub const ALLOWED_FORWARD_HEADERS: &[&str] = &[
    "cookie",
    "referer",
    "user-agent",
    "authorization",
    "accept",
    "accept-language",
    "origin",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlError {
    TooLong,
    Invalid,
    UnsupportedScheme,
    MissingHost,
    CredentialsInUrl,
}

impl UrlError {
    pub fn message_mn(&self) -> &'static str {
        match self {
            UrlError::TooLong => "URL хэт урт байна",
            UrlError::Invalid => "URL буруу байна",
            UrlError::UnsupportedScheme => "Зөвхөн HTTP болон HTTPS холбоос дэмжигдэнэ",
            UrlError::MissingHost => "URL-д серверийн хаяг алга",
            UrlError::CredentialsInUrl => {
                "URL дотор нэвтрэх нэр/нууц үг оруулахыг хориглоно (header ашиглана уу)"
            }
        }
    }
}

/// HTTP/HTTPS URL эсэхийг шалгана. Scheme, host, урт, URL дахь нууц үгийг шалгана.
/// Энэ функц нь хамааралгүй, энгийн parser ашигладаг тул `url` crate-гүйгээр ажиллана.
pub fn validate_url(url: &str) -> Result<(), UrlError> {
    if url.len() > MAX_URL_LEN {
        return Err(UrlError::TooLong);
    }
    if url.chars().any(|c| c.is_control() || c == ' ') {
        return Err(UrlError::Invalid);
    }
    let lower = url.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        r
    } else if lower.contains("://") {
        return Err(UrlError::UnsupportedScheme);
    } else {
        return Err(UrlError::Invalid);
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err(UrlError::CredentialsInUrl);
    }
    let host = if authority.starts_with('[') {
        authority.split(']').next().unwrap_or("").trim_start_matches('[')
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host.is_empty() {
        return Err(UrlError::MissingHost);
    }
    Ok(())
}

const WINDOWS_RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Файлын нэрийг цэвэрлэнэ: зам (path) хэсгийг хаяж, Windows-д хориотой тэмдэгт,
/// нөөцлөгдсөн нэр (CON, NUL г.м.), `..`-г арилгана. Хоосон бол "download" буцаана.
pub fn sanitize_file_name(name: &str) -> String {
    // Path traversal: зөвхөн сүүлийн хэсгийг авна.
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut out: String = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    // Төгсгөлийн цэг, зай Windows дээр асуудал үүсгэнэ.
    while out.ends_with('.') || out.ends_with(' ') {
        out.pop();
    }
    let out_trim = out.trim_start().to_string();
    out = out_trim;
    if out.is_empty() || out == "." || out == ".." {
        return "download".into();
    }
    let stem = out.split('.').next().unwrap_or("").to_ascii_lowercase();
    if WINDOWS_RESERVED.contains(&stem.as_str()) {
        out = format!("_{out}");
    }
    // Хэт урт нэрийг богиносгоно (өргөтгөлийг хадгална).
    const MAX: usize = 200;
    if out.chars().count() > MAX {
        let (stem, ext) = match out.rfind('.') {
            Some(i) if out.len() - i <= 16 => (out[..i].to_string(), out[i..].to_string()),
            _ => (out.clone(), String::new()),
        };
        let keep: String = stem.chars().take(MAX - ext.chars().count()).collect();
        out = format!("{keep}{ext}");
    }
    out
}

/// Header-ийн нэр зөвшөөрөгдсөн эсэх.
pub fn is_allowed_forward_header(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ALLOWED_FORWARD_HEADERS.contains(&n.as_str())
}

/// Header жагсаалтыг шүүнэ: зөвшөөрөгдөөгүй, хэт урт, CR/LF агуулсан утгуудыг хаяна.
pub fn filter_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(k, v)| {
            is_allowed_forward_header(k)
                && v.len() <= MAX_HEADER_VALUE_LEN
                && !v.contains('\r')
                && !v.contains('\n')
        })
        .take(MAX_HEADERS)
        .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
        .collect()
}

/// Логт бичих үед нууц мэдээллийг нууна (URL query string-ийг хасна).
pub fn redact_url(url: &str) -> String {
    match url.find('?') {
        Some(i) => format!("{}?…", &url[..i]),
        None => url.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation() {
        assert!(validate_url("https://example.com/a.zip").is_ok());
        assert!(validate_url("http://127.0.0.1:8080/x").is_ok());
        assert!(validate_url("http://[::1]:80/x").is_ok());
        assert_eq!(
            validate_url("file:///etc/passwd"),
            Err(UrlError::UnsupportedScheme)
        );
        assert_eq!(validate_url("ftp://x/y"), Err(UrlError::UnsupportedScheme));
        assert_eq!(validate_url("javascript:alert(1)"), Err(UrlError::Invalid));
        assert_eq!(
            validate_url("https://user:pw@host/x"),
            Err(UrlError::CredentialsInUrl)
        );
        assert_eq!(validate_url("https:///x"), Err(UrlError::MissingHost));
        assert_eq!(validate_url("https://a b/"), Err(UrlError::Invalid));
    }

    #[test]
    fn file_name_sanitize() {
        assert_eq!(sanitize_file_name("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_file_name("..\\..\\Windows\\win.ini"), "win.ini");
        assert_eq!(sanitize_file_name("a<b>c:d.txt"), "a_b_c_d.txt");
        assert_eq!(sanitize_file_name("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_file_name(".."), "download");
        assert_eq!(sanitize_file_name(""), "download");
        assert_eq!(sanitize_file_name("file. . "), "file");
        assert_eq!(sanitize_file_name("Монгол файл.zip"), "Монгол файл.zip");
        let long = "a".repeat(300) + ".iso";
        let s = sanitize_file_name(&long);
        assert!(s.ends_with(".iso") && s.chars().count() == 200);
    }

    #[test]
    fn headers_filter() {
        let h = vec![
            ("Cookie".to_string(), "a=b".to_string()),
            ("Host".to_string(), "evil".to_string()),
            ("Referer".to_string(), "x\r\nInjected: 1".to_string()),
        ];
        let f = filter_headers(&h);
        assert_eq!(f, vec![("cookie".to_string(), "a=b".to_string())]);
    }
}
