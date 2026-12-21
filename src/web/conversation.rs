//! 대화는 호출별 독립 연결로 한 페이지만 전달합니다. 모니터나 SSE에 본문을 남기지 않습니다.
use super::App;
use crate::{
    client::{Client, unsupported},
    history::{self, Input, Message, Page},
};
use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct HistoryQuery {
    thread_id: String,
    cursor: Option<String>,
}

pub(super) async fn history(
    State(app): State<Arc<App>>,
    params: Result<Query<HistoryQuery>, QueryRejection>,
) -> Result<Json<Value>, StatusCode> {
    let Query(query) = params.map_err(|_| StatusCode::BAD_REQUEST)?;
    if query.thread_id.is_empty()
        || query
            .cursor
            .as_ref()
            .is_some_and(|s| s.is_empty() || s.len() > 2048)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if !app.latest.borrow().allows_history(&query.thread_id) {
        return Err(StatusCode::FORBIDDEN);
    }
    // 요청 취소나 시간 초과 중에도 실제 연결이 닫힐 때까지 동시 조회 한도를 지킵니다.
    let slot = app
        .history_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let path = app.socket.clone();
    let read = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let mut client = Client::connect(&path).map_err(|_| StatusCode::BAD_GATEWAY)?;
        let page = history::read_page(&mut client, &query.thread_id, query.cursor.as_deref())
            .map_err(|e| {
                if unsupported(&e) {
                    StatusCode::NOT_IMPLEMENTED
                } else {
                    StatusCode::BAD_GATEWAY
                }
            })?;
        if page
            .next
            .as_ref()
            .is_some_and(|c| c.len() > 2048 || Some(c) == query.cursor.as_ref())
        {
            return Err(StatusCode::BAD_GATEWAY);
        }
        Ok(Json(render_page(page)))
    });
    tokio::time::timeout(Duration::from_secs(15), read)
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
}

fn render_page(page: Page) -> Value {
    let messages: Vec<_> = page
        .messages
        .into_iter()
        .map(|message| {
            let (role, mut text) = match message {
                Message::User(parts) => (
                    "user",
                    parts
                        .into_iter()
                        .map(|part| match part {
                            Input::Text(text) => text,
                            Input::Attachment => "[Attachment]".into(),
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
                Message::Agent {
                    mut text,
                    questions,
                } => {
                    for question in questions {
                        text.push('\n');
                        text.push_str(&question.title);
                        for option in question.options {
                            text.push_str("\n• ");
                            text.push_str(&option);
                        }
                    }
                    ("agent", text)
                }
            };
            let end = text.floor_char_boundary(64 * 1024);
            let truncated = end < text.len();
            text.truncate(end);
            json!({"role":role, "text":text, "truncated":truncated})
        })
        .collect();
    json!({"messages":messages,"nextCursor":page.next})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_history_is_valid_utf8_and_separates_roles() {
        let page = render_page(Page {
            messages: vec![
                Message::User(vec![Input::Text("hi".into()), Input::Attachment]),
                Message::Agent {
                    text: "가".repeat(30_000),
                    questions: vec![],
                },
            ],
            next: Some("next".into()),
        });
        assert_eq!(page["messages"][0]["text"], "hi\n[Attachment]");
        assert_eq!(page["messages"][1]["role"], "agent");
        assert_eq!(page["messages"][1]["truncated"], true);
        assert_eq!(page["messages"][1]["text"].as_str().unwrap().len(), 65535);
    }
}
