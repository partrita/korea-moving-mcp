//! Entry point: `korea-moving-mcp` runs the MCP stdio server by default.

use std::io::Write;

use korea_moving_mcp::adapters::Providers;
use korea_moving_mcp::mcp::{self, SERVER_NAME, SERVER_VERSION};

const USAGE: &str = "\
korea-moving-mcp — 한국 이사 의사결정 MCP 서버 (stdio, JSON-RPC 2.0)

사용법:
  korea-moving-mcp               MCP stdio 서버로 실행 (기본값)
  korea-moving-mcp serve         위와 같음
  korea-moving-mcp doctor        환경변수(API 키 설정 여부)와 curl 상태 점검 (키 값은 출력하지 않음)
  korea-moving-mcp version       버전 출력
  korea-moving-mcp help          이 도움말

환경변수(API 키는 여기서만 읽으며 로그·리포트에 출력하지 않습니다):
  VWORLD_API_KEY        V-World Geocoder 2.0 키 (주소→좌표·시군구 코드)
  KAKAO_REST_API_KEY    Kakao REST API 키 (지하철역·학교 카테고리 검색, 주소 검색 보강)
  DATA_GO_KR_API_KEY    공공데이터포털 인증키 (국토교통부 실거래가, TAGO 버스정류소, 학교위치)
  KOREA_MOVING_HTTP_TIMEOUT_SECS   HTTP 타임아웃 초 (기본 20)
  KOREA_MOVING_HTTP_RETRIES        재시도 횟수 (기본 2)
  KOREA_MOVING_MIN_INTERVAL_MS     호출 최소 간격 ms (기본 80)
  KOREA_MOVING_CACHE_TTL_SECS      캐시 TTL 초 (기본 43200 = 12시간)
  KOREA_MOVING_CURL_BIN            curl 실행 파일 경로 (기본: PATH의 curl)

move_in_checklist와 review_contract_clauses는 API 키 없이 동작합니다.
자세한 내용: README.md · docs/data-sources.md · docs/tools.md · docs/decisions.md
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("serve");

    match cmd {
        "serve" => {
            let providers = Providers::from_env();
            let stdin = std::io::stdin();
            let stdout = std::io::stdout();
            let reader = std::io::BufReader::new(stdin.lock());
            if let Err(e) = mcp::serve(providers, reader, stdout.lock()) {
                let _ = writeln!(std::io::stderr(), "korea-moving-mcp: stdio 오류: {e}");
                std::process::exit(1);
            }
        }
        "version" | "--version" | "-V" => {
            println!("{SERVER_NAME} {SERVER_VERSION}");
        }
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
        }
        "doctor" => {
            println!("{SERVER_NAME} {SERVER_VERSION} 환경 점검");
            for (var, what) in [
                ("VWORLD_API_KEY", "V-World 지오코딩 (주소→좌표·시군구 코드)"),
                (
                    "KAKAO_REST_API_KEY",
                    "Kakao 로컬 (지하철역·학교 카테고리, 주소 보강)",
                ),
                (
                    "DATA_GO_KR_API_KEY",
                    "공공데이터포털 (실거래가·버스정류소·학교위치)",
                ),
            ] {
                let set = std::env::var(var)
                    .map(|v| !v.trim().is_empty())
                    .unwrap_or(false);
                println!(
                    "- {var}: {} — {what}",
                    if set {
                        "설정됨"
                    } else {
                        "미설정 (해당 섹션은 unconfigured로 표시)"
                    }
                );
            }
            let curl_bin =
                std::env::var("KOREA_MOVING_CURL_BIN").unwrap_or_else(|_| "curl".to_string());
            match std::process::Command::new(&curl_bin).arg("--version").output() {
                Ok(out) if out.status.success() => {
                    let first = String::from_utf8_lossy(&out.stdout);
                    let line = first.lines().next().unwrap_or("").to_string();
                    println!("- curl: 사용 가능 ({curl_bin}) — {line}");
                }
                _ => println!("- curl: 사용 불가 — 경로 '{curl_bin}'를 실행하지 못했습니다. curl을 설치하거나 KOREA_MOVING_CURL_BIN을 설정하세요."),
            }
            println!("- move_in_checklist: API 키 없이 동작");
            println!(
                "- review_contract_clauses: 비활성(disabled) — 법령 MCP·Python 보조 패키지 미연결"
            );
        }
        other => {
            eprintln!("알 수 없는 명령입니다: '{other}'\n");
            eprint!("{USAGE}");
            std::process::exit(2);
        }
    }
}
