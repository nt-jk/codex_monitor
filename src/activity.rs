//! 읽기 전용 추가 정보. 조회 결과와 CLI 내부의 실제 미답변 상태를 구별합니다.
use crate::{
    client::{Client, unsupported},
    i18n::Language,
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

fn tr(lang: Language, ko: &str, en: &str) -> String {
    if lang == Language::Kor { ko } else { en }.into()
}
fn short(value: &str) -> String {
    clean(value).chars().take(1024).collect()
}

/// 목록에는 한 줄의 짧은 미리보기만, 상세에는 기존 한도 안의 내용을 표시합니다.
fn preview(label: &str, detail: &str) -> String {
    let text = short(detail)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return label.into();
    }
    let mut excerpt = String::new();
    let mut width = 0;
    for ch in text.chars() {
        let size = ratatui::text::Span::raw(ch.to_string()).width();
        if width + size > 35 {
            excerpt.push('…');
            break;
        }
        excerpt.push(ch);
        width += size;
    }
    format!("{label}: {excerpt}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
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
impl Kind {
    fn label(self, lang: Language) -> String {
        let (ko, en) = match self {
            Self::Agent => ("하위 작업 대기", "Waiting for agents"),
            Self::Command => ("명령 실행", "Commands running"),
            Self::Mcp => ("MCP 실행", "MCP running"),
            Self::Tool => ("도구 실행", "Tools running"),
            Self::File => ("파일 작업", "File changes"),
            Self::Image => ("이미지 생성", "Image generation"),
            Self::Retry => ("재시도", "Retrying"),
            Self::Hook => ("동기 hook 실행", "Synchronous hook"),
            Self::Review => ("자동 승인 심사", "Automatic approval review"),
            Self::Safety => ("안전 처리", "Safety buffering"),
            Self::Verification => ("외부 확인 요청 감지", "Verification request observed"),
            Self::Goal => ("목표 상태", "Goal status"),
            Self::Startup => ("MCP 준비 중", "MCP starting"),
            Self::Environment => ("작업환경 연결 끊김", "Environment disconnected"),
        };
        tr(lang, ko, en)
    }
}

/// 실제 수신한 알림만 저장합니다. 서버 요청에 대한 응답이나 구독은 수행하지 않습니다.
#[derive(Clone, Debug)]
pub(crate) struct EventNote {
    thread: String,
    turn: Option<String>,
    key: String,
    kind: Kind,
    active: bool,
    detail: String,
    context: String,
    at: DateTime<Utc>,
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

    fn description(&self, lang: Language) -> String {
        let status = match (self.kind, self.detail.as_str()) {
            (Kind::Goal, "active") => tr(lang, "진행 중", "Active"),
            (Kind::Goal, "paused") => tr(lang, "일시 정지", "Paused"),
            (Kind::Goal, "blocked") => tr(lang, "진행 막힘", "Blocked"),
            (Kind::Goal, "usageLimited") => tr(lang, "사용 한도 도달", "Usage limit reached"),
            (Kind::Goal, "budgetLimited") => tr(lang, "예산 한도 도달", "Budget limit reached"),
            (Kind::Goal, "complete") => tr(lang, "완료", "Complete"),
            (Kind::Hook, "running") => tr(lang, "실행 중", "Running"),
            (Kind::Review, "inProgress") => tr(lang, "심사 중", "In progress"),
            _ => self.detail.clone(),
        };
        let context = if self.kind == Kind::Verification && self.context == "trustedAccessForCyber"
        {
            tr(lang, "접근 권한 인증 필요", "Access verification required")
        } else {
            self.context.clone()
        };
        if status.is_empty() {
            context
        } else if context.is_empty() {
            status
        } else {
            format!("{status} · {context}")
        }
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
struct Question {
    id: String,
    message_id: String,
    title: String,
    options: Vec<String>,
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
    facts: BTreeMap<Kind, usize>,
    fact_details: BTreeMap<Kind, String>,
    recent: Vec<String>,
    partial: bool,
    legacy: bool,
    at: DateTime<Utc>,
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
    fn fresh(&self) -> bool {
        (Utc::now() - self.at).num_seconds() <= (self.interval() * 3) as i64
    }
    fn pending_questions(&self) -> impl Iterator<Item = &Question> {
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
struct QueueSnapshot {
    count: usize,
    partial: bool,
    at: DateTime<Utc>,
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
        self.entries.retain(|id, _| ids.contains(id));
        while let Ok(reply) = self.recv.try_recv() {
            self.busy = false;
            if ids.contains(&reply.id) {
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
        if let Some(id) = ids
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

/// 독립 worker 두 개로 기존 상태·대화 조회와 키 입력을 막지 않습니다.
pub(crate) struct Monitor {
    activity: Lane<ActivitySnapshot>,
    queue: Lane<QueueSnapshot>,
}
impl Monitor {
    pub(crate) fn new(path: PathBuf) -> Self {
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
    pub(crate) fn refresh(&mut self) {
        for entry in self.activity.entries.values_mut() {
            entry.next = Instant::now();
        }
        for entry in self.queue.entries.values_mut() {
            entry.next = Instant::now();
        }
    }
    pub(crate) fn coverage(&self, ids: &[String], lang: Language) -> String {
        let count = ids
            .iter()
            .filter(|id| {
                self.activity
                    .entries
                    .get(*id)
                    .is_some_and(|e| e.result.as_ref().is_ok_and(ActivitySnapshot::fresh))
            })
            .count();
        if lang == Language::Kor {
            format!(
                "추가 정보 {count}/{} 조회 · CLI 내부 대기 일부 미확인",
                ids.len()
            )
        } else {
            format!(
                "Extra info {count}/{} · some CLI-local waits unobservable",
                ids.len()
            )
        }
    }
    pub(crate) fn view(
        &self,
        id: &str,
        thread: Option<&Thread>,
        available: bool,
        lang: Language,
    ) -> View {
        make_view(
            thread,
            available,
            self.activity.entries.get(id).map(|e| &e.result),
            self.queue.entries.get(id).map(|e| &e.result),
            lang,
        )
    }
}

#[derive(Default)]
pub(crate) struct View {
    pub confirmed: bool,
    pub summaries: Vec<(String, bool)>,
    pub details: Vec<String>,
}
fn make_view(
    thread: Option<&Thread>,
    available: bool,
    activity: Option<&Result<ActivitySnapshot>>,
    queue: Option<&Result<QueueSnapshot>>,
    lang: Language,
) -> View {
    let mut v = View::default();
    let mut question_summary = None;
    if available
        && let Some(Thread {
            status: Status::Active { active_flags },
            ..
        }) = thread
    {
        for (flag, ko, en) in [
            ("waitingOnApproval", "승인 대기", "Approval requested"),
            ("waitingOnUserInput", "질문 대기 중", "Waiting for answer"),
        ] {
            if active_flags.iter().any(|f| f == flag) {
                let hint = if flag == "waitingOnUserInput" {
                    question_summary = Some(v.summaries.len());
                    tr(
                        lang,
                        "질문 내용은 CLI에서 확인",
                        "Check the question in the CLI",
                    )
                } else {
                    tr(
                        lang,
                        "요청 내용은 CLI에서 확인",
                        "Check the request in the CLI",
                    )
                };
                v.summaries.push((preview(&tr(lang, ko, en), &hint), true));
                v.confirmed = true;
            }
        }
    }
    if let Some(result) = activity {
        match result {
            Ok(s) => {
                v.details.push(format!(
                    "{}: {} · {}",
                    tr(lang, "추가 정보 확인", "Extra info checked"),
                    s.at.with_timezone(&crate::model::seoul())
                        .format("%H:%M:%S"),
                    if s.legacy {
                        "thread/turns/list full"
                    } else {
                        "thread/items/list"
                    }
                ));
                if !s.fresh() {
                    v.details
                        .push(tr(lang, "추가 정보 갱신 지연", "Extra information stale"));
                }
                if s.partial {
                    v.details.push(tr(
                        lang,
                        "부분 조회: 전체 개수/대기 없음은 확인하지 못함",
                        "Partial scan: total count / absence not confirmed",
                    ));
                }
                if s.fresh()
                    && available
                    && s.running
                    && matches!(thread.map(|t| &t.status), Some(Status::Active { .. }))
                {
                    let pending: Vec<_> = s.pending_questions().collect();
                    if !pending.is_empty() {
                        if let Some(index) = question_summary {
                            // 확정 대기 행을 중복하지 않고 실제 수신한 질문을 덧붙입니다.
                            v.summaries[index].0 = preview(
                                &tr(lang, "질문 대기 중", "Waiting for answer"),
                                &pending[0].title,
                            );
                        } else {
                            // A recorded async question may have expired or been skipped
                            // locally while this turn continues. No reply is not proof
                            // that the CLI is still waiting for the user.
                            let label = if lang == Language::Kor {
                                format!("질문 기록 · 답변 미확인 ({}개)", pending.len())
                            } else {
                                format!("Recorded questions · reply unverified ({})", pending.len())
                            };
                            v.summaries
                                .push((preview(&label, &pending[0].title), false));
                            v.details.push(tr(
                                lang,
                                "질문 기록만 확인됨: CLI의 현재 대기·건너뛰기·만료 여부는 확인할 수 없음",
                                "Question record only: current CLI waiting, skip or expiry state is unknown",
                            ));
                        }
                        for q in pending {
                            v.details.push(format!("? {}", q.title));
                            for option in &q.options {
                                v.details.push(format!("  - {option}"));
                            }
                        }
                    }
                    for (kind, count) in &s.facts {
                        let label = format!("{} {count}", kind.label(lang));
                        let detail = s.fact_details.get(kind).map(String::as_str).unwrap_or("");
                        v.summaries.push((preview(&label, detail), false));
                        if !detail.is_empty() {
                            v.details.push(format!("{label}: {detail}"));
                        }
                    }
                    for recent in &s.recent {
                        v.details.push(format!(
                            "{}: {recent}",
                            tr(
                                lang,
                                "최근 활동 (진행 여부 미확인)",
                                "Recent activity (progress unknown)"
                            )
                        ));
                    }
                }
                if s.fresh() && available {
                    for e in &s.events {
                        if e.active
                            && (Utc::now() - e.at).num_seconds() <= 30
                            && (matches!(e.kind, Kind::Goal | Kind::Startup | Kind::Environment)
                                || s.running
                                    && matches!(
                                        thread.map(|t| &t.status),
                                        Some(Status::Active { .. })
                                    ))
                        {
                            let description = e.description(lang);
                            v.summaries.push((
                                preview(&e.kind.label(lang), &description),
                                e.kind == Kind::Verification,
                            ));
                            v.details.push(format!(
                                "{}: {} [{}]",
                                e.kind.label(lang),
                                description,
                                e.at.with_timezone(&crate::model::seoul())
                                    .format("%H:%M:%S")
                            ));
                        }
                    }
                }
            }
            Err(e) => v.details.push(format!(
                "{}: {}",
                tr(lang, "추가 정보 조회 불가", "Extra information unavailable"),
                short(&e.to_string())
            )),
        }
    } else {
        v.details
            .push(tr(lang, "추가 정보 조회 대기", "Extra information pending"));
    }
    if let Some(result) = queue {
        match result {
            Ok(q) if (Utc::now() - q.at).num_seconds() <= 90 => {
                if q.count > 0 {
                    v.summaries.push((
                        format!(
                            "{} {}{}",
                            tr(lang, "서버 전송 큐", "Server queue"),
                            q.count,
                            if q.partial { "+" } else { "" }
                        ),
                        false,
                    ));
                }
                v.details.push(format!(
                    "thread/queue/list: {}{} [{}]",
                    q.count,
                    if q.partial { "+" } else { "" },
                    q.at.with_timezone(&crate::model::seoul())
                        .format("%H:%M:%S")
                ));
            }
            Ok(_) => v.details.push(tr(
                lang,
                "서버 큐 정보 갱신 지연",
                "Server queue information stale",
            )),
            Err(e) => v.details.push(format!(
                "{}: {}",
                tr(lang, "서버 큐 미확인", "Server queue unknown"),
                short(&e.to_string())
            )),
        }
    }
    v.details.push(tr(lang,"질문은 질문 ID와 전송된 답변 기록을 대조함. CLI 안에서만 건너뛴 질문·만료·전송 전 로컬 큐는 확인할 수 없음.","Questions are matched to committed replies by ID. CLI-local skips, expiry and unsent local queues are unobservable."));
    v
}

#[cfg(test)]
mod tests;
