# MCP 도구 레퍼런스 — korea-moving-mcp v0.1.0

전송: **stdio**, 메시지: **JSON-RPC 2.0** (새 줄 구분 JSON; 입력은 `Content-Length` 프레이밍도 허용).
지원 메서드: `initialize`, `ping`, `tools/list`, `tools/call`.
알림(`notifications/initialized`, `notifications/cancelled` 등)은 응답하지 않는다.
지원 프로토콜 버전: `2025-06-18`(기본)·`2025-03-26`·`2024-11-05`.

- 도구 호출 성공: `result: { content: [{type:"text", text:"<마크다운>"}, …], structuredContent: {…}, isError: false }`
- 입력값 오류(필수 인자 누락, 날짜 형식, 음수 보증금 등): `result`의 `isError: true` + 한국어 안내
  (모델이 읽고 고쳐 다시 호출할 수 있게 프로토콜 오류로 승격하지 않는다).
- 알 수 없는 도구 이름: JSON-RPC 오류 `-32602`. 알 수 없는 메서드: `-32601`. 파싱 오류: `-32700`.

## 공통 규칙

- 모든 데이터 섹션은 `source`(기관·API명), `as_of`(조회 기준일, KST 오늘), `status`를 가진다.
- `status`: `ok` | `partial` | `failed` | `unconfigured`.
  `unconfigured`는 필요한 환경변수 이름과 발급 URL을 메시지에 담는다. 0건은 오류가 아니라 `ok`의
  "0건"이다. 조회하지 못한 것은 절대 "없음"으로 표시하지 않는다.
- 금액은 **원 단위 정수**로 JSON에 들어가고, 마크다운에는 `11억 5,000만원`처럼 읽기 쉬운 표기를 병기한다.
- 거리는 직선거리, 도보 시간은 67m/분(약 4km/h) 가정 올림.

---

## 1. `analyze_address`

이사할 집 주소 하나로 실거래가·교통·학군을 정리한다.

### 입력 (`inputSchema`)

| 필드 | 타입 | 필수 | 기본 | 설명 |
|---|---|---|---|---|
| `address` | string | ✔ | — | 도로명 또는 지번 주소. 예: `서울특별시 강서구 공항대로57길 26` |
| `housing_type` | enum(`아파트`,`빌라`,`오피스텔`) | | `아파트` | `빌라`는 연립다세대 실거래가를 조회 |
| `deal_type` | enum(`매매`,`전세`,`월세`) | | `매매` | 관심 거래 유형(리포트 표시용). 매매·전월세 통계는 항상 함께 조회 |

### 처리

1. 지오코딩(V-World → Kakao 보강/폴백) → 좌표(위도·경도), 정제 주소, 법정동명, 법정동코드(10자리),
   `LAWD_CD`(시군구 5자리).
2. 아래 3가지를 `std::thread::scope`로 **병렬** 조회:
   - 실거래가: 이번 달 포함 최근 12개월, 매매 12회 + 전월세 12회. 시군구 전체와 법정동 단위 통계를
     함께 계산(동 매매 3건 이상이면 동 단위를 대표값으로). 건수·중위값·최저·최고, 평형별(59㎡ 이하 /
     60~85㎡ / 86~135㎡ / 136㎡ 초과) 요약, 전세가율(전세 중위 보증금 ÷ 매매 중위가격).
   - 대중교통: 반경 1,000m 지하철역(Kakao SW8), 반경 500m 버스정류장(TAGO 좌표기반 근접정류소).
   - 학군: 반경 1,500m 초·중·고(Kakao SC4, 없으면 전국초중등학교위치표준데이터).
3. 일부 소스가 실패하거나 키가 없어도 나머지를 정상 반환한다.

### 출력 (`structuredContent`)

```json
{
  "tool": "analyze_address",
  "generated_at": "2026-12-31T08:09:14+09:00",
  "as_of": "2026-12-31",
  "status": "ok | partial | failed | unconfigured",
  "input": { "address": "…", "housing_type": "아파트", "deal_type": "매매" },
  "location": {
    "status": "ok", "as_of": "…",
    "refined_address": "…", "road_address": "…", "jibun_address": "…",
    "lat": 37.5562, "lon": 126.8621,
    "legal_dong_code": "1150010500", "lawd_cd": "11500",
    "sido": "서울특별시", "sigungu": "강서구", "legal_dong": "등촌동", "admin_dong": "등촌제1동",
    "source": "V-World Geocoder 2.0 (국토교통부 공간정보 오픈플랫폼) + Kakao 로컬 API 주소 검색"
  },
  "deals": {
    "as_of": "…", "source": "국토교통부 · 아파트 매매 실거래가 상세자료 (…RTMSDataSvcAptTradeDev) / …RTMSDataSvcAptRent",
    "status": "ok", "housing_type": "아파트", "lawd_cd": "11500",
    "period": { "from": "202601", "to": "202612", "months_requested": 12, "calls_ok": 24, "calls_failed": 0 },
    "sale": { "scope": "동 단위(법정동 등촌동)", "count": 34, "median_won": 800000000, "min_won": 500000000, "max_won": 1150000000, "mean_won": 812000000,
              "by_area": [{ "area_bucket": "60~85㎡", "count": 20, "median_won": 810000000, "min_won": 700000000, "max_won": 950000000, "mean_won": 818000000 }] },
    "rent": { "scope": "동 단위(법정동 등촌동)",
              "jeonse": { "count": 18, "median_deposit_won": 510000000, "min_deposit_won": 380000000, "max_deposit_won": 640000000 },
              "wolse": { "count": 9, "median_deposit_won": 50000000, "median_monthly_rent_won": 1200000 } },
    "jeonse_ratio_pct": 63.7,
    "jeonse_ratio_basis": "동 단위(법정동 등촌동) 전세 중위보증금(18건) ÷ 동 단위(법정동 등촌동) 매매 중위가격(34건)",
    "district_summary": { "scope": "시군구 전체", "sale": { … }, "rent": { … }, "jeonse_ratio_pct": 61.2 },
    "dong_summary": { "scope": "동 단위(법정동 등촌동)", "sale": { … }, "rent": { … }, "jeonse_ratio_pct": 63.7 },
    "error": "…(실패 시에만)", "failures": [{ "month": "202603", "kind": "sale", "error_kind": "http", "message": "조회하지 못함 — …" }],
    "notes": ["실거래가는 시군구(법정동코드 앞 5자리) 단위로 공개됩니다. …", "…"]
  },
  "transit": {
    "status": "partial | ok | …", "as_of": "…", "center": { "lat": 37.5562, "lon": 126.8621 },
    "subway": { "status": "ok", "source": "Kakao 로컬 API 카테고리 검색(지하철역 SW8)", "as_of": "…", "radius_m": 1000, "count": 3,
                "items": [{ "name": "등촌역", "distance_m": 320, "walk_minutes": 5, "road_address": "…", "stop_no": null, "id": "…", "place_url": "…" }], "error": null },
    "bus": { "status": "ok", "source": "국토교통부 TAGO 버스정류소정보(좌표기반 근접정류소)", "radius_m": 500, "count": 6,
             "items": [{ "name": "등촌주공", "distance_m": 85, "walk_minutes": 2, "stop_no": "12345", "id": "…" }], "error": null },
    "note": "거리는 직선거리 기준이며 도보 시간은 약 4km/h(67m/분) 가정으로 올림 계산했습니다."
  },
  "schools": {
    "status": "ok", "source": "Kakao 로컬 API 카테고리 검색(학교 SC4)", "as_of": "…", "radius_m": 1500, "count": 5,
    "items": [{ "name": "서울등촌초등학교", "level": "초등학교", "distance_m": 250, "walk_minutes": 4, "road_address": "…" }],
    "error": null, "note": "배정 학구(통학구역) 정보가 아니라 반경 내 학교 목록입니다."
  },
  "disclaimer": "이 리포트는 공식 공개 API(…)의 공개 자료를 정리한 참고 자료입니다. …"
}
```

키가 없거나 지오코딩이 실패하면 `location`이 `{status, as_of, error_kind, error}`를 담고,
파생 섹션은 `{status:"failed", error:"주소 위치를 확인하지 못해 …를 조회하지 않았습니다", as_of}`가 된다.

---

## 2. `check_lease_risk`

전세·보증금 계약의 위험 신호 점검. **등기부등본은 조회하지 않는다.**

### 입력

| 필드 | 타입 | 필수 | 설명 |
|---|---|---|---|
| `address` | string | ✔ | 계약할 집 주소 |
| `deposit` | integer | ✔ | 보증금(원 단위 정수). 예: `250000000` (= 2억 5천만원). 문자열 숫자(`"250000000"`)도 허용, `"2억5천만원"` 같은 표기는 거부 |
| `prior_claims` | integer | | 선순위 채권액(원 단위, 선택). 근저당권 채권최고액·선순위 임차인 보증금 등 **사용자가 직접 확인한 값**. 도구는 추정하지 않는다 |
| `housing_type` | enum(`아파트`,`빌라`,`오피스텔`) | | 기본 `아파트` |

### 계산과 신호

- 지오코딩 → 최근 12개월 매매 실거래 → 추정 시세 = 대표 범위(동 단위 우선, 부족하면 시군구 전체)의
  **매매 중위가격**. `jeonse_ratio_pct = 보증금 ÷ 추정 시세 × 100`.
- 위험 수준(`risk_level`): `매우 높음`(≥100% 또는 보증금+선순위 > 시세) · `높음`(≥90%) · `주의`(≥80%) ·
  `상대적으로 낮음`(<80%) · `판단 불가(시세 없음)`.
- `signals[]` 각 항목 `{id, severity: high|medium|low|info, title, detail}`:
  `jeonse_ratio`, `negative_equity`(보증금+선순위 > 시세 → 깡통 가능성), `senior_claims_high`,
  `senior_claims_ok`, `thin_sample`(매매 5건 미만), `market_data_failed`, `market_data_partial`,
  `no_market_price`, `address_failed`, `registry_not_checked`(항상).
- `direct_checks[]`: 직접 확인 항목 8개(등기부등본 열람, 임대인=소유자, 선순위 임차인, 미납 국세·지방세,
  보증금 반환보증, 잔금일 확정일자+전입신고, 계약서 특약, …)와 방법·URL.
- `registry_checked: false`, `disclaimer`(항상 "참고용이며 법률·재정 판단을 대체하지 않습니다" 포함).

### 출력 (`structuredContent`) 요약

```json
{
  "tool": "check_lease_risk", "status": "ok | partial | failed", "as_of": "…",
  "input": { "address": "…", "deposit_won": 250000000, "prior_claims_won": null, "housing_type": "아파트" },
  "location": { … }, "deals": { … },
  "deposit_won": 250000000,
  "market_price_won": 800000000, "market_price_scope": "동 단위(법정동 등촌동)", "market_price_count": 34,
  "market_price_basis": "동 단위(법정동 등촌동) 매매 중위가격 8억원 (34건, 최근 12개월 202601~202612 실거래 기준일 2026-12-31)",
  "jeonse_ratio_pct": 31.3,
  "prior_claims_won": null, "total_senior_claims_won": null, "estimated_remaining_won": null,
  "risk_level": "상대적으로 낮음",
  "signals": [{ "id": "jeonse_ratio", "severity": "low", "title": "전세가율 31.3%", "detail": "…" }],
  "direct_checks": [{ "item": "등기부등본 열람(근저당·가압류·신탁)", "detail": "…", "how": "…", "url": "https://www.iros.go.kr" }],
  "registry_checked": false,
  "disclaimer": "이 리포트는 공개 실거래가 통계에 기반한 참고용 자료이며 법률·재정 판단을 대체하지 않습니다. 등기부등본 등 공적 장부는 조회하지 않았습니다. …"
}
```

지오코딩·시세 조회가 실패해도 `direct_checks`·`disclaimer`와 "조회하지 못한 사유"를 담아 정상 응답한다.

---

## 3. `move_in_checklist` — 외부 API 키 없이 100% 동작

### 입력

| 필드 | 타입 | 필수 | 설명 |
|---|---|---|---|
| `contract_date` | string | ✔ | 계약일 `YYYY-MM-DD` |
| `balance_date` | string | ✔ | 잔금일(인도일·소유권 이전일) `YYYY-MM-DD` — 계약일보다 앞설 수 없음 |
| `move_in_date` | string | ✔ | 전입(입주)일 `YYYY-MM-DD` — 계약일보다 앞설 수 없음 |
| `region` | string | | 지역(선택). 예: `서울 강서구` |
| `include_ics` | boolean | | 기본 `false`. `true`면 iCalendar 텍스트를 **두 번째 `content` 텍스트 블록**과 `structuredContent.ics`로 반환 |

### 생성되는 일정 (날짜순)

| 날짜 | 기한 | 할 일 | 분류 | 근거·링크 |
|---|---|---|---|---|
| 계약일 | — | 계약금 지급 · 계약서·특약 확인 | 계약 | 인터넷등기소(iros.go.kr) |
| 계약일 | +30일 | 주택임대차 계약 신고 | 신고 | rtms.molit.go.kr |
| 계약일 | — | 전세보증금 반환보증 가입 가능 여부 확인(전세) | 금융 | khug.or.kr |
| 잔금일 | — | 잔금 지급 · 열쇠 인수 · 공과금 정산 | 이사 | — |
| 잔금일 | — | 확정일자 받기(임대차) | 신고 | iros.go.kr |
| 잔금일 | +60일 | 소유권 이전 등기(매매인 경우) | 계약 | iros.go.kr |
| 전입일 | +14일 | 전입신고 | 신고 | gov.kr/portal/onestopSvc/transferReport |
| 전입일 | — | 주소 일괄변경(금융·카드·보험·통신) | 주소변경 | gov.kr 주소변경 알리미 |
| 전입일 | — | 운전면허증 주소 변경 | 주소변경 | safedriving.or.kr |
| 전입일 | — | 건강보험·국민연금 주소 변경 확인 | 주소변경 | nhis.or.kr |
| 전입일 | +30일 | 자동차 변경등록(다른 시·도 전입 시) | 자동차 | car365.go.kr |
| 전입일 | — | 어린이집·학교 전학·배정 신청(취학 아동) | 교육 | 정부24 전입신고+ |

날짜 관계가 특이하면(전입일 < 잔금일, 잔금일/전입일이 계약일+30일보다 늦음 등) `warnings[]`로 알린다.

### 출력

```json
{
  "tool": "move_in_checklist", "status": "ok", "as_of": "2026-12-31",
  "input": { "contract_date": "2026-12-20", "balance_date": "2027-01-10", "move_in_date": "2027-01-12", "region": "서울 강서구", "include_ics": true },
  "key_dates": { "contract_date": "2026-12-20", "contract_weekday": "일", "balance_date": "2027-01-10", "balance_weekday": "일",
                 "move_in_date": "2027-01-12", "move_in_weekday": "화",
                 "move_in_report_deadline": "2027-01-26", "lease_report_deadline": "2027-01-19" },
  "events": [{ "id": "move-in-report", "date": "2027-01-12", "weekday": "화", "deadline": "2027-01-26", "deadline_weekday": "화",
               "days_after_contract": 23, "days_after_move_in": 0,
               "title": "전입신고 (전입한 날부터 14일 이내)", "category": "신고",
               "legal_basis": "「주민등록법」 제16조·제40조", "official_url": "https://www.gov.kr/portal/onestopSvc/transferReport",
               "notes": ["…"] }],
  "warnings": [], "official_sources": [{ "name": "정부24 전입신고+", "url": "…" }],
  "ics": "BEGIN:VCALENDAR\r\n…(include_ics=true일 때만, 아니면 null)",
  "note": "법정 기한·절차는 정부24, … 공식 안내를 근거로 정리했습니다. …"
}
```

`ics`는 RFC 5545 형식(CRLF, 75옥텟 줄 접기, `DTSTART;VALUE=DATE`, `DTSTAMP …Z`, `UID`, `URL`,
텍스트 이스케이프)이며, 각 일정과 기한(`[기한] …`)이 별도 VEVENT로 들어간다.

---

## 4. `review_contract_clauses` — v0.1.0에서는 비활성

### 입력

| 필드 | 타입 | 필수 | 설명 |
|---|---|---|---|
| `contract_text` | string | ✔ | 검토할 계약서 텍스트 |

### 출력

- `status: "disabled"` — 법령 MCP(law.go.kr/lawmcp)와 Python 보조 패키지(python/)가 연결되지 않았다는
  사유(`reason`)와 연결 방법(`how_to_enable[]`)을 반환한다. **조항별 법령 대조는 수행하지 않았다.**
- `legal_clause_review: { "available": false, "provider": "law.go.kr/lawmcp", "message": "실행되지 않음 …" }`
- `advisory_keyword_screen`: 법령 대조와 **분리된** 참고용 키워드 점검.
  `{ status: "advisory_only", legal_advice: false, disclaimer: "…", input_stats: {char_count, line_count},
     matched_keywords: [{keyword, category, count, guidance}], screened_keywords: [22종], note }`
- 점검 키워드: 특약, 위약금, 손해배상, 원상복구, 근저당, 저당권, 가압류, 신탁, 보증금, 계약금, 잔금,
  중개보수, 중개수수료, 관리비, 대출, 권리금, 갱신, 해지, 수선, 전대, 확정일자, 반려동물.
- `disclaimer`: "…법률 자문이 아니며 … 계약 전 변호사·공인중개사 등 전문가의 검토를 받으세요."

---

## 호출 예시 (복사해서 사용)

```bash
# initialize → tools/list → move_in_checklist
printf '%s\n' \
 '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"curl-test","version":"0.1"}}}' \
 '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
 '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
 '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"move_in_checklist","arguments":{"contract_date":"2026-12-20","balance_date":"2027-01-10","move_in_date":"2027-01-12","region":"서울 강서구","include_ics":true}}}' \
 | korea-moving-mcp
```

실제 응답(키 없는 환경, 2026-12-31 실행)의 `analyze_address` 마크다운 앞부분:

```
# 이사 분석 리포트 — 서울특별시 강서구 공항대로57길 26

- 생성 시각: 2026-12-31T08:09:14+09:00
- 조회 기준일: 2026-12-31
- 종합 상태: **unconfigured**

## 주소·위치 [unconfigured · 미설정(키 없음)]
> 조회하지 못함 — 지오코딩(V-World 또는 Kakao) API 키가 설정되지 않았습니다. 환경변수 VWORLD_API_KEY (또는 KAKAO_REST_API_KEY)에 키를 넣어 주세요. 발급: https://www.vworld.kr/v4po_openapi_s001.do

- 이 주소의 좌표·법정동코드를 확보하지 못해 실거래가·교통·학군 조회를 진행하지 않았습니다.
```

실제 응답 `review_contract_clauses` 의 `structuredContent.status`는 `"disabled"`, `isError`는 `false`다.
