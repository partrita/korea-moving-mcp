# korea-moving-mcp

**이사할 집 주소 하나로 실거래가·전세가율, 반경 내 지하철·버스, 인근 초·중·고, 이사 체크리스트까지 정리해 주는 한국 이사 의사결정 MCP 서버** — 순수 Rust, 의존성 0개, 정적 단일 바이너리.

[![Rust](https://img.shields.io/badge/Rust-1.80%2B-black?logo=rust)](Cargo.toml) [![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE) [![MCP](https://img.shields.io/badge/MCP-stdio%20JSON--RPC%202.0-6f42c1)](docs/tools.md)

> 🎬 **데모 GIF 자리 (placeholder)** — MCP 클라이언트에서 `analyze_address`를 호출해 리포트가 나오는 화면을 GIF로 올릴 자리입니다.
> `move_in_checklist`는 API 키 없이도 바로 동작하니, 아래 설치 명령 후 클라이언트에서 "2026-12-20 계약, 2027-01-10 잔금, 2027-01-12 전입이면 이사 체크리스트 만들어줘"로 먼저 확인해 보세요.

## 무엇을 해 주나

| 도구 | 하는 일 | API 키 |
|---|---|---|
| `analyze_address` | 주소 → 법정동코드 → **최근 12개월 실거래가**(건수·중위값·최저·최고·평형별·전세가율) + **반경 1km 지하철역** + **반경 500m 버스정류장** + **반경 1.5km 초·중·고**를 병렬 조회해 마크다운 리포트 + 구조화 JSON으로 | 필요 |
| `check_lease_risk` | 보증금 ÷ 최근 매매 중위가격 = **전세가율**, 선순위 채권액(직접 입력)을 더한 **깡통 가능성**, 위험 신호 목록, **직접 확인 항목 8가지**(등기부등본은 조회하지 않음), 면책 고지 | 필요 |
| `move_in_checklist` | 계약일·잔금일·전입일 → 날짜순 할 일과 법정 기한(임대차 신고 30일, 확정일자, **전입신고 14일**, 자동차 변경등록 30일, 소유권 이전등기 60일 …) + 공식 근거 링크 + 선택적 **iCalendar(.ics)** | **불필요** |
| `review_contract_clauses` | 법령 MCP·Python 보조 미연결 → **`status: "disabled"`와 사유·연결 방법**을 정직하게 안내 + 참고용 위험 키워드 사전 점검(법률 자문 아님) | 불필요 |

차별화 원칙(원안 그대로): 실거래가 API를 감싸는 단순 래퍼가 아니라 **"이사 질문 하나"에 답하는 시나리오 단위 도구 4개**만 둡니다. 모든 수치에 출처(기관·API)와 기준 시점을 붙이고, 조회 실패·키 미설정은 "없음"이 아니라 **"조회하지 못함(사유 + 키 발급·설정 방법)"** 으로 표시합니다.

## 설치 (복사해서 붙여넣기)

### 1) 미리 빌드된 정적 바이너리 (Linux x86_64, musl)

```bash
curl -L -o korea-moving-mcp https://github.com/partrita/korea-moving-mcp/releases/download/v0.1.0/korea-moving-mcp-x86_64-unknown-linux-musl
chmod +x korea-moving-mcp && sudo mv korea-moving-mcp /usr/local/bin/
korea-moving-mcp --version   # korea-moving-mcp 0.1.0
```

### 2) 소스에서 빌드 (Rust 1.80+)

```bash
git clone https://github.com/partrita/korea-moving-mcp.git
cd korea-moving-mcp
cargo build --release          # 의존성 0개 — 몇 초면 끝납니다
./target/release/korea-moving-mcp --version
# 정적(static musl) 바이너리:
cargo build --release --target x86_64-unknown-linux-musl
```

### 3) cargo install

```bash
cargo install --git https://github.com/partrita/korea-moving-mcp
```

환경 점검: `korea-moving-mcp doctor` — 어떤 API 키가 설정됐는지(값은 출력하지 않음)와 `curl` 사용 가능 여부를 보여 줍니다.

> HTTP 요청은 시스템 `curl`로 나갑니다(macOS·주요 Linux·Windows 10+ 기본 포함). 다른 경로라면 `KOREA_MOVING_CURL_BIN`으로 지정하세요.

## API 키 발급 — 단계별 안내

필요한 키는 최대 3개입니다. **하나만 있어도 그 소스만 동작**하고, 나머지 섹션은 `unconfigured`로 사유와 함께 표시됩니다.

### ① `VWORLD_API_KEY` — 주소→좌표·시군구 코드 (국토교통부 V-World)

1. https://www.vworld.kr 접속 → 회원가입·로그인
2. 상단 **오픈API** → **인증키 발급**(https://www.vworld.kr/v4po_openapi_s001.do) → 사용 용도(개발) 입력 → 발급
3. 발급된 키를 `VWORLD_API_KEY`에 설정 (Geocoder 2.0, 일 40,000건, 실시간 사용·저장 금지)

### ② `KAKAO_REST_API_KEY` — 지하철역·학교 카테고리 검색, 주소 검색 보강

1. https://developers.kakao.com 로그인 → **내 애플리케이션** → 애플리케이션 추가
2. **앱 키** 화면의 **REST API 키** 복사 → `KAKAO_REST_API_KEY`
3. (선택) **카카오맵** 사용 설정을 켜면 로컬 API(주소·카테고리 검색)를 쓸 수 있습니다. 무료 쿼터: 주소→좌표 10만/일, 카테고리 검색 10만/일, 전체 월 300만 건

### ③ `DATA_GO_KR_API_KEY` — 국토교통부 실거래가, TAGO 버스정류소, 학교 위치 표준데이터

1. https://www.data.go.kr 회원가입·로그인 → **마이페이지 → 활용신청 현황**
2. 아래 API를 각각 검색해 **활용신청**(자동승인, 개발계정 10,000건/일):
   - 국토교통부_아파트 매매 실거래가 상세 자료 (`RTMSDataSvcAptTradeDev`) · 아파트 매매 실거래가 자료(`RTMSDataSvcAptTrade`, 폴백용)
   - 국토교통부_아파트 전월세 실거래가 자료 (`RTMSDataSvcAptRent`)
   - 국토교통부_연립다세대 매매 실거래가 자료 (`RTMSDataSvcRHTrade2`) · 연립다세대 전월세 실거래가 자료 (`RTMSDataSvcRHRent`)
   - 국토교통부_오피스텔 매매 실거래가 자료 (`RTMSDataSvcOffiTrade`) · 오피스텔 전월세 실거래가 자료 (`RTMSDataSvcOffiRent`)
   - 국토교통부_(TAGO)_버스정류소정보 (`BusSttnInfo`)
   - 전국초중등학교위치표준데이터 (`tn_pubr_public_elesch_mskul_lc_api` — Kakao 키가 없을 때 학교 조회에 사용)
3. 마이페이지에서 **일반 인증키(Encoding 또는 Decoding)** 를 복사 → `DATA_GO_KR_API_KEY` (둘 다 그대로 넣으면 됩니다)
4. 승인 직후 게이트웨이 반영에 수 분~수 시간 걸릴 수 있습니다. 그동안은 403/코드 30으로 실패하며, 리포트에는 "조회하지 못함"으로 표시됩니다

### 환경변수 정리

| 변수 | 필수 | 설명 |
|---|---|---|
| `VWORLD_API_KEY` | 권장 | V-World Geocoder 2.0 |
| `KAKAO_REST_API_KEY` | 권장 | 지하철역·학교 카테고리 검색, V-World 결과의 법정동명 보강 |
| `DATA_GO_KR_API_KEY` | 권장 | 실거래가·버스정류장·학교 표준데이터 |
| `KOREA_MOVING_HTTP_TIMEOUT_SECS` | | HTTP 타임아웃 초 (기본 20) |
| `KOREA_MOVING_HTTP_RETRIES` | | 재시도 횟수 (기본 2) |
| `KOREA_MOVING_MIN_INTERVAL_MS` | | 호출 최소 간격 ms (기본 80) |
| `KOREA_MOVING_CACHE_TTL_SECS` | | 캐시 TTL 초 (기본 43200 = 12시간) |
| `KOREA_MOVING_CURL_BIN` | | curl 실행 파일 경로 (기본 `curl`) |

키는 환경변수에서만 읽고 로그·리포트·오류 메시지에 출력하지 않습니다.

## MCP 클라이언트 설정

### Claude Desktop (`claude_desktop_config.json`)

```json
{
  "mcpServers": {
    "korea-moving": {
      "command": "/usr/local/bin/korea-moving-mcp",
      "args": [],
      "env": {
        "VWORLD_API_KEY": "발급받은-키",
        "KAKAO_REST_API_KEY": "발급받은-키",
        "DATA_GO_KR_API_KEY": "발급받은-키"
      }
    }
  }
}
```

- macOS: `~/Library/Application Support/Claude/claude_desktop_config.json`
- Windows: `%APPDATA%\Claude\claude_desktop_config.json`

### Claude Code

```bash
claude mcp add korea-moving -e VWORLD_API_KEY=... -e KAKAO_REST_API_KEY=... -e DATA_GO_KR_API_KEY=... -- /usr/local/bin/korea-moving-mcp
# 또는 프로젝트의 .mcp.json
```

### Cursor (`.cursor/mcp.json`)

```json
{
  "mcpServers": {
    "korea-moving": {
      "command": "/usr/local/bin/korea-moving-mcp",
      "env": {
        "VWORLD_API_KEY": "발급받은-키",
        "KAKAO_REST_API_KEY": "발급받은-키",
        "DATA_GO_KR_API_KEY": "발급받은-키"
      }
    }
  }
}
```

## 사용 예시 질문 3개와 실제 실행 출력

아래 출력은 2026-12-31에 **릴리스 바이너리를 stdio 파이프로 실제 실행**해 받은 응답 그대로입니다(`printf … | korea-moving-mcp`). 이 저장소를 만든 환경에는 API 키가 없어, 키가 필요한 두 질문은 **키 없는 환경에서의 실제 출력**(정직한 `unconfigured` 안내)입니다. 키를 넣으면 같은 형식으로 수치가 채워집니다 — 전체 스키마는 [docs/tools.md](docs/tools.md).

### 질문 1 — "2026-12-20 계약, 2027-01-10 잔금, 2027-01-12 전입이면 이사 체크리스트 만들어줘 (캘린더용 .ics도)"

`move_in_checklist {contract_date:"2026-12-20", balance_date:"2027-01-10", move_in_date:"2027-01-12", region:"서울 강서구", include_ics:true}` — **키 없이 실행한 실제 응답**:

```markdown
# 이사 체크리스트 — 2026-12-20 계약 · 2027-01-10 잔금 · 2027-01-12 전입

- 생성 시각: 2026-12-31T08:09:14+09:00 · 기준일: 2026-12-31
- 계약일: 2026-12-20 (일) · 잔금일: 2027-01-10 (일) · 전입일: 2027-01-12 (화)
- 지역: 서울 강서구
- 외부 API 키 없이 동작하는 도구입니다.

## 일정 요약 (날짜순) [ok · 정상]
| 할 일 날짜 | 기한 | 할 일 | 분류 |
|---|---|---|---|
| 2026-12-20 (일) | - | 계약금 지급 · 계약서·특약 확인 | 계약 |
| 2026-12-20 (일) | 2027-01-19 (화) | 주택임대차 계약 신고 (계약 체결일부터 30일 이내) | 신고 |
| 2026-12-20 (일) | - | 전세보증금 반환보증 가입 가능 여부 확인 (전세인 경우) | 금융 |
| 2027-01-10 (일) | - | 잔금 지급 · 열쇠 인수 · 공과금 정산 | 이사 |
| 2027-01-10 (일) | - | 확정일자 받기 (임대차) | 신고 |
| 2027-01-10 (일) | 2027-03-11 (목) | 소유권 이전 등기 신청 (매매 계약인 경우 · 잔금일부터 60일 이내) | 계약 |
| 2027-01-12 (화) | 2027-01-26 (화) | 전입신고 (전입한 날부터 14일 이내) | 신고 |
| 2027-01-12 (화) | - | 주소 일괄변경 (금융·카드·보험·통신) | 주소변경 |
| 2027-01-12 (화) | - | 운전면허증 주소 변경 | 주소변경 |
| 2027-01-12 (화) | - | 건강보험·국민연금 주소 변경 확인 | 주소변경 |
| 2027-01-12 (화) | 2027-02-11 (목) | 자동차 변경등록(사용본거지) — 다른 시·도로 전입한 경우 30일 이내 | 자동차 |
| 2027-01-12 (화) | - | 어린이집·학교 전학·배정 신청 (취학 아동이 있는 경우) | 교육 |

## 상세 [ok · 정상]
### 2026-12-20 (일) · 계약금 지급 · 계약서·특약 확인

- 분류: 계약
- 공식 안내: https://www.iros.go.kr
- 계약 전 등기부등본으로 근저당권·가압류·신탁등기와 소유자 확인
…
```

두 번째 `content` 블록(`structuredContent.ics`)의 실제 첫 부분:

```ics
BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//korea-moving-mcp//korea-moving-mcp 0.1.0//KO
CALSCALE:GREGORIAN
METHOD:PUBLISH
X-WR-CALNAME:이사 체크리스트 (2026-12-20 계약 · 2027-01-12 전입)
BEGIN:VEVENT
UID:20261220-contract-signing@korea-moving-mcp
DTSTAMP:20261230T230914Z
DTSTART;VALUE=DATE:20261220
DTEND;VALUE=DATE:20261221
SUMMARY:계약금 지급 · 계약서·특약 확인
…
```

### 질문 2 — "서울 강서구 공항대로57길 26 이사 가려는데 실거래가·교통·학군 정리해줘"

`analyze_address {address:"서울특별시 강서구 공항대로57길 26"}` — **API 키 없이 실행한 실제 응답**:

```markdown
# 이사 분석 리포트 — 서울특별시 강서구 공항대로57길 26

- 생성 시각: 2026-12-31T08:09:14+09:00
- 조회 기준일: 2026-12-31
- 종합 상태: **unconfigured**

## 주소·위치 [unconfigured · 미설정(키 없음)]
> 조회하지 못함 — 지오코딩(V-World 또는 Kakao) API 키가 설정되지 않았습니다. 환경변수 VWORLD_API_KEY (또는 KAKAO_REST_API_KEY)에 키를 넣어 주세요. 발급: https://www.vworld.kr/v4po_openapi_s001.do

- 이 주소의 좌표·법정동코드를 확보하지 못해 실거래가·교통·학군 조회를 진행하지 않았습니다.
- 확인 방법: 도로명 주소와 건물번호를 함께 넣어 다시 시도해 보세요(예: `서울특별시 강서구 공항대로57길 26`).

## 면책

이 리포트는 공식 공개 API(국토교통부 실거래가, V-World/Kakao 주소, Kakao/TAGO 교통, 교육부 학교위치)의 공개 자료를 정리한 참고 자료입니다. …
```

키를 넣으면 이 응답의 `structuredContent`는 `location` · `deals`(매매·전월세 통계, 평형별 표, 전세가율) · `transit`(지하철역·버스정류장) · `schools`가 각각 `{status, source, as_of}`와 함께 채워집니다. 마크다운 예:

```markdown
## 실거래가 — 아파트 · 최근 12개월(202601~202612 ) [ok · 정상]
- 출처: 국토교통부 · 아파트 매매 실거래가 상세자료 (공공데이터포털 data.go.kr, RTMSDataSvcAptTradeDev) / …
- 조회 범위: 법정동코드 앞 5자리(LAWD_CD) `11500` · 법정동 등촌동 · 통화: 원(JSON) / 만원 단위 거래금액 환산

#### 매매 — 동 단위(법정동 등촌동)
| 구분 | 건수 | 중위값 | 최저 | 최고 |
|---|---:|---:|---:|---:|
| 전체 | …건 | …억 …만원 | … | … |
```

### 질문 3 — "보증금 2억 5천만원인데 깡통전세 위험 있어?"

`check_lease_risk {address:"서울특별시 강서구 공항대로57길 26", deposit:250000000}` — **API 키 없이 실행한 실제 응답**:

```markdown
# 전세 위험 점검 — 서울특별시 강서구 공항대로57길 26

- 생성 시각: 2026-12-31T08:09:14+09:00 · 조회 기준일: 2026-12-31
- 종합 상태: **failed** · 위험 수준: **판단 불가(시세 없음)**

## 입력 [ok · 정상]
- 주소: 서울특별시 강서구 공항대로57길 26
- 보증금: 2억 5,000만원 (250,000,000원)
- 선순위 채권액(사용자 입력): 입력되지 않음
- 주택 유형: 아파트

## 전세가율 계산 [failed · 조회 실패]

> **전세가율을 계산하지 못했습니다(조회하지 못함).**
> - 사유: 조회하지 못함 — 지오코딩(V-World 또는 Kakao) API 키가 설정되지 않았습니다. 환경변수 VWORLD_API_KEY (또는 KAKAO_REST_API_KEY)에 키를 넣어 주세요. 발급: https://www.vworld.kr/v4po_openapi_s001.do

## 위험 신호 [ok · 정상]
- **[높음] 주소를 확인하지 못해 시세를 조회하지 못했습니다** — …
- **[참고] 등기부등본은 조회하지 않았습니다** — 근저당권·가압류·신탁등기, 실제 소유자, 선순위 임차인은 공개 API로 확인할 수 없어 직접 확인해야 합니다. …

## 직접 확인 항목 (등기부등본·공적 장부는 조회하지 않음) [ok · 정상]
| 항목 | 확인 내용 | 방법 |
|---|---|---|
| 등기부등본 열람(근저당·가압류·신탁) | 을구의 근저당권·가압류·압류, 갑구의 소유자 변동과 신탁등기 여부를 확인합니다. | 대법원 인터넷등기소에서 열람·발급하거나 주민센터에서 발급 · https://www.iros.go.kr |
…

## 면책

이 리포트는 공개 실거래가 통계에 기반한 참고용 자료이며 법률·재정 판단을 대체하지 않습니다. 등기부등본 등 공적 장부는 조회하지 않았습니다. …
```

키가 있으면 `jeonse_ratio_pct`, `market_price_won`, `risk_level`, `signals`(전세가율·깡통 가능성·표본 부족 등)가 채워집니다.

## 아키텍처

```
korea-moving-mcp/
├── Cargo.toml            # 의존성 0개 (std만)
├── src/
│   ├── main.rs           # CLI 진입점 (serve 기본 · doctor · version · help)
│   ├── mcp.rs            # MCP stdio JSON-RPC 2.0 (NDJSON + Content-Length 입력)
│   ├── tools/            # analyze_address · lease_risk · checklist · contract · stats
│   ├── adapters/         # trait + 라이브 HTTP 어댑터(geocode, molit, transit, school) + mock
│   ├── report/           # 마크다운·JSON 포맷터 (원화·거리 표기 등)
│   ├── util/             # xml · cache(TTL) · retry(지수 백오프) · ratelimit · date · ics · urlenc
│   ├── json.rs           # 자체 JSON 파서·직렬화기
│   └── error.rs          # AppError + 상태(ok/partial/failed/unconfigured)
├── tests/
│   ├── stdio.rs          # 실제 바이너리 stdio 핸드셰이크·도구 호출 통합 테스트
│   └── live_api.rs       # 실제 API 키 필요 — #[ignore] 분리
├── python/README.md      # (선택) Python 보조 모듈 안내 — v0.1.0은 번들하지 않음
├── docs/
│   ├── data-sources.md   # 공식 API 조사·비교·한도·약관·공식 링크
│   ├── decisions.md      # 설계 결정 (rmcp 대신 순수 Rust인 이유 포함)
│   ├── tools.md          # 도구 입출력 스키마 레퍼런스
│   └── original-prompt.md# 원래 README의 설계 프롬프트 원문 보관
└── ci/ci.yml             # GitHub Actions (fmt·clippy·test·musl 빌드)
```

- **왜 공식 `rmcp` 3.17.1 대신 순수 Rust인가**: 이 저장소를 만든 환경에 C 컴파일러가 없어 proc-macro·build-script 크레이트(rmcp→tokio·serde·schemars)를 컴파일할 수 없었고, 기존 23개 Rust CLI 저장소와 같은 "의존성 0·정적 musl·즉시 빌드" 규칙을 따랐습니다. MCP stdio 규약에 필요한 요청 4개는 직접 구현해 테스트로 덮었고, `rmcp` 전환 옵션과 대가(진행 알림·HTTP 전송 등 미구현)를 [docs/decisions.md](docs/decisions.md) D1에 정직하게 적었습니다.
- HTTP는 시스템 `curl` 하위 프로세스(타임아웃·지수 백오프 재시도·전역 호출 간격 제한·TTL 메모리 캐시). API 키는 환경변수에서만 읽고 질의문자열을 지운 URL만 오류에 남깁니다.

## 한계와 면책

- **참고용이며 법률·재정 판단을 대체하지 않습니다.** 계약·대출·세금 결정 전 공적 서류와 전문가 확인을 받으세요.
- **등기부등본은 조회하지 않습니다.** 근저당권·가압류·신탁등기·선순위 임차인·미납 세금은 `check_lease_risk`의 "직접 확인 항목"을 직접 확인해야 합니다.
- **데이터 지연**: 실거래가는 신고 지연으로 최근 1~2개월이 과소 반영될 수 있고, 계약 해제 건은 제외했습니다. 실거래가는 **시군구(법정동코드 앞 5자리) 단위** 공개라서 특정 단지가 아닌 같은 시군구·법정동 전체 통계입니다(동 단위 매매 3건 이상이면 동 단위를 대표값으로 사용).
- **조회 실패 가능성**: API 활용신청 지연(403/코드 30), 일일 한도(공공데이터포털 개발계정 10,000/일, V-World 40,000/일, Kakao 무료 쿼터), 네트워크 오류로 일부·전체 섹션이 실패할 수 있습니다. 이때 도구는 절대 "없음"으로 포장하지 않고 `failed`/`partial`/`unconfigured`와 사유를 표시합니다.
- **거리·학군 근사**: 거리는 직선거리, 도보 시간은 약 4km/h 가정의 올림 값입니다. 학교는 **배정 학구(통학구역)가 아니라 반경 내 학교 목록**입니다. 지하철 노선(호선) 정보는 Kakao 카테고리 응답에 없어 제공하지 않습니다.
- **계약서 조항 검토는 v0.1.0에서 비활성**입니다(법령 MCP·Python 보조 미연결). 키워드 사전 점검은 법률 자문이 아닙니다.
- **검증 범위**: 단위 테스트 116개·stdio 통합 테스트 3개·clippy·fmt는 전부 통과했지만, **실제 API 키로의 라이브 호출은 이 환경에 키가 없어 미검증**입니다. `tests/live_api.rs`(6개, `#[ignore]`)를 키가 있는 환경에서 실행해 확인하세요.
- **Windows/macOS 바이너리**: v0.1.0 릴리스에는 Linux x86_64(musl) 정적 바이너리만 첨부했습니다. 소스는 표준 라이브러리와 `curl`만 써서 다른 OS에서도 `cargo build --release`로 빌드됩니다.

## 개발·테스트

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                  # 116 단위 + 3 stdio 통합 (+6 ignored)
# 실제 API 키가 있을 때만:
VWORLD_API_KEY=... KAKAO_REST_API_KEY=... DATA_GO_KR_API_KEY=... \
  cargo test --test live_api -- --ignored --nocapture
cargo build --release --target x86_64-unknown-linux-musl
```

## GitHub topics 제안

`mcp`, `mcp-server`, `rust`, `korea`, `real-estate`, `moving`, `public-data`

(리포 설정은 GitHub 웹 UI 또는 `gh repo edit --add-topic` 으로 추가 — 브랜치·태그 푸시 권한과 별개로 웹 UI 수동 설정이 필요할 수 있습니다.)

## 라이선스

MIT © 2026 Taeyoon Kim. 자세한 데이터 출처·한도·약관은 [docs/data-sources.md](docs/data-sources.md)를 참고하세요.
