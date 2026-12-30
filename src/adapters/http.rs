//! HTTP client built on the system `curl` binary.
//!
//! Why curl: the server ships as a single static binary with zero crate
//! dependencies (no TLS stack, no async runtime). `curl` is present on macOS,
//! most Linux systems and Windows 10+. Every request goes through the shared
//! [`RateLimiter`], retries with exponential backoff on transport errors and
//! 408/429/5xx, and URL query strings (which carry API keys) never appear in
//! error messages.

use std::process::Command;
use std::time::Duration;

use crate::error::AppError;
use crate::util::cache::TtlCache;
use crate::util::ratelimit::RateLimiter;
use crate::util::retry::{is_retryable_status, next_retry};
use crate::util::urlenc::redact_url;

pub const USER_AGENT: &str = concat!(
    "korea-moving-mcp/",
    env!("CARGO_PKG_VERSION"),
    " (public-data MCP server; https://github.com/partrita/korea-moving-mcp)"
);

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

pub struct HttpClient {
    curl_bin: String,
    timeout_secs: u64,
    max_retries: u32,
    base_ms: u64,
    max_ms: u64,
    limiter: RateLimiter,
    user_agent: String,
}

impl HttpClient {
    pub fn new(timeout_secs: u64, max_retries: u32, min_interval_ms: u64) -> HttpClient {
        let curl_bin =
            std::env::var("KOREA_MOVING_CURL_BIN").unwrap_or_else(|_| "curl".to_string());
        HttpClient {
            curl_bin,
            timeout_secs,
            max_retries,
            base_ms: 300,
            max_ms: 4_000,
            limiter: RateLimiter::new(Duration::from_millis(min_interval_ms)),
            user_agent: USER_AGENT.to_string(),
        }
    }

    pub fn limiter(&self) -> &RateLimiter {
        &self.limiter
    }

    pub fn timeout_secs(&self) -> u64 {
        self.timeout_secs
    }

    /// GET a URL. Transport failures and retryable HTTP statuses are retried
    /// with exponential backoff; the final HTTP response is returned for the
    /// caller to interpret (status is not an error here).
    pub fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, AppError> {
        let mut attempt: u32 = 0;
        loop {
            self.limiter.acquire();
            let outcome = self.run_curl(url, headers);
            match outcome {
                Ok(resp) => {
                    if is_retryable_status(resp.status) {
                        if let Some(delay) = next_retry(
                            attempt,
                            self.max_retries,
                            self.base_ms,
                            self.max_ms,
                            url.len() as u64,
                        ) {
                            std::thread::sleep(delay);
                            attempt += 1;
                            continue;
                        }
                    }
                    return Ok(resp);
                }
                Err(err) => {
                    if let Some(delay) = next_retry(
                        attempt,
                        self.max_retries,
                        self.base_ms,
                        self.max_ms,
                        url.len() as u64,
                    ) {
                        std::thread::sleep(delay);
                        attempt += 1;
                        continue;
                    }
                    return Err(err);
                }
            }
        }
    }

    /// GET with a TTL cache keyed by `key`. Only successful 2xx bodies are cached.
    pub fn get_cached(
        &self,
        cache: &TtlCache,
        key: &str,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<String, AppError> {
        if let Some(hit) = cache.get(key) {
            return Ok(hit);
        }
        let resp = self.get(url, headers)?;
        check_status(&resp, url)?;
        cache.insert(key, resp.body.clone());
        Ok(resp.body)
    }

    fn run_curl(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, AppError> {
        let timeout = self.timeout_secs.to_string();
        let mut cmd = Command::new(&self.curl_bin);
        cmd.arg("-sS")
            .arg("--compressed")
            .arg("--max-time")
            .arg(&timeout)
            .arg("-A")
            .arg(&self.user_agent)
            .arg("-w")
            .arg("\n%{http_code}");
        for (name, value) in headers {
            cmd.arg("-H").arg(format!("{name}: {value}"));
        }
        cmd.arg(url);

        let output = cmd.output().map_err(|e| {
            AppError::Network(format!(
                "curl 실행 실패({e}) — curl이 설치되어 있는지 확인하거나 KOREA_MOVING_CURL_BIN으로 경로를 지정하세요"
            ))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let san = sanitize(&stderr, url);
            let code = output.status.code().unwrap_or(-1);
            let hint = match code {
                28 => " (시간 초과)",
                6 => " (호스트를 찾지 못함)",
                7 => " (연결 실패)",
                35 | 60 => " (TLS 오류)",
                _ => "",
            };
            return Err(AppError::Network(format!("{}{hint}", one_line(&san))));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let Some(pos) = stdout.rfind('\n') else {
            return Err(AppError::Parse(
                "curl 응답에서 HTTP 상태를 읽지 못했습니다".to_string(),
            ));
        };
        let status_text = stdout[pos + 1..].trim();
        let status: u16 = status_text
            .parse()
            .map_err(|_| AppError::Parse(format!("HTTP 상태 코드 해석 실패: '{status_text}'")))?;
        let body = stdout[..pos].to_string();
        Ok(HttpResponse { status, body })
    }
}

/// Turn a non-2xx response into the matching error kind.
pub fn check_status(resp: &HttpResponse, url: &str) -> Result<(), AppError> {
    if (200..300).contains(&resp.status) {
        return Ok(());
    }
    let endpoint = redact_url(url);
    let snippet = one_line(&truncate_chars(&strip_html(&resp.body), 200));
    match resp.status {
        401 | 403 => Err(AppError::Auth(format!(
            "HTTP {} · {endpoint}{}",
            resp.status,
            if snippet.is_empty() {
                String::new()
            } else {
                format!(" · {snippet}")
            }
        ))),
        429 => Err(AppError::Quota(format!("HTTP 429 · {endpoint}"))),
        _ => Err(AppError::Http {
            status: resp.status,
            message: format!(
                "{endpoint}{}",
                if snippet.is_empty() {
                    String::new()
                } else {
                    format!(" · {snippet}")
                }
            ),
        }),
    }
}

/// Remove any occurrence of the URL (with its query string) from a message and
/// collapse it to one line.
pub fn sanitize(text: &str, url: &str) -> String {
    let redacted = redact_url(url);
    text.replace(url, &redacted)
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max).collect();
        s.push('…');
        s
    }
}

/// Strip HTML tags so an error page's `<title>` text is readable in a message.
fn strip_html(text: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_status_maps_codes() {
        let url = "https://apis.data.go.kr/1613000/X/getX?serviceKey=SUPERSECRETKEY%3D%3D";
        let ok = HttpResponse {
            status: 200,
            body: "x".into(),
        };
        assert!(check_status(&ok, url).is_ok());

        let unauth = HttpResponse {
            status: 401,
            body: "<html><title>Unauthorized</title></html>".into(),
        };
        let err = check_status(&unauth, url).unwrap_err();
        assert_eq!(err.kind(), "auth");
        assert!(!err.message_ko().contains("SUPERSECRETKEY"));

        let forbidden = HttpResponse {
            status: 403,
            body: "Forbidden".into(),
        };
        assert_eq!(check_status(&forbidden, url).unwrap_err().kind(), "auth");

        let limited = HttpResponse {
            status: 429,
            body: String::new(),
        };
        assert_eq!(check_status(&limited, url).unwrap_err().kind(), "quota");

        let server = HttpResponse {
            status: 502,
            body: "<b>Bad gateway</b>".into(),
        };
        let err = check_status(&server, url).unwrap_err();
        assert_eq!(err.kind(), "http");
        let msg = err.message_ko();
        assert!(msg.contains("HTTP 502"));
        assert!(msg.contains("Bad gateway"));
        assert!(!msg.contains("SUPERSECRETKEY"));
    }

    #[test]
    fn sanitize_strips_query_url_from_curl_errors() {
        let url = "https://api.vworld.kr/req/address?key=SECRET&address=x";
        let stderr = format!("curl: (28) Operation timed out for {url} after 5000 ms\nmore");
        let out = sanitize(&stderr, url);
        assert!(!out.contains("SECRET"));
        assert!(out.contains("https://api.vworld.kr/req/address"));
        assert!(!out.contains('\n'));
    }

    #[test]
    fn missing_curl_binary_is_a_network_error() {
        let mut client = HttpClient::new(1, 0, 0);
        client.curl_bin = "/nonexistent/curl-binary-for-test".to_string();
        let err = client
            .get("https://example.test/x?key=SECRET", &[])
            .unwrap_err();
        assert_eq!(err.kind(), "network");
        assert!(!err.message_ko().contains("SECRET"));
    }
}
