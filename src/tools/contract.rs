//! `review_contract_clauses` — 선택 도구.
//!
//! 이 버전에서는 법령 MCP(law.go.kr/lawmcp)와 Python 보조 패키지(python/)가
//! 연결되어 있지 않으므로 **비활성 상태(`status: "disabled"`)와 사유, 향후 연결
//! 방법**을 정직하게 안내한다. 조용히 성공한 척하지 않는다. 대신 사용자가 계약서
//! 문구를 빠르게 훑어볼 수 있도록 핵심 위험 키워드의 "참고용 사전 점검"을
//! 별도 섹션(`advisory_keyword_screen`)으로 분리해 제공한다. 법률 자문이 아니다.

use crate::error::AppError;
use crate::json::JsonValue;
use crate::report::md_cell;
use crate::tools::{require_arg_string, ToolOutput};

pub const REASON: &str = "법령 MCP(law.go.kr/lawmcp)와 Python 보조 패키지(python/)가 이 실행 환경에 연결되지 않아 조항별 법령 대조를 수행하지 않았습니다. 이 도구는 비활성 상태입니다.";

pub const DISCLAIMER: &str = "아래 키워드 점검은 계약서 문구에서 눈여겨볼 단어를 찾아 안내할 뿐 법률 자문이 아니며, 조항의 효력·위법성·손해배상 범위를 판단하지 않습니다. 계약 전 변호사·공인중개사 등 전문가의 검토를 받으세요.";

#[derive(Debug, Clone, Copy)]
pub struct RiskKeyword {
    pub keyword: &'static str,
    pub category: &'static str,
    pub guidance: &'static str,
}

/// Core risk keywords screened in `advisory_keyword_screen`.
pub const RISK_KEYWORDS: &[RiskKeyword] = &[
    RiskKeyword { keyword: "특약", category: "계약", guidance: "특약 사항이 서면으로 적혀 있고 양쪽 서명·날인이 있는지 확인. 구두 약속은 증명이 어렵습니다." },
    RiskKeyword { keyword: "위약금", category: "해제", guidance: "위약금·손해배상 예정액이 과도하지 않은지, 누구의 귀책 사유인지 기준이 명확한지 확인." },
    RiskKeyword { keyword: "손해배상", category: "해제", guidance: "손해배상 범위가 실제 손해를 넘어 과도하게 정해져 있지 않은지 확인." },
    RiskKeyword { keyword: "원상복구", category: "시설", guidance: "원상복구 범위가 어디까지인지(자연마모 제외 여부, 입주 시 상태 사진·기록) 확인." },
    RiskKeyword { keyword: "근저당", category: "권리", guidance: "근저당권이 있다면 '잔금일까지 말소' 특약과 말소 확인 절차를 계약서에 명시." },
    RiskKeyword { keyword: "저당권", category: "권리", guidance: "저당권·근저당권 설정 여부와 말소 조건을 등기부등본으로 확인." },
    RiskKeyword { keyword: "가압류", category: "권리", guidance: "가압류·압류가 있으면 경매 위험이 있으므로 해제 조건을 확인." },
    RiskKeyword { keyword: "신탁", category: "권리", guidance: "신탁등기 된 주택은 신탁회사의 임대차 동의가 없으면 보호받기 어렵습니다." },
    RiskKeyword { keyword: "보증금", category: "금액", guidance: "보증금 반환 시기·방법(잔금일, 이사 후)과 반환 지연 시 조항 확인." },
    RiskKeyword { keyword: "계약금", category: "금액", guidance: "계약금 반환·몰취 조건(해제 사유별)이 명확한지 확인." },
    RiskKeyword { keyword: "잔금", category: "금액", guidance: "잔금 지급 조건(근저당 말소·선순위 채권 확인 후 지급)을 명시." },
    RiskKeyword { keyword: "중개보수", category: "비용", guidance: "중개보수가 법정 요율 상한 이내인지 확인." },
    RiskKeyword { keyword: "중개수수료", category: "비용", guidance: "중개수수료가 법정 요율 상한 이내인지 확인." },
    RiskKeyword { keyword: "관리비", category: "비용", guidance: "관리비 항목·선납 여부·인상 조건 확인." },
    RiskKeyword { keyword: "대출", category: "금융", guidance: "전세자금대출 실행 조건과 근저당 설정 순서를 확인." },
    RiskKeyword { keyword: "권리금", category: "금액", guidance: "상가 임대차라면 권리금 회수 기회(신규 임차인) 관련 조항 확인." },
    RiskKeyword { keyword: "갱신", category: "기간", guidance: "계약갱신청구권·묵시적 갱신 여부와 갱신 거절 사유 확인." },
    RiskKeyword { keyword: "해지", category: "해제", guidance: "해지·해제 사유와 통지 절차, 위약금 조건 확인." },
    RiskKeyword { keyword: "수선", category: "시설", guidance: "수선·보수의무가 임대인·임차인 중 누구에게 있는지 확인." },
    RiskKeyword { keyword: "전대", category: "계약", guidance: "전대·권리양도 제한 조건 확인." },
    RiskKeyword { keyword: "확정일자", category: "신고", guidance: "확정일자·전입신고 관련 조항과 불가 조건이 없는지 확인." },
    RiskKeyword { keyword: "반려동물", category: "생활", guidance: "반려동물 사육 제한·원상복구 조건 확인." },
];

#[derive(Debug, Clone, PartialEq)]
pub struct KeywordHit {
    pub keyword: &'static str,
    pub category: &'static str,
    pub guidance: &'static str,
    pub count: usize,
}

pub fn screen_keywords(text: &str) -> Vec<KeywordHit> {
    let mut hits = Vec::new();
    for kw in RISK_KEYWORDS {
        let count = text.matches(kw.keyword).count();
        if count > 0 {
            hits.push(KeywordHit {
                keyword: kw.keyword,
                category: kw.category,
                guidance: kw.guidance,
                count,
            });
        }
    }
    hits.sort_by(|a, b| b.count.cmp(&a.count).then(a.keyword.cmp(b.keyword)));
    hits
}

pub fn run(args: &JsonValue) -> Result<ToolOutput, AppError> {
    let text = require_arg_string(args, "contract_text")?;
    let generated_at = crate::util::date::now_kst_iso();
    let today = crate::util::date::today_kst().to_iso();
    let hits = screen_keywords(&text);
    let char_count = text.chars().count();
    let line_count = text.lines().count();

    let how_to_enable = [
        "공식 법령 MCP(law.go.kr/lawmcp)에 연결하면 계약서 조항과 관련 법령(주택임대차보호법·민법 등)을 대조하는 기능을 활성화할 수 있습니다: https://www.law.go.kr/lawmcp",
        "계약서 텍스트 전처리·HWP/HWPX 파싱이 필요하면 python/ 보조 패키지를 uvx로 실행하도록 Rust 서버에 연결합니다(README의 python/ 절과 docs/decisions.md 참고).",
        "v0.1.0은 법령 MCP·Python 보조 패키지를 번들하지 않으므로 이 도구는 항상 status: \"disabled\"를 반환합니다.",
    ];

    // ---- Markdown
    let mut md = String::new();
    md.push_str("# 계약서 조항 검토 — 비활성(disabled)\n\n");
    md.push_str(&format!(
        "- 생성 시각: {generated_at} · 조회 기준일: {today}\n"
    ));
    md.push_str("- 상태: **disabled** — 조항별 법령 대조는 수행하지 않았습니다\n");
    md.push_str(&format!("- 사유: {REASON}\n\n"));

    md.push_str("## 향후 연결 방법\n");
    for (i, h) in how_to_enable.iter().enumerate() {
        md.push_str(&format!("{}. {h}\n", i + 1));
    }
    md.push('\n');

    md.push_str(
        "## 참고용 키워드 사전 점검 (법률 자문 아님 · 비활성 도구의 부가 정보) [advisory_only]\n",
    );
    md.push_str(&format!(
        "- 입력 계약서: {}자 · {}줄 · 법령 대조 없이 키워드만 확인\n",
        char_count, line_count
    ));
    md.push_str(&format!("- {DISCLAIMER}\n\n"));
    if hits.is_empty() {
        md.push_str("- 위험 키워드 목록에서 발견된 단어가 없습니다. 키워드가 없다고 안전한 계약은 아닙니다.\n");
    } else {
        md.push_str("| 키워드 | 분류 | 횟수 | 눈여겨볼 점 |\n|---|---|---:|---|\n");
        for h in &hits {
            md.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                h.keyword,
                h.category,
                h.count,
                md_cell(h.guidance)
            ));
        }
        md.push('\n');
    }
    md.push_str(&format!("## 면책\n\n{DISCLAIMER}\n"));

    // ---- Structured JSON
    let hits_json: Vec<JsonValue> = hits
        .iter()
        .map(|h| {
            JsonValue::obj(vec![
                ("keyword", JsonValue::Str(h.keyword.to_string())),
                ("category", JsonValue::Str(h.category.to_string())),
                ("count", JsonValue::Int(h.count as i64)),
                ("guidance", JsonValue::Str(h.guidance.to_string())),
            ])
        })
        .collect();

    let structured = JsonValue::obj(vec![
        ("tool", JsonValue::Str("review_contract_clauses".into())),
        ("generated_at", JsonValue::Str(generated_at)),
        ("as_of", JsonValue::Str(today)),
        ("status", JsonValue::Str("disabled".into())),
        ("reason", JsonValue::Str(REASON.into())),
        (
            "how_to_enable",
            JsonValue::Array(how_to_enable.iter().map(|s| JsonValue::Str(s.to_string())).collect()),
        ),
        (
            "legal_clause_review",
            JsonValue::obj(vec![
                ("available", JsonValue::Bool(false)),
                ("provider", JsonValue::Str("law.go.kr/lawmcp".into())),
                ("message", JsonValue::Str("실행되지 않음 — 연결되지 않은 외부 법령 MCP".into())),
            ]),
        ),
        (
            "advisory_keyword_screen",
            JsonValue::obj(vec![
                ("status", JsonValue::Str("advisory_only".into())),
                ("legal_advice", JsonValue::Bool(false)),
                ("disclaimer", JsonValue::Str(DISCLAIMER.into())),
                (
                    "input_stats",
                    JsonValue::obj(vec![
                        ("char_count", JsonValue::Int(char_count as i64)),
                        ("line_count", JsonValue::Int(line_count as i64)),
                    ]),
                ),
                ("matched_keywords", JsonValue::Array(hits_json)),
                (
                    "screened_keywords",
                    JsonValue::Array(RISK_KEYWORDS.iter().map(|k| JsonValue::Str(k.keyword.to_string())).collect()),
                ),
                (
                    "note",
                    JsonValue::Str("키워드가 발견되지 않아도 안전한 계약은 아닙니다. 이 점검은 법령·판례를 조회하지 않습니다.".into()),
                ),
            ]),
        ),
        ("disclaimer", JsonValue::Str(DISCLAIMER.into())),
    ]);

    Ok(ToolOutput::ok(md, structured))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn returns_disabled_status_with_reason_and_how_to_enable() {
        let args = json::parse(r#"{"contract_text":"보증금은 3억원, 잔금일에 근저당을 말소하기로 한다. 위약금은 보증금의 10%로 하며 원상복구 특약을 둔다."}"#).unwrap();
        let out = run(&args).unwrap();
        assert!(!out.is_error);
        assert_eq!(
            out.structured.get("status").and_then(|v| v.as_str()),
            Some("disabled")
        );
        let reason = out
            .structured
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap();
        assert!(reason.contains("law.go.kr/lawmcp"));
        assert!(reason.contains("Python"));
        let how = out
            .structured
            .get("how_to_enable")
            .unwrap()
            .as_array()
            .unwrap();
        assert!(how.len() >= 2);
        let legal = out.structured.get("legal_clause_review").unwrap();
        assert_eq!(legal.get("available"), Some(&JsonValue::Bool(false)));
        assert!(out.markdown.contains("status") || out.markdown.contains("disabled"));
        assert!(out.markdown.contains("비활성"));
        assert!(out.markdown.contains("법률 자문"));
    }

    #[test]
    fn screens_keywords_separately_from_legal_review() {
        let args = json::parse(r#"{"contract_text":"보증금은 3억원, 잔금일에 근저당을 말소하기로 한다. 위약금은 보증금의 10%로 하며 원상복구 특약을 둔다. 근저당 말소 특약."}"#).unwrap();
        let out = run(&args).unwrap();
        let screen = out.structured.get("advisory_keyword_screen").unwrap();
        assert_eq!(
            screen.get("status").and_then(|v| v.as_str()),
            Some("advisory_only")
        );
        assert_eq!(screen.get("legal_advice"), Some(&JsonValue::Bool(false)));
        let matched = screen.get("matched_keywords").unwrap().as_array().unwrap();
        let words: Vec<&str> = matched
            .iter()
            .filter_map(|m| m.get("keyword").and_then(|v| v.as_str()))
            .collect();
        assert!(words.contains(&"근저당"));
        assert!(words.contains(&"특약"));
        assert!(words.contains(&"위약금"));
        assert!(words.contains(&"원상복구"));
        assert!(words.contains(&"보증금"));
        assert!(words.contains(&"잔금"));
        let koj = matched
            .iter()
            .find(|m| m.get("keyword").and_then(|v| v.as_str()) == Some("근저당"))
            .unwrap();
        assert_eq!(
            koj.get("count").and_then(|v| match v {
                JsonValue::Int(i) => Some(*i),
                _ => None,
            }),
            Some(2)
        );
    }

    #[test]
    fn empty_keyword_screen_is_explicit() {
        let args = json::parse(r#"{"contract_text":"갑과 을은 성실히 계약을 이행한다."}"#).unwrap();
        let out = run(&args).unwrap();
        let matched = out
            .structured
            .get("advisory_keyword_screen")
            .unwrap()
            .get("matched_keywords")
            .unwrap()
            .as_array()
            .unwrap();
        assert!(matched.is_empty());
        assert!(out.markdown.contains("발견된 단어가 없습니다"));
    }

    #[test]
    fn missing_contract_text_is_invalid_argument() {
        let args = json::parse(r#"{}"#).unwrap();
        let err = run(&args).unwrap_err();
        assert_eq!(err.kind(), "invalid_argument");
        assert!(err.message_ko().contains("contract_text"));
        let args = json::parse(r#"{"contract_text":"   "}"#).unwrap();
        assert_eq!(run(&args).unwrap_err().kind(), "invalid_argument");
    }
}
