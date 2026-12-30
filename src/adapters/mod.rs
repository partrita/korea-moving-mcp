//! Data-source adapters: trait boundaries that tools depend on, with live HTTP
//! implementations (public APIs only) and in-memory mocks for tests.

pub mod geocode;
pub mod gokr;
pub mod http;
pub mod mock;
pub mod molit;
pub mod school;
pub mod transit;

use crate::error::AppError;

/// House type the user is moving into. `빌라` maps to the official
/// 연립다세대 (multi-family / row house) transaction data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HousingType {
    Apartment,
    Villa,
    Officetel,
}

impl HousingType {
    pub fn parse(text: &str) -> Option<HousingType> {
        let t = text.trim().to_ascii_lowercase();
        match t.as_str() {
            "아파트" | "apartment" | "apt" => Some(HousingType::Apartment),
            "빌라" | "연립다세대" | "연립" | "villa" | "rowhouse" => {
                Some(HousingType::Villa)
            }
            "오피스텔" | "officetel" | "officetels" => Some(HousingType::Officetel),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            HousingType::Apartment => "아파트",
            HousingType::Villa => "빌라",
            HousingType::Officetel => "오피스텔",
        }
    }

    pub fn label_ko(&self) -> &'static str {
        match self {
            HousingType::Apartment => "아파트",
            HousingType::Villa => "빌라(연립다세대)",
            HousingType::Officetel => "오피스텔",
        }
    }
}

/// Deal type the user is interested in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DealType {
    Sale,
    Jeonse,
    Wolse,
}

impl DealType {
    pub fn parse(text: &str) -> Option<DealType> {
        match text.trim() {
            "매매" | "sale" => Some(DealType::Sale),
            "전세" | "jeonse" => Some(DealType::Jeonse),
            "월세" | "wolse" | "rent" => Some(DealType::Wolse),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            DealType::Sale => "매매",
            DealType::Jeonse => "전세",
            DealType::Wolse => "월세",
        }
    }
}

/// Result of turning an address into coordinates + legal district codes.
#[derive(Debug, Clone, PartialEq)]
pub struct GeocodeResult {
    pub lat: f64,
    pub lon: f64,
    pub refined_address: String,
    pub road_address: Option<String>,
    pub jibun_address: Option<String>,
    /// 10-digit legal dong code (법정동코드) when the source provides it.
    pub legal_dong_code: Option<String>,
    /// First 5 digits of the legal dong code — the `LAWD_CD` the MOLIT APIs use.
    pub lawd_cd: Option<String>,
    pub sido: Option<String>,
    pub sigungu: Option<String>,
    /// Legal dong name (법정동명, e.g. `등촌동`) — matches `umdNm` in deal rows.
    pub legal_dong: Option<String>,
    /// Administrative dong name (행정동명) when different from the legal dong.
    pub admin_dong: Option<String>,
    /// Human-readable name of the API that produced this result.
    pub source: String,
}

impl GeocodeResult {
    /// `시도 시군구 법정동` style short label.
    pub fn district_label(&self) -> String {
        let parts: Vec<String> = [
            self.sido.clone(),
            self.sigungu.clone(),
            self.legal_dong.clone(),
        ]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
        parts.join(" ")
    }
}

pub trait Geocoder: Send + Sync {
    fn geocode(&self, address: &str) -> Result<GeocodeResult, AppError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DealKind {
    Sale,
    Rent,
}

impl DealKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            DealKind::Sale => "sale",
            DealKind::Rent => "rent",
        }
    }
}

/// One normalized real-transaction row from the MOLIT XML API.
#[derive(Debug, Clone, PartialEq)]
pub struct RawDeal {
    pub name: String,
    pub umd_nm: String,
    pub jibun: String,
    pub area_m2: f64,
    pub floor: Option<i32>,
    pub build_year: Option<i32>,
    /// Sale price in 원 (converted from 만원).
    pub price_won: Option<i64>,
    /// Rent deposit in 원.
    pub deposit_won: Option<i64>,
    /// Monthly rent in 원 (0 for 전세).
    pub monthly_rent_won: Option<i64>,
    pub deal_year: Option<i32>,
    pub deal_month: Option<u8>,
    pub deal_day: Option<u8>,
    /// Contract was cancelled (`cdealType` = O) — excluded from statistics.
    pub canceled: bool,
    pub contract_type: Option<String>,
}

impl RawDeal {
    pub fn deal_date_compact(&self) -> String {
        match (self.deal_year, self.deal_month, self.deal_day) {
            (Some(y), Some(m), Some(d)) => format!("{y:04}-{m:02}-{d:02}"),
            _ => "날짜 미상".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DealPage {
    pub items: Vec<RawDeal>,
    pub total_count: usize,
    pub source: String,
}

pub trait DealProvider: Send + Sync {
    fn fetch(
        &self,
        housing: HousingType,
        kind: DealKind,
        lawd_cd: &str,
        year_month: &str,
    ) -> Result<DealPage, AppError>;

    /// Human-readable source description (agency · API name).
    fn describe(&self, housing: HousingType, kind: DealKind) -> String;
}

/// A nearby subway station or bus stop.
#[derive(Debug, Clone, PartialEq)]
pub struct TransitPlace {
    pub name: String,
    pub distance_m: f64,
    pub kind: String,
    pub road_address: Option<String>,
    pub stop_no: Option<String>,
    pub id: Option<String>,
    pub place_url: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
}

pub trait TransitProvider: Send + Sync {
    fn nearby_subway(
        &self,
        lat: f64,
        lon: f64,
        radius_m: u32,
    ) -> Result<Vec<TransitPlace>, AppError>;
    fn nearby_bus(&self, lat: f64, lon: f64, radius_m: u32) -> Result<Vec<TransitPlace>, AppError>;
    fn subway_source(&self) -> String;
    fn bus_source(&self) -> String;
}

/// A school within the radius.
#[derive(Debug, Clone, PartialEq)]
pub struct SchoolPlace {
    pub name: String,
    pub level: String,
    pub distance_m: f64,
    pub road_address: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
}

pub trait SchoolProvider: Send + Sync {
    fn nearby_schools(
        &self,
        lat: f64,
        lon: f64,
        radius_m: u32,
        sido: Option<&str>,
    ) -> Result<Vec<SchoolPlace>, AppError>;
    fn source(&self) -> String;
}

/// Great-circle distance in metres between two WGS84 points (haversine).
pub fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = 6_371_000.0_f64;
    let p1 = lat1.to_radians();
    let p2 = lat2.to_radians();
    let dp = (lat2 - lat1).to_radians();
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * r * a.sqrt().min(1.0).asin()
}

/// Walking time in minutes at about 4 km/h (67 m/min), rounded up, minimum 1.
pub fn walk_minutes(distance_m: f64) -> u32 {
    if distance_m <= 0.0 {
        return 0;
    }
    ((distance_m / 67.0).ceil() as u32).max(1)
}

/// All four adapters bundled for a tool run. Tests swap in mocks.
pub struct Providers {
    pub geocoder: Box<dyn Geocoder>,
    pub deals: Box<dyn DealProvider>,
    pub transit: Box<dyn TransitProvider>,
    pub schools: Box<dyn SchoolProvider>,
}

impl Providers {
    /// Build the live providers from environment variables.
    ///
    /// Recognised keys: `VWORLD_API_KEY`, `KAKAO_REST_API_KEY`,
    /// `DATA_GO_KR_API_KEY`. A missing key does not fail startup: the affected
    /// section reports `unconfigured` with issuance instructions.
    pub fn from_env() -> Providers {
        let http = std::sync::Arc::new(http::HttpClient::new(
            env_u64("KOREA_MOVING_HTTP_TIMEOUT_SECS", 20),
            env_u64("KOREA_MOVING_HTTP_RETRIES", 2) as u32,
            env_u64("KOREA_MOVING_MIN_INTERVAL_MS", 80),
        ));
        let ttl_secs = env_u64("KOREA_MOVING_CACHE_TTL_SECS", 12 * 3600);
        let cache = std::sync::Arc::new(crate::util::cache::TtlCache::new(
            std::time::Duration::from_secs(ttl_secs),
            env_u64("KOREA_MOVING_CACHE_MAX_ENTRIES", 512) as usize,
        ));
        let vworld = env_key("VWORLD_API_KEY");
        let kakao = env_key("KAKAO_REST_API_KEY");
        let data_go_kr = env_key("DATA_GO_KR_API_KEY");

        Providers {
            geocoder: Box::new(geocode::LiveGeocoder::new(
                vworld,
                kakao.clone(),
                http.clone(),
                cache.clone(),
            )),
            deals: Box::new(molit::MolitDeals::new(
                data_go_kr.clone(),
                http.clone(),
                cache.clone(),
            )),
            transit: Box::new(transit::LiveTransit::new(
                kakao.clone(),
                data_go_kr.clone(),
                http.clone(),
                cache.clone(),
            )),
            schools: Box::new(school::LiveSchools::new(kakao, data_go_kr, http, cache)),
        }
    }

    pub fn mocked(
        geocoder: Box<dyn Geocoder>,
        deals: Box<dyn DealProvider>,
        transit: Box<dyn TransitProvider>,
        schools: Box<dyn SchoolProvider>,
    ) -> Providers {
        Providers {
            geocoder,
            deals,
            transit,
            schools,
        }
    }
}

fn env_key(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn housing_and_deal_type_parsing() {
        assert_eq!(HousingType::parse("아파트"), Some(HousingType::Apartment));
        assert_eq!(HousingType::parse("빌라"), Some(HousingType::Villa));
        assert_eq!(HousingType::parse("연립다세대"), Some(HousingType::Villa));
        assert_eq!(HousingType::parse("오피스텔"), Some(HousingType::Officetel));
        assert_eq!(HousingType::parse("주택"), None);
        assert_eq!(DealType::parse("매매"), Some(DealType::Sale));
        assert_eq!(DealType::parse("전세"), Some(DealType::Jeonse));
        assert_eq!(DealType::parse("월세"), Some(DealType::Wolse));
        assert_eq!(DealType::parse("반전세"), None);
        assert_eq!(HousingType::Villa.label_ko(), "빌라(연립다세대)");
    }

    #[test]
    fn haversine_known_distance() {
        // Seoul City Hall → Gangnam Station ≈ 8.8 km straight line.
        let d = haversine_m(37.5665, 126.9780, 37.4979, 127.0276);
        assert!((8_500.0..9_100.0).contains(&d), "d={d}");
        assert_eq!(haversine_m(37.5, 127.0, 37.5, 127.0), 0.0);
        // ~111 km per degree of latitude.
        let d = haversine_m(37.0, 127.0, 38.0, 127.0);
        assert!((110_000.0..112_000.0).contains(&d), "d={d}");
    }

    #[test]
    fn walking_time_rounds_up() {
        assert_eq!(walk_minutes(0.0), 0);
        assert_eq!(walk_minutes(30.0), 1);
        assert_eq!(walk_minutes(67.0), 1);
        assert_eq!(walk_minutes(68.0), 2);
        assert_eq!(walk_minutes(500.0), 8);
    }

    #[test]
    fn district_label_joins_parts() {
        let g = GeocodeResult {
            lat: 37.5,
            lon: 126.8,
            refined_address: "서울특별시 강서구 공항대로57길 26".into(),
            road_address: None,
            jibun_address: None,
            legal_dong_code: Some("1150010500".into()),
            lawd_cd: Some("11500".into()),
            sido: Some("서울특별시".into()),
            sigungu: Some("강서구".into()),
            legal_dong: Some("등촌동".into()),
            admin_dong: None,
            source: "test".into(),
        };
        assert_eq!(g.district_label(), "서울특별시 강서구 등촌동");
    }
}
