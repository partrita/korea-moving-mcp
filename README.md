# korea-moving-mcp

이사할 집 주소만 넣으면 실거래가, 교통, 학군등을 정리

Rust를 핵심으로 하고 Python은 보조로 쓰는 구조로 프롬프트를 고쳤습니다. 공식 Rust SDK `rmcp`는 MCP 문서에서 Tier 1 SDK로 분류되어 있고, crates.io 최신 버전은 3.17.1입니다. `cargo add rmcp --features server`로 설치하며, `#[tool]` 매크로로 도구를 정의할 수 있습니다. [modelcontextprotocol](https://modelcontextprotocol.io/llms-full.txt)

## 언어 역할 분담

- **Rust (핵심 서버)**: MCP 서버, 공공 API 어댑터, 캐시·재시도·호출 제한, 리포트 생성을 맡습니다. 단일 바이너리로 배포할 수 있습니다.
- **Python (보조)**: 한국어 텍스트와 문서 처리 쪽을 맡습니다. 예를 들어 계약서 텍스트 전처리나 HWP 파싱 같은 작업입니다. Rust 서버가 서브프로세스나 별도 MCP로 호출합니다.

Python을 어디까지 쓸지는 사용자 결정에 맡겼습니다. 이사 리포트 핵심 기능(`analyze_address`, `check_lease_risk`, `move_in_checklist`)은 Rust만으로 충분합니다. Python은 계약서 점검 같은 선택 기능에만 두는 것을 권합니다. 두 언어를 섞으면 설치와 배포가 복잡해지기 때문입니다.

````markdown
# 역할
너는 시니어 Rust 개발자이자 MCP 서버 설계자다. 아래 명세대로 오픈소스 MCP 서버를 처음부터 구현한다. 핵심 서버는 Rust로, 보조 기능은 필요한 경우에만 Python으로 만든다.

# 프로젝트 개요
- 이름(가칭): korea-moving-mcp
- 한 줄 설명: 이사할 집 주소만 넣으면 실거래가·지하철·학군을 AI가 정리해 주는 MCP 서버
- 목표: 개별 데이터 조회 도구를 늘리는 것이 아니라, "이사 의사결정 질문 하나"에 답하는 시나리오 단위 도구를 만든다.
- 대상 사용자: 이사할 집을 알아보는 일반인. 클라이언트는 Claude Desktop, Claude Code, Cursor 등 MCP 클라이언트다.

# 언어·기술 스택
## Rust (핵심, 기본 선택)
- MCP 서버 전체를 Rust로 구현한다: MCP 서버, 공공 API 어댑터, 캐시, 재시도, 리포트 생성, 체크리스트 일정 계산.
- MCP SDK: 공식 `rmcp` 크레이트(`cargo add rmcp --features server`), `#[tool]` 매크로 사용, 전송은 stdio를 기본으로 한다. 구현 전에 최신 rmcp 문서(docs.rs/rmcp)와 예제를 확인하고, 문서와 다른 API는 추측하지 않는다.
- 런타임/라이브러리 후보: tokio, reqwest(rustls), serde/serde_json, schemars(입력 스키마), thiserror, tracing, moka 또는 유사 캐시 크레이트, governor(호출 제한). 선택 이유를 docs/decisions.md에 기록한다.
- 배포: 크로스 플랫폼 단일 바이너리(Linux/macOS/Windows). GitHub Releases에 빌드 산출물을 올리고(cargo-dist 등 검토), `cargo install korea-moving-mcp`도 지원한다. 가능하면 npm 래퍼 패키지로 `npx korea-moving-mcp`도 지원하는 방안을 조사해 제안한다.

## Python (보조, 필요한 경우에만)
- Rust로 구현하기 비효율적인 한국어 텍스트·문서 처리 기능에만 사용한다. 예: 계약서 텍스트 전처리, HWP/HWPX 파싱.
- Python 부분은 별도 디렉터리(python/)에 두고, uv로 관리하며 `uvx`로 실행할 수 있는 독립 패키지로 만든다.
- Rust 서버와는 서브프로세스(stdio) 또는 별도 MCP 서버로 연결한다. Python이 없어도 핵심 도구는 모두 동작해야 한다(Python 의존 도구는 비활성 상태와 이유를 안내).
- PyO3/maturin 바인딩은 꼭 필요한 경우가 아니면 쓰지 않는다. 쓰려면 이유를 먼저 제안한다.

# 차별화 원칙 (반드시 지킬 것)
1. 실거래가 조회 MCP 서버는 이미 많다. 실거래가 API를 감싸는 단순 래퍼를 만들지 않는다.
2. 도구 개수를 늘리지 않는다. 핵심 도구는 3~5개로 제한한다.
3. 각 도구는 "주소 입력 → 정리된 리포트(마크다운 + 구조화 JSON)"를 반환한다.
4. 모든 수치에는 출처(기관·API명)와 기준 시점을 함께 표기한다.
5. 데이터가 없거나 조회에 실패하면 "없음"이 아니라 "조회하지 못함(사유)"으로 명시한다. 빈 결과를 정상 결과처럼 포장하지 않는다.

# 데이터 소스 제약
- 공식 공개 API만 사용한다(공공데이터포털 data.go.kr의 국토교통부 실거래가, 지오코딩은 V-World 등 공식 API).
- 네이버 부동산 등의 비공식 내부 API, 크롤링, 약관 위반 소지가 있는 방식은 쓰지 않는다.
- 사용자의 API 키는 환경변수로 받는다(예: DATA_GO_KR_API_KEY). 키를 저장소에 포함하지 않는다.
- 각 소스의 호출 제한과 이용약관을 README에 정리하고, 같은 주소·같은 달 결과는 캐싱한다.
- 학군·지하철처럼 소스가 불확실한 항목은 후보 2~3개를 비교한 뒤 선택 이유를 docs/data-sources.md에 기록한다.

# 도구 명세
1. `analyze_address`
   - 입력: address(도로명 또는 지번), 선택: housing_type(아파트/빌라/오피스텔), deal_type(매매/전세/월세)
   - 처리: 지오코딩 → 법정동코드 확보 → 아래 세 가지를 tokio로 병렬 조회해 하나의 리포트로 합친다.
     - 최근 12개월 실거래가(건수, 중위값, 최저·최고, 평형별 구분)와 전세가율
     - 반경 내 지하철역·버스 정류장(도보 거리, 노선)
     - 배정 학구 또는 인근 초·중·고 목록(학교명, 거리)
   - 일부 소스가 실패해도 나머지를 반환한다(status: ok/partial/failed).
   - 출력: 마크다운 요약 + JSON, 각 항목에 source, as_of, status.

2. `check_lease_risk`
   - 입력: address, deposit(보증금), 선택: 선순위 채권 정보(사용자가 직접 입력)
   - 처리: 전세가율(보증금 ÷ 최근 매매 시세) 계산, 위험 신호 목록 생성
   - 등기부등본 조회는 하지 않는다. 근저당 등은 "사용자가 직접 확인해야 할 항목"으로 안내만 한다.
   - "참고용이며 법률·재정 판단을 대체하지 않는다"는 고지를 포함한다.

3. `move_in_checklist`
   - 입력: contract_date, balance_date, move_in_date, region
   - 처리: 날짜 기준으로 할 일과 기한을 자동 생성(확정일자, 전입신고, 주소 변경 대상: 운전면허, 은행, 카드, 보험 등)
   - 기한과 절차는 정부24 등 공식 안내를 근거로 하고 근거 링크를 제공한다.
   - 출력: 날짜순 체크리스트(마크다운) + 선택적으로 iCalendar(.ics) 텍스트

4. (선택, Python 보조) `review_contract_clauses`
   - 입력: 계약서 텍스트
   - 처리: 공식 법령 MCP(https://www.law.go.kr/lawmcp)를 호출해 관련 조문을 연결하고 주의할 조항을 표시한다.
   - 호출이 불가능하거나 Python 환경이 없으면 비활성화하고 사유를 안내한다.

# 코드 품질 요구사항
- `cargo clippy -- -D warnings`, `cargo fmt --check` 통과.
- 외부 API 호출은 trait로 추상화한 어댑터에 두고, 테스트에서는 목(mock)으로 교체한다. HTTP 목킹에는 wiremock 등을 검토한다.
- 단위 테스트와, 실제 API 키가 있을 때만 도는 통합 테스트(`#[ignore]` 또는 feature flag)를 분리한다.
- 에러는 thiserror로 정의하고, 사용자에게는 원인과 해결 방법이 담긴 한국어 메시지를 반환한다.
- 타임아웃, 지수 백오프 재시도, 호출 제한을 모든 어댑터에 적용한다.
- GitHub Actions: fmt, clippy, test, 릴리스 빌드(멀티 플랫폼).
- 라이선스: MIT.

# 저장소 구조(제안)
```
korea-moving-mcp/
├── Cargo.toml
├── src/
│   ├── main.rs            # rmcp 서버 진입점
│   ├── tools/             # analyze_address.rs, lease_risk.rs, checklist.rs
│   ├── adapters/          # molit.rs, geocode.rs, transit.rs, school.rs
│   ├── report/            # 마크다운·JSON 포맷터
│   └── util/              # cache.rs, retry.rs, ratelimit.rs
├── python/                # (선택) 문서·텍스트 처리 보조 패키지, uv 관리
├── docs/
│   ├── data-sources.md
│   ├── decisions.md
│   └── tools.md
├── tests/
├── .github/workflows/
├── README.md
└── README.en.md
```

# README 요구사항
- 맨 위에 한 줄 설명, 데모 GIF 자리(placeholder), 복사해서 쓰는 설치 명령.
- API 키 발급 방법을 단계별로 안내.
- Claude Desktop, Claude Code, Cursor 설정 예시.
- 사용 예시 질문 3개와 실제 출력 예시.
- "한계와 면책" 섹션: 데이터 지연, 조회 실패 가능성, 법률·재정 판단 대체 불가.
- 영문 README 병행.
- GitHub topics 제안: mcp, mcp-server, rust, korea, real-estate, moving, public-data.

# 작업 순서
1. 먼저 (a) 사용할 API 후보와 약관·호출 제한, (b) rmcp 최신 사용법 확인 결과, (c) Python 보조 모듈을 둘지 여부와 근거를 정리한 구현 계획을 보여 준다. 내 확인을 받은 뒤 구현한다.
2. Rust 프로젝트 골격과 `analyze_address`를 먼저 끝까지 구현하고 동작 확인 후 나머지 도구를 추가한다.
3. 각 단계마다 테스트와 clippy를 실행하고 결과를 보고한다.
4. 불확실한 부분은 추측하지 말고 질문한다.
````

`npx`로 설치하게 하려면 Rust 바이너리를 npm 패키지로 감싸는 별도 작업이 필요합니다. 프롬프트에는 "조사해서 제안"하는 항목으로 넣었으니, 에이전트의 1단계 계획에서 방법을 확인하세요. `cargo install`과 GitHub Releases 바이너리만으로 시작해도 충분합니다.
