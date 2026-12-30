//! Civil date arithmetic without external crates (proleptic Gregorian).

use std::time::{SystemTime, UNIX_EPOCH};

/// A calendar date (no time zone attached; Korean dates are KST).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

const WEEKDAYS_KO: [&str; 7] = ["목", "금", "토", "일", "월", "화", "수"];

impl Date {
    pub fn new(year: i32, month: u8, day: u8) -> Result<Date, String> {
        if !(1..=12).contains(&month) {
            return Err(format!("월이 올바르지 않습니다: {month}"));
        }
        let dim = days_in_month(year, month);
        if day == 0 || day > dim {
            return Err(format!(
                "{year}-{month:02}월은 {dim}일까지입니다 (입력: {day})"
            ));
        }
        Ok(Date { year, month, day })
    }

    /// Parse strict `YYYY-MM-DD`.
    pub fn parse_iso(text: &str) -> Result<Date, String> {
        let s = text.trim();
        let parts: Vec<&str> = s.split('-').collect();
        if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
            return Err(format!("날짜 형식이 YYYY-MM-DD가 아닙니다: '{text}'"));
        }
        let year: i32 = parts[0]
            .parse()
            .map_err(|_| format!("연도를 읽지 못했습니다: '{text}'"))?;
        let month: u8 = parts[1]
            .parse()
            .map_err(|_| format!("월을 읽지 못했습니다: '{text}'"))?;
        let day: u8 = parts[2]
            .parse()
            .map_err(|_| format!("일을 읽지 못했습니다: '{text}'"))?;
        Date::new(year, month, day).map_err(|e| format!("{e} ('{text}')"))
    }

    /// Days since 1970-01-01 (Howard Hinnant's civil calendar algorithm).
    pub fn to_days(&self) -> i64 {
        let y = self.year as i64 - if self.month <= 2 { 1 } else { 0 };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let m = self.month as i64;
        let d = self.day as i64;
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    pub fn from_days(days: i64) -> Date {
        let z = days + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = mp + if mp < 10 { 3 } else { -9 };
        let year = y + if m <= 2 { 1 } else { 0 };
        Date {
            year: year as i32,
            month: m as u8,
            day: d as u8,
        }
    }

    pub fn add_days(&self, n: i64) -> Date {
        Date::from_days(self.to_days() + n)
    }

    /// Days from `self` to `other` (positive when `other` is later).
    pub fn days_until(&self, other: Date) -> i64 {
        other.to_days() - self.to_days()
    }

    /// Korean weekday character (`월` … `일`).
    pub fn weekday_ko(&self) -> &'static str {
        // 1970-01-01 was a Thursday.
        let idx = self.to_days().rem_euclid(7) as usize;
        WEEKDAYS_KO[idx]
    }

    pub fn to_iso(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn to_compact(&self) -> String {
        format!("{:04}{:02}{:02}", self.year, self.month, self.day)
    }

    /// `2026-12-31 (목)`
    pub fn to_iso_with_weekday(&self) -> String {
        format!("{} ({})", self.to_iso(), self.weekday_ko())
    }

    pub fn year_month(&self) -> YearMonth {
        YearMonth {
            year: self.year,
            month: self.month,
        }
    }
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// A `YYYYMM` contract month used by the MOLIT real-transaction APIs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct YearMonth {
    pub year: i32,
    pub month: u8,
}

impl YearMonth {
    pub fn new(year: i32, month: u8) -> Result<YearMonth, String> {
        if !(1..=12).contains(&month) {
            return Err(format!("월이 올바르지 않습니다: {month}"));
        }
        Ok(YearMonth { year, month })
    }

    pub fn parse_compact(text: &str) -> Result<YearMonth, String> {
        let s = text.trim();
        if s.len() != 6 || !s.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!("YYYYMM 형식이 아닙니다: '{text}'"));
        }
        let year: i32 = s[0..4]
            .parse()
            .map_err(|_| format!("연도 오류: '{text}'"))?;
        let month: u8 = s[4..6].parse().map_err(|_| format!("월 오류: '{text}'"))?;
        YearMonth::new(year, month)
    }

    pub fn prev(&self) -> YearMonth {
        if self.month == 1 {
            YearMonth {
                year: self.year - 1,
                month: 12,
            }
        } else {
            YearMonth {
                year: self.year,
                month: self.month - 1,
            }
        }
    }

    /// The last `count` months ending at `self`, oldest first.
    pub fn trailing(&self, count: usize) -> Vec<YearMonth> {
        let mut out = Vec::with_capacity(count);
        let mut cur = *self;
        for _ in 0..count {
            out.push(cur);
            cur = cur.prev();
        }
        out.reverse();
        out
    }

    pub fn to_compact(&self) -> String {
        format!("{:04}{:02}", self.year, self.month)
    }
}

/// Current date in KST (UTC+9) from the system clock.
pub fn today_kst() -> Date {
    today_kst_at(SystemTime::now())
}

fn today_kst_at(now: SystemTime) -> Date {
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Date::from_days((secs + 9 * 3600).div_euclid(86_400))
}

/// Current UTC timestamp formatted for iCalendar `DTSTAMP` (`YYYYMMDDTHHMMSSZ`).
pub fn now_utc_ics() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let d = Date::from_days(days);
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        d.year,
        d.month,
        d.day,
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    )
}

/// `2026-12-31T07:45+09:00` style timestamp for reports (KST).
pub fn now_kst_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let local = secs + 9 * 3600;
    let d = Date::from_days(local.div_euclid(86_400));
    let sod = local.rem_euclid(86_400);
    format!(
        "{}T{:02}:{:02}:{:02}+09:00",
        d.to_iso(),
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn epoch_and_roundtrip() {
        assert_eq!(Date::new(1970, 1, 1).unwrap().to_days(), 0);
        for days in [-1000i64, -1, 0, 1, 59, 60, 365, 20_776, 30_000] {
            let d = Date::from_days(days);
            assert_eq!(d.to_days(), days, "{d:?}");
        }
    }

    #[test]
    fn known_dates_and_weekdays() {
        assert_eq!(Date::new(2026, 12, 31).unwrap().weekday_ko(), "목");
        assert_eq!(Date::new(2026, 1, 1).unwrap().weekday_ko(), "목");
        assert_eq!(Date::new(2024, 2, 29).unwrap().weekday_ko(), "목");
        assert_eq!(Date::new(2000, 1, 1).unwrap().weekday_ko(), "토");
    }

    #[test]
    fn add_days_crosses_months_and_years() {
        let d = Date::parse_iso("2026-12-20").unwrap();
        assert_eq!(d.add_days(14).to_iso(), "2027-01-03");
        assert_eq!(d.add_days(30).to_iso(), "2027-01-19");
        assert_eq!(
            Date::parse_iso("2024-02-28").unwrap().add_days(1).to_iso(),
            "2024-02-29"
        );
        assert_eq!(
            Date::parse_iso("2024-02-28").unwrap().add_days(2).to_iso(),
            "2024-03-01"
        );
        assert_eq!(d.add_days(-20).to_iso(), "2026-11-30");
    }

    #[test]
    fn rejects_bad_dates() {
        assert!(Date::parse_iso("2026-02-30").is_err());
        assert!(Date::parse_iso("2026-13-01").is_err());
        assert!(Date::parse_iso("2026/01/01").is_err());
        assert!(Date::parse_iso("2026-1-1").is_err());
        assert!(Date::parse_iso("2025-02-29").is_err());
        assert!(Date::parse_iso(" 2026-01-01 ").is_ok());
    }

    #[test]
    fn trailing_months_oldest_first() {
        let ym = YearMonth::new(2026, 2).unwrap();
        let list: Vec<String> = ym.trailing(4).iter().map(|m| m.to_compact()).collect();
        assert_eq!(list, vec!["202511", "202512", "202601", "202602"]);
        assert_eq!(ym.trailing(12).len(), 12);
        assert_eq!(ym.trailing(12)[0].to_compact(), "202503");
        assert_eq!(
            YearMonth::parse_compact("202612").unwrap(),
            YearMonth::new(2026, 12).unwrap()
        );
        assert!(YearMonth::parse_compact("20261").is_err());
        assert!(YearMonth::parse_compact("202613").is_err());
    }

    #[test]
    fn kst_today_shifts_by_nine_hours() {
        // 2026-12-30 16:30 UTC == 2026-12-31 01:30 KST
        let utc = UNIX_EPOCH + Duration::from_secs(1_798_648_200);
        assert_eq!(today_kst_at(utc).to_iso(), "2026-12-31");
        // 2026-12-30 14:30 UTC == 2026-12-30 23:30 KST
        let utc = UNIX_EPOCH + Duration::from_secs(1_798_641_000);
        assert_eq!(today_kst_at(utc).to_iso(), "2026-12-30");
    }

    #[test]
    fn iso_with_weekday_includes_korean_day() {
        assert_eq!(
            Date::parse_iso("2026-12-31").unwrap().to_iso_with_weekday(),
            "2026-12-31 (목)"
        );
    }
}
