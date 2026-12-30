//! Statistics over normalized real-transaction rows (pure functions, unit-tested).

use crate::adapters::RawDeal;
use crate::json::JsonValue;

/// Area buckets used for the 평형별 summary (전용면적 ㎡).
pub const AREA_BUCKETS: [&str; 4] = ["59㎡ 이하", "60~85㎡", "86~135㎡", "136㎡ 초과"];

pub fn area_bucket(area_m2: f64) -> &'static str {
    if area_m2 <= 59.0 {
        AREA_BUCKETS[0]
    } else if area_m2 <= 85.0 {
        AREA_BUCKETS[1]
    } else if area_m2 <= 135.0 {
        AREA_BUCKETS[2]
    } else {
        AREA_BUCKETS[3]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PriceStats {
    pub count: usize,
    pub median_won: i64,
    pub min_won: i64,
    pub max_won: i64,
    pub mean_won: i64,
}

/// Median (even counts: mean of the two middle values, rounded to 원).
pub fn median_won(values: &[i64]) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let n = sorted.len();
    if n % 2 == 1 {
        Some(sorted[n / 2])
    } else {
        let sum = sorted[n / 2 - 1] as i128 + sorted[n / 2] as i128;
        Some(((sum as f64) / 2.0).round() as i64)
    }
}

pub fn price_stats(values: &[i64]) -> Option<PriceStats> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let n = sorted.len();
    let sum: i128 = sorted.iter().map(|v| *v as i128).sum();
    Some(PriceStats {
        count: n,
        median_won: median_won(&sorted)?,
        min_won: sorted[0],
        max_won: sorted[n - 1],
        mean_won: (sum as f64 / n as f64).round() as i64,
    })
}

impl PriceStats {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::obj(vec![
            ("count", JsonValue::Int(self.count as i64)),
            ("median_won", JsonValue::Int(self.median_won)),
            ("min_won", JsonValue::Int(self.min_won)),
            ("max_won", JsonValue::Int(self.max_won)),
            ("mean_won", JsonValue::Int(self.mean_won)),
        ])
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RentSummary {
    pub jeonse_count: usize,
    pub jeonse_median_deposit_won: Option<i64>,
    pub jeonse_min_won: Option<i64>,
    pub jeonse_max_won: Option<i64>,
    pub wolse_count: usize,
    pub wolse_median_deposit_won: Option<i64>,
    pub wolse_median_monthly_rent_won: Option<i64>,
}

impl RentSummary {
    pub fn to_json(&self) -> JsonValue {
        let opt = |o: Option<i64>| match o {
            Some(v) => JsonValue::Int(v),
            None => JsonValue::Null,
        };
        JsonValue::obj(vec![
            (
                "jeonse",
                JsonValue::obj(vec![
                    ("count", JsonValue::Int(self.jeonse_count as i64)),
                    ("median_deposit_won", opt(self.jeonse_median_deposit_won)),
                    ("min_deposit_won", opt(self.jeonse_min_won)),
                    ("max_deposit_won", opt(self.jeonse_max_won)),
                ]),
            ),
            (
                "wolse",
                JsonValue::obj(vec![
                    ("count", JsonValue::Int(self.wolse_count as i64)),
                    ("median_deposit_won", opt(self.wolse_median_deposit_won)),
                    (
                        "median_monthly_rent_won",
                        opt(self.wolse_median_monthly_rent_won),
                    ),
                ]),
            ),
        ])
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScopeStats {
    pub sale: Option<PriceStats>,
    pub sale_by_area: Vec<(&'static str, PriceStats)>,
    pub rent: RentSummary,
    pub jeonse_ratio_pct: Option<f64>,
}

/// Keep rows of one legal dong (법정동명 = `umdNm`).
pub fn filter_dong<'a>(rows: &'a [RawDeal], dong: &str) -> Vec<&'a RawDeal> {
    rows.iter()
        .filter(|r| r.umd_nm.trim() == dong.trim())
        .collect()
}

/// Aggregate one scope (either the whole 시군구 or one 법정동).
pub fn compute_scope<'a, I>(rows: I) -> ScopeStats
where
    I: IntoIterator<Item = &'a RawDeal>,
{
    let mut sale_prices: Vec<i64> = Vec::new();
    let mut bucket_prices: [Vec<i64>; 4] = Default::default();
    let mut jeonse_deposits: Vec<i64> = Vec::new();
    let mut wolse_deposits: Vec<i64> = Vec::new();
    let mut wolse_rents: Vec<i64> = Vec::new();

    for row in rows {
        if row.canceled {
            continue;
        }
        if let Some(price) = row.price_won {
            if price > 0 {
                sale_prices.push(price);
                let idx = AREA_BUCKETS
                    .iter()
                    .position(|b| *b == area_bucket(row.area_m2))
                    .unwrap_or(0);
                bucket_prices[idx].push(price);
            }
        }
        if let Some(deposit) = row.deposit_won {
            let monthly = row.monthly_rent_won.unwrap_or(0);
            if monthly <= 0 {
                if deposit > 0 {
                    jeonse_deposits.push(deposit);
                }
            } else {
                wolse_deposits.push(deposit.max(0));
                wolse_rents.push(monthly);
            }
        }
    }

    let sale = price_stats(&sale_prices);
    let mut sale_by_area = Vec::new();
    for (idx, bucket) in AREA_BUCKETS.iter().enumerate() {
        if let Some(stats) = price_stats(&bucket_prices[idx]) {
            sale_by_area.push((*bucket, stats));
        }
    }

    let jeonse_median = median_won(&jeonse_deposits);
    let jeonse_ratio_pct = match (&sale, jeonse_median) {
        (Some(s), Some(j)) if s.median_won > 0 => {
            Some(((j as f64 / s.median_won as f64) * 100.0 * 10.0).round() / 10.0)
        }
        _ => None,
    };

    let mut jeonse_sorted = jeonse_deposits.clone();
    jeonse_sorted.sort_unstable();
    let rent = RentSummary {
        jeonse_count: jeonse_deposits.len(),
        jeonse_median_deposit_won: jeonse_median,
        jeonse_min_won: jeonse_sorted.first().copied(),
        jeonse_max_won: jeonse_sorted.last().copied(),
        wolse_count: wolse_deposits.len(),
        wolse_median_deposit_won: median_won(&wolse_deposits),
        wolse_median_monthly_rent_won: median_won(&wolse_rents),
    };

    ScopeStats {
        sale,
        sale_by_area,
        rent,
        jeonse_ratio_pct,
    }
}

/// Add 만원 amounts with commas / 원 formatting helpers live in `report`.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::mock::{rent, sale};

    #[test]
    fn area_buckets_at_boundaries() {
        assert_eq!(area_bucket(10.0), "59㎡ 이하");
        assert_eq!(area_bucket(59.0), "59㎡ 이하");
        assert_eq!(area_bucket(59.01), "60~85㎡");
        assert_eq!(area_bucket(85.0), "60~85㎡");
        assert_eq!(area_bucket(85.5), "86~135㎡");
        assert_eq!(area_bucket(135.0), "86~135㎡");
        assert_eq!(area_bucket(135.1), "136㎡ 초과");
    }

    #[test]
    fn median_odd_even_and_empty() {
        assert_eq!(median_won(&[]), None);
        assert_eq!(median_won(&[5]), Some(5));
        assert_eq!(median_won(&[1, 3, 2]), Some(2));
        assert_eq!(median_won(&[1, 2, 3, 4]), Some(3)); // 2.5 rounds to 3 (half away from zero)
        assert_eq!(median_won(&[10, 20, 30, 40]), Some(25));
        assert_eq!(median_won(&[500_000_000, 1_000_000_000]), Some(750_000_000));
    }

    #[test]
    fn price_stats_basic() {
        let s = price_stats(&[3, 1, 2]).unwrap();
        assert_eq!(s.count, 3);
        assert_eq!(s.min_won, 1);
        assert_eq!(s.max_won, 3);
        assert_eq!(s.median_won, 2);
        assert_eq!(s.mean_won, 2);
        assert!(price_stats(&[]).is_none());
    }

    #[test]
    fn scope_stats_excludes_canceled_and_splits_rent() {
        let mut canceled = sale("취소", "등촌동", 84.0, 9_000_000_000);
        canceled.canceled = true;
        let rows = [
            sale("A", "등촌동", 59.5, 500_000_000),
            sale("B", "등촌동", 84.5, 700_000_000),
            sale("C", "등촌동", 84.8, 900_000_000),
            sale("D", "등촌동", 140.0, 1_500_000_000),
            canceled,
            rent("A", "등촌동", 84.5, 400_000_000, 0),
            rent("B", "등촌동", 84.5, 450_000_000, 0),
            rent("C", "등촌동", 59.5, 50_000_000, 1_000_000),
        ];
        let s = compute_scope(rows.iter());
        assert_eq!(s.sale.as_ref().unwrap().count, 4);
        assert_eq!(s.sale.as_ref().unwrap().median_won, 800_000_000);
        assert_eq!(s.sale_by_area.len(), 2);
        assert_eq!(s.sale_by_area[0].0, "60~85㎡");
        assert_eq!(s.sale_by_area[0].1.median_won, 700_000_000);
        assert_eq!(s.sale_by_area[1].0, "136㎡ 초과");
        assert_eq!(s.rent.jeonse_count, 2);
        assert_eq!(s.rent.jeonse_median_deposit_won, Some(425_000_000));
        assert_eq!(s.rent.wolse_count, 1);
        assert_eq!(s.rent.wolse_median_monthly_rent_won, Some(1_000_000));
        assert_eq!(s.jeonse_ratio_pct, Some(53.1)); // 425,000,000 / 800,000,000
    }

    #[test]
    fn ratio_is_none_without_both_sides_and_filter_dong_works() {
        let rows = vec![
            sale("A", "등촌동", 84.5, 700_000_000),
            sale("B", "화곡동", 84.5, 800_000_000),
        ];
        let dong = filter_dong(&rows, "등촌동");
        assert_eq!(dong.len(), 1);
        let s = compute_scope(dong);
        assert_eq!(s.sale.as_ref().unwrap().count, 1);
        assert!(s.rent.jeonse_median_deposit_won.is_none());
        assert!(s.jeonse_ratio_pct.is_none());
    }
}
