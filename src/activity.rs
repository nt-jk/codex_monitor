//! 읽기 전용 추가 정보. 조회 결과와 CLI 내부의 실제 미답변 상태를 구별합니다.
use crate::{
    client::{Client, unsupported},
    model::{Status, Thread, clean},
};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    io::{Read, Write},
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

pub(crate) fn short(value: &str) -> String {
    clean(value).chars().take(1024).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Kind {
    Agent,
    Command,
    Mcp,
    Tool,
    File,
    Image,
    Retry,
    Hook,
    Review,
    Safety,
    Verification,
    Goal,
    Startup,
    Environment,
}
/// 실제 수신한 알림만 저장합니다. 서버 요청에 대한 응답이나 구독은 수행하지 않습니다.
#[derive(Clone, Debug)]
pub(crate) struct EventNote {
    thread: String,
    turn: Option<String>,
    key: String,
    pub kind: Kind,
    active: bool,
    pub detail: String,
    pub context: String,
    pub at: DateTime<Utc>,
}
impl EventNote {
    pub(crate) fn parse(value: &Value) -> Option<Self> {
        let method = value["method"].as_str()?;
        let p = &value["params"];
        let (kind, active, detail) = match method {
            "error" => (
                Kind::Retry,
                p["willRetry"].as_bool()?,
                p["error"]["message"].as_str().unwrap_or(""),
            ),
            "hook/started" | "hook/completed" if p["run"]["executionMode"] == "sync" => (
                Kind::Hook,
                method.ends_with("started"),
                p["run"]["status"].as_str().unwrap_or(""),
            ),
            "item/autoApprovalReview/started" | "item/autoApprovalReview/completed" => (
                Kind::Review,
                method.ends_with("started"),
                p["review"]["status"].as_str().unwrap_or(""),
            ),
            "model/safetyBuffering/updated" => (
                Kind::Safety,
                p["showBufferingUi"].as_bool()?,
                p["model"].as_str().unwrap_or(""),
            ),
            "model/verification" => (
                Kind::Verification,
                !p["verifications"].as_array()?.is_empty(),
                "",
            ),
            "thread/goal/updated" => (Kind::Goal, true, p["goal"]["status"].as_str()?),
            "thread/goal/cleared" => (Kind::Goal, false, ""),
            "mcpServer/startupStatus/updated" => (
                Kind::Startup,
                p["status"] == "starting",
                p["name"].as_str().unwrap_or(""),
            ),
            "thread/environment/connected" | "thread/environment/disconnected" => (
                Kind::Environment,
                method.ends_with("disconnected"),
                p["environmentId"].as_str().unwrap_or(""),
            ),
            _ => return None,
        };
        let thread = p["threadId"].as_str()?.to_owned();
        if thread.is_empty() {
            return None;
        }
        let id = p["reviewId"]
            .as_str()
            .or_else(|| p["run"]["id"].as_str())
            .or_else(|| p["name"].as_str())
            .or_else(|| p["environmentId"].as_str())
            .unwrap_or("");
        let context = match kind {
            Kind::Goal => p["goal"]["objective"].as_str(),
            Kind::Hook => p["run"]["statusMessage"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| p["run"]["eventName"].as_str()),
            Kind::Review => p["review"]["rationale"].as_str(),
            Kind::Verification => p["verifications"]
                .as_array()
                .and_then(|items| items.first())
                .and_then(Value::as_str),
            _ => None,
        };
        Some(Self {
            thread,
            turn: p["turnId"].as_str().map(str::to_owned),
            key: format!("{kind:?}:{id}"),
            kind,
            active,
            detail: short(detail),
            context: short(context.unwrap_or("")),
            at: Utc::now(),
        })
    }
}

/// 실행 중인 항목의 확인 가능한 필드만 쓰며 도구 arguments/출력 본문은 보관하지 않습니다.
fn item_context(item: &Value) -> Option<String> {
    let text = match item["type"].as_str()? {
        "commandExecution" => item["command"].as_str()?.to_owned(),
        "mcpToolCall" => format!("{}/{}", item["server"].as_str()?, item["tool"].as_str()?),
        "dynamicToolCall" => {
            let tool = item["tool"].as_str()?;
            match item["namespace"].as_str().filter(|s| !s.is_empty()) {
                Some(namespace) => format!("{namespace}/{tool}"),
                None => tool.into(),
            }
        }
        "fileChange" => item["changes"].as_array()?.first()?["path"]
            .as_str()?
            .to_owned(),
        "imageGeneration" => item["revisedPrompt"].as_str()?.to_owned(),
        _ => return None,
    };
    let text = short(&text);
    (!text.trim().is_empty()).then_some(text)
}

#[derive(Clone, Debug)]
pub(crate) struct Question {
    id: String,
    message_id: String,
    pub title: String,
    pub options: Vec<String>,
}

/// The CLI and desktop send async replies in this envelope. Only user input is
/// inspected; titles or arbitrary assistant/tool text never resolve a question.
/// Keep identifiers only, never the answer text.
fn answered_question_ids(content: &Value) -> Result<HashSet<String>> {
    let mut ids = HashSet::new();
    for part in content.as_array().context("User message missing content")? {
        if part["type"] != "text" {
            continue;
        }
        let Some(text) = part["text"].as_str() else {
            continue;
        };
        let Some(body) = text
            .trim()
            .strip_prefix("<send_user_message_question_reply>")
            .and_then(|s| s.strip_suffix("</send_user_message_question_reply>"))
        else {
            continue;
        };
        let replies: Vec<Value> = serde_json::from_str(body).context("Invalid question reply")?;
        for reply in replies {
            let id = reply["questionItemId"]
                .as_str()
                .filter(|id| !id.is_empty() && id.len() <= 512)
                .context("Question reply missing valid question ID")?;
            ensure!(reply["answer"].is_string(), "Question reply missing answer");
            ensure!(
                ids.len() < 300 || ids.contains(id),
                "Question reply ID limit exceeded"
            );
            ids.insert(id.to_owned());
        }
    }
    Ok(ids)
}
#[derive(Clone, Debug)]
pub(crate) struct ActivitySnapshot {
    turn: Option<String>,
    running: bool,
    questions: Vec<Question>,
    answered: HashSet<String>,
    pub facts: BTreeMap<Kind, usize>,
    pub fact_details: BTreeMap<Kind, String>,
    pub recent: Vec<String>,
    pub partial: bool,
    pub legacy: bool,
    pub at: DateTime<Utc>,
    events: Vec<EventNote>,
}
impl ActivitySnapshot {
    fn empty(legacy: bool) -> Self {
        Self {
            turn: None,
            running: false,
            questions: vec![],
            answered: HashSet::new(),
            facts: BTreeMap::new(),
            fact_details: BTreeMap::new(),
            recent: vec![],
            partial: false,
            legacy,
            at: Utc::now(),
            events: vec![],
        }
    }
    fn interval(&self) -> u64 {
        if self.legacy { 30 } else { 10 }
    }
    pub(crate) fn fresh(&self) -> bool {
        (Utc::now() - self.at).num_seconds() <= (self.interval() * 3) as i64
    }
    /// 진행 중이면서 최근에 확인된 턴에서만 질문과 도구 상태를 노출합니다.
    pub(crate) fn current(&self, thread: Option<&Thread>, available: bool) -> bool {
        self.fresh()
            && available
            && self.running
            && matches!(thread.map(|t| &t.status), Some(Status::Active { .. }))
    }

    pub(crate) fn active_events(
        &self,
        thread: Option<&Thread>,
        available: bool,
    ) -> impl Iterator<Item = &EventNote> {
        let fresh = self.fresh() && available;
        let running = self.current(thread, available);
        let now = Utc::now();
        self.events.iter().filter(move |e| {
            fresh
                && e.active
                && (now - e.at).num_seconds() <= 30
                && (running || matches!(e.kind, Kind::Goal | Kind::Startup | Kind::Environment))
        })
    }

    pub(crate) fn pending_questions(&self) -> impl Iterator<Item = &Question> {
        self.questions
            .iter()
            .filter(|q| !self.answered.contains(&q.id) && !self.answered.contains(&q.message_id))
    }
    /// 페이지 순서와 무관하게 질문 ID와 사용자 답변 ID를 대조합니다.
    /// 중복 항목은 한 번만 세고 답변 본문은 저장하지 않습니다.
    fn add_items(&mut self, items: &[Value], seen: &mut HashSet<String>) -> Result<()> {
        for item in items {
            let id = item["id"].as_str().context("Item missing id")?;
            if !seen.insert(id.to_owned()) {
                continue;
            }
            let kind = item["type"].as_str().context("Item missing type")?;
            if kind == "userMessage" {
                for id in answered_question_ids(&item["content"])? {
                    ensure!(
                        self.answered.len() < 300 || self.answered.contains(&id),
                        "Question reply ID limit exceeded"
                    );
                    self.answered.insert(id);
                }
            }
            if kind == "agentMessage" && !item["questions"].is_null() {
                for (index, q) in item["questions"]
                    .as_array()
                    .context("Invalid questions")?
                    .iter()
                    .enumerate()
                {
                    if self.questions.len() >= 300 {
                        self.partial = true;
                        break;
                    }
                    let title = q["title"].as_str().context("Question missing title")?;
                    let options = match &q["options"] {
                        Value::Null => vec![],
                        Value::Array(a) => a
                            .iter()
                            .take(20)
                            .map(|v| v.as_str().map(short).context("Invalid question option"))
                            .collect::<Result<Vec<_>>>()?,
                        _ => anyhow::bail!("Invalid question options"),
                    };
                    self.questions.push(Question {
                        id: serde_json::json!(["request_user_input_async", id, index]).to_string(),
                        message_id: id.to_owned(),
                        title: short(title),
                        options,
                    });
                }
            }
            if item["status"] == "inProgress" {
                let fact = match kind {
                    "collabAgentToolCall" if item["tool"] == "wait" => Some(Kind::Agent),
                    "commandExecution" => Some(Kind::Command),
                    "mcpToolCall" => Some(Kind::Mcp),
                    "dynamicToolCall" => Some(Kind::Tool),
                    "fileChange" => Some(Kind::File),
                    "imageGeneration" => Some(Kind::Image),
                    _ => None,
                };
                if let Some(fact) = fact {
                    *self.facts.entry(fact).or_default() += 1;
                    if let Some(detail) = item_context(item) {
                        self.fact_details.entry(fact).or_insert(detail);
                    }
                }
            }
            if matches!(kind, "sleep" | "contextCompaction" | "plan")
                && !self.recent.iter().any(|s| s == kind)
            {
                self.recent.push(kind.into());
            }
        }
        Ok(())
    }
}

fn newest(value: &Value) -> Result<Option<&Value>> {
    let turns = value["data"].as_array().context("Turns missing data")?;
    ensure!(
        turns.len() <= 1,
        "Latest turn response contains multiple turns"
    );
    Ok(turns.first())
}
/// 최대 3페이지를 조회하며 미지원 메서드에만 최신 full 턴으로 폴백합니다.
fn fetch<S: Read + Write>(
    client: &mut Client<S>,
    id: &str,
    legacy: &mut bool,
) -> Result<ActivitySnapshot> {
    let page = client.activity_turn(id, *legacy)?;
    let mut snapshot = ActivitySnapshot::empty(*legacy);
    let Some(turn) = newest(&page)? else {
        return Ok(snapshot);
    };
    let turn_id = turn["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .context("Turn missing id")?;
    let status = turn["status"].as_str().context("Turn missing status")?;
    ensure!(
        matches!(
            status,
            "inProgress" | "completed" | "interrupted" | "failed"
        ),
        "Unknown turn status"
    );
    snapshot.turn = Some(turn_id.into());
    snapshot.running = status == "inProgress";
    if !snapshot.running {
        return Ok(snapshot);
    }
    let mut seen = HashSet::new();
    if *legacy {
        ensure!(
            turn["itemsView"].as_str().is_none_or(|v| v == "full"),
            "Incomplete full turn"
        );
        snapshot.add_items(
            turn["items"].as_array().context("Turn missing items")?,
            &mut seen,
        )?;
    } else {
        let mut cursor: Option<String> = None;
        let mut cursors = HashSet::new();
        for _ in 0..3 {
            let page = match client.activity_items(id, turn_id, cursor.as_deref()) {
                Err(e) if unsupported(&e) => {
                    *legacy = true;
                    return fetch(client, id, legacy);
                }
                other => other?,
            };
            let entries = page["data"].as_array().context("Items missing data")?;
            ensure!(entries.len() <= 100, "Oversized item page");
            let mut items = Vec::new();
            for entry in entries {
                ensure!(entry["turnId"] == turn_id, "Item belongs to another turn");
                items.push(entry["item"].clone());
            }
            snapshot.add_items(&items, &mut seen)?;
            cursor = match &page["nextCursor"] {
                Value::Null => None,
                Value::String(s) if !s.is_empty() => Some(s.clone()),
                _ => anyhow::bail!("Invalid item cursor"),
            };

            let Some(c) = &cursor else { break };
            ensure!(cursors.insert(c.clone()), "Repeated activity cursor");
        }
        snapshot.partial |= cursor.is_some();
    }
    // Recheck the turn after paging so a completed/replaced turn is not shown as current.
    let check = client.activity_turn(id, false)?;
    if newest(&check)?.is_none_or(|t| t["id"] != turn_id || t["status"] != "inProgress") {
        let mut changed = ActivitySnapshot::empty(*legacy);
        changed.partial = true;
        return Ok(changed);
    }
    snapshot.at = Utc::now();
    Ok(snapshot)
}

#[derive(Clone, Debug)]
pub(crate) struct QueueSnapshot {
    pub count: usize,
    pub partial: bool,
    pub at: DateTime<Utc>,
}
impl QueueSnapshot {
    pub(crate) fn fresh(&self) -> bool {
        (Utc::now() - self.at).num_seconds() <= 90
    }
}

fn parse_queue(value: Value) -> Result<QueueSnapshot> {
    let data = value["data"].as_array().context("Queue missing data")?;
    ensure!(data.len() <= 100, "Oversized queue page");
    let mut seen = HashSet::new();
    for item in data {
        ensure!(
            seen.insert(item["id"].as_str().context("Queue item missing id")?),
            "Duplicate queue item"
        );
    }
    let partial = match &value["nextCursor"] {
        Value::Null => false,
        Value::String(s) if !s.is_empty() => true,
        _ => anyhow::bail!("Invalid queue cursor"),
    };
    Ok(QueueSnapshot {
        count: data.len(),
        partial,
        at: Utc::now(),
    })
}

mod exec;
struct Reply<T> {
    id: String,
    result: Result<T>,
    interval: u64,
}
struct Entry<T> {
    result: Result<T>,
    next: Instant,
}
struct Lane<T> {
    send: mpsc::Sender<String>,
    recv: mpsc::Receiver<Reply<T>>,
    busy: bool,
    entries: BTreeMap<String, Entry<T>>,
    started: Instant,
}
impl<T> Lane<T> {
    fn tick(&mut self, ids: &[String]) {
        self.poll(ids, ids);
    }

    // 여러 탭의 캐시는 공유하되 새 조회는 이번 요청의 대상에만 예약합니다.
    fn poll(&mut self, ids: &[String], requested: &[String]) {
        self.poll_with(ids, requested, |_, _| {});
    }
    fn poll_with(&mut self, ids: &[String], requested: &[String], merge: impl Fn(&mut T, &T)) {
        self.entries.retain(|id, _| ids.contains(id));
        while let Ok(mut reply) = self.recv.try_recv() {
            self.busy = false;
            if ids.contains(&reply.id) {
                if let Ok(new) = &mut reply.result
                    && let Some(Ok(old)) = self.entries.get(&reply.id).map(|e| &e.result)
                {
                    merge(new, old);
                }
                self.entries.insert(
                    reply.id,
                    Entry {
                        result: reply.result,
                        next: Instant::now() + Duration::from_secs(reply.interval),
                    },
                );
            }
        }
        if self.busy {
            return;
        }
        if let Some(id) = requested
            .iter()
            .filter(|id| {
                self.entries
                    .get(*id)
                    .is_none_or(|e| e.next <= Instant::now())
            })
            .min_by_key(|id| {
                self.entries
                    .get(*id)
                    .map(|e| e.next)
                    .unwrap_or(self.started)
            })
        {
            self.busy = self.send.send(id.clone()).is_ok();
        }
    }
}

/// 독립 worker로 기존 상태·대화 조회와 키 입력을 막지 않습니다.
pub(crate) struct Monitor {
    exec: Lane<exec::Exec>,
    preview: Lane<exec::Exec>,
    activity: Lane<ActivitySnapshot>,
    queue: Lane<QueueSnapshot>,
}
impl Monitor {
    pub(crate) fn new(path: PathBuf) -> Self {
        let exec = exec::lane(path.clone(), false);
        let preview = exec::lane(path.clone(), true);
        let (atx, arx) = mpsc::channel::<String>();
        let (artx, arrx) = mpsc::channel();
        let (qtx, qrx) = mpsc::channel::<String>();
        let (qrtx, qrrx) = mpsc::channel();
        let apath = path.clone();
        std::thread::spawn(move || {
            let mut client = None;
            let mut legacy_ids = HashSet::new();
            let mut events: BTreeMap<String, EventNote> = BTreeMap::new();
            while let Ok(id) = arx.recv() {
                let mut legacy = legacy_ids.contains(&id);
                let result = (|| {
                    if client.is_none() {
                        client = Some(Client::connect_activity(&apath, false)?);
                    }
                    let c = client.as_mut().unwrap();
                    let mut snapshot = fetch(c, &id, &mut legacy)?;
                    for e in c.take_activity_events() {
                        events.insert(format!("{}:{}", e.thread, e.key), e);
                    }
                    events.retain(|_, e| (Utc::now() - e.at).num_seconds() <= 30);
                    while events.len() > 128 {
                        events.pop_first();
                    }
                    snapshot.events = events
                        .values()
                        .filter(|e| {
                            e.thread == id
                                && e.turn
                                    .as_ref()
                                    .is_none_or(|t| snapshot.turn.as_ref() == Some(t))
                        })
                        .cloned()
                        .collect();
                    Ok(snapshot)
                })();
                if legacy {
                    legacy_ids.insert(id.clone());
                }
                // A bounded compatibility cache; no thread contents persist on disk.
                if legacy_ids.len() > 1000 {
                    legacy_ids.clear();
                }
                if result.is_err() {
                    client = None;
                    events.clear();
                }
                if artx
                    .send(Reply {
                        id,
                        result,
                        interval: if legacy { 30 } else { 10 },
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            let mut client = None;
            let mut unavailable = false;
            while let Ok(id) = qrx.recv() {
                let result = (|| {
                    ensure!(!unavailable, "Server queue unsupported on this connection");
                    if client.is_none() {
                        client = Some(Client::connect_activity(&path, true)?);
                    }
                    let c = client.as_mut().unwrap();
                    let result = c.activity_queue(&id);
                    if let Err(e) = &result {
                        unavailable = unsupported(e)
                            || e.downcast_ref::<crate::client::ApiError>()
                                .is_some_and(|e| {
                                    e.message.contains("queue")
                                        && (e.message.contains("disabled")
                                            || e.message.contains("unavailable"))
                                });
                    }
                    parse_queue(result?)
                })();
                if result.is_err() {
                    client = None;
                }
                if qrtx
                    .send(Reply {
                        id,
                        result,
                        interval: 30,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            exec,
            preview,
            activity: Lane {
                send: atx,
                recv: arrx,
                busy: false,
                entries: BTreeMap::new(),
                started: Instant::now(),
            },
            queue: Lane {
                send: qtx,
                recv: qrrx,
                busy: false,
                entries: BTreeMap::new(),
                started: Instant::now(),
            },
        }
    }
    pub(crate) fn tick(&mut self, ids: &[String]) {
        self.activity.tick(ids);
        self.queue.tick(ids);
    }
    pub(crate) fn poll_detail(&mut self, ids: &[String], requested: Option<&String>) {
        let requested = requested.map_or(&[][..], std::slice::from_ref);
        self.activity.poll(ids, requested);
        self.queue.poll(ids, requested);
    }
    pub(crate) fn refresh(&mut self) {
        for entry in self
            .preview
            .entries
            .values_mut()
            .chain(self.exec.entries.values_mut())
        {
            entry.next = Instant::now();
        }
        for entry in self.activity.entries.values_mut() {
            entry.next = Instant::now();
        }
        for entry in self.queue.entries.values_mut() {
            entry.next = Instant::now();
        }
    }
    pub(crate) fn fresh_count(&self, ids: &[String]) -> usize {
        ids.iter()
            .filter(|id| {
                self.exec_status(id).is_some()
                    || self
                        .activity
                        .entries
                        .get(*id)
                        .is_some_and(|e| e.result.as_ref().is_ok_and(ActivitySnapshot::fresh))
            })
            .count()
    }

    pub(crate) fn snapshot(&self, id: &str) -> Option<&Result<ActivitySnapshot>> {
        self.activity.entries.get(id).map(|e| &e.result)
    }

    pub(crate) fn queue(&self, id: &str) -> Option<&Result<QueueSnapshot>> {
        self.queue.entries.get(id).map(|e| &e.result)
    }
}

#[cfg(test)]
mod tests;
