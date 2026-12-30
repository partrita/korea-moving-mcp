//! `check_lease_risk` — 전세가율과 위험 신호 점검 (등기부등본은 조회하지 않음).

use crate::adapters::{HousingType, Providers};
use crate::error::{AppError, SourceStatus};
use crate::json::JsonValue;
use crate::report::{
    format_won, format_won_exact, geocode_to_json, opt_i64_json, opt_str_json, section_heading,
    source_line, status_to_str,
};
use crate::tools::analyze_address::{collect_deals, DealsSection};
use crate::tools::{arg_i64, arg_string, require_arg_i64, require_arg_string, ToolOutput};
use crate::util::date::Date;

pub const DISCLAIMER: &str = "이 리포트는 공개 실거래가 통계에 기반한 참고용 자료이며 법률·재정 판단을 대체하지 않습니다. 등기부등본 등 공적 장부는 조회하지 않았습니다. 계약 전 등기부등본·선순위 임차인·세금 체납 여부를 직접 확인하고 필요하면 전문가의 도움을 받으세요.";

#[derive(Debug, Clone, PartialEq)]
pub struct LeaseRiskInput {
    pub address: String,
    pub deposit_won: i64,
    pub prior_claims_won: Option<i64>,
    pub housing: HousingType,
}

pub fn parse_args(args: &JsonValue) -> Result<LeaseRiskInput, AppError> {
    let address = require_arg_string(args, "address")?;
    let deposit = require_arg_i64(args, "deposit")?;
    if deposit <= 0 {
        return Err(AppError::InvalidArgument(format!(
            "'deposit'은 0보다 큰 원 단위 정수여야 합니다(받은 값: {deposit})"
        )));
    }
    if deposit > 10_000_000_000_000 {
        return Err(AppError::InvalidArgument(format!(
            "'deposit' 값이 너무 큽니다({deposit}원). 원 단위로 입력했는지 확인하세요(예: 2억 5천만원 → 250000000)"
        )));
    }
    let prior = match arg_i64(args, "prior_claims")? {
        None => None,
        Some(v) if v < 0 => {
            return Err(AppError::InvalidArgument(
                "'prior_claims'는 0 이상의 원 단위 정수여야 합니다".to_string(),
            ))
        }
        Some(v) => Some(v),
    };
    let housing = match arg_string(args, "housing_type")? {
        None => HousingType::Apartment,
        Some(s) if s.is_empty() => HousingType::Apartment,
        Some(s) => HousingType::parse(&s).ok_or_else(|| {
            AppError::InvalidArgument(format!(
                "'housing_type'은 아파트·빌라·오피스텔 중 하나여야 합니다(받은 값: '{s}')"
            ))
        })?,
    };
    Ok(LeaseRiskInput {
        address,
        deposit_won: deposit,
        prior_claims_won: prior,
        housing,
    })
}

pub fn run(args: &JsonValue, providers: &Providers) -> Result<ToolOutput, AppError> {
    let input = parse_args(args)?;
    let today = crate::util::date::today_kst();
    Ok(assess(&input, providers, today))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    pub id: &'static str,
    pub severity: &'static str,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DirectCheck {
    pub item: &'static str,
    pub detail: &'static str,
    pub how: &'static str,
    pub url: Option<&'static str>,
}

pub fn direct_checks() -> Vec<DirectCheck> {
    vec![
        DirectCheck {
            item: "등기부등본 열람(근저당·가압류·신탁)",
            detail: "을구의 근저당권·가압류·압류, 갑구의 소유자 변동과 신탁등기 여부를 확인합니다.",
            how: "대법원 인터넷등기소에서 열람·발급하거나 주민센터에서 발급",
            url: Some("https://www.iros.go.kr"),
        },
        DirectCheck {
            item: "임대인과 등기부 소유자 일치",
            detail: "계약서의 임대인 성명·주민번호가 등기부등본 갑구 소유권자와 같은지 대조합니다. 대리인이라면 위임장과 인감증명서를 확인합니다.",
            how: "등기부등본과 신분증·계약서 대조",
            url: None,
        },
        DirectCheck {
            item: "선순위 임차인 보증금",
            detail: "전입세대 열람 또는 확정일자부 열람으로 먼저 들어온 임차인의 보증금을 확인해 선순위 채권액에 반영합니다.",
            how: "주민센터 방문 또는 정부24 전입세대 열람 신청",
            url: Some("https://www.gov.kr"),
        },
        DirectCheck {
            item: "미납 국세·지방세",
            detail: "임대인의 국세·지방세 체납이 있으면 경매 시 배당에서 세금이 보증금보다 우선할 수 있습니다.",
            how: "국세청 홈택스 세금미납 확인, 지방세 세목별 과세증명서 확인(임대인 동의 필요)",
            url: Some("https://www.hometax.go.kr"),
        },
        DirectCheck {
            item: "보증금 반환보증 가입 가능 여부",
            detail: "HUG·HF·SGI 서울보증의 전세보증금 반환보증 가입 조건(전세가율·주택가격 상한 등)을 확인합니다.",
            how: "HUG·HF·SGI 홈페이지 또는 제휴 은행",
            url: Some("https://www.khug.or.kr"),
        },
        DirectCheck {
            item: "잔금일 확정일자 + 전입신고",
            detail: "인도(잔금)·전입신고·확정일자를 갖추면 대항력과 우선변제권이 생깁니다. 확정일자는 잔금일 이후 계약서를 가지고 주민센터 또는 인터넷등기소에서 받습니다.",
            how: "주민센터 방문 또는 대법원 인터넷등기소(임대차 신고 시 자동 부여)",
            url: Some("https://www.iros.go.kr"),
        },
        DirectCheck {
            item: "계약서 특약 기재",
            detail: "'잔금일까지 근저당 말소', '선순위 채권 없는 상태로 인도', '임대인의 채무불이행 시 계약 해제' 등 조건을 특약으로 남깁니다.",
            how: "계약서 특약란에 명시하고 양쪽 서명·날인",
            url: None,
        },
    ]
}

fn severity_label(sev: &str) -> &'static str {
    match sev {
        "high" => "높음",
        "medium" => "주의",
        "low" => "낮음",
        _ => "참고",
    }
}

pub fn assess(input: &LeaseRiskInput, providers: &Providers, today: Date) -> ToolOutput {
    let generated_at = crate::util::date::now_kst_iso();
    let as_of = today.to_iso();
    let checks = direct_checks();

    let geo_res = providers.geocoder.geocode(&input.address);
    let mut signals: Vec<Signal> = Vec::new();
    let location_json: Option<JsonValue>;
    let mut deals_opt: Option<DealsSection> = None;
    let status: SourceStatus;

    match &geo_res {
        Ok(geo) => {
            let mut entries: Vec<(String, JsonValue)> = vec![
                ("status".to_string(), JsonValue::Str("ok".to_string())),
                ("as_of".to_string(), JsonValue::Str(as_of.clone())),
            ];
            if let JsonValue::Object(fields) = geocode_to_json(geo) {
                entries.extend(fields);
            }
            location_json = Some(JsonValue::Object(entries));
            let lawd = geo.lawd_cd.clone().unwrap_or_default();
            let dong_hint = geo.legal_dong.clone().or_else(|| geo.admin_dong.clone());
            let deals = collect_deals(providers, &lawd, dong_hint.as_deref(), input.housing, today);
            status = deals.status;
            deals_opt = Some(deals);
        }
        Err(e) => {
            status = SourceStatus::Failed;
            location_json = Some(JsonValue::obj(vec![
                (
                    "status",
                    JsonValue::Str(e.section_status().as_str().to_string()),
                ),
                ("as_of", JsonValue::Str(as_of.clone())),
                ("error_kind", JsonValue::Str(e.kind().to_string())),
                ("error", JsonValue::Str(e.message_ko())),
            ]));
            signals.push(Signal {
                id: "address_failed",
                severity: "high",
                title: "주소를 확인하지 못해 시세를 조회하지 못했습니다".to_string(),
                detail: e.message_ko(),
            });
        }
    }

    let deals = deals_opt.as_ref();
    let market = deals.and_then(|d| d.sale.as_ref());
    let market_price = market.map(|s| s.median_won);
    let market_count = market.map(|s| s.count).unwrap_or(0);
    let market_scope = deals
        .map(|d| d.sale_scope.clone())
        .unwrap_or_else(|| "시군구 전체".to_string());
    let basis = match (deals, market) {
        (Some(d), Some(s)) => Some(format!(
            "{} 매매 중위가격 {} ({}건, 최근 {}개월 {}~{} 실거래 기준일 {})",
            d.sale_scope,
            format_won(s.median_won),
            s.count,
            d.months,
            d.period_from,
            d.period_to,
            as_of
        )),
        _ => None,
    };

    let mut jeonse_ratio_pct: Option<f64> = None;
    if let Some(mp) = market_price {
        if mp > 0 {
            let ratio = ((input.deposit_won as f64 / mp as f64) * 100.0 * 10.0).round() / 10.0;
            jeonse_ratio_pct = Some(ratio);
            let (severity, verdict) = if ratio >= 100.0 {
                ("high", "보증금이 최근 매매 중위가격 이상입니다. 경매로 넘어가면 보증금 전액 회수가 어려울 수 있습니다.")
            } else if ratio >= 90.0 {
                (
                    "high",
                    "전세가율이 90% 이상입니다. 시세가 조금만 하락해도 깡통전세가 될 수 있습니다.",
                )
            } else if ratio >= 80.0 {
                ("medium", "전세가율이 80% 이상입니다. 시세 하락 위험과 선순위 채권 유무를 신중히 확인하세요.")
            } else {
                (
                    "low",
                    "전세가율이 80% 미만입니다. 다만 시세는 거래 표본에 따라 달라질 수 있습니다.",
                )
            };
            signals.push(Signal {
                id: "jeonse_ratio",
                severity,
                title: format!("전세가율 {ratio:.1}%"),
                detail: format!(
                    "보증금 {} ÷ {} = {:.1}%. {}",
                    format_won(input.deposit_won),
                    basis.clone().unwrap_or_default(),
                    ratio,
                    verdict
                ),
            });
        }
    }

    if let Some(d) = deals {
        if d.status == SourceStatus::Failed {
            signals.push(Signal {
                id: "market_data_failed",
                severity: "high",
                title: "시세 데이터를 조회하지 못했습니다".to_string(),
                detail: d
                    .first_error
                    .as_ref()
                    .map(|e| e.message_ko())
                    .unwrap_or_else(|| "실거래가 조회에 실패했습니다.".to_string()),
            });
        } else if d.status == SourceStatus::Partial {
            signals.push(Signal {
                id: "market_data_partial",
                severity: "medium",
                title: "시세 데이터 일부를 조회하지 못했습니다".to_string(),
                detail: format!(
                    "{}건의 월별 조회 중 {}건이 실패했습니다. 중위가격이 일부 거래만 반영했을 수 있습니다.",
                    d.months * 2,
                    d.calls_failed
                ),
            });
        }
        if market_price.is_some() && market_count < 5 {
            signals.push(Signal {
                id: "thin_sample",
                severity: "medium",
                title: format!("거래 표본이 적습니다({market_count}건)"),
                detail: "최근 12개월 매매 거래가 5건 미만이라 중위가격의 신뢰도가 낮습니다. 인근 단지 시세와 함께 보세요."
                    .to_string(),
            });
        }
        if market_price.is_none() && d.status != SourceStatus::Failed && geo_res.is_ok() {
            signals.push(Signal {
                id: "no_market_price",
                severity: "high",
                title: "최근 12개월 매매 거래가 없어 전세가율을 계산하지 못했습니다".to_string(),
                detail: "해당 시군구·법정동에 공개된 매매 거래가 없습니다. 인근 지역 시세나 감정가를 직접 확인하세요."
                    .to_string(),
            });
        }
    }

    let mut total_claims: Option<i64> = None;
    let mut remaining: Option<i64> = None;
    if let Some(prior) = input.prior_claims_won {
        let total = input.deposit_won.saturating_add(prior);
        total_claims = Some(total);
        if let Some(mp) = market_price {
            let cover = ((total as f64 / mp as f64) * 100.0 * 10.0).round() / 10.0;
            remaining = Some(mp.saturating_sub(total));
            if total > mp {
                signals.push(Signal {
                    id: "negative_equity",
                    severity: "high",
                    title: format!("깡통 가능성: 보증금+선순위 채권이 시세의 {cover:.1}%"),
                    detail: format!(
                        "보증금 {} + 선순위 채권 {} = {}이(가) 추정 시세 {}을(를) 넘습니다. 경매 배당에서 보증금 전액을 회수하지 못할 수 있습니다.",
                        format_won(input.deposit_won),
                        format_won(prior),
                        format_won(total),
                        format_won(mp)
                    ),
                });
            } else if cover >= 90.0 {
                signals.push(Signal {
                    id: "senior_claims_high",
                    severity: "medium",
                    title: format!("선순위 포함 총 채권이 시세의 {cover:.1}%"),
                    detail: format!(
                        "보증금 {} + 선순위 채권 {} = {} (추정 시세 대비 {:.1}%, 여유 {}). 시세 하락 시 위험이 커집니다.",
                        format_won(input.deposit_won),
                        format_won(prior),
                        format_won(total),
                        cover,
                        format_won(mp.saturating_sub(total))
                    ),
                });
            } else {
                signals.push(Signal {
                    id: "senior_claims_ok",
                    severity: "low",
                    title: format!("선순위 포함 총 채권이 시세의 {cover:.1}%"),
                    detail: format!(
                        "보증금 {} + 선순위 채권 {} = {} (추정 시세 {}). 다만 입력하신 선순위 채권액이 실제와 같은지 등기부등본으로 확인하세요.",
                        format_won(input.deposit_won),
                        format_won(prior),
                        format_won(total),
                        format_won(mp)
                    ),
                });
            }
        } else {
            signals.push(Signal {
                id: "senior_claims_no_market",
                severity: "medium",
                title: "선순위 채권 대비 여유를 계산하지 못했습니다".to_string(),
                detail:
                    "시세(매매 중위가격)를 확보하지 못해 보증금+선순위 채권과 비교하지 못했습니다."
                        .to_string(),
            });
        }
    }

    signals.push(Signal {
        id: "registry_not_checked",
        severity: "info",
        title: "등기부등본은 조회하지 않았습니다".to_string(),
        detail: "근저당권·가압류·신탁등기, 실제 소유자, 선순위 임차인은 공개 API로 확인할 수 없어 직접 확인해야 합니다. 아래 '직접 확인 항목'을 참고하세요."
            .to_string(),
    });

    let risk_level = match (market_price, total_claims) {
        (Some(mp), Some(total)) if total > mp => "매우 높음".to_string(),
        _ => level_from_ratio(jeonse_ratio_pct),
    };

    // ---- Markdown
    let mut md = String::new();
    md.push_str(&format!("# 전세 위험 점검 — {}\n\n", input.address));
    md.push_str(&format!(
        "- 생성 시각: {generated_at} · 조회 기준일: {as_of}\n"
    ));
    md.push_str(&format!(
        "- 종합 상태: **{}** · 위험 수준: **{risk_level}**\n\n",
        status.as_str()
    ));

    md.push_str(&section_heading(2, "입력", SourceStatus::Ok));
    md.push_str(&format!("- 주소: {}\n", input.address));
    md.push_str(&format!(
        "- 보증금: {} ({})\n",
        format_won(input.deposit_won),
        format_won_exact(input.deposit_won)
    ));
    md.push_str(&format!(
        "- 선순위 채권액(사용자 입력): {}\n",
        match input.prior_claims_won {
            Some(v) => format!("{} ({})", format_won(v), format_won_exact(v)),
            None => "입력되지 않음".to_string(),
        }
    ));
    md.push_str(&format!("- 주택 유형: {}\n\n", input.housing.label_ko()));

    md.push_str(&section_heading(
        2,
        "전세가율 계산",
        if market_price.is_some() {
            SourceStatus::Ok
        } else {
            status
        },
    ));
    match (jeonse_ratio_pct, &basis) {
        (Some(r), Some(b)) => {
            md.push_str(&source_line(
                deals
                    .map(|d| d.source.as_str())
                    .unwrap_or("국토교통부 실거래가(공공데이터포털)"),
                &as_of,
            ));
            md.push('\n');
            md.push_str(&format!(
                "- 추정 시세(매매 중위가격): {} ({})\n",
                format_won(market_price.unwrap_or(0)),
                format_won_exact(market_price.unwrap_or(0))
            ));
            md.push_str(&format!("- 근거: {b}\n"));
            md.push_str(&format!(
                "- **전세가율: {r:.1}%** = 보증금 {} ÷ 추정 시세 {}\n",
                format_won(input.deposit_won),
                format_won(market_price.unwrap_or(0))
            ));
            if let (Some(total), Some(rem)) = (total_claims, remaining) {
                md.push_str(&format!(
                    "- 보증금+선순위 채권: {} ({}) · 추정 시세에서 남는 금액: {}\n",
                    format_won(total),
                    format_won_exact(total),
                    format_won(rem)
                ));
            }
        }
        _ => {
            md.push_str("\n> **전세가율을 계산하지 못했습니다(조회하지 못함).**\n");
            if let Some(d) = deals {
                if let Some(e) = &d.first_error {
                    md.push_str(&format!("> - 사유: {}\n", e.message_ko()));
                } else {
                    md.push_str("> - 사유: 최근 12개월 매매 거래가 조회되지 않았습니다.\n");
                }
            } else if let Err(e) = &geo_res {
                md.push_str(&format!("> - 사유: {}\n", e.message_ko()));
            }
        }
    }
    md.push('\n');

    md.push_str(&section_heading(2, "위험 신호", SourceStatus::Ok));
    for s in &signals {
        md.push_str(&format!(
            "- **[{}] {}** — {}\n",
            severity_label(s.severity),
            s.title,
            s.detail
        ));
    }
    md.push('\n');

    md.push_str(&section_heading(
        2,
        "직접 확인 항목 (등기부등본·공적 장부는 조회하지 않음)",
        SourceStatus::Ok,
    ));
    md.push_str("| 항목 | 확인 내용 | 방법 |\n|---|---|---|\n");
    for c in &checks {
        md.push_str(&format!(
            "| {} | {} | {}{} |\n",
            c.item,
            c.detail,
            c.how,
            c.url.map(|u| format!(" · {u}")).unwrap_or_default()
        ));
    }
    md.push('\n');
    md.push_str(&format!("## 면책\n\n{DISCLAIMER}\n"));

    // ---- Structured JSON
    let signals_json: Vec<JsonValue> = signals
        .iter()
        .map(|s| {
            JsonValue::obj(vec![
                ("id", JsonValue::Str(s.id.to_string())),
                ("severity", JsonValue::Str(s.severity.to_string())),
                ("title", JsonValue::Str(s.title.clone())),
                ("detail", JsonValue::Str(s.detail.clone())),
            ])
        })
        .collect();
    let checks_json: Vec<JsonValue> = checks
        .iter()
        .map(|c| {
            JsonValue::obj(vec![
                ("item", JsonValue::Str(c.item.to_string())),
                ("detail", JsonValue::Str(c.detail.to_string())),
                ("how", JsonValue::Str(c.how.to_string())),
                ("url", opt_str_json(&c.url.map(|u| u.to_string()))),
            ])
        })
        .collect();

    let structured = JsonValue::obj(vec![
        ("tool", JsonValue::Str("check_lease_risk".into())),
        ("generated_at", JsonValue::Str(generated_at)),
        ("as_of", JsonValue::Str(as_of.clone())),
        ("status", JsonValue::Str(status_to_str(status).to_string())),
        (
            "input",
            JsonValue::obj(vec![
                ("address", JsonValue::Str(input.address.clone())),
                ("deposit_won", JsonValue::Int(input.deposit_won)),
                ("prior_claims_won", opt_i64_json(input.prior_claims_won)),
                (
                    "housing_type",
                    JsonValue::Str(input.housing.as_str().to_string()),
                ),
            ]),
        ),
        ("location", location_json.unwrap_or(JsonValue::Null)),
        (
            "deals",
            match deals {
                Some(d) => crate::tools::analyze_address::deals_to_json(d),
                None => JsonValue::Null,
            },
        ),
        ("deposit_won", JsonValue::Int(input.deposit_won)),
        ("market_price_won", opt_i64_json(market_price)),
        ("market_price_scope", JsonValue::Str(market_scope)),
        ("market_price_count", JsonValue::Int(market_count as i64)),
        ("market_price_basis", opt_str_json(&basis)),
        (
            "jeonse_ratio_pct",
            match jeonse_ratio_pct {
                Some(r) => JsonValue::Float(r),
                None => JsonValue::Null,
            },
        ),
        ("prior_claims_won", opt_i64_json(input.prior_claims_won)),
        ("total_senior_claims_won", opt_i64_json(total_claims)),
        ("estimated_remaining_won", opt_i64_json(remaining)),
        ("risk_level", JsonValue::Str(risk_level)),
        ("signals", JsonValue::Array(signals_json)),
        ("direct_checks", JsonValue::Array(checks_json)),
        ("registry_checked", JsonValue::Bool(false)),
        ("disclaimer", JsonValue::Str(DISCLAIMER.into())),
    ]);

    ToolOutput::ok(md, structured)
}

fn level_from_ratio(ratio: Option<f64>) -> String {
    match ratio {
        None => "판단 불가(시세 없음)".to_string(),
        Some(r) if r >= 100.0 => "매우 높음".to_string(),
        Some(r) if r >= 90.0 => "높음".to_string(),
        Some(r) if r >= 80.0 => "주의".to_string(),
        Some(_) => "상대적으로 낮음".to_string(),
    }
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

    fn providers_with(
        sales: Vec<crate::adapters::RawDeal>,
        rents: Vec<crate::adapters::RawDeal>,
    ) -> Providers {
        Providers::mocked(
            Box::new(MockGeocoder {
                result: Ok(mock::sample_geocode()),
            }),
            Box::new(MockDeals {
                sales,
                rents,
                error: None,
                fail_months: vec![],
                active_month: Some("202611".to_string()),
            }),
            Box::new(mock::sample_transit()),
            Box::new(mock::sample_schools()),
        )
    }

    fn sample_sales() -> Vec<crate::adapters::RawDeal> {
        vec![
            mock::sale("A", "등촌동", 84.5, 780_000_000),
            mock::sale("A", "등촌동", 84.5, 800_000_000),
            mock::sale("A", "등촌동", 84.5, 820_000_000),
            mock::sale("A", "등촌동", 59.5, 600_000_000),
            mock::sale("A", "등촌동", 84.5, 800_000_000),
        ]
    }

    fn str_at<'a>(v: &'a JsonValue, path: &[&str]) -> Option<&'a str> {
        let mut cur = v;
        for key in path {
            cur = cur.get(key)?;
        }
        cur.as_str()
    }

    fn signals_contain(v: &JsonValue, id: &str) -> bool {
        v.get("signals")
            .and_then(|s| s.as_array())
            .map(|arr| {
                arr.iter()
                    .any(|s| s.get("id").and_then(|x| x.as_str()) == Some(id))
            })
            .unwrap_or(false)
    }

    fn input(deposit: i64, prior: Option<i64>) -> LeaseRiskInput {
        LeaseRiskInput {
            address: "서울특별시 강서구 공항대로57길 26".to_string(),
            deposit_won: deposit,
            prior_claims_won: prior,
            housing: HousingType::Apartment,
        }
    }

    #[test]
    fn low_ratio_case_computes_from_dong_median() {
        let out = assess(
            &input(250_000_000, None),
            &providers_with(sample_sales(), vec![]),
            today(),
        );
        let s = &out.structured;
        assert_eq!(str_at(s, &["status"]), Some("ok"));
        assert_eq!(str_at(s, &["tool"]), Some("check_lease_risk"));
        assert_eq!(
            str_at(s, &["market_price_scope"]),
            Some("동 단위(법정동 등촌동)")
        );
        assert_eq!(
            s.get("market_price_won"),
            Some(&JsonValue::Int(800_000_000))
        );
        assert_eq!(s.get("market_price_count"), Some(&JsonValue::Int(5)));
        assert_eq!(s.get("jeonse_ratio_pct"), Some(&JsonValue::Float(31.3)));
        assert_eq!(str_at(s, &["risk_level"]), Some("상대적으로 낮음"));
        assert!(signals_contain(s, "jeonse_ratio"));
        assert!(signals_contain(s, "registry_not_checked"));
        assert_eq!(s.get("registry_checked"), Some(&JsonValue::Bool(false)));
        assert!(str_at(s, &["disclaimer"])
            .unwrap()
            .contains("법률·재정 판단을 대체하지 않습니다"));
        assert!(str_at(s, &["disclaimer"])
            .unwrap()
            .contains("등기부등본 등 공적 장부는 조회하지 않았습니다"));
        let checks = s.get("direct_checks").unwrap().as_array().unwrap();
        assert!(checks.len() >= 5);
        assert!(checks.iter().any(|c| c
            .get("item")
            .and_then(|x| x.as_str())
            .unwrap()
            .contains("등기부등본")));

        let md = &out.markdown;
        assert!(md.contains("전세가율: 31.3%"));
        assert!(md.contains("등기부등본은 조회하지 않았습니다"));
        assert!(md.contains("직접 확인 항목"));
        assert!(md.contains("## 면책"));
        assert!(md.contains("법률·재정 판단을 대체하지 않습니다"));
        assert!(md.contains("대법원 인터넷등기소"));
    }

    #[test]
    fn ratio_thresholds_raise_risk_levels() {
        let providers = providers_with(sample_sales(), vec![]);
        let out = assess(&input(640_000_000, None), &providers, today()); // 80.0%
        assert_eq!(str_at(&out.structured, &["risk_level"]), Some("주의"));
        assert_eq!(
            out.structured.get("jeonse_ratio_pct"),
            Some(&JsonValue::Float(80.0))
        );
        assert!(out.markdown.contains("[주의] 전세가율 80.0%"));

        let out = assess(&input(720_000_000, None), &providers, today()); // 90.0%
        assert_eq!(str_at(&out.structured, &["risk_level"]), Some("높음"));
        assert!(out.markdown.contains("[높음] 전세가율 90.0%"));

        let out = assess(&input(850_000_000, None), &providers, today()); // 106.3%
        assert_eq!(str_at(&out.structured, &["risk_level"]), Some("매우 높음"));
    }

    #[test]
    fn prior_claims_can_create_negative_equity_signal() {
        let providers = providers_with(sample_sales(), vec![]);
        // 보증금 5억 + 선순위 3.5억 = 8.5억 > 시세 8억 → 깡통
        let out = assess(&input(500_000_000, Some(350_000_000)), &providers, today());
        let s = &out.structured;
        assert_eq!(
            s.get("total_senior_claims_won"),
            Some(&JsonValue::Int(850_000_000))
        );
        assert_eq!(
            s.get("estimated_remaining_won"),
            Some(&JsonValue::Int(-50_000_000))
        );
        assert_eq!(str_at(s, &["risk_level"]), Some("매우 높음"));
        assert!(signals_contain(s, "negative_equity"));
        assert!(out.markdown.contains("깡통 가능성"));

        // 보증금 4억 + 선순위 3.2억 = 7.2억 (90%) → 주의 신호지만 깡통은 아님
        let out = assess(&input(400_000_000, Some(320_000_000)), &providers, today());
        assert!(signals_contain(&out.structured, "senior_claims_high"));
        assert!(!signals_contain(&out.structured, "negative_equity"));
        assert_eq!(
            out.structured.get("estimated_remaining_won"),
            Some(&JsonValue::Int(80_000_000))
        );

        // 보증금 2억 + 선순위 1억 = 3억 (37.5%) → 낮음 신호
        let out = assess(&input(200_000_000, Some(100_000_000)), &providers, today());
        assert!(signals_contain(&out.structured, "senior_claims_ok"));
    }

    #[test]
    fn thin_sample_is_flagged() {
        let sales = vec![
            mock::sale("A", "등촌동", 84.5, 800_000_000),
            mock::sale("A", "등촌동", 84.5, 820_000_000),
        ];
        let out = assess(
            &input(250_000_000, None),
            &providers_with(sales, vec![]),
            today(),
        );
        assert!(signals_contain(&out.structured, "thin_sample"));
        assert_eq!(str_at(&out.structured, &["status"]), Some("ok"));
    }

    #[test]
    fn geocode_failure_is_reported_with_checklist_and_disclaimer() {
        let providers = Providers::mocked(
            Box::new(MockGeocoder {
                result: Err(AppError::unconfigured(
                    "지오코딩(V-World 또는 Kakao)",
                    "VWORLD_API_KEY (또는 KAKAO_REST_API_KEY)",
                    "https://www.vworld.kr/v4po_openapi_s001.do",
                )),
            }),
            Box::new(MockDeals {
                sales: vec![],
                rents: vec![],
                error: None,
                fail_months: vec![],
                active_month: Some("202611".to_string()),
            }),
            Box::new(MockTransit {
                subway: Ok(vec![]),
                bus: Ok(vec![]),
            }),
            Box::new(MockSchools { result: Ok(vec![]) }),
        );
        let out = assess(&input(250_000_000, None), &providers, today());
        let s = &out.structured;
        assert_eq!(str_at(s, &["status"]), Some("failed"));
        assert_eq!(s.get("market_price_won"), Some(&JsonValue::Null));
        assert_eq!(s.get("jeonse_ratio_pct"), Some(&JsonValue::Null));
        assert_eq!(str_at(s, &["risk_level"]), Some("판단 불가(시세 없음)"));
        assert!(signals_contain(s, "address_failed"));
        assert_eq!(s.get("registry_checked"), Some(&JsonValue::Bool(false)));
        assert!(s.get("direct_checks").unwrap().as_array().unwrap().len() >= 5);
        assert!(out.markdown.contains("VWORLD_API_KEY"));
        assert!(out.markdown.contains("전세가율을 계산하지 못했습니다"));
        assert!(out.markdown.contains("## 면책"));
    }

    #[test]
    fn deals_unavailable_is_partial_not_invented() {
        let providers = Providers::mocked(
            Box::new(MockGeocoder {
                result: Ok(mock::sample_geocode()),
            }),
            Box::new(MockDeals {
                sales: vec![],
                rents: vec![],
                error: Some(AppError::Http {
                    status: 500,
                    message: "mock".to_string(),
                }),
                fail_months: vec![],
                active_month: Some("202611".to_string()),
            }),
            Box::new(mock::sample_transit()),
            Box::new(mock::sample_schools()),
        );
        let out = assess(&input(250_000_000, None), &providers, today());
        let s = &out.structured;
        assert_eq!(str_at(s, &["status"]), Some("failed"));
        assert!(signals_contain(s, "market_data_failed"));
        assert_eq!(s.get("jeonse_ratio_pct"), Some(&JsonValue::Null));
        assert!(out.markdown.contains("조회하지 못함"));
    }

    #[test]
    fn parse_args_validates_amounts() {
        let args = json::parse(r#"{"address":"x","deposit":250000000}"#).unwrap();
        let i = parse_args(&args).unwrap();
        assert_eq!(i.deposit_won, 250_000_000);
        assert_eq!(i.prior_claims_won, None);
        assert_eq!(i.housing, HousingType::Apartment);

        let args = json::parse(r#"{"address":"x","deposit":0}"#).unwrap();
        assert!(parse_args(&args)
            .unwrap_err()
            .message_ko()
            .contains("0보다 큰"));
        let args = json::parse(r#"{"address":"x","deposit":-1}"#).unwrap();
        assert!(parse_args(&args)
            .unwrap_err()
            .message_ko()
            .contains("0보다 큰"));
        let args = json::parse(r#"{"address":"x","deposit":250000000,"prior_claims":-5}"#).unwrap();
        assert!(parse_args(&args)
            .unwrap_err()
            .message_ko()
            .contains("prior_claims"));
        let args = json::parse(r#"{"address":"x"}"#).unwrap();
        assert!(parse_args(&args)
            .unwrap_err()
            .message_ko()
            .contains("deposit"));
        let args = json::parse(r#"{"address":"x","deposit":"2억5천만원"}"#).unwrap();
        assert!(parse_args(&args).unwrap_err().message_ko().contains("정수"));
    }
}
