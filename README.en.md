# korea-moving-mcp

**A Korean move-in decision MCP server: give it one address and get official real transaction prices and jeonse ratios, nearby subway stations and bus stops, nearby elementary/middle/high schools, and a move-in checklist** — pure Rust, zero crate dependencies, one static binary.

[![Rust](https://img.shields.io/badge/Rust-1.80%2B-black?logo=rust)](Cargo.toml) [![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE) [![MCP](https://img.shields.io/badge/MCP-stdio%20JSON--RPC%202.0-6f42c1)](docs/tools.md)

> 🎬 **Demo GIF placeholder** — where a recording of `analyze_address` in an MCP client goes.
> `move_in_checklist` works with no API keys at all, so try that first after installing.

## Tools (only 4 — decision scenarios, not API wrappers)

| Tool | What it returns | API key |
|---|---|---|
| `analyze_address` | Official MOLIT real transaction prices for the last 12 months (count, median, min/max, by area, jeonse ratio), subway stations within 1 km, bus stops within 500 m, schools within 1.5 km — fetched in parallel and merged into a Markdown report + structured JSON. Every section carries `source`, `as_of`, `status`. | required |
| `check_lease_risk` | Jeonse ratio (deposit ÷ median sale price) + a risk checklist with optional prior claims (user-supplied), a list of things to verify yourself (the registry is **not** queried) and a disclaimer. Reference only — not legal or financial advice. | required |
| `move_in_checklist` | Date-sorted tasks and statutory deadlines built from contract/balance/move-in dates (lease report 30 days, fixed date, move-in report within 14 days, vehicle registration change 30 days, ownership transfer registration 60 days …), official gov.kr / rtms.molit.go.kr / iros.go.kr links, optional iCalendar (`.ics`). | **none** |
| `review_contract_clauses` | Disabled in v0.1.0 (law.go.kr/lawmcp and the optional Python package are not wired in): returns `status: "disabled"`, the reason and how to enable it, plus a separate advisory keyword screen (not legal advice). | none |

Design rules: no simple real-estate API wrapper; every number has a source and an as-of date; anything that could not be fetched is reported as **"not retrieved (reason + how to configure the key)"**, never dressed up as "none".

## Install

```bash
# Prebuilt static binary (Linux x86_64, musl)
curl -L -o korea-moving-mcp https://github.com/partrita/korea-moving-mcp/releases/download/v0.1.0/korea-moving-mcp-x86_64-unknown-linux-musl
chmod +x korea-moving-mcp && sudo mv korea-moving-mcp /usr/local/bin/
korea-moving-mcp --version

# From source (Rust 1.80+, zero dependencies — builds in seconds)
git clone https://github.com/partrita/korea-moving-mcp.git && cd korea-moving-mcp
cargo build --release
cargo build --release --target x86_64-unknown-linux-musl   # static musl

# Or
cargo install --git https://github.com/partrita/korea-moving-mcp
```

`korea-moving-mcp doctor` shows which keys are set (never the values) and whether `curl` works. HTTP requests use the system `curl` binary (`KOREA_MOVING_CURL_BIN` overrides the path).

## API keys (step by step)

You can set up to 3 keys. With only one, only that source works; the rest report `unconfigured` with reasons.

1. **`VWORLD_API_KEY`** (address → coordinates + district code, Ministry of Land V-World): sign up at https://www.vworld.kr → Open API → issue key (https://www.vworld.kr/v4po_openapi_s001.do). Geocoder 2.0, 40,000 calls/day, real-time use only (no storage).
2. **`KAKAO_REST_API_KEY`** (subway/school category search, address enrichment): https://developers.kakao.com → My Application → App keys → REST API key. Enable Kakao Map for Local API. Free quota: 100,000/day for address→coords and category search.
3. **`DATA_GO_KR_API_KEY`** (MOLIT real transactions, TAGO bus stops, school location standard data): https://www.data.go.kr → apply (auto-approved, 10,000/day dev quota) for each of: 아파트 매매 상세(`RTMSDataSvcAptTradeDev`) + 아파트 매매(`RTMSDataSvcAptTrade`), 아파트 전월세(`RTMSDataSvcAptRent`), 연립다세대 매매(`RTMSDataSvcRHTrade2`)·전월세(`RTMSDataSvcRHRent`), 오피스텔 매매(`RTMSDataSvcOffiTrade`)·전월세(`RTMSDataSvcOffiRent`), TAGO 버스정류소정보(`BusSttnInfo`), 전국초중등학교위치표준데이터(`tn_pubr_public_elesch_mskul_lc_api`). Copy the Encoding or Decoding key — both work. Gateway activation may take minutes to hours after approval (403 / code 30 until then).

Optional tuning: `KOREA_MOVING_HTTP_TIMEOUT_SECS` (20), `KOREA_MOVING_HTTP_RETRIES` (2), `KOREA_MOVING_MIN_INTERVAL_MS` (80), `KOREA_MOVING_CACHE_TTL_SECS` (43200), `KOREA_MOVING_CURL_BIN` (curl).

## Client configuration

```json
{
  "mcpServers": {
    "korea-moving": {
      "command": "/usr/local/bin/korea-moving-mcp",
      "env": {
        "VWORLD_API_KEY": "…",
        "KAKAO_REST_API_KEY": "…",
        "DATA_GO_KR_API_KEY": "…"
      }
    }
  }
}
```

Claude Desktop: `~/Library/Application Support/Claude/claude_desktop_config.json` (macOS) or `%APPDATA%\Claude\claude_desktop_config.json` (Windows).
Claude Code: `claude mcp add korea-moving -e VWORLD_API_KEY=... -e KAKAO_REST_API_KEY=... -e DATA_GO_KR_API_KEY=... -- /usr/local/bin/korea-moving-mcp`.
Cursor: `.cursor/mcp.json` with the same JSON as above.

## Example questions and real output

The output below is from the actual release binary over stdio on 2026-12-31 (`printf … | korea-moving-mcp`). No API keys existed in the build environment, so the two key-requiring questions show the real key-less output (an honest `unconfigured` report); with keys, the same structure fills with numbers (full schema in [docs/tools.md](docs/tools.md)).

**Q1. "Contract 2026-12-20, balance 2027-01-10, move in 2027-01-12 — make me a moving checklist with .ics"**

`move_in_checklist {contract_date:"2026-12-20", balance_date:"2027-01-10", move_in_date:"2027-01-12", region:"서울 강서구", include_ics:true}`:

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
```

The second `content` block (`structuredContent.ics`) starts with:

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

**Q2. "I'm moving to 서울특별시 강서구 공항대로57길 26 — summarize prices, transit and schools"**

`analyze_address {address:"서울특별시 강서구 공항대로57길 26"}` — real key-less output:

```markdown
# 이사 분석 리포트 — 서울특별시 강서구 공항대로57길 26

- 생성 시각: 2026-12-31T08:09:14+09:00
- 조회 기준일: 2026-12-31
- 종합 상태: **unconfigured**

## 주소·위치 [unconfigured · 미설정(키 없음)]
> 조회하지 못함 — 지오코딩(V-World 또는 Kakao) API 키가 설정되지 않았습니다. 환경변수 VWORLD_API_KEY (또는 KAKAO_REST_API_KEY)에 키를 넣어 주세요. 발급: https://www.vworld.kr/v4po_openapi_s001.do

- 이 주소의 좌표·법정동코드를 확보하지 못해 실거래가·교통·학군 조회를 진행하지 않았습니다.
```

**Q3. "Deposit is 250,000,000 KRW — is there a jeonse (gap-investment) risk?"**

`check_lease_risk {address:"서울특별시 강서구 공항대로57길 26", deposit:250000000}` — real key-less output:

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
> - 사유: 조회하지 못함 — 지오코딩(V-World 또는 Kakao) API 키가 설정되지 않았습니다. …
```

## Architecture

```
src/main.rs        CLI entry (serve default · doctor · version · help)
src/mcp.rs         MCP stdio JSON-RPC 2.0 (NDJSON + Content-Length input)
src/tools/         analyze_address · lease_risk · checklist · contract · stats
src/adapters/      traits + live HTTP adapters (geocode, molit, transit, school) + mocks
src/report/        Markdown / JSON formatting helpers
src/util/          xml · cache (TTL) · retry (exponential backoff) · ratelimit · date · ics · urlenc
src/json.rs        in-crate JSON parser/serializer
src/error.rs       AppError + status (ok / partial / failed / unconfigured)
tests/stdio.rs     real binary stdio handshake + tool calls
tests/live_api.rs  real API key integration tests — #[ignore]
docs/              data-sources.md · decisions.md · tools.md · original-prompt.md
ci/ci.yml          GitHub Actions (fmt, clippy, test, static musl build)
```

- **Why pure Rust instead of the official `rmcp` 3.17.1**: the build environment had no C compiler, so proc-macro/build-script crates (rmcp → tokio, serde, schemars) could not be built; the project follows the same rule as the author's 23 other Rust CLI repos (zero dependencies, static musl, instant builds). The four stdio requests MCP needs are implemented and tested in-crate. Trade-offs (no progress notifications, no HTTP transport, …) and a migration path back to `rmcp` are recorded honestly in [docs/decisions.md](docs/decisions.md) (D1).
- HTTP goes through the system `curl` subprocess with timeouts, exponential-backoff retries, a global minimum-interval rate limiter and a TTL memory cache. API keys are read only from environment variables; error messages only ever contain URLs with the query string stripped.

## Limitations and disclaimer

- **Reference only — not legal or financial advice.** Confirm with official documents and professionals before signing.
- **The building registry (등기부등본) is not queried.** Mortgage, seizure, trust registration, prior tenants and unpaid taxes are listed as items to verify yourself.
- **Data lag**: recent 1–2 months of transactions may be under-reported; cancelled contracts are excluded. Prices are published at the **sigungu (first 5 digits of the legal district code)** level — statistics cover the whole district/dong, not a specific complex (the dong is used as the headline scope when it has ≥3 sales).
- **Failure is shown, never hidden**: delayed API activation (403/code 30), daily quotas (data.go.kr dev 10,000/day, V-World 40,000/day, Kakao free quotas) or network errors yield `failed` / `partial` / `unconfigured` with reasons.
- **Approximations**: distances are straight-line; walking time assumes ~4 km/h rounded up; schools are "within radius", **not** the assigned school district; subway line numbers are not available from the Kakao category response.
- **`review_contract_clauses` is disabled in v0.1.0** (law.go.kr/lawmcp and the optional Python package are not wired in); its keyword screen is not legal advice.
- **Verification scope**: 116 unit tests, 3 stdio integration tests, clippy and fmt pass; **live calls with real API keys were not verified** in the build environment (no keys). Run `tests/live_api.rs` (6 `#[ignore]` tests) where keys exist.
- Release assets: Linux x86_64 (musl) static binary only for v0.1.0; the source uses std + `curl` only and builds on other OSes with `cargo build --release`.

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
VWORLD_API_KEY=... KAKAO_REST_API_KEY=... DATA_GO_KR_API_KEY=... \
  cargo test --test live_api -- --ignored --nocapture
```

## Suggested GitHub topics

`mcp`, `mcp-server`, `rust`, `korea`, `real-estate`, `moving`, `public-data`

## License

MIT © 2026 Taeyoon Kim. See [docs/data-sources.md](docs/data-sources.md) for sources, quotas and terms.
