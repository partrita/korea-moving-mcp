//! MCP stdio server (JSON-RPC 2.0, newline-delimited JSON; Content-Length
//! framing is also accepted on input for older clients).
//!
//! Supported requests: `initialize`, `ping`, `tools/list`, `tools/call`.
//! Notifications (`notifications/initialized`, `notifications/cancelled`, …)
//! are accepted and produce no response.

use std::io::{BufRead, Write};

use crate::adapters::Providers;
use crate::error::AppError;
use crate::json::{self, JsonValue};
use crate::tools::{call_tool, tool_definitions, ToolOutput, TOOL_NAMES};

pub const SERVER_NAME: &str = "korea-moving-mcp";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Latest MCP protocol revision this server implements.
pub const LATEST_PROTOCOL: &str = "2025-06-18";
pub const SUPPORTED_PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

pub const INSTRUCTIONS: &str = "한국 이사 의사결정용 MCP 서버입니다. 주소 하나로 실거래가·전세가율(analyze_address, check_lease_risk), 이사 체크리스트(move_in_checklist), 계약서 조항 검토 상태(review_contract_clauses)를 제공합니다. API 키가 없는 항목은 '조회하지 못함(사유)'으로 표시됩니다.";

pub struct Server {
    providers: Providers,
    initialized: bool,
}

impl Server {
    pub fn new(providers: Providers) -> Server {
        Server {
            providers,
            initialized: false,
        }
    }

    /// Handle one JSON-RPC message. Returns the serialized response, or `None`
    /// for notifications.
    pub fn handle_message(&mut self, text: &str) -> Option<String> {
        let msg = match json::parse(text) {
            Ok(v) => v,
            Err(e) => {
                return Some(error_response(
                    &JsonValue::Null,
                    -32700,
                    &format!("Parse error: {}", e.msg),
                ));
            }
        };
        let Some(method) = msg
            .get("method")
            .and_then(|m| m.as_str())
            .map(|s| s.to_string())
        else {
            return Some(error_response(
                msg.get("id").unwrap_or(&JsonValue::Null),
                -32600,
                "Invalid Request: method가 없습니다",
            ));
        };
        let id = msg.get("id").cloned();
        let params = msg.get("params").cloned().unwrap_or(JsonValue::Null);

        // Notification: no id → never respond.
        let Some(id) = id else {
            if method == "notifications/initialized" {
                self.initialized = true;
            }
            return None;
        };

        let result = match method.as_str() {
            "initialize" => self.handle_initialize(&params),
            "ping" => Ok(JsonValue::obj(vec![])),
            "tools/list" => Ok(JsonValue::obj(vec![(
                "tools",
                JsonValue::Array(tool_definitions()),
            )])),
            "tools/call" => self.handle_tools_call(&params),
            other => Err(RpcError::method_not_found(other)),
        };

        Some(match result {
            Ok(value) => success_response(&id, value),
            Err(e) => error_response(&id, e.code, &e.message),
        })
    }

    fn handle_initialize(&mut self, params: &JsonValue) -> Result<JsonValue, RpcError> {
        let requested = params
            .get("protocolVersion")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let negotiated = if SUPPORTED_PROTOCOLS.contains(&requested) {
            requested.to_string()
        } else {
            LATEST_PROTOCOL.to_string()
        };
        self.initialized = true;
        Ok(JsonValue::obj(vec![
            ("protocolVersion", JsonValue::Str(negotiated)),
            (
                "capabilities",
                JsonValue::obj(vec![(
                    "tools",
                    JsonValue::obj(vec![("listChanged", JsonValue::Bool(false))]),
                )]),
            ),
            (
                "serverInfo",
                JsonValue::obj(vec![
                    ("name", JsonValue::Str(SERVER_NAME.to_string())),
                    ("version", JsonValue::Str(SERVER_VERSION.to_string())),
                ]),
            ),
            ("instructions", JsonValue::Str(INSTRUCTIONS.to_string())),
        ]))
    }

    fn handle_tools_call(&mut self, params: &JsonValue) -> Result<JsonValue, RpcError> {
        let Some(name) = params.get("name").and_then(|v| v.as_str()) else {
            return Err(RpcError::invalid_params("tools/call 에 'name'이 없습니다"));
        };
        if !TOOL_NAMES.contains(&name) {
            return Err(RpcError::invalid_params(&format!(
                "알 수 없는 도구입니다: '{name}' (사용 가능: {})",
                TOOL_NAMES.join(", ")
            )));
        }
        let args = match params.get("arguments") {
            None | Some(JsonValue::Null) => JsonValue::obj(vec![]),
            Some(v) if v.as_object().is_some() => v.clone(),
            Some(_) => {
                return Err(RpcError::invalid_params(
                    "'arguments'는 JSON 객체여야 합니다",
                ))
            }
        };

        match call_tool(name, &args, &self.providers) {
            Ok(out) => Ok(tool_result_json(out)),
            Err(AppError::InvalidArgument(message)) => Ok(tool_result_json(ToolOutput::error(
                format!("입력값이 올바르지 않습니다: {message}"),
            ))),
            Err(other) => Ok(tool_result_json(ToolOutput::error(other.message_ko()))),
        }
    }
}

/// Convert a tool outcome into an MCP `CallToolResult`.
pub fn tool_result_json(out: ToolOutput) -> JsonValue {
    let mut content = vec![JsonValue::obj(vec![
        ("type", JsonValue::Str("text".to_string())),
        ("text", JsonValue::Str(out.markdown)),
    ])];
    for extra in out.extra_text {
        content.push(JsonValue::obj(vec![
            ("type", JsonValue::Str("text".to_string())),
            ("text", JsonValue::Str(extra)),
        ]));
    }
    JsonValue::obj(vec![
        ("content", JsonValue::Array(content)),
        ("structuredContent", out.structured),
        ("isError", JsonValue::Bool(out.is_error)),
    ])
}

struct RpcError {
    code: i64,
    message: String,
}

impl RpcError {
    fn method_not_found(method: &str) -> RpcError {
        RpcError {
            code: -32601,
            message: format!("Method not found: {method}"),
        }
    }
    fn invalid_params(msg: &str) -> RpcError {
        RpcError {
            code: -32602,
            message: format!("Invalid params: {msg}"),
        }
    }
}

fn success_response(id: &JsonValue, result: JsonValue) -> String {
    json::dump_compact(&JsonValue::obj(vec![
        ("jsonrpc", JsonValue::Str("2.0".to_string())),
        ("id", id.clone()),
        ("result", result),
    ]))
}

fn error_response(id: &JsonValue, code: i64, message: &str) -> String {
    json::dump_compact(&JsonValue::obj(vec![
        ("jsonrpc", JsonValue::Str("2.0".to_string())),
        ("id", id.clone()),
        (
            "error",
            JsonValue::obj(vec![
                ("code", JsonValue::Int(code)),
                ("message", JsonValue::Str(message.to_string())),
            ]),
        ),
    ]))
}

/// Read one message: newline-delimited JSON, or `Content-Length:` framed.
pub fn read_message<R: BufRead>(reader: &mut R) -> std::io::Result<Option<String>> {
    loop {
        let mut line = Vec::new();
        let n = reader.read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&line).trim().to_string();
        if text.is_empty() {
            continue;
        }
        if text.to_ascii_lowercase().starts_with("content-length:") {
            let len: usize = text
                .split_once(':')
                .and_then(|(_, v)| v.trim().parse().ok())
                .unwrap_or(0);
            // Consume the rest of the headers up to the blank line.
            loop {
                let mut header = Vec::new();
                let n = reader.read_until(b'\n', &mut header)?;
                if n == 0 {
                    break;
                }
                let h = String::from_utf8_lossy(&header).trim().to_string();
                if h.is_empty() {
                    break;
                }
            }
            if len == 0 {
                continue;
            }
            let mut body = vec![0u8; len];
            reader.read_exact(&mut body)?;
            let msg = String::from_utf8_lossy(&body).trim().to_string();
            if msg.is_empty() {
                continue;
            }
            return Ok(Some(msg));
        }
        return Ok(Some(text));
    }
}

/// Serve MCP over the given streams until EOF.
pub fn serve<R: BufRead, W: Write>(
    providers: Providers,
    mut input: R,
    mut output: W,
) -> std::io::Result<()> {
    let mut server = Server::new(providers);
    while let Some(message) = read_message(&mut input)? {
        if let Some(response) = server.handle_message(&message) {
            output.write_all(response.as_bytes())?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::mock::{self, MockGeocoder};
    use crate::adapters::Providers;

    fn mock_providers() -> Providers {
        Providers::mocked(
            Box::new(MockGeocoder {
                result: Ok(mock::sample_geocode()),
            }),
            Box::new(mock::MockDeals {
                sales: vec![
                    mock::sale("래미안", "등촌동", 84.5, 800_000_000),
                    mock::sale("래미안", "등촌동", 84.5, 820_000_000),
                    mock::sale("래미안", "등촌동", 59.5, 600_000_000),
                ],
                rents: vec![
                    mock::rent("래미안", "등촌동", 84.5, 500_000_000, 0),
                    mock::rent("래미안", "등촌동", 84.5, 520_000_000, 0),
                ],
                error: None,
                fail_months: vec![],
                active_month: Some("202611".to_string()),
            }),
            Box::new(mock::sample_transit()),
            Box::new(mock::sample_schools()),
        )
    }

    fn parse(text: &str) -> JsonValue {
        json::parse(text).unwrap()
    }

    #[test]
    fn initialize_negotiates_protocol_and_reports_capabilities() {
        let mut server = Server::new(mock_providers());
        let resp = server
            .handle_message(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#)
            .unwrap();
        let v = parse(&resp);
        assert_eq!(v.get("jsonrpc").and_then(|x| x.as_str()), Some("2.0"));
        assert_eq!(v.get("id"), Some(&JsonValue::Int(1)));
        let result = v.get("result").unwrap();
        assert_eq!(
            result.get("protocolVersion").and_then(|x| x.as_str()),
            Some("2025-06-18")
        );
        assert_eq!(
            result
                .get("capabilities")
                .unwrap()
                .get("tools")
                .unwrap()
                .get("listChanged"),
            Some(&JsonValue::Bool(false))
        );
        assert_eq!(
            result
                .get("serverInfo")
                .unwrap()
                .get("name")
                .and_then(|x| x.as_str()),
            Some("korea-moving-mcp")
        );
        assert_eq!(
            result
                .get("serverInfo")
                .unwrap()
                .get("version")
                .and_then(|x| x.as_str()),
            Some("0.1.0")
        );

        // Unknown requested version → server answers with its latest.
        let resp = server
            .handle_message(r#"{"jsonrpc":"2.0","id":"abc","method":"initialize","params":{"protocolVersion":"2099-01-01"}}"#)
            .unwrap();
        let v = parse(&resp);
        assert_eq!(
            v.get("result")
                .unwrap()
                .get("protocolVersion")
                .and_then(|x| x.as_str()),
            Some(LATEST_PROTOCOL)
        );
        assert_eq!(v.get("id").and_then(|x| x.as_str()), Some("abc"));
    }

    #[test]
    fn notifications_get_no_response() {
        let mut server = Server::new(mock_providers());
        assert!(server
            .handle_message(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .is_none());
        assert!(server
            .handle_message(
                r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#
            )
            .is_none());
    }

    #[test]
    fn ping_and_tools_list() {
        let mut server = Server::new(mock_providers());
        let v = parse(
            &server
                .handle_message(r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#)
                .unwrap(),
        );
        assert_eq!(v.get("result"), Some(&JsonValue::obj(vec![])));

        let v = parse(
            &server
                .handle_message(r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#)
                .unwrap(),
        );
        let tools = v
            .get("result")
            .unwrap()
            .get("tools")
            .unwrap()
            .as_array()
            .unwrap();
        let names: Vec<&str> = tools
            .iter()
            .filter_map(|t| t.get("name").and_then(|x| x.as_str()))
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
        for t in tools {
            assert!(t.get("inputSchema").unwrap().get("properties").is_some());
        }
    }

    #[test]
    fn tools_call_analyze_address_with_mocks() {
        let mut server = Server::new(mock_providers());
        let req = r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"analyze_address","arguments":{"address":"서울특별시 강서구 공항대로57길 26"}}}"#;
        let v = parse(&server.handle_message(req).unwrap());
        let result = v.get("result").unwrap();
        assert_eq!(result.get("isError"), Some(&JsonValue::Bool(false)));
        let content = result.get("content").unwrap().as_array().unwrap();
        assert_eq!(content.len(), 1);
        let text = content[0].get("text").and_then(|x| x.as_str()).unwrap();
        assert!(text.contains("# 이사 분석 리포트"));
        assert!(text.contains("등촌역"));
        assert!(text.contains("서울등촌초등학교"));
        let structured = result.get("structuredContent").unwrap();
        assert_eq!(
            structured.get("tool").and_then(|x| x.as_str()),
            Some("analyze_address")
        );
        assert_eq!(
            structured.get("status").and_then(|x| x.as_str()),
            Some("ok")
        );
        assert_eq!(
            structured.get("deals").unwrap().get("jeonse_ratio_pct"),
            Some(&JsonValue::Float(63.7))
        );
    }

    #[test]
    fn tools_call_move_in_checklist_returns_two_content_blocks_with_ics() {
        let mut server = Server::new(mock_providers());
        let req = r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"move_in_checklist","arguments":{"contract_date":"2026-12-20","balance_date":"2027-01-10","move_in_date":"2027-01-12","include_ics":true}}}"#;
        let v = parse(&server.handle_message(req).unwrap());
        let result = v.get("result").unwrap();
        let content = result.get("content").unwrap().as_array().unwrap();
        assert_eq!(content.len(), 2);
        assert!(content[1]
            .get("text")
            .and_then(|x| x.as_str())
            .unwrap()
            .starts_with("BEGIN:VCALENDAR"));
        assert_eq!(result.get("isError"), Some(&JsonValue::Bool(false)));
        assert!(result
            .get("structuredContent")
            .unwrap()
            .get("ics")
            .and_then(|x| x.as_str())
            .unwrap()
            .contains("END:VCALENDAR"));
    }

    #[test]
    fn tools_call_errors_are_reported() {
        let mut server = Server::new(mock_providers());
        // Unknown tool → JSON-RPC -32602.
        let v = parse(&server.handle_message(r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#).unwrap());
        assert_eq!(
            v.get("error").unwrap().get("code"),
            Some(&JsonValue::Int(-32602))
        );
        // Missing required argument → tool result with isError true (model can fix and retry).
        let v = parse(&server.handle_message(r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"analyze_address","arguments":{}}}"#).unwrap());
        let result = v.get("result").unwrap();
        assert_eq!(result.get("isError"), Some(&JsonValue::Bool(true)));
        let text = result.get("content").unwrap().as_array().unwrap()[0]
            .get("text")
            .and_then(|x| x.as_str())
            .unwrap();
        assert!(text.contains("address"), "text: {text}");
        // Non-object arguments → -32602.
        let v = parse(&server.handle_message(r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"move_in_checklist","arguments":[1,2]}}"#).unwrap());
        assert_eq!(
            v.get("error").unwrap().get("code"),
            Some(&JsonValue::Int(-32602))
        );
        // Unknown method → -32601.
        let v = parse(
            &server
                .handle_message(r#"{"jsonrpc":"2.0","id":9,"method":"resources/list"}"#)
                .unwrap(),
        );
        assert_eq!(
            v.get("error").unwrap().get("code"),
            Some(&JsonValue::Int(-32601))
        );
        // Parse error → -32700 with id null.
        let v = parse(&server.handle_message("not json").unwrap());
        assert_eq!(
            v.get("error").unwrap().get("code"),
            Some(&JsonValue::Int(-32700))
        );
        assert_eq!(v.get("id"), Some(&JsonValue::Null));
    }

    #[test]
    fn read_message_supports_ndjson_and_content_length_framing() {
        let input =
            b"{\"a\":1}\r\n\nContent-Length: 8\r\nContent-Type: application/json\r\n\r\n{\"b\":22}";
        let mut cursor = std::io::BufReader::new(&input[..]);
        assert_eq!(
            read_message(&mut cursor).unwrap().as_deref(),
            Some("{\"a\":1}")
        );
        assert_eq!(
            read_message(&mut cursor).unwrap().as_deref(),
            Some("{\"b\":22}")
        );
        assert_eq!(read_message(&mut cursor).unwrap(), None);
    }

    #[test]
    fn serve_writes_ndjson_responses_in_order() {
        let input = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2024-11-05\"}}\n{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n";
        let mut out: Vec<u8> = Vec::new();
        serve(
            mock_providers(),
            std::io::BufReader::new(&input[..]),
            &mut out,
        )
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let first = parse(lines[0]);
        assert_eq!(first.get("id"), Some(&JsonValue::Int(1)));
        assert_eq!(
            first
                .get("result")
                .unwrap()
                .get("protocolVersion")
                .and_then(|x| x.as_str()),
            Some("2024-11-05")
        );
        let second = parse(lines[1]);
        assert_eq!(second.get("id"), Some(&JsonValue::Int(2)));
    }
}
