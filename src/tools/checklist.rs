//! `move_in_checklist` — 날짜 기반 이사 체크리스트 + 선택적 iCalendar.
//! 외부 API 키 없이 100% 동작한다.

use crate::error::{AppError, SourceStatus};
use crate::json::JsonValue;
use crate::report::{md_cell, opt_i64_json, opt_str_json, section_heading};
use crate::tools::{arg_bool, arg_string, require_arg_string, ToolOutput};
use crate::util::date::Date;
use crate::util::ics::{build_calendar, make_uid, IcsEvent};

pub const NOTE: &str = "법정 기한·절차는 정부24, 부동산거래관리시스템, 대법원 인터넷등기소 등 공식 안내를 근거로 정리했습니다. 개별 상황(매매/전세/월세, 지역, 세대 구성)에 따라 달라질 수 있으니 신청 전 해당 기관 안내를 확인하세요. 이 체크리스트는 법률 자문이 아닙니다.";

const PRODID: &str = "-//korea-moving-mcp//korea-moving-mcp 0.1.0//KO";

#[derive(Debug, Clone, PartialEq)]
pub struct ChecklistInput {
    pub contract_date: Date,
    pub balance_date: Date,
    pub move_in_date: Date,
    pub region: Option<String>,
    pub include_ics: bool,
}

pub fn parse_args(args: &JsonValue) -> Result<ChecklistInput, AppError> {
    let parse_date = |key: &str| -> Result<Date, AppError> {
        let text = require_arg_string(args, key)?;
        Date::parse_iso(&text).map_err(|e| {
            AppError::InvalidArgument(format!("'{key}' 날짜가 올바르지 않습니다: {e}"))
        })
    };
    let contract_date = parse_date("contract_date")?;
    let balance_date = parse_date("balance_date")?;
    let move_in_date = parse_date("move_in_date")?;
    if balance_date < contract_date {
        return Err(AppError::InvalidArgument(format!(
            "잔금일({})이 계약일({})보다 앞설 수 없습니다",
            balance_date.to_iso(),
            contract_date.to_iso()
        )));
    }
    if move_in_date < contract_date {
        return Err(AppError::InvalidArgument(format!(
            "전입일({})이 계약일({})보다 앞설 수 없습니다",
            move_in_date.to_iso(),
            contract_date.to_iso()
        )));
    }
    let region = arg_string(args, "region")?.filter(|s| !s.is_empty());
    let include_ics = arg_bool(args, "include_ics")?.unwrap_or(false);
    Ok(ChecklistInput {
        contract_date,
        balance_date,
        move_in_date,
        region,
        include_ics,
    })
}

pub fn run(args: &JsonValue) -> Result<ToolOutput, AppError> {
    let input = parse_args(args)?;
    let today = crate::util::date::today_kst();
    Ok(build(&input, today))
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChecklistEvent {
    pub id: String,
    pub date: Date,
    pub deadline: Option<Date>,
    pub title: String,
    pub category: &'static str,
    pub legal_basis: Option<&'static str>,
    pub official_url: Option<&'static str>,
    pub notes: Vec<String>,
    pub order: usize,
}

#[allow(clippy::too_many_arguments)]
fn push_event(
    events: &mut Vec<ChecklistEvent>,
    id: &str,
    date: Date,
    deadline: Option<Date>,
    title: String,
    category: &'static str,
    legal_basis: Option<&'static str>,
    official_url: Option<&'static str>,
    notes: &[&str],
    region: Option<&str>,
) {
    let order = events.len();
    let notes = notes
        .iter()
        .map(|n| n.replace("{region}", region.unwrap_or("거주지")))
        .collect();
    events.push(ChecklistEvent {
        id: id.to_string(),
        date,
        deadline,
        title,
        category,
        legal_basis,
        official_url,
        notes,
        order,
    });
}

/// Build all checklist events for the input, sorted by date.
pub fn build_events(input: &ChecklistInput) -> Vec<ChecklistEvent> {
    let mut events: Vec<ChecklistEvent> = Vec::new();
    let region = input.region.as_deref();
    let contract = input.contract_date;
    let balance = input.balance_date;
    let move_in = input.move_in_date;

    push_event(
        &mut events,
        "contract-signing",
        contract,
        None,
        "계약금 지급 · 계약서·특약 확인".to_string(),
        "계약",
        None,
        Some("https://www.iros.go.kr"),
        &[
            "계약 전 등기부등본으로 근저당권·가압류·신탁등기와 소유자 확인",
            "임대인(매도인)이 등기부 소유자와 같은지 대조, 대리인이면 위임장·인감증명서 확인",
            "특약 예: '잔금일까지 근저당 말소', '선순위 채권 없는 상태로 인도', '채무불이행 시 계약 해제'",
            "계약금은 계좌이체로 지급하고 영수증·계약서 원본 보관",
        ],
        region,
    );
    push_event(
        &mut events,
        "lease-report",
        contract,
        Some(contract.add_days(30)),
        "주택임대차 계약 신고 (계약 체결일부터 30일 이내)".to_string(),
        "신고",
        Some("「부동산 거래신고 등에 관한 법률」 주택 임대차 신고제"),
        Some("https://rtms.molit.go.kr/main/serviceInfo.do"),
        &[
            "대상: 수도권·광역시·세종시·제주 등(군 지역 제외)에서 보증금 6천만원 초과 또는 월세 30만원 초과 계약",
            "계약서를 첨부하면 확정일자가 자동 부여됩니다(임대차 신고 = 확정일자 의제)",
            "온라인: 부동산거래관리시스템(rtms.molit.go.kr) · 방문: 주택 소재지 주민센터",
            "미신고 과태료 2만~30만원, 거짓 신고 최대 100만원 · 문의 1533-2949",
        ],
        region,
    );
    push_event(
        &mut events,
        "jeonse-guarantee",
        contract,
        None,
        "전세보증금 반환보증 가입 가능 여부 확인 (전세인 경우)".to_string(),
        "금융",
        None,
        Some("https://www.khug.or.kr"),
        &[
            "HUG·한국주택금융공사(HF)·SGI서울보증의 전세보증금 반환보증 가입 조건 확인",
            "가입은 전세계약 기간의 1/2이 지나기 전까지 신청 가능",
            "보증금 반환보증은 전세가율·주택가격 상한 등 심사를 통과해야 합니다",
        ],
        region,
    );
    push_event(
        &mut events,
        "balance-payment",
        balance,
        None,
        "잔금 지급 · 열쇠 인수 · 공과금 정산".to_string(),
        "이사",
        None,
        None,
        &[
            "잔금 전 등기부등본 재열람: 근저당 말소 등 특약 이행 확인",
            "관리비·수도·가스·전기 검침값과 체납 여부 확인 후 인수",
            "열쇠·현관 비밀번호·시설물 상태 확인, 인도일·시간 기록(대항력은 인도 다음 날 0시 발생)",
        ],
        region,
    );
    push_event(
        &mut events,
        "fixed-date",
        balance,
        None,
        "확정일자 받기 (임대차)".to_string(),
        "신고",
        Some("「주택임대차보호법」 제3조의2"),
        Some("https://www.iros.go.kr"),
        &[
            "임대차계약서를 가지고 주민센터 방문 또는 대법원 인터넷등기소에서 온라인 신청",
            "주택임대차 신고로 확정일자가 자동 부여됐다면 생략 가능",
            "인도(잔금)·전입신고·확정일자를 모두 갖춰야 대항력과 우선변제권이 완성됩니다",
        ],
        region,
    );
    push_event(
        &mut events,
        "ownership-transfer",
        balance,
        Some(balance.add_days(60)),
        "소유권 이전 등기 신청 (매매 계약인 경우 · 잔금일부터 60일 이내)".to_string(),
        "계약",
        Some("「부동산등기 특별조치법」 제3조"),
        Some("https://www.iros.go.kr"),
        &[
            "매매·교환 등으로 부동산 소유권을 이전할 때 잔금일부터 60일 이내에 등기 신청",
            "취득세는 취득일(잔금일)부터 60일 이내에 신고·납부",
            "준비물: 매매계약서, 등기권리증, 주민등록등본 등 — 등기소·법무사 확인",
        ],
        region,
    );
    push_event(
        &mut events,
        "move-in-report",
        move_in,
        Some(move_in.add_days(14)),
        "전입신고 (전입한 날부터 14일 이내)".to_string(),
        "신고",
        Some("「주민등록법」 제16조·제40조"),
        Some("https://www.gov.kr/portal/onestopSvc/transferReport"),
        &[
            "정부24 '전입신고+' 온라인 신청 또는 {region} 관할 행정복지센터 방문",
            "준비물: 신분증, 임대차계약서(확정일자 겸용), 세대주 확인(공동인증서)",
            "기한을 넘기면 5만원 이하 과태료 · 온라인 신청은 한 달에 1회, 18시 이후·주말 신청은 다음 근무일 처리",
            "초등학교 취학 아동이 있으면 전입신고+에서 배정 신청도 함께 가능",
        ],
        region,
    );
    push_event(
        &mut events,
        "address-notify",
        move_in,
        None,
        "주소 일괄변경 (금융·카드·보험·통신)".to_string(),
        "주소변경",
        None,
        Some("https://www.gov.kr/mypage/AA040_address_chargeInfo.jsp"),
        &[
            "정부24 '주소변경 알리미' 신청 또는 거래 금융회사·카드사에서 '금융주소 한번에 변경' 요청",
            "보험·카드·통신사·인터넷(이전 설치)은 각각 별도 신청",
            "우체국 주소이전 서비스(인터넷우체국 epost.go.kr)로 우편물 전송 신청 가능",
        ],
        region,
    );
    push_event(
        &mut events,
        "driver-license",
        move_in,
        None,
        "운전면허증 주소 변경".to_string(),
        "주소변경",
        None,
        Some("https://www.safedriving.or.kr/main.do"),
        &[
            "주민센터에서 주소변경 스티커를 무료로 받아 면허증 뒷면에 부착하거나, 한국도로교통공단 안전운전 통합민원에서 재발급",
            "운전면허 전산 주소는 전입신고와 함께 자동 반영됩니다",
        ],
        region,
    );
    push_event(
        &mut events,
        "nhis-nps",
        move_in,
        None,
        "건강보험·국민연금 주소 변경 확인".to_string(),
        "주소변경",
        None,
        Some("https://www.nhis.or.kr"),
        &[
            "전입신고 후 국민건강보험공단(1577-1000)·국민연금공단(1355)에 새 주소가 반영됐는지 확인",
            "피부양자 등록·자격 변동이 있으면 별도 신청",
        ],
        region,
    );
    push_event(
        &mut events,
        "vehicle-registration",
        move_in,
        Some(move_in.add_days(30)),
        "자동차 변경등록(사용본거지) — 다른 시·도로 전입한 경우 30일 이내".to_string(),
        "자동차",
        Some("「자동차관리법」 제11조, 「자동차등록령」 제22조"),
        Some("https://www.car365.go.kr/ccpt/cvlcpt/guid/detailGuidance.do?cvlcptCd=3"),
        &[
            "시·도를 달리해 전입한 경우 30일 이내 변경등록(수수료 1,300원)",
            "주민등록 전입신고로 갈음되는 사용본거지 변경은 면제 — 전입신고 후 변경됐는지 확인",
            "자동차365 온라인 신청 또는 시·군·구 차량등록사업소 방문, 이륜차·건설기계는 별도 절차",
        ],
        region,
    );
    push_event(
        &mut events,
        "school-transfer",
        move_in,
        None,
        "어린이집·학교 전학·배정 신청 (취학 아동이 있는 경우)".to_string(),
        "교육",
        None,
        Some("https://www.gov.kr/portal/onestopSvc/transferReport"),
        &[
            "정부24 전입신고+에서 초등학교 배정 신청 가능",
            "중·고등학생은 관할 교육지원청·학교에 전학(배정원서) 절차 문의",
        ],
        region,
    );

    events.sort_by(|a, b| a.date.cmp(&b.date).then(a.order.cmp(&b.order)));
    events
}

pub fn warnings_for(input: &ChecklistInput) -> Vec<String> {
    let mut warnings = Vec::new();
    if input.move_in_date < input.balance_date {
        warnings.push(format!(
            "전입일({})이 잔금일({})보다 앞섭니다. 대항력은 인도(잔금)와 전입신고 중 늦은 때를 기준으로 판단하세요.",
            input.move_in_date.to_iso(),
            input.balance_date.to_iso()
        ));
    }
    if input
        .move_in_date
        .days_until(input.contract_date.add_days(30))
        < 0
    {
        warnings.push(format!(
            "전입일이 계약일로부터 30일을 넘어, 주택임대차 신고 기한({})이 전입·확정일자보다 먼저 도래합니다.",
            input.contract_date.add_days(30).to_iso()
        ));
    }
    if input
        .balance_date
        .days_until(input.contract_date.add_days(30))
        < 0
    {
        warnings.push(
            "잔금일이 계약일부터 30일을 넘습니다. 임대차 신고 기한(계약일+30일)을 먼저 챙기세요."
                .to_string(),
        );
    }
    warnings
}

pub fn build_ics(input: &ChecklistInput, events: &[ChecklistEvent], dtstamp_utc: &str) -> String {
    let mut ics_events: Vec<IcsEvent> = Vec::new();
    for ev in events {
        let mut description = ev.notes.join("\n");
        if let Some(deadline) = ev.deadline {
            description.push_str(&format!(
                "\n기한: {} ({})",
                deadline.to_iso(),
                deadline.weekday_ko()
            ));
        }
        if let Some(basis) = ev.legal_basis {
            description.push_str(&format!("\n근거: {basis}"));
        }
        ics_events.push(IcsEvent {
            uid: make_uid(ev.date, &ev.id, "korea-moving-mcp"),
            date: ev.date,
            summary: ev.title.clone(),
            description: description.clone(),
            url: ev.official_url.map(|u| u.to_string()),
        });
        if let Some(deadline) = ev.deadline {
            if deadline != ev.date {
                ics_events.push(IcsEvent {
                    uid: make_uid(deadline, &format!("{}-deadline", ev.id), "korea-moving-mcp"),
                    date: deadline,
                    summary: format!("[기한] {}", ev.title),
                    description: format!(
                        "오늘까지: {}\n{}",
                        ev.title,
                        ev.official_url.unwrap_or("")
                    ),
                    url: ev.official_url.map(|u| u.to_string()),
                });
            }
        }
    }
    ics_events.sort_by(|a, b| a.date.cmp(&b.date).then(a.uid.cmp(&b.uid)));
    let cal_name = format!(
        "이사 체크리스트 ({} 계약 · {} 전입)",
        input.contract_date.to_iso(),
        input.move_in_date.to_iso()
    );
    build_calendar(PRODID, &cal_name, dtstamp_utc, &ics_events)
}

pub fn build(input: &ChecklistInput, today: Date) -> ToolOutput {
    let generated_at = crate::util::date::now_kst_iso();
    let events = build_events(input);
    let warnings = warnings_for(input);
    let ics = if input.include_ics {
        Some(build_ics(input, &events, &crate::util::date::now_utc_ics()))
    } else {
        None
    };

    // ---- Markdown
    let mut md = String::new();
    md.push_str(&format!(
        "# 이사 체크리스트 — {} 계약 · {} 잔금 · {} 전입\n\n",
        input.contract_date.to_iso(),
        input.balance_date.to_iso(),
        input.move_in_date.to_iso()
    ));
    md.push_str(&format!(
        "- 생성 시각: {generated_at} · 기준일: {}\n",
        today.to_iso()
    ));
    md.push_str(&format!(
        "- 계약일: {} · 잔금일: {} · 전입일: {}\n",
        input.contract_date.to_iso_with_weekday(),
        input.balance_date.to_iso_with_weekday(),
        input.move_in_date.to_iso_with_weekday()
    ));
    if let Some(r) = &input.region {
        md.push_str(&format!("- 지역: {r}\n"));
    }
    md.push_str("- 외부 API 키 없이 동작하는 도구입니다.\n\n");

    md.push_str(&section_heading(2, "일정 요약 (날짜순)", SourceStatus::Ok));
    md.push_str("| 할 일 날짜 | 기한 | 할 일 | 분류 |\n|---|---|---|---|\n");
    for ev in &events {
        md.push_str(&format!(
            "| {} ({}) | {} | {} | {} |\n",
            ev.date.to_iso(),
            ev.date.weekday_ko(),
            ev.deadline
                .map(|d| format!("{} ({})", d.to_iso(), d.weekday_ko()))
                .unwrap_or_else(|| "-".to_string()),
            md_cell(&ev.title),
            ev.category
        ));
    }
    md.push('\n');

    if !warnings.is_empty() {
        md.push_str(&section_heading(2, "주의", SourceStatus::Partial));
        for w in &warnings {
            md.push_str(&format!("- {w}\n"));
        }
        md.push('\n');
    }

    md.push_str(&section_heading(2, "상세", SourceStatus::Ok));
    for ev in &events {
        md.push_str(&format!(
            "### {} ({}) · {}\n\n",
            ev.date.to_iso(),
            ev.date.weekday_ko(),
            ev.title
        ));
        md.push_str(&format!("- 분류: {}", ev.category));
        if let Some(d) = ev.deadline {
            md.push_str(&format!(
                " · 기한: {} ({}, 계약일 {}일 후)",
                d.to_iso(),
                d.weekday_ko(),
                input.contract_date.days_until(d)
            ));
        }
        md.push('\n');
        if let Some(b) = ev.legal_basis {
            md.push_str(&format!("- 근거: {b}\n"));
        }
        if let Some(u) = ev.official_url {
            md.push_str(&format!("- 공식 안내: {u}\n"));
        }
        for n in &ev.notes {
            md.push_str(&format!("- {n}\n"));
        }
        md.push('\n');
    }

    if ics.is_some() {
        md.push_str(&section_heading(2, "iCalendar(.ics)", SourceStatus::Ok));
        md.push_str("- 두 번째 텍스트 블록에 iCalendar(.ics) 데이터가 있습니다. `.ics` 파일로 저장해 캘린더 앱에서 가져올 수 있습니다.\n");
        md.push_str("- structuredContent.ics 에도 같은 내용이 들어 있습니다.\n\n");
    }

    md.push_str(&format!("## 참고\n\n{NOTE}\n"));

    // ---- Structured JSON
    let events_json: Vec<JsonValue> = events
        .iter()
        .map(|ev| {
            JsonValue::obj(vec![
                ("id", JsonValue::Str(ev.id.clone())),
                ("date", JsonValue::Str(ev.date.to_iso())),
                ("weekday", JsonValue::Str(ev.date.weekday_ko().to_string())),
                ("deadline", opt_str_json(&ev.deadline.map(|d| d.to_iso()))),
                (
                    "deadline_weekday",
                    opt_str_json(&ev.deadline.map(|d| d.weekday_ko().to_string())),
                ),
                (
                    "days_after_contract",
                    JsonValue::Int(input.contract_date.days_until(ev.date)),
                ),
                (
                    "days_after_move_in",
                    opt_i64_json(Some(input.move_in_date.days_until(ev.date))),
                ),
                ("title", JsonValue::Str(ev.title.clone())),
                ("category", JsonValue::Str(ev.category.to_string())),
                (
                    "legal_basis",
                    opt_str_json(&ev.legal_basis.map(|s| s.to_string())),
                ),
                (
                    "official_url",
                    opt_str_json(&ev.official_url.map(|s| s.to_string())),
                ),
                (
                    "notes",
                    JsonValue::Array(ev.notes.iter().map(|n| JsonValue::Str(n.clone())).collect()),
                ),
            ])
        })
        .collect();

    let official_sources = JsonValue::Array(vec![
        JsonValue::obj(vec![
            ("name", JsonValue::Str("정부24 전입신고+".into())),
            (
                "url",
                JsonValue::Str("https://www.gov.kr/portal/onestopSvc/transferReport".into()),
            ),
        ]),
        JsonValue::obj(vec![
            (
                "name",
                JsonValue::Str("부동산거래관리시스템 주택임대차 신고".into()),
            ),
            (
                "url",
                JsonValue::Str("https://rtms.molit.go.kr/main/serviceInfo.do".into()),
            ),
        ]),
        JsonValue::obj(vec![
            (
                "name",
                JsonValue::Str("대법원 인터넷등기소(확정일자·등기)".into()),
            ),
            ("url", JsonValue::Str("https://www.iros.go.kr".into())),
        ]),
        JsonValue::obj(vec![
            ("name", JsonValue::Str("정부24 주소변경 알리미".into())),
            (
                "url",
                JsonValue::Str("https://www.gov.kr/mypage/AA040_address_chargeInfo.jsp".into()),
            ),
        ]),
        JsonValue::obj(vec![
            ("name", JsonValue::Str("자동차365 자동차 변경등록".into())),
            (
                "url",
                JsonValue::Str(
                    "https://www.car365.go.kr/ccpt/cvlcpt/guid/detailGuidance.do?cvlcptCd=3".into(),
                ),
            ),
        ]),
        JsonValue::obj(vec![
            (
                "name",
                JsonValue::Str("한국도로교통공단 안전운전 통합민원".into()),
            ),
            (
                "url",
                JsonValue::Str("https://www.safedriving.or.kr/main.do".into()),
            ),
        ]),
    ]);

    let structured = JsonValue::obj(vec![
        ("tool", JsonValue::Str("move_in_checklist".into())),
        ("generated_at", JsonValue::Str(generated_at)),
        ("as_of", JsonValue::Str(today.to_iso())),
        ("status", JsonValue::Str("ok".into())),
        (
            "input",
            JsonValue::obj(vec![
                (
                    "contract_date",
                    JsonValue::Str(input.contract_date.to_iso()),
                ),
                ("balance_date", JsonValue::Str(input.balance_date.to_iso())),
                ("move_in_date", JsonValue::Str(input.move_in_date.to_iso())),
                ("region", opt_str_json(&input.region)),
                ("include_ics", JsonValue::Bool(input.include_ics)),
            ]),
        ),
        (
            "key_dates",
            JsonValue::obj(vec![
                (
                    "contract_date",
                    JsonValue::Str(input.contract_date.to_iso()),
                ),
                (
                    "contract_weekday",
                    JsonValue::Str(input.contract_date.weekday_ko().to_string()),
                ),
                ("balance_date", JsonValue::Str(input.balance_date.to_iso())),
                (
                    "balance_weekday",
                    JsonValue::Str(input.balance_date.weekday_ko().to_string()),
                ),
                ("move_in_date", JsonValue::Str(input.move_in_date.to_iso())),
                (
                    "move_in_weekday",
                    JsonValue::Str(input.move_in_date.weekday_ko().to_string()),
                ),
                (
                    "move_in_report_deadline",
                    JsonValue::Str(input.move_in_date.add_days(14).to_iso()),
                ),
                (
                    "lease_report_deadline",
                    JsonValue::Str(input.contract_date.add_days(30).to_iso()),
                ),
            ]),
        ),
        ("events", JsonValue::Array(events_json)),
        (
            "warnings",
            JsonValue::Array(warnings.iter().map(|w| JsonValue::Str(w.clone())).collect()),
        ),
        ("official_sources", official_sources),
        (
            "ics",
            match &ics {
                Some(text) => JsonValue::Str(text.clone()),
                None => JsonValue::Null,
            },
        ),
        ("note", JsonValue::Str(NOTE.into())),
    ]);

    let mut out = ToolOutput::ok(md, structured);
    if let Some(text) = ics {
        out.extra_text.push(text);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_input(include_ics: bool) -> ChecklistInput {
        ChecklistInput {
            contract_date: Date::parse_iso("2026-12-20").unwrap(),
            balance_date: Date::parse_iso("2027-01-10").unwrap(),
            move_in_date: Date::parse_iso("2027-01-12").unwrap(),
            region: Some("서울 강서구".to_string()),
            include_ics,
        }
    }

    #[test]
    fn events_are_sorted_by_date_and_include_statutory_deadlines() {
        let input = sample_input(false);
        let events = build_events(&input);
        let dates: Vec<_> = events.iter().map(|e| e.date).collect();
        let mut sorted = dates.clone();
        sorted.sort();
        assert_eq!(dates, sorted);

        let move_in = events.iter().find(|e| e.id == "move-in-report").unwrap();
        assert_eq!(move_in.date, Date::parse_iso("2027-01-12").unwrap());
        assert_eq!(
            move_in.deadline,
            Some(Date::parse_iso("2027-01-26").unwrap())
        );
        assert_eq!(move_in.category, "신고");
        assert!(move_in
            .official_url
            .unwrap()
            .contains("gov.kr/portal/onestopSvc/transferReport"));

        let lease = events.iter().find(|e| e.id == "lease-report").unwrap();
        assert_eq!(lease.deadline, Some(Date::parse_iso("2027-01-19").unwrap()));

        let vehicle = events
            .iter()
            .find(|e| e.id == "vehicle-registration")
            .unwrap();
        assert_eq!(
            vehicle.deadline,
            Some(Date::parse_iso("2027-02-11").unwrap())
        );

        let transfer = events
            .iter()
            .find(|e| e.id == "ownership-transfer")
            .unwrap();
        assert_eq!(
            transfer.deadline,
            Some(Date::parse_iso("2027-03-11").unwrap())
        );

        // Region is substituted into the 전입신고 note.
        assert!(move_in.notes.iter().any(|n| n.contains("서울 강서구")));
    }

    #[test]
    fn markdown_lists_every_source_link_and_events() {
        let input = sample_input(false);
        let out = build(&input, Date::parse_iso("2026-12-31").unwrap());
        assert!(!out.is_error);
        assert!(out.markdown.contains("전입신고 (전입한 날부터 14일 이내)"));
        assert!(out.markdown.contains("2027-01-26 (화)"));
        assert!(out
            .markdown
            .contains("https://www.gov.kr/portal/onestopSvc/transferReport"));
        assert!(out
            .markdown
            .contains("https://rtms.molit.go.kr/main/serviceInfo.do"));
        assert!(out.markdown.contains("https://www.iros.go.kr"));
        assert!(!out.markdown.contains("## iCalendar"));
        assert!(out.extra_text.is_empty());
        assert_eq!(out.structured.get("ics"), Some(&JsonValue::Null));
        assert_eq!(
            out.structured.get("tool").and_then(|v| v.as_str()),
            Some("move_in_checklist")
        );
    }

    #[test]
    fn ics_is_produced_only_when_requested_and_is_valid() {
        let input = sample_input(true);
        let out = build(&input, Date::parse_iso("2026-12-31").unwrap());
        assert_eq!(out.extra_text.len(), 1);
        let ics = &out.extra_text[0];
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:"));
        assert!(ics.contains("BEGIN:VEVENT"));
        assert!(ics.contains("END:VEVENT"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
        assert!(ics.contains("DTSTART;VALUE=DATE:20270112"));
        assert!(ics.contains("DTSTART;VALUE=DATE:20270126")); // 전입신고 기한 별도 이벤트
        assert!(ics.contains("[기한]"));
        assert_eq!(
            out.structured.get("ics").and_then(|v| v.as_str()),
            Some(ics.as_str())
        );
        // Every content line ≤ 75 octets and properly folded.
        for line in ics.trim_end_matches("\r\n").split("\r\n") {
            assert!(line.len() <= 75, "line too long ({}): {}", line.len(), line);
        }
        // Every event has UID, DTSTAMP, DTSTART, DTEND, SUMMARY.
        assert_eq!(
            ics.matches("BEGIN:VEVENT").count(),
            ics.matches("UID:").count()
        );
        assert_eq!(
            ics.matches("BEGIN:VEVENT").count(),
            ics.matches("DTSTAMP:").count()
        );
        assert_eq!(
            ics.matches("BEGIN:VEVENT").count(),
            ics.matches("DTEND;VALUE=DATE:").count()
        );
    }

    #[test]
    fn parse_validation_errors_are_korean() {
        let args = crate::json::parse(
            r#"{"contract_date":"2026-12-20","balance_date":"2026-12-01","move_in_date":"2027-01-12"}"#,
        )
        .unwrap();
        let err = parse_args(&args).unwrap_err();
        assert_eq!(err.kind(), "invalid_argument");
        assert!(err.message_ko().contains("잔금일"));

        let args = crate::json::parse(
            r#"{"contract_date":"2026-13-01","balance_date":"2027-01-10","move_in_date":"2027-01-12"}"#,
        )
        .unwrap();
        assert!(parse_args(&args)
            .unwrap_err()
            .message_ko()
            .contains("contract_date"));

        let args = crate::json::parse(r#"{"contract_date":"2026-12-20"}"#).unwrap();
        assert!(parse_args(&args)
            .unwrap_err()
            .message_ko()
            .contains("balance_date"));

        let args = crate::json::parse(
            r#"{"contract_date":"2026-12-20","balance_date":"2027-01-10","move_in_date":"2027-01-12","include_ics":"yes"}"#,
        )
        .unwrap();
        assert!(parse_args(&args).unwrap_err().message_ko().contains("true"));
    }

    #[test]
    fn warnings_flag_unusual_date_orders() {
        let input = ChecklistInput {
            contract_date: Date::parse_iso("2026-12-20").unwrap(),
            balance_date: Date::parse_iso("2027-02-01").unwrap(),
            move_in_date: Date::parse_iso("2027-01-25").unwrap(),
            region: None,
            include_ics: false,
        };
        let w = warnings_for(&input);
        assert!(w.iter().any(|x| x.contains("잔금일")));
        assert!(w.iter().any(|x| x.contains("30일")));
    }
}
