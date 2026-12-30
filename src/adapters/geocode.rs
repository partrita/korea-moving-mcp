//! Geocoding adapters: V-World Geocoder 2.0 (국토교통부) first, Kakao Local
//! 주소 검색 for enrichment / fallback. Both are official public APIs.
//!
//! - V-World: `GET https://api.vworld.kr/req/address` → 좌표(x=경도, y=위도)와
//!   정제 주소(`refined.structure`). 도로명 주소 조회에서 `level4AC`
//!   (행정동코드 10자리)의 앞 5자리가 실거래가 API의 `LAWD_CD`(시군구)다.
//!   V-World는 법정동 '이름'을 주지 않으므로, Kakao 키가 있으면 법정동명을
//!   보강한다.
//! - Kakao: `GET https://dapi.kakao.com/v2/local/search/address.json` →
//!   `address.b_code`(법정동코드 10자리), `region_3depth_name`(법정동명), 좌표.

use std::sync::Arc;

use crate::adapters::http::HttpClient;
use crate::adapters::{GeocodeResult, Geocoder};
use crate::error::AppError;
use crate::json::{self, JsonValue};
use crate::util::cache::TtlCache;
use crate::util::urlenc::{encode, with_query};

pub const VWORLD_SOURCE: &str = "V-World Geocoder 2.0 (국토교통부 공간정보 오픈플랫폼)";
pub const KAKAO_SOURCE: &str = "Kakao 로컬 API 주소 검색";
pub const VWORLD_ISSUE_URL: &str = "https://www.vworld.kr/v4po_openapi_s001.do";
pub const KAKAO_ISSUE_URL: &str = "https://developers.kakao.com/docs/ko/local/dev-guide";

pub struct LiveGeocoder {
    vworld_key: Option<String>,
    kakao_key: Option<String>,
    http: Arc<HttpClient>,
    cache: Arc<TtlCache>,
}

impl LiveGeocoder {
    pub fn new(
        vworld_key: Option<String>,
        kakao_key: Option<String>,
        http: Arc<HttpClient>,
        cache: Arc<TtlCache>,
    ) -> LiveGeocoder {
        LiveGeocoder {
            vworld_key,
            kakao_key,
            http,
            cache,
        }
    }

    fn vworld(&self, key: &str, address: &str, addr_type: &str) -> Result<GeocodeResult, AppError> {
        let url = with_query(
            "https://api.vworld.kr/req/address",
            &[
                ("service", "address"),
                ("request", "getCoord"),
                ("version", "2.0"),
                ("crs", "epsg:4326"),
                ("address", &encode(address)),
                ("refine", "true"),
                ("simple", "false"),
                ("format", "json"),
                ("type", addr_type),
                ("key", &encode(key)),
            ],
        );
        let cache_key = format!("vworld:geocode:{addr_type}:{address}");
        let body = self.http.get_cached(&self.cache, &cache_key, &url, &[])?;
        parse_vworld_response(&body, addr_type)
    }

    fn kakao(&self, key: &str, address: &str) -> Result<GeocodeResult, AppError> {
        let url = with_query(
            "https://dapi.kakao.com/v2/local/search/address.json",
            &[
                ("query", &encode(address)),
                ("analyze_type", "similar"),
                ("size", "5"),
            ],
        );
        let headers = [("Authorization", format!("KakaoAK {key}"))];
        let header_refs: Vec<(&str, &str)> =
            headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let cache_key = format!("kakao:address:{address}");
        let body = self
            .http
            .get_cached(&self.cache, &cache_key, &url, &header_refs)?;
        parse_kakao_address(&body)
    }
}

impl Geocoder for LiveGeocoder {
    fn geocode(&self, address: &str) -> Result<GeocodeResult, AppError> {
        let address = address.trim();
        if address.is_empty() {
            return Err(AppError::InvalidArgument(
                "주소가 비어 있습니다".to_string(),
            ));
        }

        match (&self.vworld_key, &self.kakao_key) {
            (None, None) => Err(AppError::unconfigured(
                "지오코딩(V-World 또는 Kakao)",
                "VWORLD_API_KEY (또는 KAKAO_REST_API_KEY)",
                VWORLD_ISSUE_URL,
            )),
            (Some(vk), kakao) => {
                // 도로명 주소 먼저, 실패하면 지번 주소로 재시도.
                let mut first_error: Option<AppError> = None;
                let mut result: Option<GeocodeResult> = None;
                for addr_type in ["ROAD", "PARCEL"] {
                    match self.vworld(vk, address, addr_type) {
                        Ok(r) => {
                            result = Some(r);
                            break;
                        }
                        Err(e @ AppError::NoData(_)) => {
                            if first_error.is_none() {
                                first_error = Some(e);
                            }
                        }
                        Err(e) => {
                            first_error = Some(e);
                            break;
                        }
                    }
                }
                match result {
                    Some(mut r) => {
                        if let Some(kk) = kakao {
                            if r.lawd_cd.is_none() || r.legal_dong.is_none() {
                                if let Ok(k) = self.kakao(kk, address) {
                                    enrich(&mut r, k);
                                }
                            }
                        }
                        Ok(r)
                    }
                    None => {
                        if let Some(kk) = kakao {
                            self.kakao(kk, address)
                        } else {
                            Err(first_error.unwrap_or_else(|| {
                                AppError::NoData(format!(
                                    "주소 '{address}'의 좌표를 찾지 못했습니다"
                                ))
                            }))
                        }
                    }
                }
            }
            (None, Some(kk)) => self.kakao(kk, address),
        }
    }
}

/// Fill fields V-World does not provide (legal dong name / legal dong code)
/// from a Kakao result, and fill coordinates only if they were missing.
fn enrich(vworld: &mut GeocodeResult, kakao: GeocodeResult) {
    if vworld.lawd_cd.is_none() {
        vworld.lawd_cd = kakao.lawd_cd.clone();
    }
    if vworld.legal_dong_code.is_none() {
        vworld.legal_dong_code = kakao.legal_dong_code.clone();
    }
    if vworld.legal_dong.is_none() {
        vworld.legal_dong = kakao.legal_dong.clone();
    }
    if vworld.admin_dong.is_none() {
        vworld.admin_dong = kakao.admin_dong.clone();
    }
    if vworld.road_address.is_none() {
        vworld.road_address = kakao.road_address.clone();
    }
    if vworld.jibun_address.is_none() {
        vworld.jibun_address = kakao.jibun_address.clone();
    }
    if vworld.sigungu.is_none() {
        vworld.sigungu = kakao.sigungu.clone();
    }
    if vworld.sido.is_none() {
        vworld.sido = kakao.sido.clone();
    }
    if kakao.source != vworld.source {
        vworld.source = format!("{} + {}", vworld.source, kakao.source);
    }
}

fn get_str<'a>(v: &'a JsonValue, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
}

/// Parse a V-World Geocoder 2.0 `getCoord` JSON response.
pub fn parse_vworld_response(body: &str, addr_type: &str) -> Result<GeocodeResult, AppError> {
    let root = json::parse(body)
        .map_err(|e| AppError::Parse(format!("V-World 응답 JSON 오류: {}", e.msg)))?;
    let response = root
        .get("response")
        .ok_or_else(|| AppError::Parse("V-World 응답에 response가 없습니다".to_string()))?;
    let status = get_str(response, "status").unwrap_or("");
    match status {
        "OK" => {}
        "NOT_FOUND" => {
            return Err(AppError::NoData(
                "V-World에서 주소를 찾지 못했습니다(도로명·건물번호 확인)".to_string(),
            ))
        }
        _ => {
            let code = response
                .get("error")
                .and_then(|e| get_str(e, "code"))
                .unwrap_or("UNKNOWN_ERROR")
                .to_string();
            let text = response
                .get("error")
                .and_then(|e| get_str(e, "text"))
                .unwrap_or("V-World 오류")
                .to_string();
            return Err(match code.as_str() {
                "INVALID_KEY" | "INCORRECT_KEY" | "UNAVAILABLE_KEY" => {
                    AppError::Auth(format!("V-World {code}: {text}"))
                }
                "OVER_REQUEST_LIMIT" => AppError::Quota(format!("V-World {code}: {text}")),
                _ => AppError::Api {
                    code,
                    message: text,
                },
            });
        }
    }
    let result = response
        .get("result")
        .ok_or_else(|| AppError::Parse("V-World 응답에 result가 없습니다".to_string()))?;
    let point = result
        .get("point")
        .ok_or_else(|| AppError::Parse("V-World 응답에 point가 없습니다".to_string()))?;
    let x: f64 = get_str(point, "x")
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| AppError::Parse("V-World 경도(x)를 읽지 못했습니다".to_string()))?;
    let y: f64 = get_str(point, "y")
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| AppError::Parse("V-World 위도(y)를 읽지 못했습니다".to_string()))?;
    if !(33.0..=39.0).contains(&y) || !(124.0..=132.0).contains(&x) {
        return Err(AppError::Parse(format!(
            "V-World 좌표가 한국 범위를 벗어났습니다(x={x}, y={y})"
        )));
    }

    let refined = response.get("refined");
    let structure = refined.and_then(|r| r.get("structure"));
    let refined_text = refined
        .and_then(|r| get_str(r, "text"))
        .unwrap_or("")
        .to_string();
    let level1 = structure
        .and_then(|s| get_str(s, "level1"))
        .map(|s| s.to_string());
    let level2 = structure
        .and_then(|s| get_str(s, "level2"))
        .map(|s| s.to_string());
    let level4_l = structure
        .and_then(|s| get_str(s, "level4L"))
        .map(|s| s.to_string());
    let level4_a = structure
        .and_then(|s| get_str(s, "level4A"))
        .map(|s| s.to_string());
    let level4_ac = structure
        .and_then(|s| get_str(s, "level4AC"))
        .map(|s| s.to_string());
    let level5 = structure
        .and_then(|s| get_str(s, "level5"))
        .map(|s| s.to_string());

    let lawd_cd = level4_ac
        .as_ref()
        .filter(|c| c.len() >= 5 && c.chars().take(5).all(|ch| ch.is_ascii_digit()))
        .map(|c| c[..5].to_string());

    let (road_address, jibun_address, legal_dong, admin_dong) = if addr_type == "PARCEL" {
        let jibun = match (&refined_text, &level5) {
            (t, Some(n)) if !t.is_empty() && !t.contains(n.as_str()) => format!("{t} {n}"),
            (t, _) if !t.is_empty() => t.clone(),
            _ => address_fallback(&level1, &level2, &level4_l, &level5),
        };
        (
            None,
            Some(jibun),
            level4_l.clone(), // 지번 조회의 level4L = 법정읍면동명
            None,
        )
    } else {
        (
            Some(if refined_text.is_empty() {
                address_fallback(&level1, &level2, &level4_l, &level5)
            } else {
                refined_text.clone()
            }),
            None,
            None, // 도로명 조회는 행정동명만 제공
            level4_a.clone(),
        )
    };

    Ok(GeocodeResult {
        lat: y,
        lon: x,
        refined_address: if refined_text.is_empty() {
            address_fallback(&level1, &level2, &level4_l, &level5)
        } else {
            refined_text
        },
        road_address,
        jibun_address,
        legal_dong_code: None,
        lawd_cd,
        sido: level1,
        sigungu: level2,
        legal_dong,
        admin_dong,
        source: VWORLD_SOURCE.to_string(),
    })
}

fn address_fallback(
    level1: &Option<String>,
    level2: &Option<String>,
    level4: &Option<String>,
    level5: &Option<String>,
) -> String {
    [level1, level2, level4, level5]
        .into_iter()
        .flatten()
        .cloned()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse a Kakao Local 주소 검색 JSON response.
pub fn parse_kakao_address(body: &str) -> Result<GeocodeResult, AppError> {
    let root = json::parse(body)
        .map_err(|e| AppError::Parse(format!("Kakao 응답 JSON 오류: {}", e.msg)))?;
    let documents = root
        .get("documents")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();
    if documents.is_empty() {
        return Err(AppError::NoData(
            "Kakao 주소 검색 결과가 없습니다(도로명+건물번호 확인)".to_string(),
        ));
    }

    // Prefer a document that carries a legal dong code (address.b_code).
    let doc = documents
        .iter()
        .find(|d| {
            d.get("address")
                .and_then(|a| get_str(a, "b_code"))
                .is_some()
        })
        .unwrap_or(&documents[0]);

    let x: f64 = get_str(doc, "x")
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| AppError::Parse("Kakao 경도(x)를 읽지 못했습니다".to_string()))?;
    let y: f64 = get_str(doc, "y")
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| AppError::Parse("Kakao 위도(y)를 읽지 못했습니다".to_string()))?;
    if !(33.0..=39.0).contains(&y) || !(124.0..=132.0).contains(&x) {
        return Err(AppError::Parse(format!(
            "Kakao 좌표가 한국 범위를 벗어났습니다(x={x}, y={y})"
        )));
    }

    let address = doc.get("address");
    let road = doc.get("road_address");

    let b_code = address
        .and_then(|a| get_str(a, "b_code"))
        .map(|s| s.to_string());
    let lawd_cd = b_code
        .as_ref()
        .filter(|c| c.len() >= 5 && c.chars().take(5).all(|ch| ch.is_ascii_digit()))
        .map(|c| c[..5].to_string());

    let road_address = road
        .and_then(|r| get_str(r, "address_name"))
        .map(|s| s.to_string())
        .or_else(|| {
            if get_str(doc, "address_type") == Some("ROAD_ADDR") {
                get_str(doc, "address_name").map(|s| s.to_string())
            } else {
                None
            }
        });
    let jibun_address = address
        .and_then(|a| get_str(a, "address_name"))
        .map(|s| s.to_string())
        .or_else(|| {
            if get_str(doc, "address_type") == Some("REGION_ADDR") {
                get_str(doc, "address_name").map(|s| s.to_string())
            } else {
                None
            }
        });

    let refined = road_address
        .clone()
        .or_else(|| jibun_address.clone())
        .or_else(|| get_str(doc, "address_name").map(|s| s.to_string()))
        .unwrap_or_default();

    Ok(GeocodeResult {
        lat: y,
        lon: x,
        refined_address: refined,
        road_address,
        jibun_address,
        legal_dong_code: b_code,
        lawd_cd,
        sido: address
            .and_then(|a| get_str(a, "region_1depth_name"))
            .map(|s| s.to_string()),
        sigungu: address
            .and_then(|a| get_str(a, "region_2depth_name"))
            .map(|s| s.to_string()),
        legal_dong: address
            .and_then(|a| get_str(a, "region_3depth_name"))
            .map(|s| s.to_string()),
        admin_dong: address
            .and_then(|a| get_str(a, "region_3depth_h_name"))
            .map(|s| s.to_string()),
        source: KAKAO_SOURCE.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vworld_road_success() {
        let body = r#"{
          "response": {
            "service": {"name": "address", "version": "2.0", "operation": "getCoord", "time": "3(ms)"},
            "status": "OK",
            "input": {"type": "road", "address": "서울특별시 강서구 공항대로57길 26"},
            "refined": {
              "text": "서울특별시 강서구 공항대로57길 26 (등촌동)",
              "structure": {
                "level0": "대한민국", "level1": "서울특별시", "level2": "강서구",
                "level3": "", "level4L": "공항대로57길", "level4A": "등촌제1동",
                "level4AC": "1150052000", "level5": "26", "detail": ""
              }
            },
            "result": {"crs": "EPSG:4326", "point": {"x": "126.8621", "y": "37.5562"}}
          }
        }"#;
        let g = parse_vworld_response(body, "ROAD").unwrap();
        assert!((g.lat - 37.5562).abs() < 1e-9);
        assert!((g.lon - 126.8621).abs() < 1e-9);
        assert_eq!(g.lawd_cd.as_deref(), Some("11500"));
        assert_eq!(g.sido.as_deref(), Some("서울특별시"));
        assert_eq!(g.sigungu.as_deref(), Some("강서구"));
        assert_eq!(g.admin_dong.as_deref(), Some("등촌제1동"));
        assert_eq!(
            g.road_address.as_deref(),
            Some("서울특별시 강서구 공항대로57길 26 (등촌동)")
        );
        assert!(g.legal_dong.is_none());
        assert!(g.source.contains("V-World"));
    }

    #[test]
    fn parses_vworld_parcel_success_gives_legal_dong_name() {
        let body = r#"{"response":{"status":"OK","refined":{"text":"서울특별시 강서구 등촌동 123-4","structure":{"level1":"서울특별시","level2":"강서구","level4L":"등촌동","level5":"123-4"}},"result":{"point":{"x":"126.86","y":"37.55"}}}}"#;
        let g = parse_vworld_response(body, "PARCEL").unwrap();
        assert_eq!(g.legal_dong.as_deref(), Some("등촌동"));
        assert!(g.lawd_cd.is_none());
        assert_eq!(
            g.jibun_address.as_deref(),
            Some("서울특별시 강서구 등촌동 123-4")
        );
        assert!(g.road_address.is_none());
    }

    #[test]
    fn vworld_not_found_and_auth_errors() {
        let nf = r#"{"response":{"status":"NOT_FOUND","error":{"level":3,"code":"NOT_FOUND","text":"주소를 찾을 수 없습니다."}}}"#;
        assert_eq!(
            parse_vworld_response(nf, "ROAD").unwrap_err().kind(),
            "no_data"
        );
        let bad_key = r#"{"response":{"status":"ERROR","error":{"level":2,"code":"INVALID_KEY","text":"등록되지 않은 인증키입니다."}}}"#;
        assert_eq!(
            parse_vworld_response(bad_key, "ROAD").unwrap_err().kind(),
            "auth"
        );
        let quota = r#"{"response":{"status":"ERROR","error":{"level":2,"code":"OVER_REQUEST_LIMIT","text":"일일 제한량 초과"}}}"#;
        assert_eq!(
            parse_vworld_response(quota, "ROAD").unwrap_err().kind(),
            "quota"
        );
    }

    #[test]
    fn parses_kakao_address_success() {
        let body = r#"{
          "meta": {"total_count": 1, "pageable_count": 1, "is_end": true},
          "documents": [{
            "address_name": "서울 강서구 등촌동 123-4",
            "y": "37.5562", "x": "126.8621",
            "address_type": "REGION_ADDR",
            "address": {
              "address_name": "서울 강서구 등촌동 123-4",
              "region_1depth_name": "서울", "region_2depth_name": "강서구",
              "region_3depth_name": "등촌동", "region_3depth_h_name": "등촌제1동",
              "b_code": "1150010500", "h_code": "1150052000"
            },
            "road_address": {
              "address_name": "서울 강서구 공항대로57길 26",
              "region_3depth_name": "등촌동"
            }
          }]
        }"#;
        let g = parse_kakao_address(body).unwrap();
        assert_eq!(g.lawd_cd.as_deref(), Some("11500"));
        assert_eq!(g.legal_dong_code.as_deref(), Some("1150010500"));
        assert_eq!(g.legal_dong.as_deref(), Some("등촌동"));
        assert_eq!(g.admin_dong.as_deref(), Some("등촌제1동"));
        assert_eq!(
            g.road_address.as_deref(),
            Some("서울 강서구 공항대로57길 26")
        );
        assert_eq!(g.jibun_address.as_deref(), Some("서울 강서구 등촌동 123-4"));
        assert_eq!(g.sido.as_deref(), Some("서울"));
        assert!(g.source.contains("Kakao"));
    }

    #[test]
    fn kakao_empty_documents_is_no_data() {
        let body = r#"{"meta":{"total_count":0},"documents":[]}"#;
        assert_eq!(parse_kakao_address(body).unwrap_err().kind(), "no_data");
    }

    #[test]
    fn enrichment_fills_legal_dong_from_kakao() {
        let mut vw = GeocodeResult {
            lat: 37.5562,
            lon: 126.8621,
            refined_address: "서울특별시 강서구 공항대로57길 26 (등촌동)".into(),
            road_address: Some("서울특별시 강서구 공항대로57길 26 (등촌동)".into()),
            jibun_address: None,
            legal_dong_code: None,
            lawd_cd: Some("11500".into()),
            sido: Some("서울특별시".into()),
            sigungu: Some("강서구".into()),
            legal_dong: None,
            admin_dong: Some("등촌제1동".into()),
            source: VWORLD_SOURCE.into(),
        };
        let k = GeocodeResult {
            lat: 37.5562,
            lon: 126.8621,
            refined_address: "서울 강서구 공항대로57길 26".into(),
            road_address: Some("서울 강서구 공항대로57길 26".into()),
            jibun_address: Some("서울 강서구 등촌동 123-4".into()),
            legal_dong_code: Some("1150010500".into()),
            lawd_cd: Some("11500".into()),
            sido: Some("서울".into()),
            sigungu: Some("강서구".into()),
            legal_dong: Some("등촌동".into()),
            admin_dong: Some("등촌제1동".into()),
            source: KAKAO_SOURCE.into(),
        };
        enrich(&mut vw, k);
        assert_eq!(vw.legal_dong.as_deref(), Some("등촌동"));
        assert_eq!(vw.legal_dong_code.as_deref(), Some("1150010500"));
        assert_eq!(
            vw.jibun_address.as_deref(),
            Some("서울 강서구 등촌동 123-4")
        );
        // V-World's own addresses are kept (not overwritten by Kakao's shorter forms).
        assert_eq!(
            vw.road_address.as_deref(),
            Some("서울특별시 강서구 공항대로57길 26 (등촌동)")
        );
        assert!(vw.source.contains("V-World") && vw.source.contains("Kakao"));
    }
}
