//! Formatting helpers shared by the Markdown + structured-JSON reports.

use crate::adapters::{GeocodeResult, SchoolPlace, TransitPlace};
use crate::error::SourceStatus;
use crate::json::JsonValue;

/// `1234567` → `1,234,567`
pub fn format_int(n: i64) -> String {
    let negative = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if negative {
        format!("-{out}")
    } else {
        out
    }
}

/// Korean real-estate price style: `1150000000` → `11억 5,000만원`, `850000000` → `8억 5,000만원`.
pub fn format_won(won: i64) -> String {
    let sign = if won < 0 { "-" } else { "" };
    let w = won.unsigned_abs();
    if w >= 100_000_000 {
        let eok = w / 100_000_000;
        let rem = w % 100_000_000;
        let man = rem / 10_000;
        if man > 0 {
            format!("{sign}{eok}억 {}만원", format_int(man as i64))
        } else {
            format!("{sign}{eok}억원")
        }
    } else if w >= 10_000 {
        format!("{sign}{}만원", format_int((w / 10_000) as i64))
    } else {
        format!("{sign}{}원", format_int(w as i64))
    }
}

/// `1150000000` → `1,150,000,000원`
pub fn format_won_exact(won: i64) -> String {
    format!("{}원", format_int(won))
}

pub fn format_distance(distance_m: f64) -> String {
    if distance_m.is_finite() {
        if distance_m >= 1000.0 {
            format!("{:.1}km", distance_m / 1000.0)
        } else {
            format!("{}m", distance_m.round() as i64)
        }
    } else {
        "거리 미상".to_string()
    }
}

pub fn format_optional_won(won: Option<i64>) -> String {
    match won {
        Some(v) => format_won(v),
        None => "-".to_string(),
    }
}

/// `### 제목 [status]` heading line for a section.
pub fn section_heading(level: usize, title: &str, status: SourceStatus) -> String {
    format!(
        "{} {} [{} · {}]\n",
        "#".repeat(level),
        title,
        status.as_str(),
        status.label_ko()
    )
}

/// `- 출처: … · 기준: …` metadata line.
pub fn source_line(source: &str, as_of: &str) -> String {
    format!("- 출처: {source} · 기준: {as_of}")
}

/// Escape table cell content (pipes and newlines).
pub fn md_cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

pub fn geocode_to_json(g: &GeocodeResult) -> JsonValue {
    let opt_str = |o: &Option<String>| match o {
        Some(s) => JsonValue::Str(s.clone()),
        None => JsonValue::Null,
    };
    JsonValue::obj(vec![
        ("refined_address", JsonValue::Str(g.refined_address.clone())),
        ("road_address", opt_str(&g.road_address)),
        ("jibun_address", opt_str(&g.jibun_address)),
        ("lat", JsonValue::Float(g.lat)),
        ("lon", JsonValue::Float(g.lon)),
        ("legal_dong_code", opt_str(&g.legal_dong_code)),
        ("lawd_cd", opt_str(&g.lawd_cd)),
        ("sido", opt_str(&g.sido)),
        ("sigungu", opt_str(&g.sigungu)),
        ("legal_dong", opt_str(&g.legal_dong)),
        ("admin_dong", opt_str(&g.admin_dong)),
        ("source", JsonValue::Str(g.source.clone())),
    ])
}

pub fn transit_to_json(p: &TransitPlace, walk_min: u32) -> JsonValue {
    let opt_str = |o: &Option<String>| match o {
        Some(s) => JsonValue::Str(s.clone()),
        None => JsonValue::Null,
    };
    JsonValue::obj(vec![
        ("name", JsonValue::Str(p.name.clone())),
        ("distance_m", JsonValue::Int(p.distance_m.round() as i64)),
        ("walk_minutes", JsonValue::Int(walk_min as i64)),
        ("road_address", opt_str(&p.road_address)),
        ("stop_no", opt_str(&p.stop_no)),
        ("id", opt_str(&p.id)),
        ("place_url", opt_str(&p.place_url)),
    ])
}

pub fn school_to_json(s: &SchoolPlace, walk_min: u32) -> JsonValue {
    let opt_str = |o: &Option<String>| match o {
        Some(v) => JsonValue::Str(v.clone()),
        None => JsonValue::Null,
    };
    JsonValue::obj(vec![
        ("name", JsonValue::Str(s.name.clone())),
        ("level", JsonValue::Str(s.level.clone())),
        ("distance_m", JsonValue::Int(s.distance_m.round() as i64)),
        ("walk_minutes", JsonValue::Int(walk_min as i64)),
        ("road_address", opt_str(&s.road_address)),
    ])
}

pub fn status_to_str(s: SourceStatus) -> &'static str {
    s.as_str()
}

pub fn opt_str_json(o: &Option<String>) -> JsonValue {
    match o {
        Some(s) => JsonValue::Str(s.clone()),
        None => JsonValue::Null,
    }
}

pub fn opt_i64_json(o: Option<i64>) -> JsonValue {
    match o {
        Some(v) => JsonValue::Int(v),
        None => JsonValue::Null,
    }
}

pub fn opt_f64_json(o: Option<f64>) -> JsonValue {
    match o {
        Some(v) => JsonValue::Float(v),
        None => JsonValue::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_separator() {
        assert_eq!(format_int(0), "0");
        assert_eq!(format_int(1234), "1,234");
        assert_eq!(format_int(-1234567), "-1,234,567");
    }

    #[test]
    fn korean_won_formatting() {
        assert_eq!(format_won(1_150_000_000), "11억 5,000만원");
        assert_eq!(format_won(850_000_000), "8억 5,000만원");
        assert_eq!(format_won(800_000_000), "8억원");
        assert_eq!(format_won(50_000_000), "5,000만원");
        assert_eq!(format_won(1_200_000), "120만원");
        assert_eq!(format_won(9000), "9,000원");
        assert_eq!(format_won(0), "0원");
        assert_eq!(format_won_exact(1_150_000_000), "1,150,000,000원");
    }

    #[test]
    fn distance_formatting() {
        assert_eq!(format_distance(320.4), "320m");
        assert_eq!(format_distance(1500.0), "1.5km");
        assert_eq!(format_distance(f64::INFINITY), "거리 미상");
    }

    #[test]
    fn section_heading_and_source_line() {
        let h = section_heading(3, "실거래가", SourceStatus::Partial);
        assert_eq!(h, "### 실거래가 [partial · 부분 조회]\n");
        assert_eq!(
            source_line("X", "2026-12-31"),
            "- 출처: X · 기준: 2026-12-31"
        );
        assert_eq!(md_cell("a|b\nc"), "a\\|b c");
    }
}
