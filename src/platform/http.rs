//! HTTP on Android through Java's HttpURLConnection (OpenRigHttp).

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub const CANCELLED: &str = "cancelled";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub user_agent: String,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub max_bytes: usize,
    pub body: Vec<u8>,
    pub follow_redirects: bool,
}

impl HttpRequest {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            method: "GET".into(),
            url: url.into(),
            headers: Vec::new(),
            user_agent: String::new(),
            connect_timeout: Duration::from_secs(10),
            read_timeout: Duration::from_secs(20),
            max_bytes: 8 * 1024 * 1024,
            body: Vec::new(),
            follow_redirects: true,
        }
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn user_agent(mut self, ua: impl Into<String>) -> Self {
        self.user_agent = ua.into();
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub final_url: String,
    pub content_type: Option<String>,
    pub location: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DownloadProgress {
    pub received: u64,
    pub total: Option<u64>,
}

pub fn http_get(req: &HttpRequest) -> Result<HttpResponse, String> {
    super::android::http::get(req)
}

pub fn download_to_file(
    req: &HttpRequest,
    dest: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(DownloadProgress),
) -> Result<HttpResponse, String> {
    super::android::http::download(req, dest, cancel, &mut progress)
}
