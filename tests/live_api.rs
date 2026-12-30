//! Live integration tests against the real public APIs.
//!
//! These are `#[ignore]`d: they need network access and real API keys in the
//! environment, so they never run in `cargo test`. Run them explicitly:
//!
//! ```text
//! VWORLD_API_KEY=... KAKAO_REST_API_KEY=... DATA_GO_KR_API_KEY=... \
//!   cargo test --test live_api -- --ignored --nocapture
//! ```
//!
//! The unit tests in `src/` cover parsing, statistics and tool logic with mocks
//! and do not need any of this.

use korea_moving_mcp::adapters::{DealKind, HousingType};

fn api_key(name: &str) -> String {
    match std::env::var(name) {
        Ok(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => panic!(
            "환경변수 {name} 이(가) 설정되지 않았습니다. 이 통합 테스트는 실제 API 키가 있을 때만 실행합니다."
        ),
    }
}

fn providers_from_env() -> korea_moving_mcp::adapters::Providers {
    // Clear nothing: Providers::from_env reads whatever keys are present.
    korea_moving_mcp::adapters::Providers::from_env()
}

#[test]
#[ignore = "requires real VWORLD_API_KEY and network"]
fn live_vworld_geocode_seoul() {
    let _ = api_key("VWORLD_API_KEY");
    let providers = providers_from_env();
    let g = providers
        .geocoder
        .geocode("서울특별시 강서구 공항대로57길 26")
        .expect("geocode should succeed with a valid VWORLD_API_KEY");
    assert!((37.4..37.7).contains(&g.lat), "lat={}", g.lat);
    assert!((126.7..127.2).contains(&g.lon), "lon={}", g.lon);
    assert!(g.sido.as_deref() == Some("서울특별시"), "sido={:?}", g.sido);
    assert_eq!(g.lawd_cd.as_deref().map(|c| c.len()), Some(5));
    println!(
        "geocode: {} lat={} lon={} lawd={:?}",
        g.refined_address, g.lat, g.lon, g.lawd_cd
    );
}

#[test]
#[ignore = "requires real KAKAO_REST_API_KEY and network"]
fn live_kakao_subway_and_schools_around_seoul() {
    let _ = api_key("KAKAO_REST_API_KEY");
    let providers = providers_from_env();
    let subway = providers
        .transit
        .nearby_subway(37.5562, 126.8621, 1000)
        .expect("Kakao SW8 category search");
    assert!(
        !subway.is_empty(),
        "등촌동 반경 1km에 지하철역이 없을 수 없습니다"
    );
    assert!(subway.iter().all(|s| s.distance_m <= 1000.0));
    println!("subway: {}곳, 첫 번째 {}", subway.len(), subway[0].name);

    let schools = providers
        .schools
        .nearby_schools(37.5562, 126.8621, 1500, Some("서울특별시"))
        .expect("Kakao SC4 category search");
    assert!(!schools.is_empty());
    println!(
        "schools: {}곳, 첫 번째 {} ({})",
        schools.len(),
        schools[0].name,
        schools[0].level
    );
}

#[test]
#[ignore = "requires real DATA_GO_KR_API_KEY (실거래가 활용신청) and network"]
fn live_molit_apartment_sale_and_rent() {
    let _ = api_key("DATA_GO_KR_API_KEY");
    let providers = providers_from_env();
    // 2025-01 강서구 (활용신청 승인 후 실제 데이터가 공개된 과거 월 사용)
    let sale = providers
        .deals
        .fetch(HousingType::Apartment, DealKind::Sale, "11500", "202501")
        .expect("MOLIT 아파트 매매 (RTMSDataSvcAptTradeDev)");
    assert!(
        sale.total_count > 0,
        "2025-01 강서구 아파트 매매 거래가 0건일 수 없습니다"
    );
    assert!(sale
        .items
        .iter()
        .any(|d| d.price_won.map(|p| p > 0).unwrap_or(false)));
    println!("apt sale 202501: {}건", sale.total_count);

    let rent = providers
        .deals
        .fetch(HousingType::Apartment, DealKind::Rent, "11500", "202501")
        .expect("MOLIT 아파트 전월세 (RTMSDataSvcAptRent)");
    assert!(rent.total_count > 0);
    assert!(rent.items.iter().any(|d| d.deposit_won.is_some()));
    println!("apt rent 202501: {}건", rent.total_count);
}

#[test]
#[ignore = "requires real DATA_GO_KR_API_KEY (연립다세대·오피스텔 활용신청) and network"]
fn live_molit_villa_and_officetel() {
    let _ = api_key("DATA_GO_KR_API_KEY");
    let providers = providers_from_env();
    let villa = providers
        .deals
        .fetch(HousingType::Villa, DealKind::Sale, "11500", "202501")
        .expect("MOLIT 연립다세대 매매 (RTMSDataSvcRHTrade2)");
    println!("villa sale 202501: {}건", villa.total_count);
    let offi = providers
        .deals
        .fetch(HousingType::Officetel, DealKind::Sale, "11500", "202501")
        .expect("MOLIT 오피스텔 매매 (RTMSDataSvcOffiTrade)");
    println!("officetel sale 202501: {}건", offi.total_count);
    assert!(villa.total_count > 0 || offi.total_count > 0);
}

#[test]
#[ignore = "requires real DATA_GO_KR_API_KEY (TAGO 버스정류소정보 활용신청) and network"]
fn live_tago_bus_stops() {
    let _ = api_key("DATA_GO_KR_API_KEY");
    let providers = providers_from_env();
    let buses = providers
        .transit
        .nearby_bus(37.5562, 126.8621, 500)
        .expect("TAGO 버스정류소정보 getCrdntPrxmtSttnList");
    println!("bus stops within 500m: {}", buses.len());
    assert!(!buses.is_empty());
}

#[test]
#[ignore = "requires real DATA_GO_KR_API_KEY (전국초중등학교위치표준데이터 활용신청) + no KAKAO key, and network"]
fn live_standard_data_schools() {
    let _ = api_key("DATA_GO_KR_API_KEY");
    // Force the standard-data path: temporarily hide the Kakao key for this process.
    std::env::remove_var("KAKAO_REST_API_KEY");
    let providers = providers_from_env();
    let schools = providers
        .schools
        .nearby_schools(37.5562, 126.8621, 1500, Some("서울특별시"))
        .expect("전국초중등학교위치표준데이터 API");
    println!("schools within 1.5km: {}", schools.len());
    assert!(!schools.is_empty());
    assert!(schools.iter().all(|s| s.distance_m <= 1500.0));
}
