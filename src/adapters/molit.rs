//! Real-transaction prices from the Ministry of Land, Infrastructure and
//! Transport (국토교통부) open APIs on data.go.kr.
//!
//! Endpoints (all `https://apis.data.go.kr/1613000/<service>/<operation>`,
//! parameters `serviceKey`, `LAWD_CD`(시군구 5자리), `DEAL_YMD`(YYYYMM),
//! `pageNo`, `numOfRows`; XML response):
//!
//! | 주택유형 | 매매 | 전월세 |
//! |---|---|---|
//! | 아파트 | RTMSDataSvcAptTradeDev (fallback RTMSDataSvcAptTrade) | RTMSDataSvcAptRent |
//! | 빌라(연립다세대) | RTMSDataSvcRHTrade2 | RTMSDataSvcRHRent |
//! | 오피스텔 | RTMSDataSvcOffiTrade | RTMSDataSvcOffiRent |
//!
//! See docs/data-sources.md for the verification notes on each endpoint.

use std::sync::Arc;

use crate::adapters::http::{check_status, HttpClient};
use crate::adapters::{DealKind, DealPage, DealProvider, HousingType, RawDeal};
use crate::error::AppError;
use crate::util::cache::TtlCache;
use crate::util::urlenc::{service_key, with_query};
use crate::util::xml;

pub const DATA_GO_KR_ISSUE_URL: &str = "https://www.data.go.kr";
const BASE: &str = "https://apis.data.go.kr/1613000";
const NUM_OF_ROWS: usize = 1000;
const MAX_PAGES: usize = 5;

/// One `<item>` row as (tag, trimmed text) pairs.
pub type XmlRow = Vec<(String, String)>;

#[derive(Debug, Clone, Copy)]
struct Endpoint {
    service: &'static str,
    operation: &'static str,
    label: &'static str,
}

fn endpoints(housing: HousingType, kind: DealKind) -> &'static [Endpoint] {
    use DealKind::*;
    use HousingType::*;
    match (housing, kind) {
        (Apartment, Sale) => &[
            Endpoint {
                service: "RTMSDataSvcAptTradeDev",
                operation: "getRTMSDataSvcAptTradeDev",
                label: "아파트 매매 실거래가 상세자료",
            },
            Endpoint {
                service: "RTMSDataSvcAptTrade",
                operation: "getRTMSDataSvcAptTrade",
                label: "아파트 매매 실거래가 자료",
            },
        ],
        (Apartment, Rent) => &[Endpoint {
            service: "RTMSDataSvcAptRent",
            operation: "getRTMSDataSvcAptRent",
            label: "아파트 전월세 실거래가 자료",
        }],
        (Villa, Sale) => &[Endpoint {
            service: "RTMSDataSvcRHTrade2",
            operation: "getRTMSDataSvcRHTrade2",
            label: "연립다세대 매매 실거래가 자료",
        }],
        (Villa, Rent) => &[Endpoint {
            service: "RTMSDataSvcRHRent",
            operation: "getRTMSDataSvcRHRent",
            label: "연립다세대 전월세 실거래가 자료",
        }],
        (Officetel, Sale) => &[Endpoint {
            service: "RTMSDataSvcOffiTrade",
            operation: "getRTMSDataSvcOffiTrade",
            label: "오피스텔 매매 실거래가 자료",
        }],
        (Officetel, Rent) => &[Endpoint {
            service: "RTMSDataSvcOffiRent",
            operation: "getRTMSDataSvcOffiRent",
            label: "오피스텔 전월세 실거래가 자료",
        }],
    }
}

pub struct MolitDeals {
    api_key: Option<String>,
    http: Arc<HttpClient>,
    cache: Arc<TtlCache>,
}

impl MolitDeals {
    pub fn new(api_key: Option<String>, http: Arc<HttpClient>, cache: Arc<TtlCache>) -> MolitDeals {
        MolitDeals {
            api_key,
            http,
            cache,
        }
    }

    fn fetch_endpoint(
        &self,
        key: &str,
        ep: &Endpoint,
        lawd_cd: &str,
        year_month: &str,
    ) -> Result<(Vec<XmlRow>, usize), AppError> {
        let mut all_items: Vec<XmlRow> = Vec::new();
        let mut total_count = 0usize;
        for page in 1..=MAX_PAGES {
            let url = with_query(
                &format!("{BASE}/{}/{}", ep.service, ep.operation),
                &[
                    ("serviceKey", &service_key(key)),
                    ("LAWD_CD", &crate::util::urlenc::encode(lawd_cd)),
                    ("DEAL_YMD", &crate::util::urlenc::encode(year_month)),
                    ("pageNo", &page.to_string()),
                    ("numOfRows", &NUM_OF_ROWS.to_string()),
                ],
            );
            let cache_key = format!("molit:{}:{}:{}:{}", ep.service, lawd_cd, year_month, page);
            let body = self.http.get_cached(&self.cache, &cache_key, &url, &[])?;
            let parsed = parse_molit_xml(&body)?;
            total_count = parsed.total_count.max(total_count);
            let got = parsed.items.len();
            all_items.extend(parsed.items);
            if got == 0 || all_items.len() >= total_count {
                break;
            }
        }
        Ok((all_items, total_count))
    }
}

impl DealProvider for MolitDeals {
    fn fetch(
        &self,
        housing: HousingType,
        kind: DealKind,
        lawd_cd: &str,
        year_month: &str,
    ) -> Result<DealPage, AppError> {
        let Some(key) = &self.api_key else {
            return Err(AppError::unconfigured(
                "국토교통부 실거래가(공공데이터포털)",
                "DATA_GO_KR_API_KEY",
                DATA_GO_KR_ISSUE_URL,
            ));
        };
        let eps = endpoints(housing, kind);
        let mut last_err: Option<AppError> = None;
        for ep in eps {
            match self.fetch_endpoint(key, ep, lawd_cd, year_month) {
                Ok((rows, total_count)) => {
                    let items = rows
                        .iter()
                        .filter_map(|row| normalize_item(row, kind))
                        .collect::<Vec<_>>();
                    return Ok(DealPage {
                        items,
                        total_count,
                        source: self.describe(housing, kind),
                    });
                }
                Err(e) => {
                    let try_next = eps.len() > 1 && is_service_unavailable(&e);
                    last_err = Some(e);
                    if !try_next {
                        break;
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| AppError::Internal("실거래가 조회 실패".to_string())))
    }

    fn describe(&self, housing: HousingType, kind: DealKind) -> String {
        let ep = &endpoints(housing, kind)[0];
        format!(
            "국토교통부 · {} (공공데이터포털 data.go.kr, {})",
            ep.label, ep.service
        )
    }
}

/// Errors that mean "this service name is not available for this key" — try the
/// next candidate endpoint.
fn is_service_unavailable(e: &AppError) -> bool {
    match e {
        AppError::Api { code, .. } => code == "12" || code == "30",
        // code 30 (키가 이 API에 등록되지 않음) is mapped to Auth with the code prefix.
        AppError::Auth(msg) => msg.starts_with("30 "),
        AppError::Http { status: 404, .. } => true,
        _ => false,
    }
}

/// One parsed XML page before normalization.
#[derive(Debug, Clone, PartialEq)]
pub struct MolitPage {
    pub items: Vec<XmlRow>,
    pub total_count: usize,
}

/// Parse a MOLIT data.go.kr XML response (success or error envelope).
pub fn parse_molit_xml(body: &str) -> Result<MolitPage, AppError> {
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if !trimmed.starts_with('<') {
        let snippet: String = trimmed.chars().take(120).collect();
        return Err(AppError::Parse(format!(
            "실거래가 응답이 XML이 아닙니다: {}",
            snippet.split_whitespace().collect::<Vec<_>>().join(" ")
        )));
    }
    let root =
        xml::parse(trimmed).map_err(|e| AppError::Parse(format!("실거래가 XML 오류: {e}")))?;

    if root.name == "OpenAPI_ServiceResponse" {
        let code = root
            .find_all("returnReasonCode")
            .first()
            .map(|n| n.text.trim().to_string())
            .unwrap_or_else(|| "UNKNOWN".to_string());
        let msg = root
            .find_all("returnAuthMsg")
            .first()
            .map(|n| n.text.trim().to_string())
            .or_else(|| {
                root.find_all("errMsg")
                    .first()
                    .map(|n| n.text.trim().to_string())
            })
            .unwrap_or_else(|| "SERVICE ERROR".to_string());
        return Err(map_molit_error(&code, &msg));
    }

    if root.name != "response" {
        return Err(AppError::Parse(format!(
            "예상하지 못한 XML 루트 요소: <{}>",
            root.name
        )));
    }
    let code = root
        .path_text(&["header", "resultCode"])
        .unwrap_or_default();
    let msg = root.path_text(&["header", "resultMsg"]).unwrap_or_default();
    if !is_ok_code(&code) {
        if code == "03" {
            // NODATA_ERROR: a valid answer meaning "no rows for this month".
            return Ok(MolitPage {
                items: Vec::new(),
                total_count: 0,
            });
        }
        return Err(map_molit_error(&code, &msg));
    }

    let total_count = root
        .path_text(&["body", "totalCount"])
        .and_then(|t| t.parse::<usize>().ok())
        .unwrap_or(0);
    let mut items = Vec::new();
    for item in root.find_all("item") {
        let mut row: XmlRow = Vec::new();
        for child in &item.children {
            row.push((child.name.clone(), child.text.trim().to_string()));
        }
        items.push(row);
    }
    let total_count = total_count.max(items.len());
    Ok(MolitPage { items, total_count })
}

fn is_ok_code(code: &str) -> bool {
    matches!(code, "000" | "00" | "0")
}

fn map_molit_error(code: &str, msg: &str) -> AppError {
    let hint = match code {
        "03" => "해당 기간에 공개된 실거래가가 없습니다",
        "10" => "요청 파라미터가 올바르지 않습니다",
        "11" => "필수 요청 파라미터가 없습니다",
        "12" => "해당 오픈API 서비스가 없거나 폐기되었습니다",
        "20" => "서비스 키가 누락되었습니다",
        "22" => "일일 호출 한도를 초과했습니다",
        "30" => "서비스 키가 이 API에 등록(활용신청)되지 않았습니다",
        "31" => "서비스 키 사용 기한이 만료되었습니다",
        "32" => "등록되지 않은 IP입니다",
        "33" => "서명되지 않은 호출입니다",
        _ => "알 수 없는 오류입니다",
    };
    match code {
        "22" => AppError::Quota(format!("{code} {msg} — {hint}")),
        "20" | "30" | "31" | "32" | "33" => AppError::Auth(format!("{code} {msg} — {hint}")),
        "10" | "11" => AppError::Api {
            code: code.to_string(),
            message: format!("{msg} — {hint}"),
        },
        _ => AppError::Api {
            code: code.to_string(),
            message: format!("{msg} — {hint}"),
        },
    }
}

fn field<'a>(row: &'a [(String, String)], names: &[&str]) -> Option<&'a str> {
    for name in names {
        if let Some((_, v)) = row.iter().find(|(k, _)| k == name) {
            let t = v.trim();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}

/// Convert a 만원 amount string such as `"115,000"` into 원.
pub fn manwon_to_won(text: &str) -> Option<i64> {
    let cleaned: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',')
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    let value: f64 = cleaned.parse().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    Some((value * 10_000.0).round() as i64)
}

/// Normalize one `<item>` row into a [`RawDeal`].
pub fn normalize_item(row: &[(String, String)], kind: DealKind) -> Option<RawDeal> {
    let name = field(
        row,
        &["aptNm", "mhouseNm", "offiNm", "houseType", "umNm", "bldNm"],
    )
    .unwrap_or("")
    .to_string();
    let umd_nm = field(row, &["umdNm"]).unwrap_or("").to_string();
    let jibun = field(row, &["jibun", "jibunNm"]).unwrap_or("").to_string();
    let area_m2 = field(row, &["excluUseAr", "totalFloorAr", "buildingAr"])
        .and_then(|s| s.replace(',', "").parse::<f64>().ok())
        .unwrap_or(0.0);
    let floor = field(row, &["floor"]).and_then(|s| s.replace(',', "").parse::<i32>().ok());
    let build_year = field(row, &["buildYear"]).and_then(|s| s.parse::<i32>().ok());
    let price_won = match kind {
        DealKind::Sale => field(row, &["dealAmount"]).and_then(manwon_to_won),
        DealKind::Rent => None,
    };
    let deposit_won = match kind {
        DealKind::Rent => field(row, &["deposit"]).and_then(manwon_to_won),
        DealKind::Sale => None,
    };
    let monthly_rent_won = match kind {
        DealKind::Rent => field(row, &["monthlyRent"]).and_then(manwon_to_won),
        DealKind::Sale => None,
    };
    let deal_year = field(row, &["dealYear"]).and_then(|s| s.parse::<i32>().ok());
    let deal_month = field(row, &["dealMonth"]).and_then(|s| s.parse::<u8>().ok());
    let deal_day = field(row, &["dealDay"]).and_then(|s| s.parse::<u8>().ok());
    let canceled = field(row, &["cdealType"])
        .map(|s| s.eq_ignore_ascii_case("O"))
        .unwrap_or(false);
    let contract_type = field(row, &["contractType"]).map(|s| s.to_string());

    // A row with neither a price nor a deposit cannot contribute anything.
    if price_won.is_none() && deposit_won.is_none() {
        return None;
    }

    Some(RawDeal {
        name,
        umd_nm,
        jibun,
        area_m2,
        floor,
        build_year,
        price_won,
        deposit_won,
        monthly_rent_won,
        deal_year,
        deal_month,
        deal_day,
        canceled,
        contract_type,
    })
}

/// Helper used by mocks/tests: build a row from pairs.
pub fn row(pairs: &[(&str, &str)]) -> XmlRow {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Check the HTTP status of a fetched page (re-exported for adapter tests).
pub fn _check_status_for_tests(body: &str, url: &str, status: u16) -> Result<(), AppError> {
    check_status(
        &crate::adapters::http::HttpResponse {
            status,
            body: body.to_string(),
        },
        url,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const APT_SALE_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<response>
  <header><resultCode>000</resultCode><resultMsg>OK</resultMsg></header>
  <body>
    <items>
      <item>
        <aptNm>인왕산아이파크</aptNm>
        <dealAmount>115,000</dealAmount>
        <excluUseAr>84.858</excluUseAr>
        <floor>10</floor>
        <buildYear>2008</buildYear>
        <umdNm>등촌동</umdNm>
        <jibun>123-4</jibun>
        <dealYear>2025</dealYear>
        <dealMonth>1</dealMonth>
        <dealDay>18</dealDay>
        <cdealType> </cdealType>
        <dealingGbn>중개거래</dealingGbn>
      </item>
      <item>
        <aptNm>해제된 거래</aptNm>
        <dealAmount>90,000</dealAmount>
        <excluUseAr>59.99</excluUseAr>
        <umdNm>등촌동</umdNm>
        <dealYear>2025</dealYear>
        <dealMonth>1</dealMonth>
        <dealDay>20</dealDay>
        <cdealType>O</cdealType>
        <cdealDay>2025.02.01</cdealDay>
      </item>
    </items>
    <numOfRows>1000</numOfRows>
    <pageNo>1</pageNo>
    <totalCount>2</totalCount>
  </body>
</response>"#;

    const RENT_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<response>
  <header><resultCode>000</resultCode><resultMsg>OK</resultMsg></header>
  <body>
    <items>
      <item>
        <aptNm>인왕산아이파크</aptNm>
        <deposit>50,000</deposit>
        <monthlyRent>0</monthlyRent>
        <excluUseAr>84.858</excluUseAr>
        <umdNm>등촌동</umdNm>
        <dealYear>2025</dealYear><dealMonth>1</dealMonth><dealDay>5</dealDay>
        <contractType>신규</contractType>
      </item>
      <item>
        <aptNm>인왕산아이파크</aptNm>
        <deposit>5,000</deposit>
        <monthlyRent>120</monthlyRent>
        <excluUseAr>84.858</excluUseAr>
        <umdNm>등촌동</umdNm>
        <dealYear>2025</dealYear><dealMonth>1</dealMonth><dealDay>6</dealDay>
        <contractType>갱신</contractType>
      </item>
    </items>
    <numOfRows>1000</numOfRows>
    <pageNo>1</pageNo>
    <totalCount>2</totalCount>
  </body>
</response>"#;

    #[test]
    fn parses_sale_xml_and_normalizes() {
        let page = parse_molit_xml(APT_SALE_XML).unwrap();
        assert_eq!(page.total_count, 2);
        assert_eq!(page.items.len(), 2);
        let first = normalize_item(&page.items[0], DealKind::Sale).unwrap();
        assert_eq!(first.name, "인왕산아이파크");
        assert_eq!(first.price_won, Some(1_150_000_000));
        assert_eq!(first.umd_nm, "등촌동");
        assert_eq!(first.jibun, "123-4");
        assert!((first.area_m2 - 84.858).abs() < 1e-9);
        assert_eq!(first.floor, Some(10));
        assert_eq!(first.build_year, Some(2008));
        assert_eq!(first.deal_date_compact(), "2025-01-18");
        assert!(!first.canceled);
        let second = normalize_item(&page.items[1], DealKind::Sale).unwrap();
        assert!(second.canceled);
    }

    #[test]
    fn parses_rent_xml_jeonse_and_wolse() {
        let page = parse_molit_xml(RENT_XML).unwrap();
        let a = normalize_item(&page.items[0], DealKind::Rent).unwrap();
        assert_eq!(a.deposit_won, Some(500_000_000));
        assert_eq!(a.monthly_rent_won, Some(0));
        assert_eq!(a.contract_type.as_deref(), Some("신규"));
        assert!(a.price_won.is_none());
        let b = normalize_item(&page.items[1], DealKind::Rent).unwrap();
        assert_eq!(b.deposit_won, Some(50_000_000));
        assert_eq!(b.monthly_rent_won, Some(1_200_000));
        assert_eq!(b.contract_type.as_deref(), Some("갱신"));
    }

    #[test]
    fn empty_items_and_nodata_code() {
        let empty = "<response><header><resultCode>000</resultCode><resultMsg>OK</resultMsg></header><body><items></items><totalCount>0</totalCount></body></response>";
        let page = parse_molit_xml(empty).unwrap();
        assert_eq!(page.total_count, 0);
        assert!(page.items.is_empty());

        let nodata = "<response><header><resultCode>03</resultCode><resultMsg>NODATA_ERROR</resultMsg></header></response>";
        let page = parse_molit_xml(nodata).unwrap();
        assert_eq!(page.total_count, 0);
        assert!(page.items.is_empty());
    }

    #[test]
    fn gateway_error_document_maps_to_auth_or_api_errors() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<OpenAPI_ServiceResponse>
  <cmmMsgHeader>
    <errMsg>SERVICE ERROR</errMsg>
    <returnAuthMsg>SERVICE_KEY_IS_NOT_REGISTERED_ERROR</returnAuthMsg>
    <returnReasonCode>30</returnReasonCode>
  </cmmMsgHeader>
</OpenAPI_ServiceResponse>"#;
        let err = parse_molit_xml(xml).unwrap_err();
        assert_eq!(err.kind(), "auth");
        assert!(is_service_unavailable(&err));
        assert!(err.message_ko().contains("활용신청"));

        let quota = xml.replace("30", "22").replace(
            "SERVICE_KEY_IS_NOT_REGISTERED_ERROR",
            "LIMITED_NUMBER_OF_SERVICE_REQUESTS_EXCEEDS",
        );
        assert_eq!(parse_molit_xml(&quota).unwrap_err().kind(), "quota");

        let nf = xml.replace("30", "12");
        let err = parse_molit_xml(&nf).unwrap_err();
        assert!(is_service_unavailable(&err));
    }

    #[test]
    fn non_xml_body_is_parse_error() {
        let err = parse_molit_xml("<html>403 Forbidden</html>").unwrap_err();
        // Starts with '<' so it is parsed as XML and rejected by root name.
        assert_eq!(err.kind(), "parse");
        let err = parse_molit_xml("Forbidden").unwrap_err();
        assert_eq!(err.kind(), "parse");
        assert!(err.message_ko().contains("Forbidden"));
    }

    #[test]
    fn manwon_conversion() {
        assert_eq!(manwon_to_won("115,000"), Some(1_150_000_000));
        assert_eq!(manwon_to_won(" 50,000 "), Some(500_000_000));
        assert_eq!(manwon_to_won("0"), Some(0));
        assert_eq!(manwon_to_won(""), None);
        assert_eq!(manwon_to_won(" "), None);
        assert_eq!(manwon_to_won("abc"), None);
    }

    #[test]
    fn endpoint_table_covers_all_types() {
        for housing in [
            HousingType::Apartment,
            HousingType::Villa,
            HousingType::Officetel,
        ] {
            for kind in [DealKind::Sale, DealKind::Rent] {
                let eps = endpoints(housing, kind);
                assert!(!eps.is_empty());
                assert!(eps[0].service.starts_with("RTMSDataSvc"));
                assert_eq!(eps[0].operation, format!("get{}", eps[0].service));
            }
        }
        assert_eq!(
            endpoints(HousingType::Villa, DealKind::Sale)[0].service,
            "RTMSDataSvcRHTrade2"
        );
        assert_eq!(endpoints(HousingType::Apartment, DealKind::Sale).len(), 2);
    }

    #[test]
    fn describe_names_agency_and_service() {
        let deals = MolitDeals::new(
            None,
            Arc::new(HttpClient::new(1, 0, 0)),
            Arc::new(TtlCache::new(std::time::Duration::from_secs(1), 4)),
        );
        let d = deals.describe(HousingType::Apartment, DealKind::Sale);
        assert!(d.contains("국토교통부"));
        assert!(d.contains("RTMSDataSvcAptTradeDev"));
        assert_eq!(
            deals
                .fetch(HousingType::Apartment, DealKind::Sale, "11500", "202601")
                .unwrap_err()
                .kind(),
            "unconfigured"
        );
    }
}
