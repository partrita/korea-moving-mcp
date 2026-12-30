# 데이터 소스 조사·비교 (2026-12-31 확인)

이 문서는 `korea-moving-mcp`가 쓰는 공식 공개 API와 후보 비교 결과를 기록한다.
모든 항목은 2026-12-31에 공식 문서/포털 페이지(공공데이터포털 data.go.kr, V-World
vworld.kr, 카카오디벨로퍼스 developers.kakao.com, 부동산거래관리시스템 rtms.molit.go.kr,
정부24 gov.kr 등)를 확인해 정리했다. **이 개발 환경에는 실제 API 키가 없어 라이브 호출은
하지 못했다** — 라이브 확인 항목은 `tests/live_api.rs`의 `#[ignore]` 통합 테스트로 분리해
두었고, 어떤 부분이 문서 근거이고 어떤 부분이 실호출 미검증인지 아래에 명시한다.

## 한눈에 보기

| 항목 | 환경변수 | 채택 소스(주 → 보조) | 엔드포인트 | 키 없을 때 |
|---|---|---|---|---|
| 주소→좌표·법정동코드 | `VWORLD_API_KEY`, `KAKAO_REST_API_KEY` | V-World Geocoder 2.0 → Kakao 로컬 주소 검색 | `https://api.vworld.kr/req/address`, `https://dapi.kakao.com/v2/local/search/address.json` | `unconfigured` |
| 실거래가(매매·전월세) | `DATA_GO_KR_API_KEY` | 국토교통부 실거래가 (data.go.kr) | `https://apis.data.go.kr/1613000/RTMSDataSvc…` | `unconfigured` |
| 지하철역 | `KAKAO_REST_API_KEY` | Kakao 로컬 카테고리 검색(SW8) | `https://dapi.kakao.com/v2/local/search/category.json` | `unconfigured` |
| 버스정류장 | `DATA_GO_KR_API_KEY` | 국토교통부 TAGO 버스정류소정보 | `https://apis.data.go.kr/1613000/BusSttnInfo/GetCrdntPrxmtSttnList` | `unconfigured` |
| 학교(초·중·고) | `KAKAO_REST_API_KEY` (또는 `DATA_GO_KR_API_KEY`) | Kakao 로컬 카테고리 검색(SC4) → 전국초중등학교위치표준데이터 | `https://api.data.go.kr/openapi/tn_pubr_public_elesch_mskul_lc_api` | `unconfigured` |
| 이사 체크리스트 | (없음) | 정부24·부동산거래관리시스템·인터넷등기소 등 공식 안내 링크 | — | 항상 동작 |
| 계약서 조항 검토 | (없음) | 비활성(법령 MCP·Python 보조 미연결) | — | 항상 `disabled` |

API 키는 **환경변수에서만** 읽고, URL 질의문자열에 실려 나가므로 리포트·로그·오류 메시지에는
질의문자열을 지운 URL(`https://apis.data.go.kr/1613000/RTMSDataSvcAptTradeDev` 형태)만 남긴다
(`src/util/urlenc.rs::redact_url`, `src/adapters/http.rs`).

---

## 1. 지오코딩 & 법정동코드

### 후보 비교

| 후보 | 인증·엔드포인트 | 주는 것 | 한도·약관 | 판단 |
|---|---|---|---|---|
| **V-World Geocoder API 2.0** (국토교통부 공간정보 오픈플랫폼) | `GET https://api.vworld.kr/req/address?service=address&request=getCoord&version=2.0&crs=epsg:4326&address=…&type=ROAD\|PARCEL&refine=true&simple=false&format=json&key=VWORLD_API_KEY` | 좌표(`result.point.x`=경도, `y`=위도), 정제 주소(`refined.text`), 구조(`refined.structure.level1` 시도, `level2` 시군구, `level4L` 도로명/법정동명, `level4A` 행정동명, `level4AC` 행정동코드 10자리, `level5`) | 공식 가이드: **일일 최대 40,000건**, "실시간 사용, 별도 저장장치·DB 저장 불가" | **채택(주)**. 공식 정부 API이고 도로명·지번 모두 지원. `level4AC`(행정동코드) 앞 5자리가 시군구 코드(법정동코드 앞 5자리와 같은 체계)라 실거래가 `LAWD_CD`로 쓸 수 있음. 단, 도로명 조회는 **법정동 '이름'을 주지 않음** → Kakao 키가 있으면 보강 |
| **Kakao 로컬 API — 주소로 좌표 변환** | `GET https://dapi.kakao.com/v2/local/search/address.json?query=…` + 헤더 `Authorization: KakaoAK {REST_API_KEY}` | 좌표(`x`,`y`), `address.b_code`(법정동코드 10자리), `address.region_1/2/3depth_name`(법정동명), `region_3depth_h_name`(행정동명), `road_address`, `jibun address` | 카카오디벨로퍼스 쿼터: 주소로 좌표 변환 **일 100,000건**, 전체 API 월 3,000,000건 무료(초과 시 유료) | **채택(보강·폴백)**. 한 번의 호출로 법정동명·법정동코드·좌표를 모두 준다. V-World 결과에서 법정동명이 비면 Kakao로 보강하고, V-World가 실패하면 Kakao로 폴백, V-World 키가 없으면 Kakao 단독 사용 |
| 행안부 도로명주소 검색 API | `GET https://business.juso.go.kr/addrlink/addrLinkApi.do?confmKey=…&currentPage=1&countPerPage=10&keyword=…&resultType=json` | `roadAddr`, `jibunAddr`, `admCd`(행정구역코드 10자리), `bdNm`, `zipNo` 등 | 개발 승인키 실시간 발급, 별도 호출 한도 공지는 확인하지 못함 | **미채택**. 좌표를 주지 않아 지오코딩 단독으로 쓸 수 없음. 주소 정규화 보조로는 향후 추가 여지 |

### 구현 메모

- V-World는 도로명(`type=ROAD`)을 먼저, 결과가 없으면 지번(`PARCEL`)을 재시도한다.
  `PARCEL` 응답의 `level4L`이 법정동명(예: `등촌동`)이며 `level5`가 번지다.
- V-World 오류 코드 매핑: `INVALID_KEY`/`INCORRECT_KEY`/`UNAVAILABLE_KEY` → 인증 실패，
  `OVER_REQUEST_LIMIT` → 호출 한도 초과, `NOT_FOUND` → 결과 없음, 그 외 `ERROR` → API 오류.
- Kakao 응답 문서 여러 개 중 `address.b_code`가 있는 문서를 우선 사용한다.
- **미검증**: 실제 키로 라이브 호출(`tests/live_api.rs::live_vworld_geocode_seoul`,
  `live_kakao_subway_and_schools_around_seoul`는 Kakao 부분을 함께 확인). 응답 구조·필드는
  공식 가이드와 공개 예제로 확인했다.

---

## 2. 실거래가 — 국토교통부 (공공데이터포털 data.go.kr)

### 공통 사항

- 요청 형식: `GET https://apis.data.go.kr/1613000/{서비스}/{오퍼레이션}?serviceKey=…&LAWD_CD={시군구 5자리}&DEAL_YMD={YYYYMM}&pageNo={n}&numOfRows=1000`
- 응답: **XML** (`<response><header><resultCode>000</resultCode><resultMsg>OK</resultMsg></header><body><items><item>…</item></items><totalCount>…</totalCount></body></response>`)
- 정상 코드 `000`(OK), 데이터 없음 `03`(NODATA_ERROR) — 0건은 오류가 아니라 "해당 월 거래 없음".
- 오류는 `OpenAPI_ServiceResponse` 문서(`returnReasonCode`, `returnAuthMsg`)로도 온다: `20` 키 누락, `22` 한도 초과, `30` 활용신청 안 됨, `31` 기한 만료, `32` IP 미등록, `33` 서명 오류, `12` 서비스 없음.
- 이용 조건: **무료**, 라이선스 "이용허락범위 제한 없음", 심의 **자동승인**(개발·운영), 개발계정 트래픽 **10,000/일** (운영계정은 활용사례 등록 시 증액).
- 갱신: 실시간/일 단위 공개. 신고 지연으로 최근 1~2개월은 과소 반영될 수 있다(리포트에 명시).
- 취득세·해제 거래: `cdealType = O`인 해제 건은 통계에서 제외한다.
- 금액 단위: 매매 `dealAmount`·전월세 `deposit`/`monthlyRent` 모두 **만원**. 도구는 원 단위로 환산해 저장·표시한다.

### 채택 엔드포인트 표

| 주택유형 | 매매 | 전월세 | 비고 |
|---|---|---|---|
| 아파트 | `RTMSDataSvcAptTradeDev/getRTMSDataSvcAptTradeDev` (상세) → 실패 시 `RTMSDataSvcAptTrade/getRTMSDataSvcAptTrade` 폴백 | `RTMSDataSvcAptRent/getRTMSDataSvcAptRent` | data.go.kr 15126468(아파트 매매 상세)/15126469(아파트 매매)/아파트 전월세 |
| 빌라(연립다세대) | `RTMSDataSvcRHTrade2/getRTMSDataSvcRHTrade2` | `RTMSDataSvcRHRent/getRTMSDataSvcRHRent` | data.go.kr 15126467. **옛 `RTMSDataSvcRHTrade`는 같은 키로 코드 30(미등록)을 반환**한다는 공개 실호출 기록이 있어 `RHTrade2`를 기본으로 쓴다 |
| 오피스텔 | `RTMSDataSvcOffiTrade/getRTMSDataSvcOffiTrade` | `RTMSDataSvcOffiRent/getRTMSDataSvcOffiRent` | data.go.kr 15126464 |

주요 응답 필드(매매): `aptNm`/`mhouseNm`/`offiNm`, `dealAmount`, `excluUseAr`, `floor`, `buildYear`, `umdNm`, `jibun`, `dealYear`/`dealMonth`/`dealDay`, `cdealType`, `dealingGbn`.
전월세: `deposit`, `monthlyRent`, `excluUseAr`, `umdNm`, `contractType`(신규/갱신) 등. `monthlyRent=0`을 전세로 분류한다.

### 미검증·주의

- **실호출 미검증**: 이 환경에 키가 없어 라이브 호출을 못 했다. `tests/live_api.rs::live_molit_apartment_sale_and_rent`(2025-01 강서구)와 `live_molit_villa_and_officetel`이 키만 넣으면 확인한다.
- 아파트 매매는 상세(`AptTradeDev`, 15126468)와 구 서비스(`AptTrade`, 15126469)가 공존한다. 포털에서 어느 쪽에 활용신청했는지에 따라 한쪽이 코드 30을 줄 수 있어 **자동 폴백**한다.
- `serviceKey`는 포털이 주는 **일반(Decoding) 키**든 **Encoding 키**든 그대로 넣을 수 있다(`src/util/urlenc.rs::service_key`가 `%` 포함 여부로 판단).
- 실거래가는 **시군구(법정동코드 앞 5자리) 단위** 공개다. 리포트는 같은 시군구 전체 통계와, 법정동명(`umdNm`)이 일치하는 거래의 동 단위 통계를 함께 계산하고, 동 단위 매매가 3건 이상일 때 동 단위를 대표값으로 쓴다.

---

## 3. 대중교통 (지하철역·버스정류장)

### 후보 비교

| 후보 | 인증·엔드포인트 | 주는 것 | 한도·약관 | 판단 |
|---|---|---|---|---|
| **Kakao 로컬 카테고리 검색 — 지하철역(SW8)** | `GET https://dapi.kakao.com/v2/local/search/category.json?category_group_code=SW8&x=경도&y=위도&radius=1000&sort=distance&size=15` + `Authorization: KakaoAK …` | `place_name`(예: 등촌역), `distance`(m), `road_address_name`, `place_url`, `x`, `y` | 카테고리로 장소 검색 일 100,000건(무료 쿼터표), radius 최대 20,000m, size 최대 15, page 최대 45 | **채택(지하철역)**. 반경 검색·거리순 정렬이 그대로 된다. 단, 노선(호선) 정보는 응답에 없음 → 리포트에 노선 정보 미제공을 명시 |
| **국토교통부 TAGO 버스정류소정보** | `GET https://apis.data.go.kr/1613000/BusSttnInfo/GetCrdntPrxmtSttnList?serviceKey=…&gpsLati=위도&gpsLong=경도&numOfRows=30&pageNo=1&_type=json` (구 서비스명 `BusSttnInfoInqireService/getCrdntPrxmtSttnList`로 폴백) | 좌표 기반 근접 정류소(반경 약 500m): `nodeid`, `nodenm`, `nodeno`, `gpslati`, `gpslong`, `citycode` | 공공데이터포털 자동승인, 개발계정 10,000/일, 무료 | **채택(버스정류장)**. 좌표로 바로 근접 정류소를 준다. 반경 파라미터는 없고 500m 내외 반환 → 클라이언트에서 거리 계산·반경 필터. 경유 노선은 `getSttnThrghRouteList` 호출이 추가로 필요해 v0.1.0 범위에서 제외 |
| 서울 열린데이터광장 / T Data 역사 좌표 (OA-22534, OA-21232, T Data `지하철역_GEOM`) | 파일(CSV) 또는 `apikey` 기반 OpenAPI | 서울교통공사 1~8호선 276개 역사 좌표 등 | 서울 한정, 기관별 apikey, 파일 다운로드 | **미채택**. 서울 외 지역을 못 다루고 별도 키·데이터 적재가 필요. Kakao 카테고리 검색이 전국을 커버 |
| 공공데이터포털 전국 버스정류소 표준데이터 | 파일 데이터 | 전국 정류소 | 파일(전체 적재 필요) | **미채택** |
| 네이버 지도·부동산 내부 API | — | — | 약관 위반 소지 | **사용 안 함** (README 제약) |

### 구현 메모

- 지하철역: Kakao `distance`(m)를 그대로 사용, 최대 3페이지(45곳)까지 수집하나 15곳에서 중단.
- 버스정류장: TAGO가 준 `gpslati/gpslong`으로 하버사인 직선거리를 계산, 500m 반경으로 필터·정렬.
- 도보 시간은 직선거리 ÷ 67m/분(약 4km/h) 올림. 실제 도보 경로와 다를 수 있음을 리포트에 명시.
- **미검증**: 실제 키 라이브 호출(`live_kakao_subway_and_schools_around_seoul`, `live_tago_bus_stops`).

---

## 4. 학교 (초·중·고)

### 후보 비교

| 후보 | 인증·엔드포인트 | 주는 것 | 한도·약관 | 판단 |
|---|---|---|---|---|
| **Kakao 로컬 카테고리 검색 — 학교(SC4)** | `GET https://dapi.kakao.com/v2/local/search/category.json?category_group_code=SC4&x=…&y=…&radius=1500&sort=distance` | `place_name`, `category_name`(예: `교육,학문 > 학교 > 초등학교` → 초/중/고 구분), `distance`, `road_address_name` | 카테고리 검색 일 100,000건 무료 쿼터표 | **채택(주)**. 거리·유형·주소를 한 번에 준다 |
| **전국초중등학교위치표준데이터 OpenAPI** (교육부·한국교육시설안전원) | `GET https://api.data.go.kr/openapi/tn_pubr_public_elesch_mskul_lc_api?serviceKey=…&pageNo=1&numOfRows=1000&type=json&cddcNm=서울특별시교육청` | `schoolId`, `schoolNm`, `schoolSe`(초/중/고), `operSttus`(운영상태), `rdnmadr`, `latitude`, `longitude`, `cddcNm`(시도교육청명), `referenceDate` | 공공데이터포털 자동승인, 10,000/일, 무료, cv-zero 계열 | **채택(보조)**. Kakao 키가 없고 data.go.kr 키만 있을 때 사용. 시도교육청명으로 받아 위경도로 반경 계산(페이지 최대 6회) |
| 교육부 NEIS Open API — 학교기본정보 | `GET https://open.neis.go.kr/hub/schoolInfo?KEY=…&Type=json&pIndex=1&pSize=100&ATPT_OFCDC_SC_CODE=B10&SCHUL_KND_SC_NM=초등학교` | 학교명, 도로명주소(`ORG_RDNMA`), 전화, 설립구분 등 | "신청제한횟수 제한없음"(샘플 키는 5건·1페이지 고정), 인증키는 포털에서 별도 발급(`NEIS_API_KEY`), 일별 트래픽 제한 코드 337 존재 | **미채택**. **좌표(위도·경도)를 주지 않아** 반경 내 학교 거리 계산에 쓸 수 없다(학교마다 별도 지오코딩 호출이 필요) |
| 학구도안내서비스 (schoolzone.emac.kr) | 지도 기반 서비스 | 학교 배정 학구(통학구역) | 웹 지도 | **미채택(참고 링크만)**. 공개 API가 아니다. 리포트에 "배정 학구가 아니라 반경 내 학교 목록"이라 명시하고, 배정 학교는 교육지원청·학교알리미에서 확인하도록 안내 |

### 구현 메모

- Kakao 카테고리 검색 `category_name`의 마지막 구분(`초등학교`/`중학교`/`고등학교`/`특수학교` 등)을 학교급으로 쓴다.
- 표준데이터 경로: `시도명 → 시도교육청명` 매핑(17개 시도)으로 `cddcNm` 필터를 만든다. 응답 `totalCount`가 10건 미만이면 필터가 맞지 않은 것으로 보고 "조회하지 못함"으로 처리한다(0건을 '학교 없음'으로 포장하지 않음). `operSttus`가 있고 `운영`이 아니면(폐교 등) 제외.
- **미검증**: `cddcNm` 필터 값이 실제 API에서 그대로 일치하는지는 실호출로 확인해야 한다(`live_standard_data_schools`).

---

## 5. 이사 체크리스트 공식 근거 링크 (2026-12-31 확인)

| 항목 | 근거·기한 | 공식 URL |
|---|---|---|
| 전입신고 | 「주민등록법」 제16조·제40조 — **전입한 날부터 14일 이내**, 지연 시 5만원 이하 과태료 | https://www.gov.kr/portal/onestopSvc/transferReport (정부24 전입신고+), 유의사항: https://www.gov.kr/minwon/inc/AA040_form_notice_13100000016_2.jsp |
| 주택임대차 계약 신고 | 「부동산 거래신고 등에 관한 법률」 주택 임대차 신고제 — **계약 체결일부터 30일 이내**, 수도권·광역시·세종·제주 등(군 지역 제외), 보증금 6천만원 초과 또는 월세 30만원 초과. 계약서 첨부 시 확정일자 자동 부여. 과태료 2만~30만원(거짓 신고 최대 100만원), 문의 1533-2949 | https://rtms.molit.go.kr/main/serviceInfo.do |
| 확정일자 | 「주택임대차보호법」 제3조의2 — 주민센터 방문 또는 **대법원 인터넷등기소** 온라인 신청 | https://www.iros.go.kr |
| 자동차 변경등록(사용본거지) | 「자동차관리법」 제11조, 「자동차등록령」 제22조 — 다른 시·도 전입 시 **30일 이내**, 수수료 1,300원(주민등록 전입신고로 갈음되는 사용본거지 변경은 제외) | https://www.car365.go.kr/ccpt/cvlcpt/guid/detailGuidance.do?cvlcptCd=3 · 정부24 민원 안내 https://www.gov.kr/mw/AA020InfoCappView.do?CappBizCD=15000000371&HighCtgCD=A09006 |
| 소유권 이전 등기(매매) | 「부동산등기 특별조치법」 제3조 — 잔금일부터 60일 이내(취득세도 취득일부터 60일 이내) | https://www.iros.go.kr |
| 주소 일괄변경(금융·카드·보험 등) | 정부24 주소변경 알리미, 금융권 '금융주소 한번에 변경' | https://www.gov.kr/mypage/AA040_address_chargeInfo.jsp · 정부24 이사 민원 패키지 https://www.gov.kr/main?a=AA040PkgInfoViewApp&pkg_in_gubun=01 |
| 운전면허증 주소 변경 | 주민센터 주소변경 스티커(무료) 또는 한국도로교통공단 안전운전 통합민원 재발급 | https://www.safedriving.or.kr/main.do |
| 전세보증금 반환보증 | HUG·HF·SGI서울보증 — 전세계약 기간의 1/2 경과 전까지 가입 신청 | https://www.khug.or.kr · https://www.hf.go.kr · https://www.sgic.co.kr |
| 건강보험·국민연금 주소 | 전입신고 후 반영 확인 | https://www.nhis.or.kr (1577-1000) · 국민연금공단 1355 |

---

## 6. 호출 예절·제한 준수

- 모든 외부 호출은 프로세스 전역 최소 간격 제한(`KOREA_MOVING_MIN_INTERVAL_MS`, 기본 80ms)을 통과한다.
- 408·429·5xx와 전송 오류는 지수 백오프(기본 300ms → 최대 4s, 시도당 10~40% 지터)로 최대 `KOREA_MOVING_HTTP_RETRIES`(기본 2)회 재시도한다.
- 같은 주소·같은 달 응답은 TTL 캐시(기본 12시간, `KOREA_MOVING_CACHE_TTL_SECS`)에 보관해 반복 호출을 막는다. V-World 가이드의 "저장 불가" 조건을 지키기 위해 캐시는 프로세스 메모리 한정이며 디스크에 남기지 않는다.
- 인증·한도 오류(키 미등록·한도 초과)가 나면 그 실행에서는 남은 월 반복 호출을 중단한다.
- 크롤링·비공식 내부 API는 쓰지 않는다.
