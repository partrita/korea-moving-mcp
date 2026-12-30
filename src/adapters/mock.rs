//! In-memory mock adapters for tests.

use crate::adapters::geocode::{KAKAO_ISSUE_URL, VWORLD_ISSUE_URL};
use crate::adapters::molit::DATA_GO_KR_ISSUE_URL;
use crate::adapters::{
    DealKind, DealPage, DealProvider, GeocodeResult, Geocoder, HousingType, Providers, RawDeal,
    SchoolPlace, SchoolProvider, TransitPlace, TransitProvider,
};
use crate::error::AppError;

#[derive(Clone)]
pub struct MockGeocoder {
    pub result: Result<GeocodeResult, AppError>,
}

impl Geocoder for MockGeocoder {
    fn geocode(&self, _address: &str) -> Result<GeocodeResult, AppError> {
        self.result.clone()
    }
}

/// Returns the configured rows for every (lawd, month) call. `fail_months`
/// makes those months return `error` (default: generic failure) to exercise
/// partial-failure reporting.
pub struct MockDeals {
    pub sales: Vec<RawDeal>,
    pub rents: Vec<RawDeal>,
    pub error: Option<AppError>,
    pub fail_months: Vec<String>,
    /// When set, the rows are returned only for this `YYYYMM` (other months are
    /// empty) — mirroring how real rows belong to one contract month.
    pub active_month: Option<String>,
}

impl DealProvider for MockDeals {
    fn fetch(
        &self,
        housing: HousingType,
        kind: DealKind,
        _lawd_cd: &str,
        year_month: &str,
    ) -> Result<DealPage, AppError> {
        if let Some(e) = &self.error {
            return Err(e.clone());
        }
        if self.fail_months.iter().any(|m| m == year_month) {
            return Err(AppError::Http {
                status: 500,
                message: "mock failure".to_string(),
            });
        }
        if let Some(active) = &self.active_month {
            if active != year_month {
                return Ok(DealPage {
                    items: Vec::new(),
                    total_count: 0,
                    source: self.describe(housing, kind),
                });
            }
        }
        let items = match kind {
            DealKind::Sale => self.sales.clone(),
            DealKind::Rent => self.rents.clone(),
        };
        Ok(DealPage {
            total_count: items.len(),
            items,
            source: self.describe(housing, kind),
        })
    }

    fn describe(&self, housing: HousingType, kind: DealKind) -> String {
        format!(
            "목(mock) 실거래가 · {} · {}",
            housing.as_str(),
            kind.as_str()
        )
    }
}

pub struct MockTransit {
    pub subway: Result<Vec<TransitPlace>, AppError>,
    pub bus: Result<Vec<TransitPlace>, AppError>,
}

impl TransitProvider for MockTransit {
    fn nearby_subway(
        &self,
        _lat: f64,
        _lon: f64,
        _radius_m: u32,
    ) -> Result<Vec<TransitPlace>, AppError> {
        self.subway.clone()
    }
    fn nearby_bus(
        &self,
        _lat: f64,
        _lon: f64,
        _radius_m: u32,
    ) -> Result<Vec<TransitPlace>, AppError> {
        self.bus.clone()
    }
    fn subway_source(&self) -> String {
        "목(mock) 지하철".to_string()
    }
    fn bus_source(&self) -> String {
        "목(mock) 버스".to_string()
    }
}

pub struct MockSchools {
    pub result: Result<Vec<SchoolPlace>, AppError>,
}

impl SchoolProvider for MockSchools {
    fn nearby_schools(
        &self,
        _lat: f64,
        _lon: f64,
        _radius_m: u32,
        _sido: Option<&str>,
    ) -> Result<Vec<SchoolPlace>, AppError> {
        self.result.clone()
    }
    fn source(&self) -> String {
        "목(mock) 학교".to_string()
    }
}

/// Sample geocode result used across tool tests (서울 강서구 등촌동).
pub fn sample_geocode() -> GeocodeResult {
    GeocodeResult {
        lat: 37.5562,
        lon: 126.8621,
        refined_address: "서울특별시 강서구 공항대로57길 26 (등촌동)".to_string(),
        road_address: Some("서울특별시 강서구 공항대로57길 26".to_string()),
        jibun_address: Some("서울특별시 강서구 등촌동 123-4".to_string()),
        legal_dong_code: Some("1150010500".to_string()),
        lawd_cd: Some("11500".to_string()),
        sido: Some("서울특별시".to_string()),
        sigungu: Some("강서구".to_string()),
        legal_dong: Some("등촌동".to_string()),
        admin_dong: Some("등촌제1동".to_string()),
        source: "목(mock) 지오코더".to_string(),
    }
}

/// Build a sale row.
pub fn sale(name: &str, umd: &str, area: f64, price_won: i64) -> RawDeal {
    RawDeal {
        name: name.to_string(),
        umd_nm: umd.to_string(),
        jibun: "".to_string(),
        area_m2: area,
        floor: Some(10),
        build_year: Some(2010),
        price_won: Some(price_won),
        deposit_won: None,
        monthly_rent_won: None,
        deal_year: Some(2026),
        deal_month: Some(11),
        deal_day: Some(15),
        canceled: false,
        contract_type: None,
    }
}

/// Build a rent row (`monthly_rent_won` 0 = 전세).
pub fn rent(name: &str, umd: &str, area: f64, deposit_won: i64, monthly_rent_won: i64) -> RawDeal {
    RawDeal {
        name: name.to_string(),
        umd_nm: umd.to_string(),
        jibun: "".to_string(),
        area_m2: area,
        floor: Some(5),
        build_year: Some(2010),
        price_won: None,
        deposit_won: Some(deposit_won),
        monthly_rent_won: Some(monthly_rent_won),
        deal_year: Some(2026),
        deal_month: Some(11),
        deal_day: Some(20),
        canceled: false,
        contract_type: Some("신규".to_string()),
    }
}

pub fn sample_transit() -> MockTransit {
    MockTransit {
        subway: Ok(vec![TransitPlace {
            name: "등촌역".to_string(),
            distance_m: 320.0,
            kind: "지하철역".to_string(),
            road_address: Some("서울 강서구 공항대로 지하".to_string()),
            stop_no: None,
            id: Some("1".to_string()),
            place_url: None,
            x: Some(126.86),
            y: Some(37.55),
        }]),
        bus: Ok(vec![TransitPlace {
            name: "등촌주공".to_string(),
            distance_m: 85.0,
            kind: "버스정류장".to_string(),
            road_address: None,
            stop_no: Some("12345".to_string()),
            id: Some("DJB123".to_string()),
            place_url: None,
            x: Some(126.862),
            y: Some(37.556),
        }]),
    }
}

pub fn sample_schools() -> MockSchools {
    MockSchools {
        result: Ok(vec![
            SchoolPlace {
                name: "서울등촌초등학교".to_string(),
                level: "초등학교".to_string(),
                distance_m: 250.0,
                road_address: Some("서울 강서구 등촌로 1".to_string()),
                x: None,
                y: None,
            },
            SchoolPlace {
                name: "등촌중학교".to_string(),
                level: "중학교".to_string(),
                distance_m: 480.0,
                road_address: Some("서울 강서구 등촌로 2".to_string()),
                x: None,
                y: None,
            },
        ]),
    }
}

/// Providers where every source reports `unconfigured` (no API keys set).
pub fn unconfigured_providers() -> Providers {
    Providers::mocked(
        Box::new(MockGeocoder {
            result: Err(AppError::unconfigured(
                "지오코딩(V-World 또는 Kakao)",
                "VWORLD_API_KEY (또는 KAKAO_REST_API_KEY)",
                VWORLD_ISSUE_URL,
            )),
        }),
        Box::new(MockDeals {
            sales: Vec::new(),
            rents: Vec::new(),
            error: Some(AppError::unconfigured(
                "국토교통부 실거래가(공공데이터포털)",
                "DATA_GO_KR_API_KEY",
                DATA_GO_KR_ISSUE_URL,
            )),
            fail_months: Vec::new(),
            active_month: None,
        }),
        Box::new(MockTransit {
            subway: Err(AppError::unconfigured(
                "지하철역 조회(Kakao 로컬)",
                "KAKAO_REST_API_KEY",
                KAKAO_ISSUE_URL,
            )),
            bus: Err(AppError::unconfigured(
                "버스정류장 조회(국토교통부 TAGO)",
                "DATA_GO_KR_API_KEY",
                DATA_GO_KR_ISSUE_URL,
            )),
        }),
        Box::new(MockSchools {
            result: Err(AppError::unconfigured(
                "학교 조회(Kakao 로컬 또는 전국초중등학교위치표준데이터)",
                "KAKAO_REST_API_KEY (또는 DATA_GO_KR_API_KEY)",
                KAKAO_ISSUE_URL,
            )),
        }),
    )
}
