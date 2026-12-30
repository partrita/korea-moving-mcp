//! Nearby schools (초·중·고).
//!
//! Primary: Kakao 로컬 API 카테고리 검색 (`category_group_code=SC4` = 학교) —
//! 반경 내 학교를 거리순으로 주고 `category_name`으로 초/중/고를 구분한다.
//! Fallback (Kakao 키가 없고 data.go.kr 키만 있을 때): 교육부
//! 「전국초중등학교위치표준데이터」 오픈API
//! (`https://api.data.go.kr/openapi/tn_pubr_public_elesch_mskul_lc_api`)를
//! 시도교육청명으로 필터해 받아 위도·경도로 거리를 계산한다.
//!
//! 학구(통학구역) 정보는 제공하지 않는다 — 반경 내 학교 목록이다.

use std::sync::Arc;

use crate::adapters::geocode::KAKAO_ISSUE_URL;
use crate::adapters::gokr::{self, number, text};
use crate::adapters::http::HttpClient;
use crate::adapters::{haversine_m, SchoolPlace, SchoolProvider};
use crate::error::AppError;
use crate::json::{self, JsonValue};
use crate::util::cache::TtlCache;
use crate::util::urlenc::{encode, service_key, with_query};

pub const KAKAO_SCHOOL_SOURCE: &str = "Kakao 로컬 API 카테고리 검색(학교 SC4)";
pub const STANDARD_SCHOOL_SOURCE: &str =
    "교육부·한국교육시설안전원 전국초중등학교위치표준데이터(data.go.kr)";

const STANDARD_API: &str = "https://api.data.go.kr/openapi/tn_pubr_public_elesch_mskul_lc_api";
const MAX_SCHOOLS: usize = 30;

pub struct LiveSchools {
    kakao_key: Option<String>,
    data_key: Option<String>,
    http: Arc<HttpClient>,
    cache: Arc<TtlCache>,
}

impl LiveSchools {
    pub fn new(
        kakao_key: Option<String>,
        data_key: Option<String>,
        http: Arc<HttpClient>,
        cache: Arc<TtlCache>,
    ) -> LiveSchools {
        LiveSchools {
            kakao_key,
            data_key,
            http,
            cache,
        }
    }

    fn kakao_schools(
        &self,
        key: &str,
        lat: f64,
        lon: f64,
        radius_m: u32,
    ) -> Result<Vec<SchoolPlace>, AppError> {
        let radius = radius_m.clamp(100, 20_000);
        let mut places: Vec<SchoolPlace> = Vec::new();
        for page in 1..=3 {
            let url = with_query(
                "https://dapi.kakao.com/v2/local/search/category.json",
                &[
                    ("category_group_code", "SC4"),
                    ("x", &format!("{lon:.7}")),
                    ("y", &format!("{lat:.7}")),
                    ("radius", &radius.to_string()),
                    ("sort", "distance"),
                    ("size", "15"),
                    ("page", &page.to_string()),
                ],
            );
            let auth = format!("KakaoAK {key}");
            let headers = [("Authorization", auth.as_str())];
            let cache_key = format!("kakao:school:{lat:.5}:{lon:.5}:{radius}:{page}");
            let body = self
                .http
                .get_cached(&self.cache, &cache_key, &url, &headers)?;
            let (page_places, is_end) = parse_kakao_schools(&body)?;
            places.extend(page_places);
            if is_end || places.len() >= MAX_SCHOOLS {
                break;
            }
        }
        places.truncate(MAX_SCHOOLS);
        Ok(places)
    }

    fn standard_schools(
        &self,
        key: &str,
        lat: f64,
        lon: f64,
        radius_m: u32,
        sido: Option<&str>,
    ) -> Result<Vec<SchoolPlace>, AppError> {
        let sido = sido
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AppError::InvalidArgument(
                    "지오코딩 결과에 시도명이 없어 학교 표준데이터 API를 조회할 수 없습니다"
                        .to_string(),
                )
            })?;
        let cddc = sido_to_office(sido).ok_or_else(|| AppError::Api {
            code: "SIDO_UNKNOWN".to_string(),
            message: format!("시도명 '{sido}'을(를) 시도교육청명으로 변환하지 못했습니다"),
        })?;
        let mut rows: Vec<JsonValue> = Vec::new();
        let mut total = 0usize;
        for page in 1..=6 {
            let url = with_query(
                STANDARD_API,
                &[
                    ("serviceKey", &service_key(key)),
                    ("pageNo", &page.to_string()),
                    ("numOfRows", "1000"),
                    ("type", "json"),
                    ("cddcNm", &encode(cddc)),
                ],
            );
            let cache_key = format!("gokr:school:{cddc}:{page}");
            let body = self.http.get_cached(&self.cache, &cache_key, &url, &[])?;
            let parsed = gokr::parse_gokr_json(&body)?;
            if page == 1 {
                total = parsed.total_count;
                if total < 10 {
                    return Err(AppError::Api {
                        code: "SCHOOL_FILTER_EMPTY".to_string(),
                        message: format!(
                            "전국초중등학교위치표준데이터 API가 시도교육청명 '{cddc}' 필터로 {total}건만 반환했습니다. 활용신청 상태와 필터 값을 확인해 주세요"
                        ),
                    });
                }
            }
            if parsed.items.is_empty() {
                break;
            }
            let got = parsed.items.len();
            rows.extend(parsed.items);
            if rows.len() >= total || got == 0 {
                break;
            }
        }
        let radius = radius_m as f64;
        let mut places = Vec::new();
        for row in &rows {
            let oper = text(row, "operSttus").unwrap_or_default();
            if !oper.is_empty() && oper != "운영" {
                continue; // 폐교·휴교 등 제외
            }
            let (Some(y), Some(x)) = (number(row, "latitude"), number(row, "longitude")) else {
                continue;
            };
            let d = haversine_m(lat, lon, y, x);
            if d > radius {
                continue;
            }
            let name = text(row, "schoolNm").unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            places.push(SchoolPlace {
                name,
                level: text(row, "schoolSe").unwrap_or_else(|| "학교".to_string()),
                distance_m: d,
                road_address: text(row, "rdnmadr"),
                x: Some(x),
                y: Some(y),
            });
        }
        places.sort_by(|a, b| {
            a.distance_m
                .partial_cmp(&b.distance_m)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        places.truncate(MAX_SCHOOLS);
        Ok(places)
    }
}

impl SchoolProvider for LiveSchools {
    fn nearby_schools(
        &self,
        lat: f64,
        lon: f64,
        radius_m: u32,
        sido: Option<&str>,
    ) -> Result<Vec<SchoolPlace>, AppError> {
        if let Some(key) = &self.kakao_key {
            return self.kakao_schools(key, lat, lon, radius_m);
        }
        if let Some(key) = &self.data_key {
            return self.standard_schools(key, lat, lon, radius_m, sido);
        }
        Err(AppError::unconfigured(
            "학교 조회(Kakao 로컬 또는 전국초중등학교위치표준데이터)",
            "KAKAO_REST_API_KEY (또는 DATA_GO_KR_API_KEY)",
            KAKAO_ISSUE_URL,
        ))
    }

    fn source(&self) -> String {
        if self.kakao_key.is_some() {
            KAKAO_SCHOOL_SOURCE.to_string()
        } else if self.data_key.is_some() {
            STANDARD_SCHOOL_SOURCE.to_string()
        } else {
            "Kakao 로컬 API 또는 전국초중등학교위치표준데이터".to_string()
        }
    }
}

/// `서울특별시` → `서울특별시교육청` … (17개 시도).
pub fn sido_to_office(sido: &str) -> Option<&'static str> {
    let s = sido.trim();
    let key = s.split_whitespace().next().unwrap_or(s);
    match key {
        "서울특별시" | "서울시" | "서울" => Some("서울특별시교육청"),
        "부산광역시" | "부산시" | "부산" => Some("부산광역시교육청"),
        "대구광역시" | "대구시" | "대구" => Some("대구광역시교육청"),
        "인천광역시" | "인천시" | "인천" => Some("인천광역시교육청"),
        "광주광역시" | "광주시" | "광주" => Some("광주광역시교육청"),
        "대전광역시" | "대전시" | "대전" => Some("대전광역시교육청"),
        "울산광역시" | "울산시" | "울산" => Some("울산광역시교육청"),
        "세종특별자치시" | "세종시" | "세종" => Some("세종특별자치시교육청"),
        "경기도" | "경기" => Some("경기도교육청"),
        "강원특별자치도" | "강원도" | "강원" => Some("강원특별자치도교육청"),
        "충청북도" | "충북" => Some("충청북도교육청"),
        "충청남도" | "충남" => Some("충청남도교육청"),
        "전북특별자치도" | "전라북도" | "전북" => Some("전북특별자치도교육청"),
        "전라남도" | "전남" => Some("전라남도교육청"),
        "경상북도" | "경북" => Some("경상북도교육청"),
        "경상남도" | "경남" => Some("경상남도교육청"),
        "제주특별자치도" | "제주도" | "제주" => Some("제주특별자치도교육청"),
        _ => None,
    }
}

/// Parse a Kakao Local category search response for schools.
pub fn parse_kakao_schools(body: &str) -> Result<(Vec<SchoolPlace>, bool), AppError> {
    let root = json::parse(body)
        .map_err(|e| AppError::Parse(format!("Kakao 학교 검색 응답 JSON 오류: {}", e.msg)))?;
    if let Some(code) = match root.get("code") {
        Some(JsonValue::Int(c)) => Some(*c),
        _ => None,
    } {
        let msg = root
            .get("msg")
            .and_then(|m| m.as_str())
            .unwrap_or("Kakao API 오류")
            .to_string();
        return Err(if code == -401 || code == -403 || code == -10 {
            AppError::Auth(format!("Kakao {code}: {msg}"))
        } else {
            AppError::Api {
                code: code.to_string(),
                message: msg,
            }
        });
    }
    let is_end = matches!(
        root.get("meta").and_then(|m| m.get("is_end")),
        Some(JsonValue::Bool(true))
    );
    let documents = root
        .get("documents")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();
    let mut places = Vec::new();
    for doc in &documents {
        let name = doc
            .get("place_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let category = doc
            .get("category_name")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let level = category
            .rsplit('>')
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
            .unwrap_or("학교")
            .to_string();
        let distance_m = doc
            .get("distance")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
        let road_address = doc
            .get("road_address_name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        places.push(SchoolPlace {
            name,
            level,
            distance_m,
            road_address,
            x: doc
                .get("x")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse().ok()),
            y: doc
                .get("y")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse().ok()),
        });
    }
    Ok((places, is_end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kakao_school_category_and_levels() {
        let body = r#"{
          "meta": {"total_count": 3, "pageable_count": 3, "is_end": true},
          "documents": [
            {"place_name":"서울등촌초등학교","category_name":"교육,학문 > 학교 > 초등학교","distance":"210","road_address_name":"서울 강서구 등촌로 1","x":"126.86","y":"37.55"},
            {"place_name":"등촌중학교","category_name":"교육,학문 > 학교 > 중학교","distance":"350","road_address_name":"서울 강서구 등촌로 2","x":"126.86","y":"37.55"},
            {"place_name":"등촌고등학교","category_name":"교육,학문 > 학교 > 고등학교","distance":"700","road_address_name":"","x":"126.86","y":"37.55"}
          ]
        }"#;
        let (places, is_end) = parse_kakao_schools(body).unwrap();
        assert!(is_end);
        assert_eq!(places.len(), 3);
        assert_eq!(places[0].name, "서울등촌초등학교");
        assert_eq!(places[0].level, "초등학교");
        assert_eq!(places[1].level, "중학교");
        assert_eq!(places[2].level, "고등학교");
        assert_eq!(places[0].distance_m, 210.0);
        assert!(places[2].road_address.is_none());
    }

    #[test]
    fn sido_to_office_covers_17_divisions() {
        let names = [
            "서울특별시",
            "부산광역시",
            "대구광역시",
            "인천광역시",
            "광주광역시",
            "대전광역시",
            "울산광역시",
            "세종특별자치시",
            "경기도",
            "강원특별자치도",
            "충청북도",
            "충청남도",
            "전북특별자치도",
            "전라남도",
            "경상북도",
            "경상남도",
            "제주특별자치도",
        ];
        for n in names {
            let office = sido_to_office(n).unwrap_or_else(|| panic!("no office for {n}"));
            assert!(office.ends_with("교육청"), "{n} -> {office}");
        }
        assert_eq!(sido_to_office("서울특별시"), Some("서울특별시교육청"));
        assert_eq!(sido_to_office("강원도"), Some("강원특별자치도교육청"));
        assert_eq!(sido_to_office("어딘가"), None);
    }

    #[test]
    fn unconfigured_message_names_env_var() {
        let schools = LiveSchools::new(
            None,
            None,
            Arc::new(HttpClient::new(1, 0, 0)),
            Arc::new(TtlCache::new(std::time::Duration::from_secs(1), 4)),
        );
        let e = schools
            .nearby_schools(37.5, 126.9, 1500, Some("서울특별시"))
            .unwrap_err();
        assert_eq!(e.kind(), "unconfigured");
        assert!(e.message_ko().contains("KAKAO_REST_API_KEY"));
        assert!(schools.source().contains("전국초중등학교위치표준데이터"));
    }
}
