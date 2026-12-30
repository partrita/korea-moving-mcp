# 설계 결정 기록 (ADR)

이 문서는 `korea-moving-mcp` v0.1.0을 만들며 내린 결정과 근거를 정직하게 남긴다.
데이터 소스 선택 근거는 `docs/data-sources.md`, 도구 입출력은 `docs/tools.md` 참고.

## D1. MCP 서버는 공식 `rmcp` 3.17.1 대신 **순수 Rust(std만)** 로 구현

README 원안은 공식 Rust SDK `rmcp`(crates.io 최신 3.17.1, `cargo add rmcp --features server`,
`#[tool]` 매크로)와 tokio·reqwest(rustls)·serde/serde_json·schemars·thiserror·tracing·moka·governor를
후보로 적었다. v0.1.0은 이를 쓰지 않고 **의존성 0개(`Cargo.lock` 패키지 1개)** 로 구현했다.

근거:

1. **빌드 환경 제약**: 이 저장소를 만든 환경에는 `/workspace/.cargo/bin/rustc 1.101.0`과
   `rust-lld`만 있고 시스템에 C 컴파일러(`cc`/`gcc`/`clang`)와 C 런타임(`crt1.o`)이 없다.
   `rmcp`는 `tokio`·`serde`(proc-macro `serde_derive`)·`schemars`(proc-macro) 등
   build script/proc-macro 크레이트를 끌어와 여기서 컴파일·검증할 수 없다.
   기존 23개 Rust CLI 저장소(`work/rust-migration/PROGRESS.md`)와 같은 규칙 —
   build script/proc-macro 0개, 정적 `x86_64-unknown-linux-musl`, `rust-lld` 링크 — 을 따랐다.
2. **정적 단일 바이너리·즉시 빌드**: 의존성이 없어 `cargo build --release`가 수 초 안에 끝나고,
   결과물은 952,392 B(약 952 KB, 0.91 MiB) static-pie stripped ELF다(sha256 `7675ef4e…443433`). TLS 스택·비동기 런타임이 없어
   musl 정적 링크의 골칫거리(openssl/링커)가 없다.
3. **MCP stdio 규약이 단순하다**: 실제로 필요한 것은 JSON-RPC 2.0 요청 4개
   (`initialize`, `ping`, `tools/list`, `tools/call`)와 알림 처리뿐이라 직접 구현 분량이
   작고(약 350줄) 테스트로 전부 덮을 수 있다. 새 줄 구분 JSON(NDJSON)과 구형 클라이언트의
   `Content-Length` 프레이밍을 둘 다 읽는다.

**대가(정직한 기록)**:
- `rmcp`가 제공하는 기능 일부가 없다 — progress notification, 취소 알림 처리(무시만 함),
  리소스/프롬프트/샘플링, 로깅 capability, Streamable HTTP 전송.
- 프로토콜 개정은 `2025-06-18`·`2025-03-26`·`2024-11-05`를 지원하고, 클라이언트가 다른
  버전을 요청하면 `2025-06-18`로 응답한다(`src/mcp.rs`).
- HTTP를 `curl` 하위 프로세스로 보내므로 `curl`이 설치되어 있어야 한다(macOS·주요 Linux·
  Windows 10+에 기본 포함). `KOREA_MOVING_CURL_BIN`으로 경로를 바꿀 수 있고,
  `korea-moving-mcp doctor`로 확인한다.

**향후 `rmcp` 전환 옵션**:
- `src/mcp.rs`의 전송 계층만 `rmcp::transport::stdio`로 갈아끼우고, `tools::call_tool` /
  `tools::tool_definitions`(JSON Schema)를 `#[tool]` 핸들러로 옮긴다. 어댑터·유틸·리포트는
  `std::sync` 기반 그대로 두거나 tokio 채널로 감싼다.
- 그때는 CI에 `cc`(GitHub-hosted 우분투에 기본 존재)가 있어 빌드 제약이 사라진다.
  Cargo.toml의 `[dependencies]`에 `rmcp`, `tokio`, `reqwest(rustls)`, `serde`, `schemars`를
  추가하는 한 커밋으로 분리한다. 이 저장소의 테스트(모의 어댑터 기반)와 `docs/tools.md` 스키마는
  그대로 회귀 기준이 된다.

## D2. 도구는 4개로 고정 (README 차별화 원칙)

`analyze_address`, `check_lease_risk`, `move_in_checklist`, `review_contract_clauses`.
개별 API를 감싼 조회 도구를 늘리지 않는다. 각 도구는 "질문 하나 → 정리된 리포트(마크다운 +
구조화 JSON `structuredContent`)"를 돌려준다.

## D3. 상태값과 "빈 결과를 없음으로 포장하지 않기"

- 모든 데이터 섹션은 `source`(기관·API명), `as_of`(조회 기준일), `status`를 가진다.
- `status`는 `ok` / `partial` / `failed` / `unconfigured` 4가지다.
  - `unconfigured`: 필요한 환경변수 키가 없다 → 메시지에 **환경변수 이름과 발급 URL**을 적는다.
  - `failed`: 조회했으나 실패(네트워크·HTTP·인증·파싱·API 오류) → 사유를 적는다.
  - `partial`: 일부 호출·일부 소스만 실패(예: 12개월 중 한 달 실패, 지하철만 미설정).
  - `ok`: 조회 성공. **0건은 정상 결과**다("반경 내 지하철역 없음", "이 기간 매매 거래 0건").
- 지오코딩 실패 시 파생 섹션(실거래가·교통·학군)은 `failed` + "주소 위치를 확인하지 못해
  조회하지 않았습니다"로 남기고, 0건처럼 표시하지 않는다.
- 전체 `status`는 섹션 상태를 합친다(`SourceStatus::combine`): 하나라도 실패·미설정이 섞이면
  `partial`, 전부 미설정이면 `unconfigured`, 지오코딩 자체가 실패·미설정이면 그 상태 그대로.

## D4. HTTP는 `curl` 하위 프로세스 (크레이트 없이 TLS 포함)

- `reqwest`(rustls)는 build script/proc-macro·TLS 크레이트를 끌어와 D1의 제약에 걸린다.
  `curl`은 TLS·리다이렉트·압축(`--compressed`)을 그대로 제공하고, `Command::args`로 셸을 거치지
  않아 명령 주입 위험이 없다.
- 호출 규칙(`src/adapters/http.rs`): `--max-time`(기본 20s), `-A korea-moving-mcp/0.1.0 (…)`,
  상태 코드는 `-w "\n%{http_code}"`로 받는다.
- **키 비노출**: 키는 V-World·data.go.kr는 질의문자열, Kakao는 `Authorization` 헤더로만 나간다.
  오류 메시지에는 질의문자열을 지운 URL(`redact_url`)과 상태 코드만 남기고, curl stderr도
  전체 URL을 지운 뒤 한 줄로 요약한다. 단위 테스트로 키가 새지 않음을 확인한다.
- 전역 최소 간격 제한(기본 80ms) → 지수 백오프 재시도(429·408·5xx·전송 오류) → TTL 메모리 캐시.
  캐시는 프로세스 메모리 한정(V-World 가이드의 저장 금지 조건 준수).

## D5. JSON·XML·날짜·iCalendar 직접 구현

- `src/json.rs`: 값 모델·파서·직렬화기(삽입 순서 보존, 큰 정수, 파이썬 호환 부동소수 표기).
  MCP JSON-RPC 메시지, 모든 API JSON 응답, `structuredContent` 생성에 쓴다.
- `src/util/xml.rs`: 실거래가 XML 응답용 소형 리더(선언·주석·CDATA·엔티티·속성·자기닫힘).
  DTD·네임스페이스는 다루지 않는다(해당 API 응답에 없음).
- `src/util/date.rs`: 그레고리력 날짜 연산(Hinnant 알고리즘), KST 오늘 날짜, `YYYYMM` 월 목록.
- `src/util/ics.rs`: RFC 5545 최소 구현 — VCALENDAR/VEVENT(종일 일정), 텍스트 이스케이프,
  75옥텟 줄 접기(UTF-8 문자를 쪼개지 않음), CRLF.
- `thiserror` 대신 `src/error.rs`의 `AppError` enum + `Display`(한국어 메시지).

## D6. 실거래가 통계 해석

- 시군구 전체 통계와 법정동(`umdNm`) 일치 거래의 동 단위 통계를 **둘 다** 계산해 JSON에 넣고,
  동 단위 매매가 3건 이상이면 동 단위를 대표값으로, 아니면 시군구 전체를 대표값으로 쓴다.
  근거는 `scope`·`basis`·`district_summary`·`dong_summary`에 그대로 노출한다.
- 평형 구간: `59㎡ 이하` / `60~85㎡` / `86~135㎡` / `136㎡ 초과` (전용면적).
- 전세 = 전월세 응답 중 `monthlyRent = 0`. 전세가율 = 전세 중위 보증금 ÷ 매매 중위가격 × 100.
- 계약 해제(`cdealType = O`) 제외. 중위값은 짝수일 때 가운데 두 값의 평균(원 단위 반올림).
- 최근 12개월 = 이번 달 포함 12개 `YYYYMM`(KST 기준). 매매·전월세 각 12회, 최대 24회 호출이지만
  캐시로 반복 질의는 줄어든다. 인증·한도 오류면 남은 월 호출을 즉시 중단한다.

## D7. Python 보조 모듈·법령 MCP는 v0.1.0에 번들하지 않음

- README 원안의 `review_contract_clauses`는 공식 법령 MCP(https://www.law.go.kr/lawmcp) 호출과
  Python 보조(HWP/HWPX 파싱·텍스트 전처리)를 전제로 한다. v0.1.0은 이 둘을 연결하지 않았다.
- 따라서 이 도구는 **조용히 성공한 척하지 않고** `status: "disabled"` + 사유 + 향후 연결 방법을
  반환한다. 부가 정보로 계약서 문구의 위험 키워드 22종을 세어 참고용으로만 보여주며,
  `advisory_keyword_screen.legal_advice = false`와 면책을 분리 표시한다.
- Python을 핵심 경로에 넣지 않은 근거: 핵심 도구 3개(`analyze_address`, `check_lease_risk`,
  `move_in_checklist`)는 Rust std만으로 100% 동작하며, Python 의존은 설치·배포 복잡도만 늘린다.
  **PyO3/maturin은 쓰지 않는다** — 바인딩 이득이 없다. `python/README.md`에 선택 보조 패키지의
  향후 형태(uv 관리, `uvx` 실행, Rust 서버가 서브프로세스 stdio로 호출)를 적어 두었다.
- `NEIS_API_KEY` 역시 v0.1.0에서는 읽지 않는다(학교 좌표 미제공, `docs/data-sources.md` §4).

## D8. 보안·개인정보

- API 키는 환경변수에서만 읽고 어떤 출력·로그·오류에도 넣지 않는다. `doctor`는 설정 여부만 출력한다.
- 사용자 주소·보증금은 조회를 위해 해당 공공 API에만 전달되며, 서버는 상태를 저장하지 않는다.
- 외부 응답의 문장은 데이터로만 다루고 지시로 따르지 않는다.
- 이 도구는 법률 자문·재정 판단을 대체하지 않는다. `check_lease_risk`는 등기부등본 등 공적 장부를
  조회하지 않으며(`registry_checked: false`), 직접 확인 항목과 면책 고지를 항상 함께 반환한다.

## D9. 테스트 전략

- 단위 테스트(116개): XML/JSON 파서, 실거래가 XML 정규화(취소 건·전월세 구분·금액 환산),
  V-World/Kakao/TAGO/표준데이터 응답 파싱, 오류 코드 매핑, 통계·전월세율 계산, 체크리스트 날짜·ICS,
  키워드 점검, 마크다운·JSON 포맷터, MCP 프로토콜 처리.
- 통합 테스트(`tests/stdio.rs`): 실제 바이너리를 띄워 stdin/stdout 파이프로 `initialize` →
  `notifications/initialized` → `tools/list` → 4개 도구 `tools/call`(키 없는 환경 그대로)을
  검증하고, 미설정 상태가 "조회하지 못함 + 키 안내"로 나오는지 확인한다.
- 라이브 통합 테스트(`tests/live_api.rs`, 6개): 실제 키와 네트워크가 필요해 `#[ignore]`로 분리.
  `cargo test --test live_api -- --ignored`로 실행한다. **이 환경에는 키가 없어 미실행**이다.
