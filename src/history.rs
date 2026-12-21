//! 대화 화면의 독립 조회 작업과 메시지 필터입니다. 본문은 메모리에만 보관합니다.
//! Reader는 최신 요청의 구조화된 메시지와 다음 커서를 전달합니다. 표시 형식은 UI가 정합니다.
//! pub(crate)는 같은 crate(여기서는 이 라이브러리)의 모듈에만 공개하고 외부 이용자에게는 숨깁니다.
use crate::client::Client;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{path::PathBuf, sync::mpsc};

struct Query {
    generation: u64,
    id: String,
    cursor: Option<String>,
}

struct Update {
    generation: u64,
    result: Result<Page>,
}

/// 대화 한 건을 보는 소비자마다 요청 세대를 독립적으로 유지합니다.
pub(crate) struct Reader {
    commands: mpsc::Sender<Query>,
    results: mpsc::Receiver<Update>,
    generation: u64,
}
impl Reader {
    pub fn new(path: PathBuf) -> Self {
        let (commands, receiver) = mpsc::channel();
        let (sender, results) = mpsc::channel();
        std::thread::spawn(move || worker(path, receiver, sender));
        Self {
            commands,
            results,
            generation: 0,
        }
    }

    pub fn request(&mut self, id: &str, cursor: Option<String>) -> Result<()> {
        self.generation += 1;
        self.commands.send(Query {
            generation: self.generation,
            id: id.to_owned(),
            cursor,
        })?;
        Ok(())
    }

    /// 새 화면을 열거나 페이지를 바꾼 뒤 도착한 이전 요청 결과는 성공·실패 모두 버립니다.
    pub fn take_result(&self) -> Option<Result<Page>> {
        self.results
            .try_iter()
            .find(|update| update.generation == self.generation)
            .map(|update| update.result)
    }
}

pub(crate) struct Page {
    pub messages: Vec<Message>,
    pub next: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Message {
    User(Vec<Input>),
    Agent {
        text: String,
        questions: Vec<Question>,
    },
}

#[derive(Debug, PartialEq)]
pub(crate) enum Input {
    Text(String),
    Attachment,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Question {
    pub title: String,
    pub options: Vec<String>,
}

/// 요청별 독립 연결에서 TUI와 같은 메시지 필터를 적용합니다.
pub(crate) fn read_page(client: &mut Client, id: &str, cursor: Option<&str>) -> Result<Page> {
    parse(client.conversation(id, cursor)?)
}

/// 사용자·Codex 메시지를 페이지 안의 시간순으로 보존합니다. 도구 출력과 첨부 내용은 제외합니다.
/// 필수 배열·텍스트 형식이나 빈 cursor가 잘못되면 페이지 전체를 Err로 반환합니다.
fn parse(value: Value) -> Result<Page> {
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
    // 서버에 최신 턴 우선(desc)으로 요청했으므로 턴 순서만 뒤집습니다. 턴 안의 항목 순서는 유지합니다.
    for turn in page.data.into_iter().rev() {
        for item in turn["items"]
            .as_array()
            .context("Conversation turn missing items")?
        {
            let message = match item["type"].as_str() {
                Some("userMessage") => {
                    let mut inputs = Vec::new();
                    for input in item["content"]
                        .as_array()
                        .context("Message missing content")?
                    {
                        inputs.push(if input["type"] == "text" {
                            Input::Text(input["text"].as_str().context("Invalid text")?.to_owned())
                        } else {
                            Input::Attachment
                        });
                    }
                    Message::User(inputs)
                }
                Some("agentMessage") => {
                    let text = item["text"]
                        .as_str()
                        .context("Invalid agent message")?
                        .to_owned();
                    let questions = item["questions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|q| {
                            let title = q["title"].as_str()?.to_owned();
                            let options = q["options"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect();
                            Some(Question { title, options })
                        })
                        .collect();
                    Message::Agent { text, questions }
                }
                _ => continue,
            };
            messages.push(message);
        }
    }
    Ok(Page {
        messages,
        next: page.next,
    })
}

/// 세션 상태 조회와 별도 연결로 대화를 읽습니다. 대기 명령은 가장 최근 요청으로 합칩니다.
/// 연결·조회·해석 오류를 Update로 전달하고 다음 요청에서 다시 연결합니다. 자동 재전송은 하지 않습니다.
/// UI가 채널을 닫으면 이 작업만 끝나며 Codex 세션을 시작·재개·중단하지 않습니다.
fn worker(path: PathBuf, commands: mpsc::Receiver<Query>, results: mpsc::Sender<Update>) {
    // Option<Client>는 연결 없음(None)과 재사용할 연결 있음(Some)을 표현합니다.
    let mut client = None;
    // recv는 명령이 올 때까지 이 작업 스레드만 기다립니다. 모든 송신자가 닫히면 Err로 루프가 끝납니다.
    while let Ok(mut query) = commands.recv() {
        // try_iter는 추가로 기다리지 않고 이미 쌓인 요청만 꺼내 가장 마지막 요청으로 대체합니다.
        // 이미 실행 중인 네트워크 조회는 취소하지 않으며, 늦은 결과는 Reader가 generation으로 거릅니다.
        for newer in commands.try_iter() {
            query = newer;
        }
        // 즉시 실행하는 클로저 안의 ?는 worker 전체 대신 이번 조회의 Result만 실패로 만듭니다.
        let result = (|| {
            if client.is_none() {
                client = Some(Client::connect(&path)?);
            }
            // 위 연결이 성공한 경로에서는 Some이 보장됩니다. as_mut로 연결을 빌려 내부 상태를 갱신합니다.
            read_page(client.as_mut().unwrap(), &query.id, query.cursor.as_deref())
        })();
        if result.is_err() {
            // 파싱 오류도 포함해 실패한 연결을 버립니다. 다음 조회에서 연결 상태를 새로 확인합니다.
            client = None;
        }
        // send가 실패하면 결과를 받을 UI가 사라졌으므로 더 조회하지 않고 종료합니다.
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
    /// ignore 때문에 기본 cargo test에서는 실행하지 않으며, Loaded 중 최대 두 세션의 첫 페이지만 봅니다.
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
            let page = parse(response).unwrap();
            println!(
                "model_present={} effort_present={} messages={}",
                thread.model.is_some(),
                thread.reasoning_effort.is_some(),
                page.messages.len()
            );
        }
    }

    /// 알 수 없는 새 effort 문자열도 수신하고 model/effort를 기존 CLI JSON 출력에서 제외하는지 검증합니다.
    #[test]
    fn settings_remain_optional_and_private_to_display() {
        let thread: crate::model::Thread = serde_json::from_value(json!({"id":"mock","createdAt":0,"status":{"type":"idle"},"model":"future-model","reasoningEffort":"future-effort"})).unwrap();
        assert_eq!(thread.reasoning_effort.as_deref(), Some("future-effort"));
        let json = serde_json::to_value(thread).unwrap();
        assert!(json.get("model").is_none());
        assert!(json.get("reasoningEffort").is_none());
    }
    #[test]
    fn keeps_roles_questions_and_attachments_without_tool_output() {
        let page = parse(json!({"data":[
            {"items":[{"type":"agentMessage","text":"reply","questions":[{"title":"Which?","options":["A","B"]}]},
                      {"type":"commandExecution","aggregatedOutput":"secret"}]},
            {"items":[{"type":"userMessage","content":[{"type":"text","text":"hello"},{"type":"image"}]}]}
        ],"nextCursor":"older"})).unwrap();
        assert_eq!(
            page.messages,
            [
                Message::User(vec![Input::Text("hello".into()), Input::Attachment]),
                Message::Agent {
                    text: "reply".into(),
                    questions: vec![Question {
                        title: "Which?".into(),
                        options: vec!["A".into(), "B".into()]
                    }]
                }
            ]
        );
        assert_eq!(page.next.as_deref(), Some("older"));
        assert!(parse(json!({})).is_err());
        assert!(parse(json!({"data":[],"nextCursor":""})).is_err());
    }

    #[test]
    fn late_results_cannot_replace_a_newer_page_or_reopened_conversation() {
        let (commands, requests) = mpsc::channel();
        let (replies, results) = mpsc::channel();
        let mut reader = Reader {
            commands,
            results,
            generation: 0,
        };
        reader.request("first", None).unwrap();
        reader.request("second", None).unwrap();
        reader.request("second", Some("older".into())).unwrap();
        let old = requests.recv().unwrap();
        let previous = requests.recv().unwrap();
        let current = requests.recv().unwrap();
        assert_eq!(current.cursor.as_deref(), Some("older"));
        for query in [previous, current, old] {
            let n = query.generation;
            replies
                .send(Update {
                    generation: n,
                    result: parse(json!({"data":[],"nextCursor":n.to_string()})),
                })
                .unwrap();
        }
        assert_eq!(
            reader.take_result().unwrap().unwrap().next.as_deref(),
            Some("3")
        );
        assert!(reader.take_result().is_none());
    }
}
