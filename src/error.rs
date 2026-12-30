//! Error type and per-source status values shared by adapters, tools and reports.
//!
//! All messages are Korean and user-facing: they say what went wrong and what
//! the user can do about it. API keys never appear in any message.

use std::fmt;

/// Status of one data section of a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceStatus {
    Ok,
    Partial,
    Failed,
    Unconfigured,
}

impl SourceStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            SourceStatus::Ok => "ok",
            SourceStatus::Partial => "partial",
            SourceStatus::Failed => "failed",
            SourceStatus::Unconfigured => "unconfigured",
        }
    }

    pub fn label_ko(&self) -> &'static str {
        match self {
            SourceStatus::Ok => "정상",
            SourceStatus::Partial => "부분 조회",
            SourceStatus::Failed => "조회 실패",
            SourceStatus::Unconfigured => "미설정(키 없음)",
        }
    }

    /// Combine two statuses into an overall status.
    pub fn combine(self, other: SourceStatus) -> SourceStatus {
        use SourceStatus::*;
        match (self, other) {
            (Failed, Failed) => Failed,
            (Failed, _) | (_, Failed) => Partial,
            (Partial, _) | (_, Partial) => Partial,
            (Unconfigured, Ok) | (Ok, Unconfigured) => Partial,
            (Unconfigured, Unconfigured) => Unconfigured,
            (Ok, Ok) => Ok,
        }
    }
}

/// Every failure mode an adapter or tool can produce.
#[derive(Debug, Clone, PartialEq)]
pub enum AppError {
    /// Bad tool argument (date format, negative deposit, unknown enum …).
    InvalidArgument(String),
    /// Required API key is not set in the environment.
    Unconfigured {
        source: String,
        env_var: String,
        issue_url: String,
    },
    /// Transport-level failure (curl missing, timeout, DNS …).
    Network(String),
    /// Non-2xx HTTP response.
    Http { status: u16, message: String },
    /// 401/403 or an API-specific authentication error code.
    Auth(String),
    /// The API answered correctly but had no result for this query.
    NoData(String),
    /// Response could not be parsed.
    Parse(String),
    /// An API-level error envelope (data.go.kr resultCode, V-World status …).
    Api { code: String, message: String },
    /// Quota / rate-limit exceeded.
    Quota(String),
    /// Anything else (I/O, bugs).
    Internal(String),
}

impl AppError {
    pub fn unconfigured(source: &str, env_var: &str, issue_url: &str) -> AppError {
        AppError::Unconfigured {
            source: source.to_string(),
            env_var: env_var.to_string(),
            issue_url: issue_url.to_string(),
        }
    }

    /// Report-section status that corresponds to this error.
    pub fn section_status(&self) -> SourceStatus {
        match self {
            AppError::Unconfigured { .. } => SourceStatus::Unconfigured,
            _ => SourceStatus::Failed,
        }
    }

    /// Short machine-readable kind.
    pub fn kind(&self) -> &'static str {
        match self {
            AppError::InvalidArgument(_) => "invalid_argument",
            AppError::Unconfigured { .. } => "unconfigured",
            AppError::Network(_) => "network",
            AppError::Http { .. } => "http",
            AppError::Auth(_) => "auth",
            AppError::NoData(_) => "no_data",
            AppError::Parse(_) => "parse",
            AppError::Api { .. } => "api",
            AppError::Quota(_) => "quota",
            AppError::Internal(_) => "internal",
        }
    }

    /// Korean one-line explanation, including how to fix the problem.
    pub fn message_ko(&self) -> String {
        match self {
            AppError::InvalidArgument(m) => format!("입력값이 올바르지 않습니다: {m}"),
            AppError::Unconfigured {
                source,
                env_var,
                issue_url,
            } => format!(
                "조회하지 못함 — {source} API 키가 설정되지 않았습니다. 환경변수 {env_var}에 키를 넣어 주세요. 발급: {issue_url}"
            ),
            AppError::Network(m) => {
                format!("조회하지 못함 — 네트워크 오류로 응답을 받지 못했습니다({m}). 인터넷 연결·방화벽을 확인한 뒤 다시 시도해 주세요.")
            }
            AppError::Http { status, message } => {
                format!("조회하지 못함 — 서버가 HTTP {status}로 응답했습니다({message}). 잠시 뒤 다시 시도하거나 API 활용신청 상태를 확인해 주세요.")
            }
            AppError::Auth(m) => {
                format!("조회하지 못함 — API 인증에 실패했습니다({m}). 키가 올바른지, 해당 API 활용신청이 승인되었는지 확인해 주세요.")
            }
            AppError::NoData(m) => format!("조회 결과가 없습니다: {m}"),
            AppError::Parse(m) => {
                format!("조회하지 못함 — 응답을 해석하지 못했습니다({m}). API 응답 형식이 바뀌었을 수 있습니다.")
            }
            AppError::Api { code, message } => {
                format!("조회하지 못함 — API가 오류를 반환했습니다(코드 {code}: {message}). API 활용신청·키 상태를 확인해 주세요.")
            }
            AppError::Quota(m) => {
                format!("조회하지 못함 — 호출 한도를 초과했습니다({m}). 잠시 뒤 다시 시도해 주세요.")
            }
            AppError::Internal(m) => format!("내부 오류: {m}"),
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message_ko())
    }
}

impl std::error::Error for AppError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unconfigured_message_names_env_var_and_issue_url() {
        let e = AppError::unconfigured(
            "V-World Geocoder",
            "VWORLD_API_KEY",
            "https://www.vworld.kr",
        );
        let msg = e.message_ko();
        assert!(msg.contains("조회하지 못함"));
        assert!(msg.contains("VWORLD_API_KEY"));
        assert!(msg.contains("https://www.vworld.kr"));
        assert_eq!(e.section_status(), SourceStatus::Unconfigured);
        assert_eq!(e.kind(), "unconfigured");
    }

    #[test]
    fn combine_statuses() {
        use SourceStatus::*;
        assert_eq!(Ok.combine(Ok), Ok);
        assert_eq!(Ok.combine(Unconfigured), Partial);
        assert_eq!(Unconfigured.combine(Unconfigured), Unconfigured);
        assert_eq!(Failed.combine(Ok), Partial);
        assert_eq!(Failed.combine(Failed), Failed);
        assert_eq!(Partial.combine(Failed), Partial);
    }
}
