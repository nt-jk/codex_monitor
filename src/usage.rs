//! 계정 전체의 한도와 Thread별 최근 토큰 사용량을 별도 자료형으로 표현합니다.
//! 필드가 없다는 상태(Option::None)를 실제 0 사용량과 구분하며 누적 토큰으로 컨텍스트를 계산하지 않습니다.

//! Read-only account quota windows and received per-thread token snapshots.
use anyhow::{Result, ensure};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::collections::BTreeMap;

pub const WEEK_MINUTES: i64 = 7 * 24 * 60;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitWindow {
    // 사용률(계정 전체)과 컨텍스트 토큰 수(개별 Thread)는 서로 단위와 범위가 다릅니다.
    pub used_percent: i32,
    pub window_duration_mins: Option<i64>,
    pub resets_at: Option<i64>,
}
impl RateLimitWindow {
    /// 검증된 사용률에서 남은 비율을 계산합니다. 100% 초과 사용은 남음 0%로 제한합니다.
    /// 음수 사용률 거부는 AccountRateLimits::validate가 먼저 수행해야 합니다.
    pub fn remaining_percent(&self) -> i32 {
        (100 - self.used_percent).max(0)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitSnapshot {
    pub limit_id: Option<String>,
    pub limit_name: Option<String>,
    pub primary: Option<RateLimitWindow>,
    pub secondary: Option<RateLimitWindow>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRateLimits {
    pub rate_limits: RateLimitSnapshot,
    pub rate_limits_by_limit_id: Option<BTreeMap<String, RateLimitSnapshot>>,
}
impl AccountRateLimits {
    /// 기본/개별 버킷의 모든 창을 순회해 음수 사용률을 거부합니다.
    /// 선택 필드 누락은 그대로 유지하며 값이 없다는 이유로 0 사용량을 만들지 않습니다.
    pub fn validate(&self) -> Result<()> {
        // once는 기본 응답 하나를, chain은 뒤의 버킷 응답들을 이어서 순회하게 합니다.
        for snapshot in std::iter::once(&self.rate_limits).chain(
            self.rate_limits_by_limit_id
                .iter()
                .flat_map(|buckets| buckets.values()),
        ) {
            // Option::iter()는 Some이면 한 항목, None이면 빈 반복자가 되어 누락된 창을 건너뜁니다.
            for window in snapshot.primary.iter().chain(&snapshot.secondary) {
                ensure!(
                    window.used_percent >= 0,
                    "Invalid negative rate-limit usage"
                );
            }
        }
        Ok(())
    }

    // A weekly window can be primary OR secondary. Never infer its duration
    // from its position, and prefer the authoritative multi-bucket response.
    /// primary/secondary의 위치 대신 10080분이라는 기간으로 주간 창을 고릅니다.
    /// 버킷별 응답이 있으면 그것을 우선하며, 반환값은 원본의 이름·한도를 빌린 참조입니다.
    /// 빈 버킷 맵이 명시적으로 제공된 경우도 기본 응답으로 대체하지 않습니다.
    pub fn weekly_windows(&self) -> Vec<(&str, &RateLimitWindow)> {
        let buckets: Vec<_> = match &self.rate_limits_by_limit_id {
            Some(buckets) => buckets
                .iter()
                .map(|(key, bucket)| (key.as_str(), bucket))
                .collect(),
            None => vec![(
                self.rate_limits.limit_id.as_deref().unwrap_or("codex"),
                &self.rate_limits,
            )],
        };
        buckets
            .into_iter()
            .flat_map(|(key, bucket)| {
                let label = bucket
                    .limit_name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(key);
                bucket
                    .primary
                    .iter()
                    .chain(&bucket.secondary)
                    .filter(|window| window.window_duration_mins == Some(WEEK_MINUTES))
                    .map(move |window| (label, window))
            })
            .collect()
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageBreakdown {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadTokenUsage {
    // Option<u64>는 값 누락을 표현하고 u64는 JSON의 음수 토큰 수를 역직렬화 때 거부합니다.
    // Deliberately do not use cumulative `total` as context occupancy.
    pub last: TokenUsageBreakdown,
    #[serde(default, deserialize_with = "read_total")]
    pub total: Option<u64>,
    pub model_context_window: Option<u64>,
}
fn read_total<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Ok(serde_json::Value::deserialize(d)?["totalTokens"].as_u64())
}
impl ThreadTokenUsage {
    /// Match Codex 0.167.1 TokenUsage::percent_of_context_window_remaining.
    /// `last.totalTokens` is the latest context count, not cumulative `total`.
    /// 최근 요청 totalTokens와 모델 한도로 남은 컨텍스트 비율을 추정합니다.
    /// 0.167.1 기준 12000토큰 보정과 반올림을 적용하며 누적 total은 쓰지 않습니다.
    /// 필수 값이 없거나 한도가 0이면 None을 반환해 미제공과 0%를 구분합니다.
    pub fn context_remaining_percent(&self) -> Option<u8> {
        const BASELINE: u64 = 12_000;
        // 이 함수의 ?는 Result가 아닌 Option에 적용되어 값이 없으면 즉시 None을 반환합니다.
        let window = self.model_context_window.filter(|window| *window > 0)?;
        let total = self.last.total_tokens?;
        if window <= BASELINE {
            return Some(0);
        }
        let usable = window - BASELINE;
        // saturating_sub는 뺄셈 결과가 음수가 될 때 0으로 멈춰 u64 언더플로를 막습니다.
        let remaining = usable.saturating_sub(total.saturating_sub(BASELINE));
        Some((100.0 * remaining as f64 / usable as f64).round() as u8)
    }
}

/// 토큰 수를 K/M/B/T 단위로 반올림하고 불필요한 소수점 0을 제거합니다.
/// 예: 305873 → 306K. 단위 경계에서는 반올림으로 1000K가 되는 대신 1M을 씁니다.
pub fn compact_tokens(value: u64) -> String {
    if value < 1000 {
        return value.to_string();
    }
    let (scale, suffix) = [
        (999_500_000_000, 1_000_000_000_000.0, "T"),
        (999_500_000, 1_000_000_000.0, "B"),
        (999_500, 1_000_000.0, "M"),
    ]
    .into_iter()
    .find(|(threshold, _, _)| value >= *threshold)
    .map(|(_, scale, suffix)| (scale, suffix))
    .unwrap_or((1000.0, "K"));
    let scaled = value as f64 / scale;
    let digits = if scaled < 10.0 {
        2
    } else if scaled < 100.0 {
        1
    } else {
        0
    };
    let mut text = format!("{scaled:.digits$}");
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    format!("{text}{suffix}")
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageNotification {
    pub thread_id: String,
    pub turn_id: String,
    pub token_usage: ThreadTokenUsage,
}

#[derive(Clone, Debug)]
pub struct TokenUsageObservation {
    // received는 알림 출처라면 수신 시각, SessionLog 출처라면 파일 레코드의 기록 시각입니다.
    pub usage: ThreadTokenUsage,
    pub received: DateTime<Utc>,
    pub source: TokenUsageSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenUsageSource {
    Notification,
    SessionLog,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    /// 최근 total과 12000토큰 보정, 한도 초과 및 값 누락에 대한 잔여율 계산을 검증합니다.
    fn codex_context_percentage_uses_last_total_and_baseline() {
        let mut usage = ThreadTokenUsage {
            last: TokenUsageBreakdown {
                input_tokens: 305790,
                output_tokens: 83,
                total_tokens: Some(305873),
            },
            total: None,
            model_context_window: Some(760000),
        };
        assert_eq!(usage.context_remaining_percent(), Some(61));
        assert_eq!(compact_tokens(usage.last.total_tokens.unwrap()), "306K");
        for (tokens, expected) in [(0, 100), (12000, 100), (760000, 0), (900000, 0)] {
            usage.last.total_tokens = Some(tokens);
            assert_eq!(usage.context_remaining_percent(), Some(expected));
        }
        usage.model_context_window = Some(12000);
        assert_eq!(usage.context_remaining_percent(), Some(0));
        usage.model_context_window = None;
        assert!(usage.context_remaining_percent().is_none());
        usage.model_context_window = Some(760000);
        usage.last.total_tokens = None;
        assert!(usage.context_remaining_percent().is_none());
    }

    #[test]
    /// 토큰 단위 변환의 자리수·반올림과 K/M/B/T 경계를 검증합니다.
    fn compact_token_units_follow_codex_rounding_and_unit_boundaries() {
        for (value, text) in [
            (0, "0"),
            (999, "999"),
            (1000, "1K"),
            (1234, "1.23K"),
            (12345, "12.3K"),
            (305873, "306K"),
            (760000, "760K"),
            (999500, "1M"),
            (999500000, "1B"),
            (999500000000, "1T"),
        ] {
            assert_eq!(compact_tokens(value), text);
        }
    }

    #[test]
    /// 주간 창을 기간으로 식별하고 여러 버킷·한도 초과 사용률을 처리하는지 검증합니다.
    fn weekly_windows_follow_duration_and_all_buckets_not_position() {
        let limits: AccountRateLimits = serde_json::from_value(json!({
            "rateLimits":{"primary":{"usedPercent":99,"windowDurationMins":10080}},
            "rateLimitsByLimitId":{
                "codex":{"primary":{"usedPercent":9,"windowDurationMins":10080}},
                "other":{"limitName":"Other model","primary":{"usedPercent":20,"windowDurationMins":300},
                    "secondary":{"usedPercent":101,"windowDurationMins":10080}},
                "unknown":{"primary":{"usedPercent":1,"windowDurationMins":null}}
            }
        })).unwrap();
        limits.validate().unwrap();
        let windows = limits.weekly_windows();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].0, "codex");
        assert_eq!(windows[0].1.remaining_percent(), 91);
        assert_eq!(windows[1].0, "Other model");
        assert_eq!(windows[1].1.remaining_percent(), 0);
    }

    #[test]
    /// 필수 응답 누락·null·음수 사용률을 구분하고 가짜 0 사용량을 만들지 않는지 검증합니다.
    fn missing_null_and_malformed_limits_do_not_become_zero_usage() {
        assert!(serde_json::from_value::<AccountRateLimits>(json!({})).is_err());
        for value in [
            json!({"rateLimits":{}}),
            json!({"rateLimits":{"primary":null,"secondary":null}}),
        ] {
            let limits: AccountRateLimits = serde_json::from_value(value).unwrap();
            assert!(limits.weekly_windows().is_empty());
        }
        let bad: AccountRateLimits = serde_json::from_value(json!({
            "rateLimits":{"secondary":{"usedPercent":-1,"windowDurationMins":10080}}
        }))
        .unwrap();
        assert!(bad.validate().is_err());
    }
}
