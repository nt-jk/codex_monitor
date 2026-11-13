//! 대화 화면의 독립 조회 작업과 메시지 필터입니다. 본문은 메모리에만 보관합니다.
//! UI가 Query를 보내면 worker가 API 응답을 Page로 바꾸고 Update로 돌려줍니다.
//! pub(crate)는 같은 crate(여기서는 이 라이브러리)의 모듈에만 공개하고 외부 이용자에게는 숨깁니다.
use crate::{client::Client, i18n::Language, model::clean};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{path::PathBuf, sync::mpsc};

/// UI에서 대화 조회 작업으로 넘기는 한 번의 요청입니다. 문자열은 요청이 직접 소유합니다.
pub(crate) struct Query {
    // UI가 조회마다 부여하는 번호입니다. Thread ID나 서버의 turn ID와는 다릅니다.
    pub generation: u64,
    pub id: String,
    // None은 최신 페이지, Some은 서버가 이전 응답에서 준 다음 페이지 위치입니다.
    pub cursor: Option<String>,
}
/// 요청의 번호와 성공/실패를 함께 돌려줘 다른 화면의 늦은 응답을 걸러낼 수 있게 합니다.
pub(crate) struct Update {
    pub generation: u64,
    pub result: Result<Page>,
}
/// 한 API 페이지에서 화면에 보여 줄 메시지와 더 오래된 페이지의 위치를 묶습니다.
pub(crate) struct Page {
    pub messages: Vec<String>,
    // None이면 후속 페이지가 없습니다. 화면 안의 스크롤 위치와는 별개입니다.
    pub next: Option<String>,
}
/// 현재 열린 대화 화면의 메모리 상태입니다. 선택 JSON이나 Codex 파일에 저장하지 않습니다.
pub(crate) struct View {
    pub id: String,
    pub generation: u64,
    // 최신 페이지의 None부터 방문한 cursor를 쌓고, 마지막 값을 빼면 앞 페이지로 돌아갑니다.
    pub cursors: Vec<Option<String>>,
    // 아직 조회 전이거나 오류가 나면 표시할 Page가 없을 수 있습니다.
    pub page: Option<Page>,
    pub error: Option<String>,
    // busy는 대화 조회가 진행 중이라는 뜻이며 Codex 작업의 Working 상태와 다릅니다.
    pub busy: bool,
    // 현재 API 페이지를 줄바꿈해 표시한 행 중 위에서 건너뛸 행 수입니다.
    pub scroll: u16,
    // UI가 조회 결과를 받은 시각입니다. 성공한 대화의 최종 변경 시각은 아닙니다.
    pub checked: Option<String>,
}
impl View {
    /// 새 대화 화면의 상태를 만듭니다.
    /// ID의 소유권을 받고 최신 페이지를 가리키지만, 생성만으로 네트워크 요청을 보내지는 않습니다.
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
    /// 대기 표시·오류·스크롤을 초기화하며, 반환한 Query를 채널에 보내는 일은 UI가 맡습니다.
    pub fn query(&mut self, generation: u64) -> Query {
        self.generation = generation;
        self.busy = true;
        self.error = None;
        self.scroll = 0;
        Query {
            generation,
            // clone은 화면이 가진 ID를 유지하면서 요청도 독립된 String을 소유하게 합니다.
            id: self.id.clone(),
            // last가 빌린 마지막 Option을 cloned로 복사하고 flatten으로 중첩 Option을 풉니다.
            cursor: self.cursors.last().cloned().flatten(),
        }
    }
}

/// 응답에서 사용자·Codex 메시지만 추려 페이지 안의 시간순으로 정렬합니다.
/// data/nextCursor를 읽고 필수 배열·텍스트 형식이나 빈 cursor가 잘못되면 페이지 전체를 Err로 반환합니다.
/// 도구 실행·reasoning은 표시하지 않으며 비텍스트 입력은 첨부 안내로 대신합니다.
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
    // 서버에 최신 턴 우선(desc)으로 요청했으므로 턴 순서만 뒤집습니다. 턴 안의 항목 순서는 유지합니다.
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
                Some("agentMessage") => {
                    let mut text = item["text"]
                        .as_str()
                        .context("Invalid agent message")?
                        .to_owned();
                    if let Some(questions) = item["questions"].as_array() {
                        for question in questions {
                            if let Some(title) = question["title"].as_str() {
                                text.push_str(if lang == Language::Kor {
                                    "\n[질문 기록 · 현재 처리 여부 미확인] "
                                } else {
                                    "\n[Recorded question · resolution unknown] "
                                });
                                text.push_str(title);
                                if let Some(options) = question["options"].as_array() {
                                    for option in options.iter().filter_map(Value::as_str) {
                                        text.push_str("\n- ");
                                        text.push_str(option);
                                    }
                                }
                            }
                        }
                    }
                    ("Codex", text)
                }
                _ => continue,
            };
            // String::len은 글자 수가 아닌 UTF-8 바이트 수입니다. 메시지 본문에서 최대 64 KiB를 표시합니다.
            // 원문 수신 자체를 제한하는 코드는 아니며, 긴 본문을 받은 뒤 표시할 부분만 자릅니다.
            let truncated = text.len() > 65536;
            let mut end = text.len().min(65536);
            // 한글처럼 여러 바이트인 문자의 중간을 자르면 패닉이 나므로 문자 경계까지 되돌립니다.
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            // 줄바꿈은 보존하고 다른 제어 문자는 clean에서 공백으로 바꿉니다.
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
/// 연결·조회·해석 오류를 Update로 전달하고 다음 요청에서 다시 연결합니다. 자동 재전송은 하지 않습니다.
/// UI가 채널을 닫으면 이 작업만 끝나며 Codex 세션을 시작·재개·중단하지 않습니다.
pub(crate) fn worker(
    path: PathBuf,
    lang: Language,
    commands: mpsc::Receiver<Query>,
    results: mpsc::Sender<Update>,
) {
    // Option<Client>는 연결 없음(None)과 재사용할 연결 있음(Some)을 표현합니다.
    let mut client = None;
    // recv는 명령이 올 때까지 이 작업 스레드만 기다립니다. 모든 송신자가 닫히면 Err로 루프가 끝납니다.
    while let Ok(mut query) = commands.recv() {
        // try_iter는 추가로 기다리지 않고 이미 쌓인 요청만 꺼내 가장 마지막 요청으로 대체합니다.
        // 이미 실행 중인 네트워크 조회는 취소하지 않으며, 늦은 결과는 UI가 generation으로 거릅니다.
        for newer in commands.try_iter() {
            query = newer;
        }
        // 즉시 실행하는 클로저 안의 ?는 worker 전체 대신 이번 조회의 Result만 실패로 만듭니다.
        let result = (|| {
            if client.is_none() {
                client = Some(Client::connect(&path)?);
            }
            // 위 연결이 성공한 경로에서는 Some이 보장됩니다. as_mut로 연결을 빌려 내부 상태를 갱신합니다.
            parse(
                client
                    .as_mut()
                    .unwrap()
                    .conversation(&query.id, query.cursor.as_deref())?,
                lang,
            )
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

    /// 알 수 없는 새 effort 문자열도 수신하고 model/effort를 기존 CLI JSON 출력에서 제외하는지 검증합니다.
    #[test]
    fn settings_remain_optional_and_private_to_display() {
        let thread: crate::model::Thread = serde_json::from_value(json!({"id":"mock","createdAt":0,"status":{"type":"idle"},"model":"future-model","reasoningEffort":"future-effort"})).unwrap();
        assert_eq!(thread.reasoning_effort.as_deref(), Some("future-effort"));
        let json = serde_json::to_value(thread).unwrap();
        assert!(json.get("model").is_none());
        assert!(json.get("reasoningEffort").is_none());
    }
    /// 도구 원문 제외, 시간순, 첨부와 긴 UTF-8 메시지 처리를 확인합니다.
    /// 가짜 응답을 직접 파싱하는 시험이므로 실제 데몬 연결이나 여러 페이지 UI 이동은 검증하지 않습니다.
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
