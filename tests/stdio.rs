//! End-to-end stdio tests against the real binary (`korea-moving-mcp`).
//!
//! The child process is started with the API key variables removed, so the
//! "no keys configured" path is exercised exactly as a fresh user would see it:
//! every source reports `unconfigured` / "조회하지 못함" and nothing is faked.

use std::io::Write;
use std::process::{Command, Stdio};

use korea_moving_mcp::json::{self, JsonValue};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_korea-moving-mcp")
}

fn run_stdio(input_lines: &[&str]) -> Vec<JsonValue> {
    let mut child = Command::new(bin())
        .env_remove("VWORLD_API_KEY")
        .env_remove("KAKAO_REST_API_KEY")
        .env_remove("DATA_GO_KR_API_KEY")
        .env("KOREA_MOVING_MIN_INTERVAL_MS", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn korea-moving-mcp");
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        for line in input_lines {
            stdin.write_all(line.as_bytes()).unwrap();
            stdin.write_all(b"\n").unwrap();
        }
    }
    let output = child.wait_with_output().expect("wait");
    assert!(
        output.status.success(),
        "서버가 비정상 종료했습니다: {:?}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            json::parse(l).unwrap_or_else(|e| panic!("응답이 JSON이 아닙니다: {l} ({})", e.msg))
        })
        .collect()
}

fn text_of(result: &JsonValue) -> Vec<String> {
    result
        .get("content")
        .and_then(|c| c.as_array())
        .unwrap()
        .iter()
        .map(|c| {
            c.get("text")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string()
        })
        .collect()
}

#[test]
fn full_stdio_handshake_and_tool_calls_without_keys() {
    let lines = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"stdio-test","version":"1.0"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"move_in_checklist","arguments":{"contract_date":"2026-12-20","balance_date":"2027-01-10","move_in_date":"2027-01-12","region":"서울 강서구","include_ics":true}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"analyze_address","arguments":{"address":"서울특별시 강서구 공항대로57길 26"}}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"check_lease_risk","arguments":{"address":"서울특별시 강서구 공항대로57길 26","deposit":250000000}}}"#,
        r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"review_contract_clauses","arguments":{"contract_text":"보증금 3억, 잔금일에 근저당 말소 특약. 위약금 10%."}}}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#,
    ];
    let responses = run_stdio(&lines);
    // 8 requests, one notification → 7 responses in order.
    assert_eq!(responses.len(), 7, "responses: {responses:?}");

    // 1) initialize
    let init = &responses[0];
    assert_eq!(init.get("id"), Some(&JsonValue::Int(1)));
    let result = init.get("result").unwrap();
    assert_eq!(
        result.get("protocolVersion").and_then(|v| v.as_str()),
        Some("2025-06-18")
    );
    let server_info = result.get("serverInfo").unwrap();
    assert_eq!(
        server_info.get("name").and_then(|v| v.as_str()),
        Some("korea-moving-mcp")
    );
    assert_eq!(
        server_info.get("version").and_then(|v| v.as_str()),
        Some("0.1.0")
    );
    assert!(result.get("capabilities").unwrap().get("tools").is_some());
    assert!(result
        .get("instructions")
        .and_then(|v| v.as_str())
        .unwrap()
        .contains("이사"));

    // 2) tools/list
    let list = &responses[1];
    assert_eq!(list.get("id"), Some(&JsonValue::Int(2)));
    let tools = list
        .get("result")
        .unwrap()
        .get("tools")
        .unwrap()
        .as_array()
        .unwrap();
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t.get("name").and_then(|v| v.as_str()))
        .collect();
    assert_eq!(
        names,
        vec![
            "analyze_address",
            "check_lease_risk",
            "move_in_checklist",
            "review_contract_clauses"
        ]
    );

    // 3) move_in_checklist — works with no API keys, returns Markdown + .ics block.
    let checklist = &responses[2];
    assert_eq!(checklist.get("id"), Some(&JsonValue::Int(3)));
    let res = checklist.get("result").unwrap();
    assert_eq!(res.get("isError"), Some(&JsonValue::Bool(false)));
    let blocks = text_of(res);
    assert_eq!(blocks.len(), 2);
    assert!(blocks[0].contains("# 이사 체크리스트"));
    assert!(blocks[0].contains("전입신고 (전입한 날부터 14일 이내)"));
    assert!(blocks[0].contains("2027-01-26 (화)"));
    assert!(blocks[0].contains("https://www.gov.kr/portal/onestopSvc/transferReport"));
    assert!(blocks[0].contains("서울 강서구"));
    assert!(blocks[1].starts_with("BEGIN:VCALENDAR\r\n"));
    assert!(blocks[1].contains("DTSTART;VALUE=DATE:20270112\r\n"));
    assert!(blocks[1].trim_end().ends_with("END:VCALENDAR"));
    let sc = res.get("structuredContent").unwrap();
    assert_eq!(
        sc.get("tool").and_then(|v| v.as_str()),
        Some("move_in_checklist")
    );
    assert_eq!(sc.get("status").and_then(|v| v.as_str()), Some("ok"));
    assert!(sc
        .get("ics")
        .and_then(|v| v.as_str())
        .unwrap()
        .starts_with("BEGIN:VCALENDAR"));
    let events = sc.get("events").unwrap().as_array().unwrap();
    assert!(events.len() >= 10);
    assert_eq!(
        sc.get("key_dates")
            .unwrap()
            .get("move_in_report_deadline")
            .and_then(|v| v.as_str()),
        Some("2027-01-26")
    );

    // 4) analyze_address with no keys → honest unconfigured report, no fake "없음".
    let analyze = &responses[3];
    let res = analyze.get("result").unwrap();
    assert_eq!(res.get("isError"), Some(&JsonValue::Bool(false)));
    let sc = res.get("structuredContent").unwrap();
    assert_eq!(
        sc.get("status").and_then(|v| v.as_str()),
        Some("unconfigured")
    );
    assert_eq!(
        sc.get("location")
            .unwrap()
            .get("status")
            .and_then(|v| v.as_str()),
        Some("unconfigured")
    );
    let err = sc
        .get("location")
        .unwrap()
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap();
    assert!(err.contains("조회하지 못함"));
    assert!(err.contains("VWORLD_API_KEY"));
    assert!(err.contains("https://www.vworld.kr"));
    let md = &text_of(res)[0];
    assert!(md.contains("조회하지 못함"));
    assert!(md.contains("VWORLD_API_KEY"));
    assert!(!md.contains("조회된 매매 거래가 없습니다"));
    assert!(md.contains("## 면책"));

    // 5) check_lease_risk with no keys → still returns checklist + disclaimer.
    let lease = &responses[4];
    let res = lease.get("result").unwrap();
    assert_eq!(res.get("isError"), Some(&JsonValue::Bool(false)));
    let sc = res.get("structuredContent").unwrap();
    assert_eq!(
        sc.get("tool").and_then(|v| v.as_str()),
        Some("check_lease_risk")
    );
    assert_eq!(sc.get("status").and_then(|v| v.as_str()), Some("failed"));
    assert_eq!(sc.get("jeonse_ratio_pct"), Some(&JsonValue::Null));
    assert_eq!(sc.get("registry_checked"), Some(&JsonValue::Bool(false)));
    let disclaimer = sc.get("disclaimer").and_then(|v| v.as_str()).unwrap();
    assert!(disclaimer.contains("법률·재정 판단을 대체하지 않습니다"));
    assert!(disclaimer.contains("등기부등본 등 공적 장부는 조회하지 않았습니다"));
    let md = &text_of(res)[0];
    assert!(md.contains("직접 확인 항목"));
    assert!(md.contains("대법원 인터넷등기소"));
    assert!(md.contains("## 면책"));

    // 6) review_contract_clauses → disabled with reason, keyword screen separated.
    let contract = &responses[5];
    let res = contract.get("result").unwrap();
    let sc = res.get("structuredContent").unwrap();
    assert_eq!(sc.get("status").and_then(|v| v.as_str()), Some("disabled"));
    let reason = sc.get("reason").and_then(|v| v.as_str()).unwrap();
    assert!(reason.contains("law.go.kr/lawmcp"));
    assert_eq!(
        sc.get("legal_clause_review").unwrap().get("available"),
        Some(&JsonValue::Bool(false))
    );
    let screen = sc.get("advisory_keyword_screen").unwrap();
    assert_eq!(screen.get("legal_advice"), Some(&JsonValue::Bool(false)));
    let words: Vec<&str> = screen
        .get("matched_keywords")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m.get("keyword").and_then(|v| v.as_str()))
        .collect();
    assert!(words.contains(&"근저당"));
    assert!(words.contains(&"위약금"));
    let md = &text_of(res)[0];
    assert!(md.contains("비활성"));
    assert!(md.contains("법률 자문"));

    // 7) ping
    assert_eq!(responses[6].get("id"), Some(&JsonValue::Int(7)));
    assert_eq!(responses[6].get("result"), Some(&JsonValue::obj(vec![])));
}

#[test]
fn unknown_tool_and_malformed_messages_return_jsonrpc_errors() {
    let responses = run_stdio(&[
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"no_such_tool","arguments":{}}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"resources/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"move_in_checklist","arguments":{"contract_date":"2026-12-20"}}}"#,
    ]);
    assert_eq!(responses.len(), 3);
    assert_eq!(
        responses[0].get("error").unwrap().get("code"),
        Some(&JsonValue::Int(-32602))
    );
    assert_eq!(
        responses[1].get("error").unwrap().get("code"),
        Some(&JsonValue::Int(-32601))
    );
    // Missing required arguments is a tool-level error the model can read and fix.
    let res = responses[2].get("result").unwrap();
    assert_eq!(res.get("isError"), Some(&JsonValue::Bool(true)));
    let text = &text_of(res)[0];
    assert!(text.contains("balance_date"), "text: {text}");
}

#[test]
fn version_and_doctor_commands() {
    let version = Command::new(bin()).arg("--version").output().unwrap();
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        "korea-moving-mcp 0.1.0"
    );

    let doctor = Command::new(bin())
        .arg("doctor")
        .env_remove("VWORLD_API_KEY")
        .env_remove("KAKAO_REST_API_KEY")
        .env_remove("DATA_GO_KR_API_KEY")
        .output()
        .unwrap();
    assert!(doctor.status.success());
    let out = String::from_utf8_lossy(&doctor.stdout);
    assert!(out.contains("VWORLD_API_KEY: 미설정"));
    assert!(out.contains("move_in_checklist: API 키 없이 동작"));
    assert!(out.contains("review_contract_clauses: 비활성"));

    let bad = Command::new(bin()).arg("bogus-command").output().unwrap();
    assert_eq!(bad.status.code(), Some(2));
    let help = Command::new(bin()).arg("help").output().unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("korea-moving-mcp"));
}
