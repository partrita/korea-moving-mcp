//! Nearby subway stations and bus stops.
//!
//! - 지하철역: Kakao 로컬 API 카테고리 검색 (`category_group_code=SW8` = 지하철역,
//!   `sort=distance`). 응답의 `distance`는 미터 단위.
//! - 버스정류장: 국토교통부 TAGO 버스정류소정보
//!   `getCrdntPrxmtSttnList` (좌표 기반 근접 정류소, 반경 500m).
//!   현재 서비스명 `BusSttnInfo/GetCrdntPrxmtSttnList`를 먼저 쓰고,
//!   구 서비스명 `BusSttnInfoInqireService/getCrdntPrxmtSttnList`로 폴백한다.

use std::sync::Arc;

use crate::adapters::geocode::KAKAO_ISSUE_URL;
use crate::adapters::gokr::{self, number, text};
use crate::adapters::http::HttpClient;
use crate::adapters::molit::DATA_GO_KR_ISSUE_URL;
use crate::adapters::{haversine_m, TransitPlace, TransitProvider};
use crate::error::AppError;
use crate::json::{self, JsonValue};
use crate::util::cache::TtlCache;
use crate::util::urlenc::{service_key, with_query};

pub const KAKAO_SUBWAY_SOURCE: &str = "Kakao 로컬 API 카테고리 검색(지하철역 SW8)";
pub const TAGO_BUS_SOURCE: &str = "국토교통부 TAGO 버스정류소정보(좌표기반 근접정류소)";

const TAGO_ENDPOINTS: [&str; 2] = [
    "https://apis.data.go.kr/1613000/BusSttnInfo/GetCrdntPrxmtSttnList",
    "https://apis.data.go.kr/1613000/BusSttnInfoInqireService/getCrdntPrxmtSttnList",
];

pub struct LiveTransit {
    kakao_key: Option<String>,
    data_key: Option<String>,
    http: Arc<HttpClient>,
    cache: Arc<TtlCache>,
}

impl LiveTransit {
    pub fn new(
        kakao_key: Option<String>,
        data_key: Option<String>,
        http: Arc<HttpClient>,
        cache: Arc<TtlCache>,
    ) -> LiveTransit {
        LiveTransit {
            kakao_key,
            data_key,
            http,
            cache,
        }
    }

    fn kakao_subway(
        &self,
        key: &str,
        lat: f64,
        lon: f64,
        radius_m: u32,
    ) -> Result<Vec<TransitPlace>, AppError> {
        let radius = radius_m.clamp(100, 20_000);
        let mut places = Vec::new();
        for page in 1..=3 {
            let url = with_query(
                "https://dapi.kakao.com/v2/local/search/category.json",
                &[
                    ("category_group_code", "SW8"),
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
            let cache_key = format!("kakao:subway:{lat:.5}:{lon:.5}:{radius}:{page}");
            let body = self
                .http
                .get_cached(&self.cache, &cache_key, &url, &headers)?;
            let (page_places, is_end) = parse_kakao_category(&body, "지하철역")?;
            places.extend(page_places);
            if is_end || places.len() >= 15 {
                break;
            }
        }
        Ok(places)
    }

    fn tago_bus(
        &self,
        key: &str,
        lat: f64,
        lon: f64,
        radius_m: u32,
    ) -> Result<Vec<TransitPlace>, AppError> {
        let mut last_err: Option<AppError> = None;
        for endpoint in TAGO_ENDPOINTS {
            let url = with_query(
                endpoint,
                &[
                    ("serviceKey", &service_key(key)),
                    ("gpsLati", &format!("{lat:.6}")),
                    ("gpsLong", &format!("{lon:.6}")),
                    ("numOfRows", "30"),
                    ("pageNo", "1"),
                    ("_type", "json"),
                ],
            );
            let cache_key = format!(
                "tago:bus:{lat:.5}:{lon:.5}:{}",
                endpoint.contains("InqireService")
            );
            match self.http.get_cached(&self.cache, &cache_key, &url, &[]) {
                Ok(body) => {
                    let mut places = parse_tago_bus(&body, lat, lon)?;
                    let radius = radius_m.clamp(100, 800) as f64;
                    places.retain(|p| p.distance_m <= radius);
                    places.sort_by(|a, b| {
                        a.distance_m
                            .partial_cmp(&b.distance_m)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                    return Ok(places);
                }
                Err(e) => {
                    let try_next = endpoint == TAGO_ENDPOINTS[0]
                        && matches!(&e, AppError::Api { code, .. } if code == "12")
                        || matches!(&e, AppError::Http { status: 404, .. });
                    last_err = Some(e);
                    if !try_next {
                        break;
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| AppError::Internal("버스정류장 조회 실패".to_string())))
    }
}

impl TransitProvider for LiveTransit {
    fn nearby_subway(
        &self,
        lat: f64,
        lon: f64,
        radius_m: u32,
    ) -> Result<Vec<TransitPlace>, AppError> {
        match &self.kakao_key {
            Some(key) => self.kakao_subway(key, lat, lon, radius_m),
            None => Err(AppError::unconfigured(
                "지하철역 조회(Kakao 로컬)",
                "KAKAO_REST_API_KEY",
                KAKAO_ISSUE_URL,
            )),
        }
    }

    fn nearby_bus(&self, lat: f64, lon: f64, radius_m: u32) -> Result<Vec<TransitPlace>, AppError> {
        match &self.data_key {
            Some(key) => self.tago_bus(key, lat, lon, radius_m),
            None => Err(AppError::unconfigured(
                "버스정류장 조회(국토교통부 TAGO)",
                "DATA_GO_KR_API_KEY",
                DATA_GO_KR_ISSUE_URL,
            )),
        }
    }

    fn subway_source(&self) -> String {
        KAKAO_SUBWAY_SOURCE.to_string()
    }

    fn bus_source(&self) -> String {
        TAGO_BUS_SOURCE.to_string()
    }
}

/// Parse a Kakao Local category search JSON response.
/// Returns `(places, is_end)`.
pub fn parse_kakao_category(body: &str, kind: &str) -> Result<(Vec<TransitPlace>, bool), AppError> {
    let root = json::parse(body)
        .map_err(|e| AppError::Parse(format!("Kakao 카테고리 응답 JSON 오류: {}", e.msg)))?;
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
        } else if code == -429 {
            AppError::Quota(format!("Kakao {code}: {msg}"))
        } else {
            AppError::Api {
                code: code.to_string(),
                message: msg,
            }
        });
    }
    let is_end = root
        .get("meta")
        .and_then(|m| m.get("is_end"))
        .and_then(|v| match v {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        })
        .unwrap_or(true);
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
        places.push(TransitPlace {
            name,
            distance_m,
            kind: kind.to_string(),
            road_address,
            stop_no: None,
            id: doc
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            place_url: doc
                .get("place_url")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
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

/// Parse a TAGO 버스정류소정보 JSON response and compute straight-line distances.
pub fn parse_tago_bus(body: &str, lat: f64, lon: f64) -> Result<Vec<TransitPlace>, AppError> {
    let page = gokr::parse_gokr_json(body)?;
    let mut places = Vec::new();
    for item in &page.items {
        let name = text(item, "nodenm").unwrap_or_default();
        let y = number(item, "gpslati");
        let x = number(item, "gpslong");
        let distance_m = match (y, x) {
            (Some(y), Some(x)) => haversine_m(lat, lon, y, x),
            _ => f64::INFINITY,
        };
        let stop_no = text(item, "nodeno");
        let id = text(item, "nodeid").or_else(|| text(item, "nodeId"));
        let display = if name.is_empty() {
            match &stop_no {
                Some(no) => format!("정류소 {no}"),
                None => "이름 없는 정류소".to_string(),
            }
        } else {
            name
        };
        places.push(TransitPlace {
            name: display,
            distance_m,
            kind: "버스정류장".to_string(),
            road_address: None,
            stop_no,
            id,
            place_url: None,
            x,
            y,
        });
    }
    Ok(places)
}

/// Is this error a "second endpoint may work" signal for TAGO?
pub fn _tago_fallback_error(e: &AppError) -> bool {
    matches!(e, AppError::Api { code, .. } if code == "12")
        || matches!(e, AppError::Http { status: 404, .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kakao_subway_category() {
        let body = r#"{
          "meta": {"total_count": 2, "pageable_count": 2, "is_end": true},
          "documents": [
            {"id":"123","place_name":"등촌역","category_name":"교통,수송 > 지하철, 기차 > 지하철역","distance":"123","place_url":"http://place.map.kakao.com/123","road_address_name":"서울 강서구 공항대로 지하","x":"126.86","y":"37.55"},
            {"id":"456","place_name":"증미역","distance":"480","place_url":"http://place.map.kakao.com/456","road_address_name":"","x":"126.86","y":"37.55"}
          ]
        }"#;
        let (places, is_end) = parse_kakao_category(body, "지하철역").unwrap();
        assert!(is_end);
        assert_eq!(places.len(), 2);
        assert_eq!(places[0].name, "등촌역");
        assert_eq!(places[0].distance_m, 123.0);
        assert_eq!(
            places[0].road_address.as_deref(),
            Some("서울 강서구 공항대로 지하")
        );
        assert!(places[1].road_address.is_none());
        assert_eq!(places[1].distance_m, 480.0);
    }

    #[test]
    fn kakao_error_payload_maps_to_auth() {
        let body = r#"{"code":-401,"msg":"invalid API key"}"#;
        assert_eq!(
            parse_kakao_category(body, "지하철역").unwrap_err().kind(),
            "auth"
        );
    }

    #[test]
    fn parses_tago_bus_and_computes_distance() {
        let body = r#"{"response":{"header":{"resultCode":"00","resultMsg":"NORMAL_CODE"},"body":{"items":{"item":[
            {"citycode":"25","gpslati":37.5565,"gpslong":126.8623,"nodeid":"DJB123","nodenm":"등촌주공","nodeno":12345},
            {"citycode":"25","gpslati":37.60,"gpslong":126.90,"nodeid":"DJB999","nodenm":"먼곳","nodeno":999}
        ]},"numOfRows":30,"pageNo":1,"totalCount":2}}}"#;
        let places = parse_tago_bus(body, 37.5562, 126.8621).unwrap();
        assert_eq!(places.len(), 2);
        assert_eq!(places[0].name, "등촌주공");
        assert_eq!(places[0].stop_no.as_deref(), Some("12345"));
        assert_eq!(places[0].id.as_deref(), Some("DJB123"));
        assert!(places[0].distance_m < 100.0, "d={}", places[0].distance_m);
        assert!(places[1].distance_m > 5_000.0);
    }

    #[test]
    fn unconfigured_messages_name_env_vars() {
        let transit = LiveTransit::new(
            None,
            None,
            Arc::new(HttpClient::new(1, 0, 0)),
            Arc::new(TtlCache::new(std::time::Duration::from_secs(1), 4)),
        );
        let e = transit.nearby_subway(37.5, 126.9, 1000).unwrap_err();
        assert_eq!(e.kind(), "unconfigured");
        assert!(e.message_ko().contains("KAKAO_REST_API_KEY"));
        let e = transit.nearby_bus(37.5, 126.9, 500).unwrap_err();
        assert_eq!(e.kind(), "unconfigured");
        assert!(e.message_ko().contains("DATA_GO_KR_API_KEY"));
        assert!(transit.subway_source().contains("Kakao"));
        assert!(transit.bus_source().contains("TAGO"));
    }
}
