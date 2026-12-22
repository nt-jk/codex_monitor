//! 상세를 연 탭만 받는 응답입니다. 명령, 경로, 이벤트 본문과 큐 항목은 보내지 않습니다.
use super::{App, Control};
use crate::{activity::Monitor, model::Thread};
use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::oneshot;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DetailQuery {
    thread_id: String,
}

pub(super) async fn detail(
    State(app): State<Arc<App>>,
    params: Result<Query<DetailQuery>, QueryRejection>,
) -> Result<Json<Value>, StatusCode> {
    let Query(query) = params.map_err(|_| StatusCode::BAD_REQUEST)?;
    if query.thread_id.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let (sender, result) = oneshot::channel();
    app.controls
        .try_send(Control::Detail(query.thread_id, sender))
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    result
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map(Json)
        .ok_or(StatusCode::FORBIDDEN)
}

pub(super) fn render(monitor: &Monitor, id: &str, thread: Option<&Thread>) -> Value {
    let activity = match monitor.snapshot(id) {
        None => json!({"status":"loading"}),
        Some(Err(_)) => json!({"status":"unavailable"}),
        Some(Ok(s)) if !s.fresh() => json!({"status":"stale","checkedAt":s.at}),
        Some(Ok(s)) => {
            let current = s.current(thread, true);
            let mut pending = s.pending_questions();
            let questions: Vec<_> = pending
                .by_ref()
                .take(if current { 16 } else { 0 })
                .map(|q| json!({"title":q.title,"options":q.options}))
                .collect();
            let events: Vec<_> = s
                .active_events(thread, true)
                .map(|e| json!({"kind":e.kind,"at":e.at}))
                .collect();
            json!({
                "status":"ready", "checkedAt":s.at,
                "partial":s.partial || (current && pending.next().is_some()),
                "questions":questions, "events":events,
                "facts":if current { json!(s.facts) } else { json!({}) },
                "recent":if current { &s.recent[..] } else { &[] }
            })
        }
    };
    let queue = match monitor.queue(id) {
        None => json!({"status":"loading"}),
        Some(Err(_)) => json!({"status":"unavailable"}),
        Some(Ok(q)) if !q.fresh() => json!({"status":"stale","checkedAt":q.at}),
        Some(Ok(q)) => {
            json!({"status":"ready","checkedAt":q.at,"partial":q.partial,"count":q.count})
        }
    };
    json!({"threadId":id,"activity":activity,"queue":queue})
}
