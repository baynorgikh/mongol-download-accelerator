use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use std::time::Duration;

pub const USER_AGENT: &str = concat!("MongolDownloadAccelerator/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug)]
pub struct ClientOptions {
    pub connect_timeout: Duration,
    /// Нэг read үйлдлийн хугацааны хязгаар (холболт "гацсан" эсэхийг илрүүлнэ).
    pub read_timeout: Duration,
    pub max_redirects: usize,
    /// Системийн proxy ашиглах эсэх.
    pub use_system_proxy: bool,
}

impl Default for ClientOptions {
    fn default() -> Self {
        ClientOptions {
            connect_timeout: Duration::from_secs(15),
            read_timeout: Duration::from_secs(30),
            max_redirects: 10,
            use_system_proxy: true,
        }
    }
}

/// Таталтад зориулсан HTTP client.
///
/// HTTP/1.1-ийг албадан ашиглана: хэсэг бүр *тусдаа TCP холболт* ашиглах ёстой
/// (HTTP/2 бүх хүсэлтийг нэг холболтоор multiplex хийдэг тул зэрэгцээ холболтын
/// давуу тал алга болно).
pub fn build_client(opts: &ClientOptions) -> Result<reqwest::Client, reqwest::Error> {
    let mut b = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .http1_only()
        .connect_timeout(opts.connect_timeout)
        .read_timeout(opts.read_timeout)
        .tcp_nodelay(true)
        .tcp_keepalive(Duration::from_secs(30))
        .pool_max_idle_per_host(64)
        .redirect(reqwest::redirect::Policy::limited(opts.max_redirects));
    if !opts.use_system_proxy {
        b = b.no_proxy();
    }
    b.build()
}

/// (нэр, утга) жагсаалтаас HeaderMap үүсгэнэ. Буруу header-ийг алгасна.
pub fn header_map(headers: &[(String, String)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (k, v) in headers {
        if let (Ok(name), Ok(val)) = (
            HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(v),
        ) {
            let mut val = val;
            if name == reqwest::header::COOKIE || name == reqwest::header::AUTHORIZATION {
                val.set_sensitive(true);
            }
            map.append(name, val);
        }
    }
    map
}
