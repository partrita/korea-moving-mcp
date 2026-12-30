//! Shared parsing for data.go.kr JSON envelopes
//! (`{"response":{"header":{"resultCode":"00",…},"body":{"items":…,"totalCount":…}}}`).

use crate::error::AppError;
use crate::json::{self, JsonValue};

#[derive(Debug, Clone, PartialEq)]
pub struct GokrPage {
    pub items: Vec<JsonValue>,
    pub total_count: usize,
}

fn str_of(v: &JsonValue, key: &str) -> Option<String> {
    match v.get(key) {
        Some(JsonValue::Str(s)) => Some(s.trim().to_string()),
        Some(JsonValue::Int(n)) => Some(n.to_string()),
        Some(JsonValue::BigInt(s)) => Some(s.clone()),
        Some(JsonValue::Float(f)) => Some(f.to_string()),
        _ => None,
    }
}

/// Parse a data.go.kr JSON response envelope.
pub fn parse_gokr_json(body: &str) -> Result<GokrPage, AppError> {
    let root = json::parse(body).map_err(|e| {
        let snippet: String = body.trim().chars().take(100).collect();
        AppError::Parse(format!(
            "공공데이터 JSON 오류({}; 응답: {})",
            e.msg,
            snippet.split_whitespace().collect::<Vec<_>>().join(" ")
        ))
    })?;

    if let Some(gw) = root.get("OpenAPI_ServiceResponse") {
        let code = gw
            .find("returnReasonCode")
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .or_else(|| str_of_in(gw, "cm_Message", "returnReasonCode"))
            .unwrap_or_else(|| "UNKNOWN".to_string());
        return Err(map_code(&code, "SERVICE ERROR"));
    }

    let response = root
        .get("response")
        .ok_or_else(|| AppError::Parse("응답에 response가 없습니다".to_string()))?;
    let header = response.get("header");
    let code = header
        .and_then(|h| str_of(h, "resultCode"))
        .unwrap_or_default();
    let msg = header
        .and_then(|h| str_of(h, "resultMsg"))
        .unwrap_or_default();
    if !matches!(code.as_str(), "00" | "000" | "0" | "NORMAL_CODE") {
        if code == "03" {
            return Ok(GokrPage {
                items: Vec::new(),
                total_count: 0,
            });
        }
        return Err(map_code(&code, &msg));
    }

    let body_node = response.get("body");
    let total_count = body_node
        .and_then(|b| str_of(b, "totalCount"))
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let mut items: Vec<JsonValue> = Vec::new();
    if let Some(items_node) = body_node.and_then(|b| b.get("items")) {
        match items_node {
            JsonValue::Str(_) => {} // empty string when there are no rows
            JsonValue::Array(arr) => items.extend(arr.iter().cloned()),
            JsonValue::Object(_) => match items_node.get("item") {
                Some(JsonValue::Array(arr)) => items.extend(arr.iter().cloned()),
                Some(other) if !matches!(other, JsonValue::Null) => items.push(other.clone()),
                _ => {}
            },
            _ => {}
        }
    }
    let total_count = total_count.max(items.len());
    Ok(GokrPage { items, total_count })
}

fn str_of_in(v: &JsonValue, parent_key: &str, key: &str) -> Option<String> {
    v.get(parent_key).and_then(|p| str_of(p, key))
}

/// Same code table as MOLIT XML (data.go.kr common gateway codes).
pub fn map_code(code: &str, msg: &str) -> AppError {
    let hint = match code {
        "10" => "요청 파라미터가 올바르지 않습니다",
        "11" => "필수 요청 파라미터가 없습니다",
        "12" => "해당 오픈API 서비스가 없거나 폐기되었습니다",
        "20" => "서비스 키가 누락되었습니다",
        "22" => "일일 호출 한도를 초과했습니다",
        "30" => "서비스 키가 이 API에 등록(활용신청)되지 않았습니다",
        "31" => "서비스 키 사용 기한이 만료되었습니다",
        "32" => "등록되지 않은 IP입니다",
        "33" => "서명되지 않은 호출입니다",
        _ => "알 수 없는 오류입니다",
    };
    match code {
        "22" => AppError::Quota(format!("{code} {msg} — {hint}")),
        "20" | "30" | "31" | "32" | "33" => AppError::Auth(format!("{code} {msg} — {hint}")),
        _ => AppError::Api {
            code: code.to_string(),
            message: format!("{msg} — {hint}"),
        },
    }
}

trait FindValue {
    fn find(&self, key: &str) -> Option<&JsonValue>;
}

impl FindValue for JsonValue {
    fn find(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(entries) => {
                if let Some((_, v)) = entries.iter().find(|(k, _)| k == key) {
                    return Some(v);
                }
                entries.iter().find_map(|(_, v)| v.find(key))
            }
            JsonValue::Array(items) => items.iter().find_map(|v| v.find(key)),
            _ => None,
        }
    }
}

pub fn text(v: &JsonValue, key: &str) -> Option<String> {
    str_of(v, key).filter(|s| !s.is_empty())
}

pub fn number(v: &JsonValue, key: &str) -> Option<f64> {
    match v.get(key) {
        Some(JsonValue::Float(f)) => Some(*f),
        Some(JsonValue::Int(i)) => Some(*i as f64),
        Some(JsonValue::Str(s)) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_array_items() {
        let body = r#"{"response":{"header":{"resultCode":"00","resultMsg":"NORMAL_CODE"},"body":{"items":{"item":[{"nodenm":"등촌역","nodeno":123},{"nodenm":"강서구청","nodeno":456}]},"numOfRows":10,"pageNo":1,"totalCount":2}}}"#;
        let page = parse_gokr_json(body).unwrap();
        assert_eq!(page.total_count, 2);
        assert_eq!(page.items.len(), 2);
        assert_eq!(text(&page.items[0], "nodenm").as_deref(), Some("등촌역"));
        assert_eq!(number(&page.items[0], "nodeno"), Some(123.0));
    }

    #[test]
    fn parses_single_object_item_and_empty_string_items() {
        let single = r#"{"response":{"header":{"resultCode":"00","resultMsg":"NORMAL_CODE"},"body":{"items":{"item":{"nodenm":"하나뿐"}},"totalCount":1}}}"#;
        let page = parse_gokr_json(single).unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(text(&page.items[0], "nodenm").as_deref(), Some("하나뿐"));

        let empty = r#"{"response":{"header":{"resultCode":"00","resultMsg":"NORMAL_CODE"},"body":{"items":"","numOfRows":10,"pageNo":1,"totalCount":0}}}"#;
        let page = parse_gokr_json(empty).unwrap();
        assert_eq!(page.total_count, 0);
        assert!(page.items.is_empty());
    }

    #[test]
    fn maps_error_codes_and_nodata() {
        let auth = r#"{"response":{"header":{"resultCode":"30","resultMsg":"SERVICE_KEY_IS_NOT_REGISTERED_ERROR"}}}"#;
        assert_eq!(parse_gokr_json(auth).unwrap_err().kind(), "auth");
        let quota = r#"{"response":{"header":{"resultCode":"22","resultMsg":"LIMITED_NUMBER_OF_SERVICE_REQUESTS_EXCEEDS"}}}"#;
        assert_eq!(parse_gokr_json(quota).unwrap_err().kind(), "quota");
        let nodata = r#"{"response":{"header":{"resultCode":"03","resultMsg":"NODATA_ERROR"}}}"#;
        assert_eq!(parse_gokr_json(nodata).unwrap().items.len(), 0);
        let html = "<html>blocked</html>";
        assert_eq!(parse_gokr_json(html).unwrap_err().kind(), "parse");
    }
}
