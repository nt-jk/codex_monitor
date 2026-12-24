//! RPC 응답을 직접 직렬화하지 않습니다. 공통 스트림에는 대화, 미리보기, 경로, 내부 오류가 없습니다.
use crate::{
    backend::{Monitor, RateLimitUpdate, Scope, Targets},
    i18n::Language,
    model::{Range, Thread, WaitReason, clean},
    tree,
};
use chrono::{DateTime, Utc};
use serde::Serialize;

#[derive(Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Snapshot {
    pub revision: u64,
    pub selection_version: u64,
    language: &'static str,
    scope: Scope,
    range: Range,
    source: crate::backend::Source,
    exec_error: bool,
    selected_ids: Vec<String>,
    outside_filter: usize,
    connection: &'static str,
    refreshing: bool,
    updated_at: Option<DateTime<Utc>>,
    sessions: Vec<Session>,
    tree: Vec<Node>,
    quota: Quota,
}

// 트리의 순서와 관계는 TUI와 공유합니다. 참고 부모는 sessions 및 조회 권한에 포함되지 않습니다.
#[derive(Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Node {
    id: String,
    parent_id: Option<String>,
    reference: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
}

#[derive(Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Session {
    id: String,
    title: Option<String>,
    status: &'static str,
    waits: Vec<&'static str>,
    checked_at: Option<DateTime<Utc>>,
    created_at: Option<i64>,
    model: Option<String>,
    effort: Option<String>,
    exec: bool,
    official_status: &'static str,
    context_used: Option<u64>,
    context_size: Option<u64>,
    total_tokens: Option<u64>,
    context_remaining: Option<u8>,
    selectable: bool,
    history_available: bool,
}

#[derive(Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Quota {
    status: &'static str,
    checked_at: Option<DateTime<Utc>>,
    weekly: Vec<Window>,
}
#[derive(Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Window {
    label: String,
    remaining: Option<i32>,
    resets_at: Option<i64>,
}

fn summary(text: &str) -> String {
    clean(&text.chars().take(256).collect::<String>())
}

fn title(thread: &Thread) -> Option<String> {
    thread
        .name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(summary)
}

impl Quota {
    fn new(update: Option<&RateLimitUpdate>, now: DateTime<Utc>) -> Self {
        let mut quota = Self {
            status: "loading",
            checked_at: update.map(|u| u.checked),
            weekly: vec![],
        };
        let Some(update) = update else { return quota };
        let Ok(limits) = &update.result else {
            quota.status = "unavailable";
            return quota;
        };
        for (label, window) in limits.weekly_windows() {
            let stale = (now - update.checked).num_seconds() > 90
                || window
                    .resets_at
                    .is_some_and(|reset| reset <= now.timestamp());
            quota.weekly.push(Window {
                label: summary(label),
                remaining: (!stale).then(|| window.remaining_percent()),
                resets_at: window.resets_at,
            });
        }
        quota.status = if quota.weekly.is_empty() {
            "missing"
        } else {
            "ready"
        };
        quota
    }
}

impl Snapshot {
    pub fn allows_history(&self, id: &str) -> bool {
        self.sessions
            .iter()
            .any(|s| s.id == id && s.history_available)
    }

    pub fn new(monitor: &Monitor, targets: Targets, now: DateTime<Utc>, lang: Language) -> Self {
        let state = monitor.state();
        let tree = tree::rows(&targets.ids, &state.threads)
            .into_iter()
            .map(|node| Node {
                title: if node.reference {
                    state.threads.get(&node.id).and_then(title)
                } else {
                    None
                },
                reference: node.reference,
                id: node.id,
                parent_id: node.parent,
            })
            .collect();
        let sessions = targets
            .ids
            .into_iter()
            .map(|id| {
                let row = state.session(&id, now);
                let thread = row.thread;
                Session {
                    title: thread.and_then(title),
                    waits: thread
                        .filter(|_| row.available)
                        .into_iter()
                        .flat_map(Thread::waits)
                        .map(|reason| match reason {
                            WaitReason::Approval => "approval",
                            WaitReason::UserInput => "userInput",
                        })
                        .collect(),
                    status: monitor.observed_status(&id, now),
                    official_status: row.status,
                    exec: thread.is_some_and(Thread::is_exec),
                    context_used: row.usage.and_then(|u| u.usage.last.total_tokens),
                    context_size: row.usage.and_then(|u| u.usage.model_context_window),
                    total_tokens: row.usage.and_then(|u| u.usage.total),
                    checked_at: row.checked,
                    created_at: thread.map(|t| t.created_at),
                    model: thread.and_then(|t| t.model.as_deref()).map(summary),
                    effort: thread
                        .and_then(|t| t.reasoning_effort.as_deref())
                        .map(summary),
                    context_remaining: row.usage.and_then(|u| u.usage.context_remaining_percent()),
                    selectable: monitor.selection().has(&id)
                        || (state.candidate(&id) && row.available),
                    history_available: row.available,
                    id,
                }
            })
            .collect();
        Self {
            revision: 0,
            selection_version: 0,
            language: if lang == Language::Kor { "ko" } else { "en" },
            scope: monitor.scope(),
            range: monitor.selection().list_filter,
            source: state.source,
            exec_error: state.exec_error,
            selected_ids: monitor.selection().monitor_ids(),
            outside_filter: targets.outside_filter,
            connection: if state.connection_error.is_some() {
                "unavailable"
            } else if state.last_update.is_none() {
                "loading"
            } else {
                "ready"
            },
            refreshing: monitor.refreshing(),
            updated_at: state.last_update,
            sessions,
            tree,
            quota: Quota::new(state.quota.as_ref(), now),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expired_quota_and_zero_remaining_are_distinct() {
        let now = Utc::now();
        let update = RateLimitUpdate { checked: now, result: Ok(serde_json::from_value(serde_json::json!({
            "rateLimits":{"primary":{"usedPercent":100,"windowDurationMins":10080},
                          "secondary":{"usedPercent":1,"windowDurationMins":10080,"resetsAt":now.timestamp()}}
        })).unwrap()) };
        let quota = Quota::new(Some(&update), now);
        assert_eq!(quota.weekly[0].remaining, Some(0));
        assert_eq!(quota.weekly[1].remaining, None);
        assert_eq!(
            Quota::new(Some(&update), now + chrono::Duration::seconds(91)).weekly[0].remaining,
            None
        );
    }
}
