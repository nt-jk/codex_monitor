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
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadTokenUsage {
    // Deliberately do not use cumulative `total` as context occupancy.
    pub last: TokenUsageBreakdown,
    pub model_context_window: Option<u64>,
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
