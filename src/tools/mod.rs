//! The four MCP tools and their shared dispatch table.

pub mod analyze_address;
pub mod checklist;
pub mod contract;
pub mod lease_risk;
pub mod stats;

use crate::adapters::Providers;
use crate::error::AppError;
use crate::json::JsonValue;

/// Result of one tool call: a Markdown report for humans/LLMs, the structured
/// JSON for programmatic use, and optional extra text blocks (e.g. `.ics`).
#[derive(Debug, Clone)]
pub struct ToolOutput {
    pub markdown: String,
    pub structured: JsonValue,
    pub extra_text: Vec<String>,
    pub is_error: bool,
}

impl ToolOutput {
    pub fn ok(markdown: String, structured: JsonValue) -> ToolOutput {
        ToolOutput {
            markdown,
            structured,
            extra_text: Vec::new(),
            is_error: false,
        }
    }

    pub fn error(message: String) -> ToolOutput {
        ToolOutput {
            markdown: message.clone(),
            structured: JsonValue::obj(vec![
                ("status", JsonValue::Str("error".to_string())),
                ("message", JsonValue::Str(message)),
            ]),
            extra_text: Vec::new(),
            is_error: true,
        }
    }
}

pub const TOOL_NAMES: [&str; 4] = [
    "analyze_address",
    "check_lease_risk",
    "move_in_checklist",
    "review_contract_clauses",
];

/// Dispatch a tools/call by name. Unknown tool names return `InvalidArgument`
/// (the MCP layer turns that into a JSON-RPC -32602 error).
pub fn call_tool(
    name: &str,
    args: &JsonValue,
    providers: &Providers,
) -> Result<ToolOutput, AppError> {
    match name {
        "analyze_address" => analyze_address::run(args, providers),
        "check_lease_risk" => lease_risk::run(args, providers),
        "move_in_checklist" => checklist::run(args),
        "review_contract_clauses" => contract::run(args),
        other => Err(AppError::InvalidArgument(format!(
            "알 수 없는 도구입니다: '{other}' (사용 가능: {})",
            TOOL_NAMES.join(", ")
        ))),
    }
}

/// JSON-RPC `tools/list` entries (name, description, inputSchema).
pub fn tool_definitions() -> Vec<JsonValue> {
    vec![
        JsonValue::obj(vec![
            ("name", JsonValue::Str("analyze_address".into())),
            (
                "description",
                JsonValue::Str(
                    "이사할 집 주소 하나로 실거래가(최근 12개월 매매·전월세 통계와 전세가율), 반경 내 지하철역·버스정류장, 인근 초·중·고를 조회해 마크다운 리포트와 구조화 JSON을 돌려줍니다. 공식 공개 API만 사용하며, 키가 없거나 조회에 실패한 항목은 '없음'이 아니라 '조회하지 못함(사유)'으로 표시합니다."
                        .into(),
                ),
            ),
            (
                "inputSchema",
                JsonValue::obj(vec![
                    ("type", JsonValue::Str("object".into())),
                    (
                        "properties",
                        JsonValue::obj(vec![
                            (
                                "address",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::Str("string".into())),
                                    (
                                        "description",
                                        JsonValue::Str("이사할 집 주소(도로명 또는 지번). 예: 서울특별시 강서구 공항대로57길 26".into()),
                                    ),
                                ]),
                            ),
                            (
                                "housing_type",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::Str("string".into())),
                                    ("enum", JsonValue::Array(vec![
                                        JsonValue::Str("아파트".into()),
                                        JsonValue::Str("빌라".into()),
                                        JsonValue::Str("오피스텔".into()),
                                    ])),
                                    ("default", JsonValue::Str("아파트".into())),
                                    ("description", JsonValue::Str("주택 유형. 빌라는 연립다세대 실거래가를 조회합니다.".into())),
                                ]),
                            ),
                            (
                                "deal_type",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::Str("string".into())),
                                    ("enum", JsonValue::Array(vec![
                                        JsonValue::Str("매매".into()),
                                        JsonValue::Str("전세".into()),
                                        JsonValue::Str("월세".into()),
                                    ])),
                                    ("default", JsonValue::Str("매매".into())),
                                    ("description", JsonValue::Str("관심 거래 유형(리포트 강조용). 매매·전월세 통계는 항상 함께 조회합니다.".into())),
                                ]),
                            ),
                        ]),
                    ),
                    ("required", JsonValue::Array(vec![JsonValue::Str("address".into())])),
                    ("additionalProperties", JsonValue::Bool(false)),
                ]),
            ),
        ]),
        JsonValue::obj(vec![
            ("name", JsonValue::Str("check_lease_risk".into())),
            (
                "description",
                JsonValue::Str(
                    "전세·보증금 계약의 위험 신호를 점검합니다: 보증금 ÷ 최근 매매 시세(중위값)로 전세가율을 계산하고, 선순위 채권액(사용자 직접 입력)을 더해 깡통 가능성을 살핍니다. 등기부등본은 조회하지 않으며 근저당 등 직접 확인 항목과 면책 고지를 함께 안내합니다. 참고용이며 법률·재정 판단을 대체하지 않습니다."
                        .into(),
                ),
            ),
            (
                "inputSchema",
                JsonValue::obj(vec![
                    ("type", JsonValue::Str("object".into())),
                    (
                        "properties",
                        JsonValue::obj(vec![
                            (
                                "address",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::Str("string".into())),
                                    ("description", JsonValue::Str("계약할 집 주소(도로명 또는 지번)".into())),
                                ]),
                            ),
                            (
                                "deposit",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::Str("integer".into())),
                                    ("description", JsonValue::Str("보증금(원 단위 정수). 예: 250000000 (= 2억 5천만원)".into())),
                                ]),
                            ),
                            (
                                "prior_claims",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::Str("integer".into())),
                                    ("description", JsonValue::Str("선순위 채권액(원 단위 정수, 선택): 근저당권 채권최고액·선순위 임차인 보증금 등 사용자가 직접 확인한 값".into())),
                                ]),
                            ),
                            (
                                "housing_type",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::Str("string".into())),
                                    ("enum", JsonValue::Array(vec![
                                        JsonValue::Str("아파트".into()),
                                        JsonValue::Str("빌라".into()),
                                        JsonValue::Str("오피스텔".into()),
                                    ])),
                                    ("default", JsonValue::Str("아파트".into())),
                                ]),
                            ),
                        ]),
                    ),
                    (
                        "required",
                        JsonValue::Array(vec![
                            JsonValue::Str("address".into()),
                            JsonValue::Str("deposit".into()),
                        ]),
                    ),
                    ("additionalProperties", JsonValue::Bool(false)),
                ]),
            ),
        ]),
        JsonValue::obj(vec![
            ("name", JsonValue::Str("move_in_checklist".into())),
            (
                "description",
                JsonValue::Str(
                    "계약일·잔금일·전입일로 이사 체크리스트를 만듭니다: 계약금·잔금, 주택임대차 신고(계약일부터 30일), 확정일자, 전입신고(14일 이내), 자동차 변경등록(30일), 소유권 이전등기(매매 시 60일) 등 법정 기한과 정부24 등 공식 근거 링크를 날짜순으로 정리하고, include_ics=true이면 iCalendar(.ics) 텍스트도 함께 돌려줍니다. 외부 API 키 없이 동작합니다."
                        .into(),
                ),
            ),
            (
                "inputSchema",
                JsonValue::obj(vec![
                    ("type", JsonValue::Str("object".into())),
                    (
                        "properties",
                        JsonValue::obj(vec![
                            (
                                "contract_date",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::Str("string".into())),
                                    ("description", JsonValue::Str("계약일 YYYY-MM-DD".into())),
                                ]),
                            ),
                            (
                                "balance_date",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::Str("string".into())),
                                    ("description", JsonValue::Str("잔금일(인도일·소유권 이전일) YYYY-MM-DD".into())),
                                ]),
                            ),
                            (
                                "move_in_date",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::Str("string".into())),
                                    ("description", JsonValue::Str("전입(입주)일 YYYY-MM-DD".into())),
                                ]),
                            ),
                            (
                                "region",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::Str("string".into())),
                                    ("description", JsonValue::Str("지역(선택). 예: 서울 강서구 — 관할 주민센터 안내에 사용".into())),
                                ]),
                            ),
                            (
                                "include_ics",
                                JsonValue::obj(vec![
                                    ("type", JsonValue::Str("boolean".into())),
                                    ("default", JsonValue::Bool(false)),
                                    ("description", JsonValue::Str("true면 iCalendar(.ics) 텍스트를 두 번째 텍스트 블록과 structuredContent.ics로 반환".into())),
                                ]),
                            ),
                        ]),
                    ),
                    (
                        "required",
                        JsonValue::Array(vec![
                            JsonValue::Str("contract_date".into()),
                            JsonValue::Str("balance_date".into()),
                            JsonValue::Str("move_in_date".into()),
                        ]),
                    ),
                    ("additionalProperties", JsonValue::Bool(false)),
                ]),
            ),
        ]),
        JsonValue::obj(vec![
            ("name", JsonValue::Str("review_contract_clauses".into())),
            (
                "description",
                JsonValue::Str(
                    "계약서 조항 검토(선택 도구). 공식 법령 MCP(law.go.kr/lawmcp)와 Python 보조 패키지가 연결되지 않아 이 버전에서는 비활성 상태(status: \"disabled\")로 사유와 향후 연결 방법을 안내하고, 부가적으로 핵심 위험 키워드(특약·위약금·원상복구·근저당 등)의 참고용 사전 점검 결과만 분리해 돌려줍니다. 법률 자문이 아닙니다."
                        .into(),
                ),
            ),
            (
                "inputSchema",
                JsonValue::obj(vec![
                    ("type", JsonValue::Str("object".into())),
                    (
                        "properties",
                        JsonValue::obj(vec![(
                            "contract_text",
                            JsonValue::obj(vec![
                                ("type", JsonValue::Str("string".into())),
                                ("description", JsonValue::Str("검토할 계약서 텍스트(임대차·매매 계약서 등)".into())),
                            ]),
                        )]),
                    ),
                    ("required", JsonValue::Array(vec![JsonValue::Str("contract_text".into())])),
                    ("additionalProperties", JsonValue::Bool(false)),
                ]),
            ),
        ]),
    ]
}

// ------------------------------------------------------------------ arguments

pub fn arg_string(args: &JsonValue, key: &str) -> Result<Option<String>, AppError> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Str(s)) => Ok(Some(s.trim().to_string())),
        Some(_) => Err(AppError::InvalidArgument(format!(
            "'{key}' 값은 문자열이어야 합니다"
        ))),
    }
}

pub fn arg_i64(args: &JsonValue, key: &str) -> Result<Option<i64>, AppError> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Int(i)) => Ok(Some(*i)),
        Some(JsonValue::BigInt(s)) => s
            .parse::<i64>()
            .map(Some)
            .map_err(|_| AppError::InvalidArgument(format!("'{key}' 값이 너무 큽니다"))),
        Some(JsonValue::Str(s)) => {
            let t = s.trim().replace(',', "");
            t.parse::<i64>().map(Some).map_err(|_| {
                AppError::InvalidArgument(format!(
                    "'{key}' 값은 원 단위 정수여야 합니다(예: 250000000). 받은 값: '{s}'"
                ))
            })
        }
        Some(_) => Err(AppError::InvalidArgument(format!(
            "'{key}' 값은 원 단위 정수(JSON integer)여야 합니다(예: 250000000)"
        ))),
    }
}

pub fn arg_bool(args: &JsonValue, key: &str) -> Result<Option<bool>, AppError> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(AppError::InvalidArgument(format!(
            "'{key}' 값은 true 또는 false여야 합니다"
        ))),
    }
}

pub fn require_arg_string(args: &JsonValue, key: &str) -> Result<String, AppError> {
    match arg_string(args, key)? {
        Some(s) if !s.is_empty() => Ok(s),
        Some(_) => Err(AppError::InvalidArgument(format!(
            "'{key}' 값이 비어 있습니다"
        ))),
        None => Err(AppError::InvalidArgument(format!(
            "필수 입력 '{key}'가 없습니다"
        ))),
    }
}

pub fn require_arg_i64(args: &JsonValue, key: &str) -> Result<i64, AppError> {
    match arg_i64(args, key)? {
        Some(v) => Ok(v),
        None => Err(AppError::InvalidArgument(format!(
            "필수 입력 '{key}'가 없습니다"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn tool_definitions_have_four_valid_schemas() {
        let defs = tool_definitions();
        assert_eq!(defs.len(), 4);
        for (def, name) in defs.iter().zip(TOOL_NAMES.iter()) {
            assert_eq!(def.get("name").and_then(|v| v.as_str()), Some(*name));
            assert!(!def
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .is_empty());
            let schema = def.get("inputSchema").unwrap();
            assert_eq!(schema.get("type").and_then(|v| v.as_str()), Some("object"));
            assert!(schema.get("properties").unwrap().as_object().is_some());
            assert!(schema.get("required").unwrap().as_array().is_some());
        }
    }

    #[test]
    fn argument_helpers_validate_types() {
        let args = json::parse(r#"{"a":" hi ","n":250000000,"s":"1,000","b":true}"#).unwrap();
        assert_eq!(arg_string(&args, "a").unwrap().as_deref(), Some("hi"));
        assert_eq!(arg_i64(&args, "n").unwrap(), Some(250000000));
        assert_eq!(arg_i64(&args, "s").unwrap(), Some(1000));
        assert_eq!(arg_bool(&args, "b").unwrap(), Some(true));
        assert_eq!(arg_string(&args, "missing").unwrap(), None);
        let bad = json::parse(r#"{"n":1.5,"b":"yes","o":{}}"#).unwrap();
        assert_eq!(arg_i64(&bad, "n").unwrap_err().kind(), "invalid_argument");
        assert_eq!(arg_bool(&bad, "b").unwrap_err().kind(), "invalid_argument");
        assert_eq!(
            arg_string(&bad, "o").unwrap_err().kind(),
            "invalid_argument"
        );
        let bad_str = json::parse(r#"{"d":"2억5천만원"}"#).unwrap();
        assert!(arg_i64(&bad_str, "d")
            .unwrap_err()
            .message_ko()
            .contains("250000000"));
    }

    #[test]
    fn unknown_tool_is_invalid_argument() {
        let providers = crate::adapters::mock::unconfigured_providers();
        let err = call_tool("nope", &JsonValue::obj(vec![]), &providers).unwrap_err();
        assert_eq!(err.kind(), "invalid_argument");
        assert!(err.message_ko().contains("analyze_address"));
    }
}
