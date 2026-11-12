use chrono::{DateTime, Days, FixedOffset, Months, TimeZone, Utc};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub fn seoul() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).unwrap()
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, ValueEnum, PartialEq, Eq)]
pub enum Range {
    #[serde(rename = "today")]
    Today,
    #[value(name = "7d")]
    #[serde(rename = "7d")]
    Week,
    #[value(name = "1mo")]
    #[serde(rename = "1mo")]
    Month,
    #[default]
    #[serde(rename = "all")]
    All,
}

impl Range {
    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Week => "7d",
            Self::Month => "1mo",
            Self::All => "All",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Today => Self::Week,
            Self::Week => Self::Month,
            Self::Month => Self::All,
            Self::All => Self::Today,
        }
    }
    pub fn contains(self, created_at: i64, now: DateTime<Utc>) -> bool {
        if self == Self::All {
            return true;
        }
        let today = now.with_timezone(&seoul()).date_naive();
        let start = match self {
            Self::Today => today,
            Self::Week => today.checked_sub_days(Days::new(6)).unwrap(),
            Self::Month => today.checked_sub_months(Months::new(1)).unwrap(),
            Self::All => unreachable!(),
        };
        let start = seoul()
            .from_local_datetime(&start.and_hms_opt(0, 0, 0).unwrap())
            .unwrap()
            .timestamp();
        created_at >= start && created_at <= now.timestamp()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Status {
    NotLoaded,
    Idle,
    SystemError,
    Active {
        #[serde(rename = "activeFlags")]
        active_flags: Vec<String>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String,
    pub created_at: i64,
    pub status: Status,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default, alias = "parent_thread_id")]
    pub parent_thread_id: Option<String>,
    #[serde(default)]
    pub source: Value,
    // Needed only for the read-only context fallback; preserve existing CLI JSON.
    #[serde(default, rename = "path", skip_serializing)]
    pub rollout_path: Option<std::path::PathBuf>,
}

impl Thread {
    pub fn title(&self) -> &str {
        self.name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.preview)
    }
    pub fn is_subagent(&self) -> bool {
        self.parent_thread_id.is_some()
            || self.source.get("subAgent").is_some()
            || self.source.get("subagent").is_some()
            || matches!(self.source.as_str(), Some("subAgent" | "subagent"))
    }
    pub fn label(&self) -> &'static str {
        match &self.status {
            Status::Active { active_flags }
                if active_flags
                    .iter()
                    .any(|s| s == "waitingOnApproval" || s == "waitingOnUserInput") =>
            {
                "Needs input"
            }
            Status::Active { .. } => "Working",
            Status::Idle => "Ready",
            Status::SystemError if !self.is_subagent() => "Error",
            Status::SystemError | Status::NotLoaded => "Inactive",
            Status::Unknown => "Unknown",
        }
    }
    pub fn waiting_reason(&self) -> &'static str {
        if let Status::Active { active_flags } = &self.status {
            if active_flags.iter().any(|s| s == "waitingOnApproval") {
                return "Approval";
            }
            if active_flags.iter().any(|s| s == "waitingOnUserInput") {
                return "User input";
            }
        }
        ""
    }
}

pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn official_status_mapping_and_unknown() {
        for (status, source, expected) in [
            (json!({"type":"idle"}), json!("cli"), "Ready"),
            (json!({"type":"notLoaded"}), json!("cli"), "Inactive"),
            (json!({"type":"systemError"}), json!("cli"), "Error"),
            (
                json!({"type":"systemError"}),
                json!({"subAgent":{}}),
                "Inactive",
            ),
            (
                json!({"type":"active","activeFlags":[]}),
                json!("cli"),
                "Working",
            ),
            (
                json!({"type":"active","activeFlags":["waitingOnApproval"]}),
                json!("cli"),
                "Needs input",
            ),
            (
                json!({"type":"active","activeFlags":["waitingOnUserInput"]}),
                json!("cli"),
                "Needs input",
            ),
            (json!({"type":"futureState"}), json!("cli"), "Unknown"),
        ] {
            let thread: Thread = serde_json::from_value(
                json!({"id":"test", "createdAt":0,"status":status,"source":source}),
            )
            .unwrap();
            assert_eq!(thread.label(), expected);
        }
    }
    #[test]
    fn calendar_boundaries_in_seoul() {
        for (now, range, first) in [
            (
                "2026-11-11T00:00:00+09:00",
                Range::Today,
                "2026-11-11T00:00:00+09:00",
            ),
            (
                "2026-01-02T12:00:00+09:00",
                Range::Week,
                "2025-12-27T00:00:00+09:00",
            ),
            (
                "2026-03-31T12:00:00+09:00",
                Range::Month,
                "2026-02-28T00:00:00+09:00",
            ),
            (
                "2024-03-31T12:00:00+09:00",
                Range::Month,
                "2024-02-29T00:00:00+09:00",
            ),
        ] {
            let now = DateTime::parse_from_rfc3339(now)
                .unwrap()
                .with_timezone(&Utc);
            let first = DateTime::parse_from_rfc3339(first).unwrap().timestamp();
            assert!(range.contains(first, now));
            assert!(!range.contains(first - 1, now));
            assert!(!range.contains(now.timestamp() + 1, now));
        }
    }
}
