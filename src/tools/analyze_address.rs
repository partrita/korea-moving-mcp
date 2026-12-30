//! `analyze_address` — one address in, one decision report out.
//!
//! 1. 지오코딩 → 좌표 + 법정동코드(LAWD_CD 5자리)
//! 2. 최근 12개월 실거래가(매매·전월세) + 전세가율
//! 3. 반경 내 지하철역·버스정류장
//! 4. 반경 내 초·중·고
//!
//! 2~4번은 `std::thread::scope`로 병렬 조회하고, 일부 소스가 실패하거나 키가
//! 없어도 나머지를 정상 반환한다. 각 섹션은 `source`, `as_of`, `status`를
//! 가지며, 빈 결과를 "없음"으로 포장하지 않고 "조회하지 못함(사유)"으로 적는다.

use crate::adapters::{
    walk_minutes, DealKind, DealType, HousingType, Providers, RawDeal, SchoolPlace, TransitPlace,
};
use crate::error::{AppError, SourceStatus};
use crate::json::JsonValue;
use crate::report::{
    format_distance, format_optional_won, format_won, geocode_to_json, md_cell, opt_f64_json,
    opt_str_json, school_to_json, section_heading, source_line, status_to_str, transit_to_json,
};
use crate::tools::stats::{compute_scope, filter_dong, PriceStats, ScopeStats};
use crate::tools::{arg_string, require_arg_string, ToolOutput};
use crate::util::date::{Date, YearMonth};

pub const SUBWAY_RADIUS_M: u32 = 1000;
pub const BUS_RADIUS_M: u32 = 500;
pub const SCHOOL_RADIUS_M: u32 = 1500;
pub const DEAL_MONTHS: usize = 12;

pub const DISCLAIMER: &str = "이 리포트는 공식 공개 API(국토교통부 실거래가, V-World/Kakao 주소, Kakao/TAGO 교통, 교육부 학교위치)의 공개 자료를 정리한 참고 자료입니다. 실거래가는 신고 지연으로 최근 1~2개월이 과소 반영될 수 있고, 거리·학군은 직선거리 기준의 근사치입니다. 법률·재정 판단의 근거로 단독 사용하지 마세요.";

#[derive(Debug, Clone, PartialEq)]
pub struct AnalyzeInput {
    pub address: String,
    pub housing: HousingType,
    pub deal_type: DealType,
}

pub fn parse_args(args: &JsonValue) -> Result<AnalyzeInput, AppError> {
    let address = require_arg_string(args, "address")?;
    let housing = match arg_string(args, "housing_type")? {
        None => HousingType::Apartment,
        Some(s) if s.is_empty() => HousingType::Apartment,
        Some(s) => HousingType::parse(&s).ok_or_else(|| {
            AppError::InvalidArgument(format!(
                "'housing_type'은 아파트·빌라·오피스텔 중 하나여야 합니다(받은 값: '{s}')"
            ))
        })?,
    };
    let deal_type = match arg_string(args, "deal_type")? {
        None => DealType::Sale,
        Some(s) if s.is_empty() => DealType::Sale,
        Some(s) => DealType::parse(&s).ok_or_else(|| {
            AppError::InvalidArgument(format!(
                "'deal_type'은 매매·전세·월세 중 하나여야 합니다(받은 값: '{s}')"
            ))
        })?,
    };
    Ok(AnalyzeInput {
        address,
        housing,
        deal_type,
    })
}

pub fn run(args: &JsonValue, providers: &Providers) -> Result<ToolOutput, AppError> {
    let input = parse_args(args)?;
    let today = crate::util::date::today_kst();
    Ok(analyze(&input, providers, today))
}

// ------------------------------------------------------------ deals section

#[derive(Debug, Clone)]
pub struct MonthFailure {
    pub month: String,
    pub kind: DealKind,
    pub error: AppError,
}

#[derive(Debug, Clone)]
pub struct DealsSection {
    pub status: SourceStatus,
    pub source: String,
    pub as_of: String,
    pub period_from: String,
    pub period_to: String,
    pub months: usize,
    pub calls_ok: usize,
    pub calls_failed: usize,
    pub failures: Vec<MonthFailure>,
    pub first_error: Option<AppError>,
    pub housing: HousingType,
    pub lawd_cd: String,
    pub dong_hint: Option<String>,
    pub district: ScopeStats,
    pub dong: Option<ScopeStats>,
    pub sale_scope: String,
    pub sale: Option<PriceStats>,
    pub sale_by_area: Vec<(&'static str, PriceStats)>,
    pub rent_scope: String,
    pub primary_sale_scope: String,
    pub primary_rent_scope: String,
    pub jeonse_ratio_pct: Option<f64>,
    pub jeonse_ratio_basis: Option<String>,
}

/// Collect the last 12 months of sale + rent transactions for a 시군구 and
/// aggregate them (시군구 전체 and, when a legal dong name is known, that dong).
pub fn collect_deals(
    providers: &Providers,
    lawd_cd: &str,
    dong_hint: Option<&str>,
    housing: HousingType,
    today: Date,
) -> DealsSection {
    let months_list: Vec<YearMonth> = today.year_month().trailing(DEAL_MONTHS);
    let period_from = months_list
        .first()
        .map(|m| m.to_compact())
        .unwrap_or_default();
    let period_to = months_list
        .last()
        .map(|m| m.to_compact())
        .unwrap_or_default();
    let source = format!(
        "{} / {}",
        providers.deals.describe(housing, DealKind::Sale),
        providers.deals.describe(housing, DealKind::Rent)
    );
    let dong_hint_owned = dong_hint
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if lawd_cd.trim().is_empty() {
        let err = AppError::Api {
            code: "LAWD_CD_MISSING".to_string(),
            message:
                "주소에서 법정동코드(시군구 5자리)를 확보하지 못해 실거래가를 조회하지 못했습니다"
                    .to_string(),
        };
        return DealsSection {
            status: SourceStatus::Failed,
            source,
            as_of: today.to_iso(),
            period_from,
            period_to,
            months: DEAL_MONTHS,
            calls_ok: 0,
            calls_failed: 0,
            failures: Vec::new(),
            first_error: Some(err),
            housing,
            lawd_cd: lawd_cd.to_string(),
            dong_hint: dong_hint_owned,
            district: empty_scope(),
            dong: None,
            sale_scope: "시군구 전체".to_string(),
            sale: None,
            sale_by_area: Vec::new(),
            rent_scope: "시군구 전체".to_string(),
            primary_sale_scope: "시군구 전체".to_string(),
            primary_rent_scope: "시군구 전체".to_string(),
            jeonse_ratio_pct: None,
            jeonse_ratio_basis: None,
        };
    }

    let mut sales: Vec<RawDeal> = Vec::new();
    let mut rents: Vec<RawDeal> = Vec::new();
    let mut calls_ok = 0usize;
    let mut calls_failed = 0usize;
    let mut failures: Vec<MonthFailure> = Vec::new();
    let mut first_error: Option<AppError> = None;
    let mut consecutive_fatal: Option<AppError> = None;

    'months: for ym in &months_list {
        let ym_text = ym.to_compact();
        for kind in [DealKind::Sale, DealKind::Rent] {
            match providers.deals.fetch(housing, kind, lawd_cd, &ym_text) {
                Ok(page) => {
                    calls_ok += 1;
                    match kind {
                        DealKind::Sale => sales.extend(page.items),
                        DealKind::Rent => rents.extend(page.items),
                    }
                }
                Err(e) => {
                    calls_failed += 1;
                    let fatal = matches!(
                        &e,
                        AppError::Unconfigured { .. } | AppError::Auth(_) | AppError::Quota(_)
                    );
                    if first_error.is_none() {
                        first_error = Some(e.clone());
                    }
                    failures.push(MonthFailure {
                        month: ym_text.clone(),
                        kind,
                        error: e,
                    });
                    if fatal {
                        // No point hammering the API 22 more times with a key/quota problem.
                        consecutive_fatal = Some(
                            failures
                                .last()
                                .map(|f| f.error.clone())
                                .unwrap_or(AppError::Internal("조회 실패".into())),
                        );
                        break 'months;
                    }
                }
            }
        }
    }

    let status = if calls_failed == 0 {
        SourceStatus::Ok
    } else if calls_ok == 0 {
        first_error
            .as_ref()
            .map(|e| e.section_status())
            .unwrap_or(SourceStatus::Failed)
    } else {
        SourceStatus::Partial
    };

    let mut district = compute_scope(sales.iter().chain(rents.iter()));
    // When nothing could be fetched we keep the empty stats (no fake zeros).
    if calls_ok == 0 {
        district = empty_scope();
    }

    let dong = dong_hint_owned.as_ref().map(|dong_name| {
        let s_rows = filter_dong(&sales, dong_name);
        let r_rows = filter_dong(&rents, dong_name);
        compute_scope(s_rows.into_iter().chain(r_rows))
    });

    let dong_label = dong_hint_owned
        .as_ref()
        .map(|d| format!("동 단위(법정동 {d})"))
        .unwrap_or_else(|| "동 단위".to_string());

    let use_dong_sale = dong
        .as_ref()
        .map(|d| d.sale.as_ref().map(|s| s.count >= 3).unwrap_or(false))
        .unwrap_or(false);
    let (sale_scope, sale, sale_by_area) = if use_dong_sale {
        let d = dong.as_ref().unwrap();
        (dong_label.clone(), d.sale.clone(), d.sale_by_area.clone())
    } else {
        (
            "시군구 전체".to_string(),
            district.sale.clone(),
            district.sale_by_area.clone(),
        )
    };

    let use_dong_rent = dong
        .as_ref()
        .map(|d| d.rent.jeonse_count + d.rent.wolse_count >= 3)
        .unwrap_or(false);
    let (rent_scope, rent_summary) = if use_dong_rent {
        let d = dong.as_ref().unwrap();
        (dong_label.clone(), d.rent.clone())
    } else {
        ("시군구 전체".to_string(), district.rent.clone())
    };

    let (jeonse_ratio_pct, jeonse_ratio_basis) =
        match (&sale, rent_summary.jeonse_median_deposit_won) {
            (Some(s), Some(j)) if s.median_won > 0 => {
                let ratio = ((j as f64 / s.median_won as f64) * 100.0 * 10.0).round() / 10.0;
                (
                    Some(ratio),
                    Some(format!(
                        "{} 전세 중위보증금({}건) ÷ {} 매매 중위가격({}건)",
                        rent_scope, rent_summary.jeonse_count, sale_scope, s.count
                    )),
                )
            }
            _ => (None, None),
        };

    DealsSection {
        status,
        source,
        as_of: today.to_iso(),
        period_from,
        period_to,
        months: DEAL_MONTHS,
        calls_ok,
        calls_failed,
        failures,
        first_error: first_error.or(consecutive_fatal),
        housing,
        lawd_cd: lawd_cd.to_string(),
        dong_hint: dong_hint_owned,
        district,
        dong,
        sale_scope: sale_scope.clone(),
        sale,
        sale_by_area,
        rent_scope: rent_scope.clone(),
        primary_sale_scope: sale_scope,
        primary_rent_scope: rent_scope,
        jeonse_ratio_pct,
        jeonse_ratio_basis,
    }
}

fn empty_scope() -> ScopeStats {
    ScopeStats {
        sale: None,
        sale_by_area: Vec::new(),
        rent: crate::tools::stats::RentSummary {
            jeonse_count: 0,
            jeonse_median_deposit_won: None,
            jeonse_min_won: None,
            jeonse_max_won: None,
            wolse_count: 0,
            wolse_median_deposit_won: None,
            wolse_median_monthly_rent_won: None,
        },
        jeonse_ratio_pct: None,
    }
}

fn scope_summary_json(label: &str, s: &ScopeStats) -> JsonValue {
    JsonValue::obj(vec![
        ("scope", JsonValue::Str(label.to_string())),
        (
            "sale",
            match &s.sale {
                Some(st) => st.to_json(),
                None => JsonValue::Null,
            },
        ),
        ("rent", s.rent.to_json()),
        ("jeonse_ratio_pct", opt_f64_json(s.jeonse_ratio_pct)),
    ])
}

pub fn deals_to_json(d: &DealsSection) -> JsonValue {
    let failures: Vec<JsonValue> = d
        .failures
        .iter()
        .map(|f| {
            JsonValue::obj(vec![
                ("month", JsonValue::Str(f.month.clone())),
                ("kind", JsonValue::Str(f.kind.as_str().to_string())),
                ("error_kind", JsonValue::Str(f.error.kind().to_string())),
                ("message", JsonValue::Str(f.error.message_ko())),
            ])
        })
        .collect();

    let by_area: Vec<JsonValue> = d
        .sale_by_area
        .iter()
        .map(|(bucket, st)| match st.to_json() {
            JsonValue::Object(mut fields) => {
                let mut all = vec![(
                    "area_bucket".to_string(),
                    JsonValue::Str(bucket.to_string()),
                )];
                all.append(&mut fields);
                JsonValue::Object(all)
            }
            other => other,
        })
        .collect();

    let mut sale_fields: Vec<(String, JsonValue)> =
        vec![("scope".to_string(), JsonValue::Str(d.sale_scope.clone()))];
    match &d.sale {
        Some(st) => {
            if let JsonValue::Object(fields) = st.to_json() {
                sale_fields.extend(fields);
            }
        }
        None => sale_fields.push(("count".to_string(), JsonValue::Int(0))),
    }
    sale_fields.push(("by_area".to_string(), JsonValue::Array(by_area)));

    let rent_source = if d.primary_rent_scope == "시군구 전체" {
        &d.district.rent
    } else {
        d.dong.as_ref().map(|x| &x.rent).unwrap_or(&d.district.rent)
    };
    let mut rent_fields: Vec<(String, JsonValue)> = vec![(
        "scope".to_string(),
        JsonValue::Str(d.primary_rent_scope.clone()),
    )];
    if let JsonValue::Object(fields) = rent_source.to_json() {
        rent_fields.extend(fields);
    }

    let mut entries: Vec<(String, JsonValue)> = vec![
        ("as_of".to_string(), JsonValue::Str(d.as_of.clone())),
        ("source".to_string(), JsonValue::Str(d.source.clone())),
        (
            "status".to_string(),
            JsonValue::Str(status_to_str(d.status).to_string()),
        ),
        (
            "housing_type".to_string(),
            JsonValue::Str(d.housing.as_str().to_string()),
        ),
        ("lawd_cd".to_string(), JsonValue::Str(d.lawd_cd.clone())),
        (
            "period".to_string(),
            JsonValue::obj(vec![
                ("from", JsonValue::Str(d.period_from.clone())),
                ("to", JsonValue::Str(d.period_to.clone())),
                ("months_requested", JsonValue::Int(d.months as i64)),
                ("calls_ok", JsonValue::Int(d.calls_ok as i64)),
                ("calls_failed", JsonValue::Int(d.calls_failed as i64)),
            ]),
        ),
        ("sale".to_string(), JsonValue::Object(sale_fields)),
        ("rent".to_string(), JsonValue::Object(rent_fields)),
        (
            "jeonse_ratio_pct".to_string(),
            opt_f64_json(d.jeonse_ratio_pct),
        ),
        (
            "jeonse_ratio_basis".to_string(),
            opt_str_json(&d.jeonse_ratio_basis),
        ),
        (
            "district_summary".to_string(),
            scope_summary_json("시군구 전체", &d.district),
        ),
    ];
    match &d.dong {
        Some(dong) => {
            let label = format!(
                "동 단위(법정동 {})",
                d.dong_hint.clone().unwrap_or_default()
            );
            entries.push(("dong_summary".to_string(), scope_summary_json(&label, dong)));
        }
        None => entries.push(("dong_summary".to_string(), JsonValue::Null)),
    }
    if let Some(e) = &d.first_error {
        entries.push(("error".to_string(), JsonValue::Str(e.message_ko())));
        entries.push((
            "error_kind".to_string(),
            JsonValue::Str(e.kind().to_string()),
        ));
    }
    entries.push(("failures".to_string(), JsonValue::Array(failures)));
    entries.push((
        "notes".to_string(),
        JsonValue::Array(vec![
            JsonValue::Str("실거래가는 시군구(법정동코드 앞 5자리) 단위로 공개됩니다. 같은 단지가 아닌 같은 시군구·법정동의 전체 거래 통계입니다.".into()),
            JsonValue::Str("금액은 신고된 만원 단위 거래금액을 원으로 환산했고, 계약 해제(cdealType=O) 건은 통계에서 제외했습니다.".into()),
            JsonValue::Str("전세가율 = 전세(monthlyRent=0) 중위 보증금 ÷ 매매 중위가격 × 100.".into()),
            JsonValue::Str("최근 1~2개월은 신고 지연으로 거래 건수가 적을 수 있습니다.".into()),
        ]),
    ));
    JsonValue::Object(entries)
}

fn price_table(sale: &PriceStats) -> String {
    let mut out = String::new();
    out.push_str("| 구분 | 건수 | 중위값 | 최저 | 최고 |\n|---|---:|---:|---:|---:|\n");
    out.push_str(&format!(
        "| 전체 | {}건 | {} | {} | {} |\n",
        sale.count,
        format_won(sale.median_won),
        format_won(sale.min_won),
        format_won(sale.max_won)
    ));
    out
}

fn area_table(d: &DealsSection) -> String {
    if d.sale_by_area.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    out.push_str("\n평형별(전용면적):\n\n| 평형 | 건수 | 중위값 | 최저 | 최고 |\n|---|---:|---:|---:|---:|\n");
    for (bucket, st) in &d.sale_by_area {
        out.push_str(&format!(
            "| {} | {}건 | {} | {} | {} |\n",
            bucket,
            st.count,
            format_won(st.median_won),
            format_won(st.min_won),
            format_won(st.max_won)
        ));
    }
    out
}

fn render_deals_md(d: &DealsSection, level: usize) -> String {
    let mut out = String::new();
    out.push_str(&section_heading(
        level,
        &format!(
            "실거래가 — {} · 최근 {}개월({}~{} )",
            d.housing.label_ko(),
            d.months,
            d.period_from,
            d.period_to
        ),
        d.status,
    ));
    out.push_str(&source_line(&d.source, &d.as_of));
    out.push('\n');

    if d.status == SourceStatus::Failed || d.status == SourceStatus::Unconfigured {
        let msg = d
            .first_error
            .as_ref()
            .map(|e| e.message_ko())
            .unwrap_or_else(|| "실거래가를 조회하지 못했습니다".to_string());
        out.push_str(&format!(
            "\n> **실거래가를 조회하지 못했습니다.**\n> - 사유: {msg}\n"
        ));
        out.push_str("- 해결 방법: 공공데이터포털(data.go.kr)에서 회원가입 후 국토교통부 아파트/연립다세대/오피스텔 매매·전월세 실거래가 API를 각각 활용신청하고, 발급받은 인증키를 환경변수 `DATA_GO_KR_API_KEY`에 설정하세요.\n");
        return out;
    }

    out.push_str(&format!(
        "- 조회 범위: 법정동코드 앞 5자리(LAWD_CD) `{}` · 법정동 {} · 통화: 원(JSON) / 만원 단위 거래금액 환산\n",
        d.lawd_cd,
        d.dong_hint.as_deref().unwrap_or("미확인")
    ));
    out.push_str(&format!(
        "- 호출 결과: {}건 성공 / {}건 실패 ({}개월 × 매매·전월세 2회)\n",
        d.calls_ok, d.calls_failed, d.months
    ));
    out.push_str("- 주의: 실거래가는 시군구(법정동코드 앞 5자리) 단위 공개라서 특정 단지가 아닌 같은 시군구·법정동의 전체 거래 통계입니다.\n");

    if let Some(s) = &d.primary_sale_ref() {
        out.push_str(&format!("\n#### 매매 — {}\n\n", d.sale_scope));
        out.push_str(&price_table(s));
        out.push_str(&area_table(d));
    } else {
        out.push_str("\n#### 매매\n\n- 조회된 매매 거래가 없습니다(이 기간에 신고된 거래 0건).\n");
    }

    let (rent, rent_is_dong) = if d.primary_rent_scope == "시군구 전체" {
        (&d.district.rent, false)
    } else {
        match &d.dong {
            Some(dong) => (&dong.rent, true),
            None => (&d.district.rent, false),
        }
    };
    let _ = rent_is_dong;
    out.push_str(&format!("\n#### 전월세 — {}\n\n", d.rent_scope));
    out.push_str("| 구분 | 건수 | 중위 보증금 | 비고 |\n|---|---:|---:|---|\n");
    out.push_str(&format!(
        "| 전세 | {}건 | {} | {} |\n",
        rent.jeonse_count,
        format_optional_won(rent.jeonse_median_deposit_won),
        match (rent.jeonse_min_won, rent.jeonse_max_won) {
            (Some(lo), Some(hi)) => format!("최저 {} / 최고 {}", format_won(lo), format_won(hi)),
            _ => "-".to_string(),
        }
    ));
    out.push_str(&format!(
        "| 월세 | {}건 | {} | {} |\n",
        rent.wolse_count,
        format_optional_won(rent.wolse_median_deposit_won),
        match rent.wolse_median_monthly_rent_won {
            Some(m) => format!("중위 월세 {}", format_won(m)),
            None => "-".to_string(),
        }
    ));

    out.push_str("\n#### 전세가율\n\n");
    match (d.jeonse_ratio_pct, &d.jeonse_ratio_basis) {
        (Some(r), Some(basis)) => out.push_str(&format!("- **{r:.1}%** — {basis}\n")),
        _ => out.push_str("- 계산하지 못했습니다(전세 또는 매매 표본이 없습니다).\n"),
    }

    out.push_str("\n#### 시군구 전체 요약(참고)\n\n");
    out.push_str(&format!(
        "- 매매 {} · 전세 {} · 월세 {} · 전세가율 {}\n",
        match &d.district.sale {
            Some(s) => format!("{}건(중위 {})", s.count, format_won(s.median_won)),
            None => "0건".to_string(),
        },
        d.district.rent.jeonse_count,
        d.district.rent.wolse_count,
        match d.district.jeonse_ratio_pct {
            Some(r) => format!("{r:.1}%"),
            None => "-".to_string(),
        }
    ));
    if let Some(dong) = &d.dong {
        out.push_str(&format!(
            "- 법정동 {}: 매매 {} · 전세 {} · 월세 {} · 전세가율 {}\n",
            d.dong_hint.as_deref().unwrap_or(""),
            match &dong.sale {
                Some(s) => format!("{}건(중위 {})", s.count, format_won(s.median_won)),
                None => "0건".to_string(),
            },
            dong.rent.jeonse_count,
            dong.rent.wolse_count,
            match dong.jeonse_ratio_pct {
                Some(r) => format!("{r:.1}%"),
                None => "-".to_string(),
            }
        ));
    }

    if !d.failures.is_empty() {
        out.push_str("\n#### 일부 조회 실패\n\n");
        for f in d.failures.iter().take(6) {
            out.push_str(&format!(
                "- {} {}: {}\n",
                f.month,
                match f.kind {
                    DealKind::Sale => "매매",
                    DealKind::Rent => "전월세",
                },
                f.error.message_ko()
            ));
        }
        if d.failures.len() > 6 {
            out.push_str(&format!("- 외 {}건\n", d.failures.len() - 6));
        }
    }
    out
}

impl DealsSection {
    /// Sale stats selected as the primary scope.
    fn primary_sale_ref(&self) -> Option<&PriceStats> {
        self.sale.as_ref()
    }
}

// --------------------------------------------------------- transit / school

#[derive(Debug, Clone)]
pub struct SubwaySection {
    pub status: SourceStatus,
    pub source: String,
    pub radius_m: u32,
    pub items: Vec<TransitPlace>,
    pub error: Option<AppError>,
}

#[derive(Debug, Clone)]
pub struct BusSection {
    pub status: SourceStatus,
    pub source: String,
    pub radius_m: u32,
    pub items: Vec<TransitPlace>,
    pub error: Option<AppError>,
}

#[derive(Debug, Clone)]
pub struct SchoolsSection {
    pub status: SourceStatus,
    pub source: String,
    pub radius_m: u32,
    pub items: Vec<SchoolPlace>,
    pub error: Option<AppError>,
}

fn outcome<T>(
    res: Result<Vec<T>, AppError>,
    source: String,
) -> (SourceStatus, Vec<T>, Option<AppError>, String) {
    match res {
        Ok(items) => (SourceStatus::Ok, items, None, source),
        Err(e) => (e.section_status(), Vec::new(), Some(e), source),
    }
}

pub fn subway_to_json(s: &SubwaySection, as_of: &str) -> JsonValue {
    let items: Vec<JsonValue> = s
        .items
        .iter()
        .map(|p| transit_to_json(p, walk_minutes(p.distance_m)))
        .collect();
    JsonValue::obj(vec![
        (
            "status",
            JsonValue::Str(status_to_str(s.status).to_string()),
        ),
        ("source", JsonValue::Str(s.source.clone())),
        ("as_of", JsonValue::Str(as_of.to_string())),
        ("radius_m", JsonValue::Int(s.radius_m as i64)),
        ("count", JsonValue::Int(s.items.len() as i64)),
        ("items", JsonValue::Array(items)),
        (
            "error",
            opt_str_json(&s.error.as_ref().map(|e| e.message_ko())),
        ),
    ])
}

pub fn bus_to_json(b: &BusSection, as_of: &str) -> JsonValue {
    let items: Vec<JsonValue> = b
        .items
        .iter()
        .map(|p| transit_to_json(p, walk_minutes(p.distance_m)))
        .collect();
    JsonValue::obj(vec![
        (
            "status",
            JsonValue::Str(status_to_str(b.status).to_string()),
        ),
        ("source", JsonValue::Str(b.source.clone())),
        ("as_of", JsonValue::Str(as_of.to_string())),
        ("radius_m", JsonValue::Int(b.radius_m as i64)),
        ("count", JsonValue::Int(b.items.len() as i64)),
        ("items", JsonValue::Array(items)),
        (
            "error",
            opt_str_json(&b.error.as_ref().map(|e| e.message_ko())),
        ),
    ])
}

pub fn schools_to_json(s: &SchoolsSection, as_of: &str) -> JsonValue {
    let items: Vec<JsonValue> = s
        .items
        .iter()
        .map(|p| school_to_json(p, walk_minutes(p.distance_m)))
        .collect();
    JsonValue::obj(vec![
        (
            "status",
            JsonValue::Str(status_to_str(s.status).to_string()),
        ),
        ("source", JsonValue::Str(s.source.clone())),
        ("as_of", JsonValue::Str(as_of.to_string())),
        ("radius_m", JsonValue::Int(s.radius_m as i64)),
        ("count", JsonValue::Int(s.items.len() as i64)),
        ("items", JsonValue::Array(items)),
        (
            "error",
            opt_str_json(&s.error.as_ref().map(|e| e.message_ko())),
        ),
        (
            "note",
            JsonValue::Str(
                "배정 학구(통학구역) 정보가 아니라 반경 내 학교 목록입니다.".to_string(),
            ),
        ),
    ])
}

fn render_subway_md(s: &SubwaySection) -> String {
    let mut out = String::new();
    out.push_str(&format!("\n#### 지하철역 (반경 {}m)\n\n", s.radius_m));
    out.push_str(&format!(
        "- status: {} · 출처: {}\n",
        s.status.as_str(),
        s.source
    ));
    match s.status {
        SourceStatus::Ok => {
            if s.items.is_empty() {
                out.push_str("- 반경 내 조회된 지하철역이 없습니다(0곳).\n");
            } else {
                for p in s.items.iter().take(6) {
                    out.push_str(&format!(
                        "- {} — {} (도보 약 {}분){}\n",
                        md_cell(&p.name),
                        format_distance(p.distance_m),
                        walk_minutes(p.distance_m),
                        p.road_address
                            .as_ref()
                            .map(|a| format!(" · {}", md_cell(a)))
                            .unwrap_or_default()
                    ));
                }
                if s.items.len() > 6 {
                    out.push_str(&format!("- 외 {}곳(JSON에 전체)\n", s.items.len() - 6));
                }
            }
        }
        _ => {
            out.push_str(&format!(
                "- **{}** — {}\n",
                s.status.as_str(),
                s.error.as_ref().map(|e| e.message_ko()).unwrap_or_default()
            ));
        }
    }
    out.push_str("- 거리는 직선거리 기준이며 실제 도보 경로와 다를 수 있습니다.\n");
    out
}

fn render_bus_md(b: &BusSection) -> String {
    let mut out = String::new();
    out.push_str(&format!("\n#### 버스정류장 (반경 {}m)\n\n", b.radius_m));
    out.push_str(&format!(
        "- status: {} · 출처: {}\n",
        b.status.as_str(),
        b.source
    ));
    match b.status {
        SourceStatus::Ok => {
            if b.items.is_empty() {
                out.push_str("- 반경 내 조회된 버스정류장이 없습니다(0곳).\n");
            } else {
                for p in b.items.iter().take(8) {
                    out.push_str(&format!(
                        "- {} {} — {} (도보 약 {}분)\n",
                        md_cell(&p.name),
                        p.stop_no
                            .as_ref()
                            .map(|n| format!("(정류소번호 {n})"))
                            .unwrap_or_default(),
                        format_distance(p.distance_m),
                        walk_minutes(p.distance_m)
                    ));
                }
                if b.items.len() > 8 {
                    out.push_str(&format!("- 외 {}곳(JSON에 전체)\n", b.items.len() - 8));
                }
            }
        }
        _ => {
            out.push_str(&format!(
                "- **{}** — {}\n",
                b.status.as_str(),
                b.error.as_ref().map(|e| e.message_ko()).unwrap_or_default()
            ));
        }
    }
    out
}

fn render_schools_md(s: &SchoolsSection) -> String {
    let mut out = String::new();
    out.push_str(&format!("\n#### 학교 (반경 {}m)\n\n", s.radius_m));
    out.push_str(&format!(
        "- status: {} · 출처: {}\n",
        s.status.as_str(),
        s.source
    ));
    match s.status {
        SourceStatus::Ok => {
            if s.items.is_empty() {
                out.push_str("- 반경 내 조회된 학교가 없습니다(0곳).\n");
            } else {
                for p in s.items.iter().take(10) {
                    out.push_str(&format!(
                        "- {} ({}) — {} (도보 약 {}분){}\n",
                        md_cell(&p.name),
                        p.level,
                        format_distance(p.distance_m),
                        walk_minutes(p.distance_m),
                        p.road_address
                            .as_ref()
                            .map(|a| format!(" · {}", md_cell(a)))
                            .unwrap_or_default()
                    ));
                }
                if s.items.len() > 10 {
                    out.push_str(&format!("- 외 {}곳(JSON에 전체)\n", s.items.len() - 10));
                }
            }
        }
        _ => {
            out.push_str(&format!(
                "- **{}** — {}\n",
                s.status.as_str(),
                s.error.as_ref().map(|e| e.message_ko()).unwrap_or_default()
            ));
        }
    }
    out.push_str("- 배정 학구가 아니라 반경 내 학교 목록입니다. 배정 학교는 교육지원청·학교알리미에서 확인하세요.\n");
    out
}

// -------------------------------------------------------------- main flow

pub fn analyze(input: &AnalyzeInput, providers: &Providers, today: Date) -> ToolOutput {
    let generated_at = crate::util::date::now_kst_iso();
    let as_of = today.to_iso();

    let geo = providers.geocoder.geocode(&input.address);
    let geo = match geo {
        Ok(g) => g,
        Err(err) => {
            let status = err.section_status();
            let mut md = String::new();
            md.push_str(&format!("# 이사 분석 리포트 — {}\n\n", input.address));
            md.push_str(&format!(
                "- 생성 시각: {generated_at}\n- 조회 기준일: {as_of}\n- 종합 상태: **{}**\n\n",
                status.as_str()
            ));
            md.push_str(&section_heading(2, "주소·위치", status));
            md.push_str(&format!("> {}\n\n", err.message_ko()));
            md.push_str("- 이 주소의 좌표·법정동코드를 확보하지 못해 실거래가·교통·학군 조회를 진행하지 않았습니다.\n");
            md.push_str("- 확인 방법: 도로명 주소와 건물번호를 함께 넣어 다시 시도해 보세요(예: `서울특별시 강서구 공항대로57길 26`).\n\n");
            md.push_str(&format!("## 면책\n\n{DISCLAIMER}\n"));

            let skipped = |name: &str| {
                JsonValue::obj(vec![
                    ("status", JsonValue::Str("failed".to_string())),
                    (
                        "error",
                        JsonValue::Str(format!(
                            "주소 위치를 확인하지 못해 {name}를 조회하지 않았습니다"
                        )),
                    ),
                    ("as_of", JsonValue::Str(as_of.clone())),
                ])
            };
            let structured = JsonValue::obj(vec![
                ("tool", JsonValue::Str("analyze_address".into())),
                ("generated_at", JsonValue::Str(generated_at)),
                ("as_of", JsonValue::Str(as_of.clone())),
                ("status", JsonValue::Str(status.as_str().to_string())),
                (
                    "input",
                    JsonValue::obj(vec![
                        ("address", JsonValue::Str(input.address.clone())),
                        (
                            "housing_type",
                            JsonValue::Str(input.housing.as_str().to_string()),
                        ),
                        (
                            "deal_type",
                            JsonValue::Str(input.deal_type.as_str().to_string()),
                        ),
                    ]),
                ),
                (
                    "location",
                    JsonValue::obj(vec![
                        ("status", JsonValue::Str(status.as_str().to_string())),
                        ("as_of", JsonValue::Str(as_of.clone())),
                        ("error_kind", JsonValue::Str(err.kind().to_string())),
                        ("error", JsonValue::Str(err.message_ko())),
                    ]),
                ),
                ("deals", skipped("실거래가")),
                ("transit", skipped("대중교통")),
                ("schools", skipped("학군")),
                ("disclaimer", JsonValue::Str(DISCLAIMER.into())),
            ]);
            return ToolOutput::ok(md, structured);
        }
    };

    let lawd = geo.lawd_cd.clone().unwrap_or_default();
    let dong_hint = geo.legal_dong.clone().or_else(|| geo.admin_dong.clone());
    let lat = geo.lat;
    let lon = geo.lon;
    let sido = geo.sido.clone();

    // Sections 2-4 run in parallel threads.
    let (deals, subway, bus, schools) = std::thread::scope(|scope| {
        let deals_handle = scope
            .spawn(|| collect_deals(providers, &lawd, dong_hint.as_deref(), input.housing, today));
        let transit_handle = scope.spawn(|| {
            let subway_src = providers.transit.subway_source();
            let bus_src = providers.transit.bus_source();
            let subway_res = providers.transit.nearby_subway(lat, lon, SUBWAY_RADIUS_M);
            let bus_res = providers.transit.nearby_bus(lat, lon, BUS_RADIUS_M);
            let (ss, si, se, ssrc) = outcome(subway_res, subway_src);
            let (bs, bi, be, bsrc) = outcome(bus_res, bus_src);
            (
                SubwaySection {
                    status: ss,
                    source: ssrc,
                    radius_m: SUBWAY_RADIUS_M,
                    items: si,
                    error: se,
                },
                BusSection {
                    status: bs,
                    source: bsrc,
                    radius_m: BUS_RADIUS_M,
                    items: bi,
                    error: be,
                },
            )
        });
        let schools_handle = scope.spawn(|| {
            let src = providers.schools.source();
            let res = providers
                .schools
                .nearby_schools(lat, lon, SCHOOL_RADIUS_M, sido.as_deref());
            let (st, items, err, source) = outcome(res, src);
            SchoolsSection {
                status: st,
                source,
                radius_m: SCHOOL_RADIUS_M,
                items,
                error: err,
            }
        });
        let (subway, bus) = transit_handle.join().unwrap_or_else(|_| {
            let e = AppError::Internal("대중교통 조회 스레드가 비정상 종료했습니다".into());
            (
                SubwaySection {
                    status: SourceStatus::Failed,
                    source: String::new(),
                    radius_m: SUBWAY_RADIUS_M,
                    items: Vec::new(),
                    error: Some(e.clone()),
                },
                BusSection {
                    status: SourceStatus::Failed,
                    source: String::new(),
                    radius_m: BUS_RADIUS_M,
                    items: Vec::new(),
                    error: Some(e),
                },
            )
        });
        let schools = schools_handle.join().unwrap_or_else(|_| SchoolsSection {
            status: SourceStatus::Failed,
            source: String::new(),
            radius_m: SCHOOL_RADIUS_M,
            items: Vec::new(),
            error: Some(AppError::Internal(
                "학군 조회 스레드가 비정상 종료했습니다".into(),
            )),
        });
        let deals = deals_handle
            .join()
            .unwrap_or_else(|_| collect_deals(providers, "", None, input.housing, today));
        (deals, subway, bus, schools)
    });

    let transit_status = subway.status.combine(bus.status);
    let overall = SourceStatus::Ok
        .combine(SourceStatus::Ok)
        .combine(deals.status)
        .combine(transit_status)
        .combine(schools.status);

    // ---- Markdown
    let mut md = String::new();
    md.push_str(&format!("# 이사 분석 리포트 — {}\n\n", input.address));
    md.push_str(&format!("- 생성 시각: {generated_at}\n"));
    md.push_str(&format!("- 조회 기준일: {as_of}\n"));
    md.push_str(&format!(
        "- 주택 유형: {} · 관심 거래: {}\n",
        input.housing.label_ko(),
        input.deal_type.as_str()
    ));
    md.push_str(&format!(
        "- 종합 상태: **{}** — 위치 {}, 실거래가 {}, 대중교통 {}, 학군 {}\n\n",
        overall.as_str(),
        SourceStatus::Ok.as_str(),
        deals.status.as_str(),
        transit_status.as_str(),
        schools.status.as_str()
    ));

    md.push_str(&section_heading(2, "주소·위치", SourceStatus::Ok));
    md.push_str(&source_line(&geo.source, &as_of));
    md.push('\n');
    md.push_str(&format!("- 정제 주소: {}\n", geo.refined_address));
    if let Some(r) = &geo.road_address {
        md.push_str(&format!("- 도로명 주소: {r}\n"));
    }
    if let Some(j) = &geo.jibun_address {
        md.push_str(&format!("- 지번 주소: {j}\n"));
    }
    md.push_str(&format!(
        "- 법정동: {} · 법정동코드: {} · LAWD_CD(시군구): {}\n",
        geo.district_label(),
        geo.legal_dong_code.as_deref().unwrap_or("미확인"),
        geo.lawd_cd.as_deref().unwrap_or("미확인")
    ));
    md.push_str(&format!(
        "- 좌표(WGS84): 위도 {:.6}, 경도 {:.6}\n\n",
        geo.lat, geo.lon
    ));

    md.push_str(&render_deals_md(&deals, 2));
    md.push('\n');

    md.push_str(&section_heading(2, "대중교통", transit_status));
    md.push_str(&source_line(
        &format!("{} / {}", subway.source, bus.source),
        &as_of,
    ));
    md.push('\n');
    md.push_str(&render_subway_md(&subway));
    md.push_str(&render_bus_md(&bus));
    md.push('\n');

    md.push_str(&section_heading(2, "학군", schools.status));
    md.push_str(&source_line(&schools.source, &as_of));
    md.push('\n');
    md.push_str(&render_schools_md(&schools));
    md.push('\n');

    md.push_str(&format!("## 면책\n\n{DISCLAIMER}\n"));

    // ---- Structured JSON
    let location_json = {
        let mut entries: Vec<(String, JsonValue)> = vec![
            ("status".to_string(), JsonValue::Str("ok".to_string())),
            ("as_of".to_string(), JsonValue::Str(as_of.clone())),
        ];
        if let JsonValue::Object(geo_fields) = geocode_to_json(&geo) {
            entries.extend(geo_fields);
        }
        JsonValue::Object(entries)
    };

    let transit_json = JsonValue::obj(vec![
        (
            "status",
            JsonValue::Str(transit_status.as_str().to_string()),
        ),
        ("as_of", JsonValue::Str(as_of.clone())),
        (
            "center",
            JsonValue::obj(vec![
                ("lat", JsonValue::Float(geo.lat)),
                ("lon", JsonValue::Float(geo.lon)),
            ]),
        ),
        ("subway", subway_to_json(&subway, &as_of)),
        ("bus", bus_to_json(&bus, &as_of)),
        (
            "note",
            JsonValue::Str(
                "거리는 직선거리 기준이며 도보 시간은 약 4km/h(67m/분) 가정으로 올림 계산했습니다."
                    .to_string(),
            ),
        ),
    ]);

    let school_json = schools_to_json(&schools, &as_of);

    let structured = JsonValue::obj(vec![
        ("tool", JsonValue::Str("analyze_address".into())),
        ("generated_at", JsonValue::Str(generated_at)),
        ("as_of", JsonValue::Str(as_of.clone())),
        ("status", JsonValue::Str(overall.as_str().to_string())),
        (
            "input",
            JsonValue::obj(vec![
                ("address", JsonValue::Str(input.address.clone())),
                (
                    "housing_type",
                    JsonValue::Str(input.housing.as_str().to_string()),
                ),
                (
                    "deal_type",
                    JsonValue::Str(input.deal_type.as_str().to_string()),
                ),
            ]),
        ),
        ("location", location_json),
        ("deals", deals_to_json(&deals)),
        ("transit", transit_json),
        ("schools", school_json),
        ("disclaimer", JsonValue::Str(DISCLAIMER.into())),
    ]);

    ToolOutput::ok(md, structured)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::mock::{self, MockDeals, MockGeocoder, MockSchools, MockTransit};
    use crate::adapters::Providers;
    use crate::json;

    fn today() -> Date {
        Date::parse_iso("2026-12-31").unwrap()
    }

    fn ok_providers() -> Providers {
        Providers::mocked(
            Box::new(MockGeocoder {
                result: Ok(mock::sample_geocode()),
            }),
            Box::new(MockDeals {
                sales: vec![
                    mock::sale("래미안", "등촌동", 84.5, 800_000_000),
                    mock::sale("래미안", "등촌동", 84.5, 820_000_000),
                    mock::sale("래미안", "등촌동", 59.5, 600_000_000),
                    mock::sale("다른동단지", "화곡동", 84.5, 900_000_000),
                ],
                rents: vec![
                    mock::rent("래미안", "등촌동", 84.5, 500_000_000, 0),
                    mock::rent("래미안", "등촌동", 84.5, 520_000_000, 0),
                    mock::rent("래미안", "등촌동", 84.5, 50_000_000, 1_000_000),
                ],
                error: None,
                fail_months: vec![],
                active_month: Some("202611".to_string()),
            }),
            Box::new(mock::sample_transit()),
            Box::new(mock::sample_schools()),
        )
    }

    fn str_at<'a>(v: &'a JsonValue, path: &[&str]) -> Option<&'a str> {
        let mut cur = v;
        for key in path {
            cur = cur.get(key)?;
        }
        cur.as_str()
    }

    fn int_at(v: &JsonValue, path: &[&str]) -> Option<i64> {
        let mut cur = v;
        for key in path {
            cur = cur.get(key)?;
        }
        match cur {
            JsonValue::Int(i) => Some(*i),
            _ => None,
        }
    }

    #[test]
    fn full_report_is_ok_with_all_sections_and_metadata() {
        let input = AnalyzeInput {
            address: "서울특별시 강서구 공항대로57길 26".to_string(),
            housing: HousingType::Apartment,
            deal_type: DealType::Sale,
        };
        let out = analyze(&input, &ok_providers(), today());
        assert!(!out.is_error);
        let s = &out.structured;
        assert_eq!(str_at(s, &["tool"]), Some("analyze_address"));
        assert_eq!(str_at(s, &["status"]), Some("ok"));
        assert_eq!(str_at(s, &["as_of"]), Some("2026-12-31"));
        assert_eq!(str_at(s, &["location", "status"]), Some("ok"));
        assert_eq!(str_at(s, &["location", "lawd_cd"]), Some("11500"));
        assert_eq!(str_at(s, &["deals", "status"]), Some("ok"));
        assert_eq!(str_at(s, &["deals", "lawd_cd"]), Some("11500"));
        assert_eq!(str_at(s, &["deals", "period", "from"]), Some("202601"));
        assert_eq!(str_at(s, &["deals", "period", "to"]), Some("202612"));
        assert_eq!(
            str_at(s, &["deals", "sale", "scope"]),
            Some("동 단위(법정동 등촌동)")
        );
        assert_eq!(
            s.get("deals").unwrap().get("sale").unwrap().get("count"),
            Some(&JsonValue::Int(3))
        );
        assert_eq!(str_at(s, &["transit", "status"]), Some("ok"));
        assert_eq!(str_at(s, &["transit", "subway", "status"]), Some("ok"));
        assert_eq!(
            str_at(s, &["transit", "subway", "source"]),
            Some("목(mock) 지하철")
        );
        assert_eq!(
            str_at(s, &["transit", "subway", "as_of"]),
            Some("2026-12-31")
        );
        assert_eq!(
            s.get("transit")
                .unwrap()
                .get("subway")
                .unwrap()
                .get("count"),
            Some(&JsonValue::Int(1))
        );
        assert_eq!(str_at(s, &["schools", "status"]), Some("ok"));
        assert_eq!(str_at(s, &["schools", "source"]), Some("목(mock) 학교"));
        assert!(str_at(s, &["disclaimer"]).unwrap().contains("참고 자료"));

        // Markdown has every section with source/as_of/status.
        let md = &out.markdown;
        assert!(md.contains("# 이사 분석 리포트 — 서울특별시 강서구 공항대로57길 26"));
        assert!(md.contains("## 주소·위치 [ok · 정상]"));
        assert!(md.contains("## 실거래가 — 아파트 · 최근 12개월(202601~202612 ) [ok · 정상]"));
        assert!(md.contains("- 출처: 목(mock) 실거래가"));
        assert!(md.contains("## 대중교통 [ok · 정상]"));
        assert!(md.contains("## 학군 [ok · 정상]"));
        assert!(md.contains("등촌역"));
        assert!(md.contains("등촌주공"));
        assert!(md.contains("서울등촌초등학교 (초등학교)"));
        assert!(md.contains("전세가율"));
        assert!(md.contains("63.7%"));
        assert!(md.contains("동 단위(법정동 등촌동) 전세 중위보증금(2건)"));
        assert!(md.contains("## 면책"));
        // District summary includes the 화곡동 sale (not in dong scope).
        assert!(md.contains("시군구 전체 요약"));
        assert!(md.contains("매매 4건"));
    }

    #[test]
    fn unconfigured_keys_yield_honest_failed_report_with_guidance() {
        let input = AnalyzeInput {
            address: "서울특별시 강서구 공항대로57길 26".to_string(),
            housing: HousingType::Apartment,
            deal_type: DealType::Sale,
        };
        let out = analyze(&input, &mock::unconfigured_providers(), today());
        let s = &out.structured;
        assert_eq!(str_at(s, &["status"]), Some("unconfigured"));
        assert_eq!(str_at(s, &["location", "status"]), Some("unconfigured"));
        assert_eq!(str_at(s, &["location", "error_kind"]), Some("unconfigured"));
        let err = str_at(s, &["location", "error"]).unwrap();
        assert!(err.contains("조회하지 못함"));
        assert!(err.contains("VWORLD_API_KEY"));
        assert!(err.contains("https://www.vworld.kr"));
        assert_eq!(str_at(s, &["deals", "status"]), Some("failed"));
        assert!(str_at(s, &["deals", "error"])
            .unwrap()
            .contains("주소 위치를 확인하지 못해"));
        assert_eq!(str_at(s, &["transit", "status"]), Some("failed"));
        assert_eq!(str_at(s, &["schools", "status"]), Some("failed"));
        // Never claims "no data" when nothing was queried.
        assert!(out.markdown.contains("조회하지 못함"));
        assert!(out.markdown.contains("VWORLD_API_KEY"));
        assert!(!out.markdown.contains("조회된 매매 거래가 없습니다"));
        assert!(out.markdown.contains("## 면책"));
    }

    #[test]
    fn partial_failures_keep_the_other_sections() {
        let providers = Providers::mocked(
            Box::new(MockGeocoder {
                result: Ok(mock::sample_geocode()),
            }),
            Box::new(MockDeals {
                sales: vec![
                    mock::sale("래미안", "등촌동", 84.5, 800_000_000),
                    mock::sale("래미안", "등촌동", 84.5, 820_000_000),
                    mock::sale("래미안", "등촌동", 59.5, 600_000_000),
                ],
                rents: vec![mock::rent("래미안", "등촌동", 84.5, 500_000_000, 0)],
                error: None,
                fail_months: vec!["202603".to_string()],
                active_month: Some("202611".to_string()),
            }),
            Box::new(MockTransit {
                subway: Err(AppError::unconfigured(
                    "지하철역 조회(Kakao 로컬)",
                    "KAKAO_REST_API_KEY",
                    "https://developers.kakao.com/docs/ko/local/dev-guide",
                )),
                bus: Ok(vec![TransitPlace {
                    name: "등촌주공".to_string(),
                    distance_m: 85.0,
                    kind: "버스정류장".to_string(),
                    road_address: None,
                    stop_no: Some("12345".to_string()),
                    id: None,
                    place_url: None,
                    x: None,
                    y: None,
                }]),
            }),
            Box::new(MockSchools {
                result: Err(AppError::Network("timeout".to_string())),
            }),
        );
        let input = AnalyzeInput {
            address: "서울특별시 강서구 공항대로57길 26".to_string(),
            housing: HousingType::Apartment,
            deal_type: DealType::Sale,
        };
        let out = analyze(&input, &providers, today());
        let s = &out.structured;
        assert_eq!(str_at(s, &["status"]), Some("partial"));
        assert_eq!(str_at(s, &["deals", "status"]), Some("partial"));
        assert_eq!(int_at(s, &["deals", "period", "calls_failed"]), Some(2)); // 매매+전월세 that month
        assert_eq!(str_at(s, &["transit", "status"]), Some("partial"));
        assert_eq!(
            str_at(s, &["transit", "subway", "status"]),
            Some("unconfigured")
        );
        assert!(str_at(s, &["transit", "subway", "error"])
            .unwrap()
            .contains("KAKAO_REST_API_KEY"));
        assert_eq!(str_at(s, &["transit", "bus", "status"]), Some("ok"));
        assert_eq!(str_at(s, &["schools", "status"]), Some("failed"));
        assert!(str_at(s, &["schools", "error"])
            .unwrap()
            .contains("timeout"));
        assert!(out.markdown.contains("일부 조회 실패"));
        assert!(out.markdown.contains("202603 매매"));
        assert!(out
            .markdown
            .contains("**unconfigured** — 조회하지 못함 — 지하철역 조회"));
        // The rest of the report is still filled in.
        assert!(out.markdown.contains("등촌주공"));
        assert!(out.markdown.contains("매매 — 동 단위(법정동 등촌동)"));
    }

    #[test]
    fn zero_trades_is_ok_no_data_not_an_error() {
        let providers = Providers::mocked(
            Box::new(MockGeocoder {
                result: Ok(mock::sample_geocode()),
            }),
            Box::new(MockDeals {
                sales: vec![],
                rents: vec![],
                error: None,
                fail_months: vec![],
                active_month: Some("202611".to_string()),
            }),
            Box::new(mock::sample_transit()),
            Box::new(mock::sample_schools()),
        );
        let input = AnalyzeInput {
            address: "서울특별시 강서구 공항대로57길 26".to_string(),
            housing: HousingType::Apartment,
            deal_type: DealType::Sale,
        };
        let out = analyze(&input, &providers, today());
        let s = &out.structured;
        assert_eq!(str_at(s, &["deals", "status"]), Some("ok"));
        assert_eq!(
            s.get("deals").unwrap().get("sale").unwrap().get("count"),
            Some(&JsonValue::Int(0))
        );
        assert_eq!(
            s.get("deals").unwrap().get("jeonse_ratio_pct"),
            Some(&JsonValue::Null)
        );
        assert_eq!(str_at(s, &["status"]), Some("ok"));
        assert!(out.markdown.contains("조회된 매매 거래가 없습니다"));
        assert!(out.markdown.contains("계산하지 못했습니다"));
    }

    #[test]
    fn dong_scope_falls_back_to_district_when_too_few_dong_trades() {
        let providers = Providers::mocked(
            Box::new(MockGeocoder {
                result: Ok(mock::sample_geocode()),
            }),
            Box::new(MockDeals {
                sales: vec![
                    mock::sale("A", "등촌동", 84.5, 800_000_000),
                    mock::sale("B", "화곡동", 84.5, 900_000_000),
                    mock::sale("C", "화곡동", 84.5, 950_000_000),
                    mock::sale("D", "화곡동", 84.5, 1_000_000_000),
                ],
                rents: vec![
                    mock::rent("B", "화곡동", 84.5, 600_000_000, 0),
                    mock::rent("C", "화곡동", 84.5, 620_000_000, 0),
                    mock::rent("D", "화곡동", 84.5, 640_000_000, 0),
                ],
                error: None,
                fail_months: vec![],
                active_month: Some("202611".to_string()),
            }),
            Box::new(mock::sample_transit()),
            Box::new(mock::sample_schools()),
        );
        let input = AnalyzeInput {
            address: "서울특별시 강서구 공항대로57길 26".to_string(),
            housing: HousingType::Apartment,
            deal_type: DealType::Sale,
        };
        let out = analyze(&input, &providers, today());
        let s = &out.structured;
        assert_eq!(str_at(s, &["deals", "sale", "scope"]), Some("시군구 전체"));
        assert_eq!(
            s.get("deals").unwrap().get("sale").unwrap().get("count"),
            Some(&JsonValue::Int(4))
        );
        assert_eq!(str_at(s, &["deals", "rent", "scope"]), Some("시군구 전체"));
        assert_eq!(
            s.get("deals").unwrap().get("jeonse_ratio_pct"),
            Some(&JsonValue::Float(67.0))
        );
        // dong_summary still reports the dong's own single trade.
        assert_eq!(
            s.get("deals")
                .unwrap()
                .get("dong_summary")
                .unwrap()
                .get("sale")
                .unwrap()
                .get("count"),
            Some(&JsonValue::Int(1))
        );
    }

    #[test]
    fn deals_unconfigured_after_geocode_is_reported_separately() {
        let providers = Providers::mocked(
            Box::new(MockGeocoder {
                result: Ok(mock::sample_geocode()),
            }),
            Box::new(mock::MockDeals {
                sales: vec![],
                rents: vec![],
                error: Some(AppError::unconfigured(
                    "국토교통부 실거래가(공공데이터포털)",
                    "DATA_GO_KR_API_KEY",
                    "https://www.data.go.kr",
                )),
                fail_months: vec![],
                active_month: Some("202611".to_string()),
            }),
            Box::new(mock::sample_transit()),
            Box::new(MockSchools { result: Ok(vec![]) }),
        );
        let input = AnalyzeInput {
            address: "서울특별시 강서구 공항대로57길 26".to_string(),
            housing: HousingType::Villa,
            deal_type: DealType::Jeonse,
        };
        let out = analyze(&input, &providers, today());
        let s = &out.structured;
        // A fatal key error stops after the first failed call and is not retried 24 times.
        assert_eq!(str_at(s, &["deals", "status"]), Some("unconfigured"));
        assert_eq!(int_at(s, &["deals", "period", "calls_failed"]), Some(1));
        assert!(str_at(s, &["deals", "error"])
            .unwrap()
            .contains("DATA_GO_KR_API_KEY"));
        assert_eq!(str_at(s, &["status"]), Some("partial"));
        assert!(out.markdown.contains("DATA_GO_KR_API_KEY"));
        assert!(out.markdown.contains("공공데이터포털(data.go.kr)"));
        // Empty school list is ok, not an error.
        assert_eq!(str_at(s, &["schools", "status"]), Some("ok"));
        assert!(out.markdown.contains("반경 내 조회된 학교가 없습니다"));
    }

    #[test]
    fn parse_args_validates_inputs() {
        let args = json::parse(r#"{"address":" 서울 강서구 "}"#).unwrap();
        let input = parse_args(&args).unwrap();
        assert_eq!(input.address, "서울 강서구");
        assert_eq!(input.housing, HousingType::Apartment);
        assert_eq!(input.deal_type, DealType::Sale);

        let args =
            json::parse(r#"{"address":"x","housing_type":"빌라","deal_type":"월세"}"#).unwrap();
        let input = parse_args(&args).unwrap();
        assert_eq!(input.housing, HousingType::Villa);
        assert_eq!(input.deal_type, DealType::Wolse);

        let args = json::parse(r#"{"address":"x","housing_type":"주택"}"#).unwrap();
        let err = parse_args(&args).unwrap_err();
        assert_eq!(err.kind(), "invalid_argument");
        assert!(err.message_ko().contains("아파트·빌라·오피스텔"));

        let args = json::parse(r#"{"address":"x","deal_type":"반전세"}"#).unwrap();
        assert!(parse_args(&args)
            .unwrap_err()
            .message_ko()
            .contains("매매·전세·월세"));

        let args = json::parse(r#"{}"#).unwrap();
        assert!(parse_args(&args)
            .unwrap_err()
            .message_ko()
            .contains("address"));
    }
}
