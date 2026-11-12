//! Read-only account quota windows and received per-thread token snapshots.
use anyhow::{Result, ensure};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::collections::BTreeMap;

pub const WEEK_MINUTES: i64 = 7 * 24 * 60;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitWindow {
    pub used_percent: i32,
    pub window_duration_mins: Option<i64>,
    pub resets_at: Option<i64>,
}
impl RateLimitWindow {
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
    pub fn validate(&self) -> Result<()> {
        for snapshot in std::iter::once(&self.rate_limits).chain(
            self.rate_limits_by_limit_id
                .iter()
                .flat_map(|buckets| buckets.values()),
        ) {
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
    // Deliberately do not use cumulative `total` as context occupancy.
    pub last: TokenUsageBreakdown,
    pub model_context_window: Option<u64>,
}
impl ThreadTokenUsage {
    /// Match Codex 0.167.1 TokenUsage::percent_of_context_window_remaining.
    /// `last.totalTokens` is the latest context count, not cumulative `total`.
    pub fn context_remaining_percent(&self) -> Option<u8> {
        const BASELINE: u64 = 12_000;
        let window = self.model_context_window.filter(|window| *window > 0)?;
        let total = self.last.total_tokens?;
        if window <= BASELINE {
            return Some(0);
        }
        let usable = window - BASELINE;
        let remaining = usable.saturating_sub(total.saturating_sub(BASELINE));
        Some((100.0 * remaining as f64 / usable as f64).round() as u8)
    }
}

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
    fn codex_context_percentage_uses_last_total_and_baseline() {
        let mut usage = ThreadTokenUsage {
            last: TokenUsageBreakdown {
                input_tokens: 305790,
                output_tokens: 83,
                total_tokens: Some(305873),
            },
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
