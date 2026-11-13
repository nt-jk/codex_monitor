//! 대화 화면의 독립 조회 작업과 메시지 필터입니다. 본문은 메모리에만 보관합니다.
use crate::{client::Client, i18n::Language, model::clean};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{path::PathBuf, sync::mpsc};

pub(crate) struct Query {
    pub generation: u64,
    pub id: String,
    pub cursor: Option<String>,
}
pub(crate) struct Update {
    pub generation: u64,
    pub result: Result<Page>,
}
pub(crate) struct Page {
    pub messages: Vec<String>,
    pub next: Option<String>,
}
pub(crate) struct View {
    pub id: String,
    pub generation: u64,
    pub cursors: Vec<Option<String>>,
    pub page: Option<Page>,
    pub error: Option<String>,
    pub busy: bool,
    pub scroll: u16,
    pub checked: Option<String>,
}
impl View {
    /// 새 대화 화면의 상태를 만듭니다.
    pub fn new(id: String) -> Self {
        Self {
            id,
            generation: 0,
            cursors: vec![None],
            page: None,
            error: None,
            busy: false,
            scroll: 0,
            checked: None,
        }
    }
    /// 세대 번호로 이전 화면의 늦은 응답을 구분하는 조회 요청을 만듭니다.
    pub fn query(&mut self, generation: u64) -> Query {
        self.generation = generation;
        self.busy = true;
        self.error = None;
        self.scroll = 0;
        Query {
            generation,
            id: self.id.clone(),
            cursor: self.cursors.last().cloned().flatten(),
        }
    }
}

/// 응답에서 사용자·Codex 메시지만 추려 페이지 안의 시간순으로 정렬합니다.
fn parse(value: Value, lang: Language) -> Result<Page> {
    #[derive(Deserialize)]
    struct WirePage {
        data: Vec<Value>,
        #[serde(rename = "nextCursor")]
        next: Option<String>,
    }
    let page: WirePage = serde_json::from_value(value).context("Invalid conversation page")?;
    ensure!(
        page.next.as_ref().is_none_or(|c| !c.is_empty()),
        "Empty history cursor"
    );
    let mut messages = Vec::new();
    for turn in page.data.into_iter().rev() {
        for item in turn["items"]
            .as_array()
            .context("Conversation turn missing items")?
        {
            let (role, text) = match item["type"].as_str() {
                Some("userMessage") => {
                    let mut text = String::new();
                    for input in item["content"]
                        .as_array()
                        .context("Message missing content")?
                    {
                        if input["type"] == "text" {
                            text.push_str(input["text"].as_str().context("Invalid text")?);
                        } else {
                            text.push_str(if lang == Language::Kor {
                                " [첨부] "
                            } else {
                                " [attachment] "
                            });
                        }
                    }
                    ("User", text)
                }
                Some("agentMessage") => (
                    "Codex",
                    item["text"]
                        .as_str()
                        .context("Invalid agent message")?
                        .into(),
                ),
                _ => continue,
            };
            let truncated = text.len() > 65536;
            let mut end = text.len().min(65536);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            // 줄바꿈은 보존하고 다른 제어 문자만 제거합니다.
            let body = text[..end]
                .split('\n')
                .map(clean)
                .collect::<Vec<_>>()
                .join("\n");
            messages.push(format!(
                "{role}:\n{body}{}\n",
                if truncated {
                    "\n[truncated / 표시 한도 초과]"
                } else {
                    ""
                }
            ));
        }
    }
    Ok(Page {
        messages,
        next: page.next,
    })
}

/// 세션 상태 조회와 별도 연결로 대화를 읽습니다. 대기 명령은 가장 최근 요청으로 합칩니다.
pub(crate) fn worker(
    path: PathBuf,
    lang: Language,
    commands: mpsc::Receiver<Query>,
    results: mpsc::Sender<Update>,
) {
    let mut client = None;
    while let Ok(mut query) = commands.recv() {
        for newer in commands.try_iter() {
            query = newer;
        }
        let result = (|| {
            if client.is_none() {
                client = Some(Client::connect(&path)?);
            }
            parse(
                client
                    .as_mut()
                    .unwrap()
                    .conversation(&query.id, query.cursor.as_deref())?,
                lang,
            )
        })();
        if result.is_err() {
            client = None;
        }
        if results
            .send(Update {
                generation: query.generation,
                result,
            })
            .is_err()
        {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    /// 실제 데몬에서 쓰기 없이 설정과 대화 페이지를 검증하며 본문은 출력하지 않습니다.
    #[test]
    #[ignore = "Explicit live read-only check"]
    fn live_readonly_conversation() {
        let mut client = Client::connect(&crate::client::default_socket().unwrap()).unwrap();
        let ids = client.loaded_ids().unwrap();
        assert!(!ids.is_empty());
        for id in ids.into_iter().take(2) {
            let thread = client.read_thread(&id).unwrap();
            let response = client.conversation(&id, None).unwrap();
            println!(
                "m4_session={} history_turns={} next_cursor_present={} next_cursor_null={} response_keys={:?}",
                thread.title().starts_with("M4-2"),
                response["data"].as_array().unwrap().len(),
                response.get("nextCursor").is_some(),
                response["nextCursor"].is_null(),
                response.as_object().unwrap().keys().collect::<Vec<_>>()
            );
            let page = parse(response, Language::Kor).unwrap();
            println!(
                "display_chars={} has_next={}",
                page.messages
                    .iter()
                    .map(|m| m.chars().count())
                    .sum::<usize>(),
                page.next.is_some()
            );
            println!(
                "model_present={} effort_present={} messages={}",
                thread.model.is_some(),
                thread.reasoning_effort.is_some(),
                page.messages.len()
            );
        }
    }

    /// 선택 필드의 누락/새 effort 값을 허용하고 기존 CLI JSON은 보존합니다.
    #[test]
    fn settings_remain_optional_and_private_to_display() {
        let thread: crate::model::Thread = serde_json::from_value(json!({"id":"mock","createdAt":0,"status":{"type":"idle"},"model":"future-model","reasoningEffort":"future-effort"})).unwrap();
        assert_eq!(thread.reasoning_effort.as_deref(), Some("future-effort"));
        let json = serde_json::to_value(thread).unwrap();
        assert!(json.get("model").is_none());
        assert!(json.get("reasoningEffort").is_none());
    }
    /// 도구 원문 제외, 시간순, 첨부와 긴 UTF-8 메시지 처리를 확인합니다.
    #[test]
    fn filters_and_bounds_messages() {
        let page = parse(json!({"data":[{"items":[{"type":"agentMessage","text":"가".repeat(30000)},{"type":"commandExecution","aggregatedOutput":"secret"}]},{"items":[{"type":"userMessage","content":[{"type":"text","text":"hello"},{"type":"image"}]}]}],"nextCursor":"older"}), Language::Kor).unwrap();
        assert!(page.messages[0].contains("hello"));
        assert!(page.messages[0].contains("첨부"));
        assert!(page.messages[1].contains("truncated"));
        assert!(!page.messages.join("").contains("secret"));
        assert_eq!(page.next.as_deref(), Some("older"));
        assert!(parse(json!({}), Language::Eng).is_err());
    }
}
