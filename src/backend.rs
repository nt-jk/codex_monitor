//! 기존 데몬의 메타데이터와 한도를 별도 연결에서 읽습니다.
//! 호출자는 한 곳에서 tick을 구동합니다. 상태를 읽는 것만으로는 조회를 시작하지 않습니다.
use crate::{
    activity,
    client::Client,
    logging,
    model::{Range, Status, Thread},
    polling::Schedule,
    selection::{Selected, Selection},
    usage::{AccountRateLimits, TokenUsageObservation},
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

/// 공통 모니터가 세션 조회 worker에 보내는 명령입니다. candidates=false이면 후보 목록을 조회하지 않습니다.
struct Query {
    candidates: bool,
    selected: Vec<String>,
}

/// 목록 전체 오류와 개별 Thread 오류를 구분해 UI로 전달하는 한 번의 조회 결과입니다.
struct Update {
    exec: Option<Result<Vec<Thread>, String>>,
    loaded: Option<Vec<String>>,
    rows: Vec<(String, std::result::Result<Thread, String>, DateTime<Utc>)>,
    error: Option<String>,
    token_usage: BTreeMap<String, TokenUsageObservation>,
}
/// 계정 한도 조회 결과와 조회 완료 시각입니다. 세션 조회 결과와 별도 채널을 사용합니다.
pub(crate) struct RateLimitUpdate {
    pub result: std::result::Result<AccountRateLimits, String>,
    pub checked: DateTime<Utc>,
}

#[derive(Default)]
struct Observation {
    // checked는 마지막 성공 시각입니다. 실패가 나도 예전 성공 시각을 현재 시각으로 바꾸지 않습니다.
    checked: Option<DateTime<Utc>>,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Scope {
    Candidates,
    Selected,
}

pub(crate) struct Targets {
    pub ids: Vec<String>,
    pub outside_filter: usize,
}

/// 한 번의 조회 결과를 합친 메모리 상태. 오류가 나도 마지막 성공 시각은 보존합니다.
#[derive(Default)]
pub(crate) struct State {
    pub last_update: Option<DateTime<Utc>>,
    pub threads: BTreeMap<String, Thread>,
    pub loaded: HashSet<String>,
    exec: HashSet<String>,
    pub exec_error: bool,
    pub source: Source,
    pub connection_error: Option<String>,
    pub quota: Option<RateLimitUpdate>,
    observations: BTreeMap<String, Observation>,
    token_usage: BTreeMap<String, TokenUsageObservation>,
}

pub(crate) struct Session<'a> {
    pub thread: Option<&'a Thread>,
    pub checked: Option<DateTime<Utc>>,
    pub error: Option<&'a str>,
    pub status: &'static str,
    pub available: bool,
    pub usage: Option<&'a TokenUsageObservation>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Source {
    #[default]
    All,
    Cli,
    Exec,
}
impl Source {
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Cli,
            Self::Cli => Self::Exec,
            Self::Exec => Self::All,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Cli => "CLI",
            Self::Exec => "EXEC",
        }
    }
}

impl State {
    pub fn candidate(&self, id: &str) -> bool {
        (self.loaded.contains(id) || self.exec.contains(id)) && self.matches_source(id)
    }
    fn matches_source(&self, id: &str) -> bool {
        let exec = self.threads.get(id).is_some_and(Thread::is_exec);
        match self.source {
            Source::All => true,
            Source::Cli => !exec,
            Source::Exec => exec,
        }
    }
    /// 조회 실패 및 15초 초과 지연은 원래 Thread 상태와 별도로 처리합니다.
    pub fn session(&self, id: &str, now: DateTime<Utc>) -> Session<'_> {
        let thread = self.threads.get(id);
        let observation = self.observations.get(id);
        let checked = observation.and_then(|o| o.checked);
        let error = self
            .connection_error
            .as_deref()
            .or_else(|| observation.and_then(|o| o.error.as_deref()));
        let stale = checked.is_none_or(|time| (now - time).num_seconds() > 15);
        let status = if error.is_some() {
            "Unavailable"
        } else if stale {
            "Stale"
        } else {
            thread.map(Thread::label).unwrap_or("Unavailable")
        };
        let available = error.is_none() && !stale && thread.is_some();
        Session {
            thread,
            checked,
            error,
            status,
            available,
            usage: if available {
                self.token_usage.get(id)
            } else {
                None
            },
        }
    }

    fn apply(&mut self, update: Update) {
        self.last_update = Some(Utc::now());
        self.connection_error = update.error;
        self.token_usage = update.token_usage;
        if let Some(ids) = update.loaded {
            self.loaded = ids.into_iter().collect();
        }
        let mut rows = update.rows;
        if let Some(result) = update.exec {
            self.exec_error = result.is_err();
            if let Ok(threads) = result {
                let known: HashSet<_> = rows.iter().map(|r| r.0.clone()).collect();
                self.exec = threads.iter().map(|t| t.id.clone()).collect();
                rows.extend(
                    threads
                        .into_iter()
                        .filter(|t| !known.contains(&t.id))
                        .map(|t| (t.id.clone(), Ok(t), Utc::now())),
                );
            }
        }
        for (id, result, checked) in rows {
            let observation = self.observations.entry(id.clone()).or_default();
            match result {
                Ok(thread) => {
                    if self.threads.get(&id).is_none_or(|old| {
                        old.label() != thread.label()
                            || old.waiting_reason() != thread.waiting_reason()
                            || std::mem::discriminant(&old.status)
                                != std::mem::discriminant(&thread.status)
                    }) || observation.error.is_some()
                    {
                        logging::event(
                            "thread_status",
                            json!({"thread_id":id.chars().take(128).collect::<String>(),"previous":self.threads.get(&id).map(|t| t.label()),"status":thread.label(),"raw_type":match &thread.status {Status::NotLoaded => "notLoaded", Status::Idle => "idle", Status::SystemError => "systemError", Status::Active{..} => "active", Status::Unknown => "unknown"},"waiting":thread.waiting_reason(),"subagent":thread.is_subagent()}),
                        );
                    }
                    observation.checked = Some(checked);
                    observation.error = None;
                    self.threads.insert(id, thread);
                }
                Err(error) => observation.error = Some(error),
            }
        }
    }

    fn targets(&self, scope: Scope, selection: &Selection, now: DateTime<Utc>) -> Targets {
        // Loaded에서 사라진 선택은 선택 화면에 남으므로 기간 밖 개수에서 제외합니다.
        let candidates: HashSet<_> = self.loaded.union(&self.exec).cloned().collect();
        let outside_filter = selection
            .selected_threads
            .iter()
            .filter(|s| {
                !self.matches_source(&s.thread_id)
                    || candidates.contains(&s.thread_id)
                        && self.threads.get(&s.thread_id).is_some_and(|thread| {
                            !selection.list_filter.contains(thread.created_at, now)
                        })
            })
            .count();
        let ids = match scope {
            Scope::Selected => selection.monitor_ids(),
            Scope::Candidates => candidate_ids(&candidates, &self.threads, selection, now)
                .into_iter()
                .filter(|id| self.matches_source(id))
                .cloned()
                .collect(),
        };
        Targets {
            ids,
            outside_filter,
        }
    }
}

/// 기간 내 Loaded 후보와 목록에서 사라진 명시적 선택을 함께 반환합니다.
/// 누락 선택은 날짜와 무관하게 수동 해제할 수 있으며 새 선택은 만들지 않습니다.
fn candidate_ids<'a>(
    loaded: &'a HashSet<String>,
    threads: &BTreeMap<String, Thread>,
    selection: &'a Selection,
    now: DateTime<Utc>,
) -> Vec<&'a String> {
    let mut candidates: Vec<_> = loaded
        .iter()
        .filter(|id| {
            threads
                .get(*id)
                .is_none_or(|t| selection.list_filter.contains(t.created_at, now))
        })
        .collect();
    // Loaded에서 사라진 선택도 선택 화면에서 Space로 해제할 수 있게 유지합니다.
    candidates.extend(
        selection
            .selected_threads
            .iter()
            .filter(|selected| !loaded.contains(&selected.thread_id))
            .map(|selected| &selected.thread_id),
    );
    candidates.sort_by_key(|id| {
        (
            std::cmp::Reverse(threads.get(*id).map(|t| t.created_at).unwrap_or(i64::MAX)),
            *id,
        )
    });
    candidates
}

/// 세션과 계정 한도는 각자 하나의 진행 중 요청과 하나의 후속 예약만 가집니다.
struct Poller<Q, U> {
    commands: mpsc::Sender<Q>,
    results: mpsc::Receiver<U>,
    schedule: Schedule,
    interval: Duration,
}

impl<Q: Send + 'static, U: Send + 'static> Poller<Q, U> {
    fn new(
        path: PathBuf,
        interval: Duration,
        run: fn(PathBuf, mpsc::Receiver<Q>, mpsc::Sender<U>),
    ) -> Self {
        let (commands, receiver) = mpsc::channel();
        let (sender, results) = mpsc::channel();
        std::thread::spawn(move || run(path, receiver, sender));
        Self {
            commands,
            results,
            schedule: Schedule::default(),
            interval,
        }
    }

    fn poll(&mut self, now: Instant, query: impl FnOnce() -> Q) -> Result<Option<U>> {
        let update = match self.results.try_recv() {
            Ok(result) => {
                self.schedule.complete(now, self.interval);
                Some(result)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => anyhow::bail!("Monitor worker disconnected"),
        };
        if self.schedule.ready(now) {
            self.commands
                .send(query())
                .map_err(|_| anyhow::anyhow!("Monitor worker stopped"))?;
            self.schedule.start();
        }
        Ok(update)
    }
}

pub(crate) struct Monitor {
    sessions: Poller<Query, Update>,
    quota: Poller<(), RateLimitUpdate>,
    activity: activity::Monitor,
    state: State,
    scope: Scope,
    selection: Selection,
}

impl Monitor {
    pub fn new(path: PathBuf) -> Self {
        Self {
            sessions: Poller::new(path.clone(), Duration::from_secs(5), worker),
            quota: Poller::new(path.clone(), Duration::from_secs(60), rate_limit_worker),
            activity: activity::Monitor::new(path),
            state: State::default(),
            scope: Scope::Candidates,
            selection: Selection::default(),
        }
    }

    pub fn state(&self) -> &State {
        &self.state
    }
    /// 현재 대상만 계산합니다. 반복 호출해도 갱신이나 연결을 시작하지 않습니다.
    pub fn targets(&self, now: DateTime<Utc>) -> Targets {
        self.state.targets(self.scope, &self.selection, now)
    }

    pub fn observed_status(&self, id: &str, now: DateTime<Utc>) -> &'static str {
        let row = self.state.session(id, now);
        if row.available
            && row.status == "Inactive"
            && row
                .thread
                .is_some_and(|t| t.is_exec() && matches!(t.status, Status::NotLoaded))
        {
            if let Some(x) = self.activity.exec_status(id) {
                return x.label(now.timestamp());
            }
            if (self.selection.has(id) && self.activity.exec_failed(id))
                || self.activity.preview_failed(id)
            {
                return "Unavailable";
            }
            return "Unknown";
        }
        row.status
    }

    pub fn activity(&self) -> &activity::Monitor {
        &self.activity
    }

    /// 웹 상세 요청만 추가 조회합니다. 참고 부모, 필터 밖, 지연·실패 세션은 허용하지 않습니다.
    pub fn poll_detail(
        &mut self,
        targets: &Targets,
        id: Option<&String>,
        now: DateTime<Utc>,
    ) -> bool {
        let requested =
            id.filter(|id| targets.ids.contains(id) && self.state.session(id, now).available);
        let cli = self.poll_exec(targets, requested, now);
        self.activity
            .poll_detail(&cli, requested.filter(|id| cli.contains(id)));
        requested.is_some()
    }
    fn poll_exec(
        &mut self,
        targets: &Targets,
        detail: Option<&String>,
        now: DateTime<Utc>,
    ) -> Vec<String> {
        let (exec, cli): (Vec<_>, Vec<_>) = targets
            .ids
            .iter()
            .cloned()
            .partition(|id| self.state.threads.get(id).is_some_and(Thread::is_exec));
        let requested: Vec<_> = exec
            .iter()
            .filter(|id| {
                (self.selection.has(id) || detail == Some(*id))
                    && self.state.session(id, now).available
            })
            .cloned()
            .collect();
        let mut candidates = Vec::new();
        if self.scope == Scope::Candidates {
            for id in &exec {
                if requested.contains(id) || !self.state.session(id, now).available {
                    continue;
                }
                let updated = self.state.threads[id].updated_at;
                if self.activity.needs_preview(id, updated, now) {
                    candidates.push(id.clone());
                }
            }
            candidates.sort_by_key(|id| std::cmp::Reverse(self.state.threads[id].updated_at));
        }
        self.activity.poll_exec(&exec, &requested, &candidates);
        cli
    }
    pub fn selection(&self) -> &Selection {
        &self.selection
    }
    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// 여러 탭이 공유할 선택을 검증한 뒤 한 번에 교체합니다. 선택 전용 화면의 잠금도 유지합니다.
    pub fn replace_selection(&mut self, ids: Vec<String>, range: Range, scope: Scope) -> bool {
        if scope == Scope::Selected && ids.is_empty() {
            return false;
        }
        if self.scope == Scope::Selected
            && (range != self.selection.list_filter || ids != self.selection.monitor_ids())
        {
            return false;
        }
        let now = Utc::now();
        let mut seen = HashSet::new();
        let mut selected_threads = Vec::with_capacity(ids.len());
        for id in &ids {
            if !seen.insert(id) {
                return false;
            }
            if let Some(previous) = self
                .selection
                .selected_threads
                .iter()
                .find(|s| &s.thread_id == id)
            {
                selected_threads.push(previous.clone());
                continue;
            }
            let session = self.state.session(id, now);
            if !self.state.candidate(id)
                || !session.available
                || !session.thread.is_some_and(|thread| {
                    self.selection.list_filter.contains(thread.created_at, now)
                })
            {
                return false;
            }
            selected_threads.push(Selected {
                thread_id: id.clone(),
                label: String::new(),
            });
        }
        self.selection = Selection {
            list_filter: range,
            selected_threads,
        };
        if self.scope != scope {
            self.set_scope(scope);
        }
        true
    }

    pub fn set_source(&mut self, source: Source) {
        self.state.source = source;
    }

    pub fn cycle_filter(&mut self) {
        if self.scope == Scope::Candidates {
            self.selection.list_filter = self.selection.list_filter.next();
            logging::event(
                "filter_changed",
                json!({"filter":self.selection.list_filter.label()}),
            );
        }
    }

    /// 선택 화면에서만 후보를 추가합니다. 사라진 선택은 메타데이터 없이도 해제할 수 있습니다.
    pub fn toggle(&mut self, id: &str) -> bool {
        if self.scope != Scope::Candidates {
            return false;
        }
        if self.selection.has(id) {
            self.selection.remove(id);
        } else if self.state.candidate(id)
            && self.state.session(id, Utc::now()).available
            && let Some(thread) = self.state.threads.get(id)
        {
            self.selection.toggle(thread);
        } else {
            return false;
        }
        logging::event(
            "selection_toggle",
            json!({"thread_id":id.chars().take(128).collect::<String>(),"selected":self.selection.has(id)}),
        );
        true
    }

    pub fn refreshing(&self) -> bool {
        self.sessions.schedule.busy()
    }

    /// 목록 전환은 세션 조회만 예약합니다. 읽는 도중 바뀐 범위는 다음 요청에 사용합니다.
    pub fn set_scope(&mut self, scope: Scope) {
        self.scope = scope;
        self.sessions.schedule.request();
    }

    pub fn refresh(&mut self) {
        self.sessions.schedule.request();
        self.quota.schedule.request();
        self.activity.refresh();
    }

    /// 결과를 기다리지 않고 완료된 것만 반영합니다. 구독자별로 worker를 만들지 않습니다.
    #[cfg(test)]
    pub fn tick(&mut self, now: DateTime<Utc>) -> Result<Targets> {
        self.tick_with_detail(now, None)
    }
    pub fn tick_with_detail(
        &mut self,
        now: DateTime<Utc>,
        detail: Option<&String>,
    ) -> Result<Targets> {
        let targets = self.tick_summary(now)?;
        let cli = self.poll_exec(&targets, detail, now);
        self.activity.tick(&cli);
        Ok(targets)
    }

    /// 세션 및 계정 한도를 갱신합니다. 추가 활동 조회는 화면별로 별도 예약합니다.
    pub fn tick_summary(&mut self, now: DateTime<Utc>) -> Result<Targets> {
        let clock = Instant::now();
        if let Some(quota) = self.quota.poll(clock, || ()).context("Quota refresh")? {
            self.state.quota = Some(quota);
        }
        if let Some(update) = self
            .sessions
            .poll(clock, || Query {
                candidates: self.scope == Scope::Candidates,
                selected: self.selection.monitor_ids(),
            })
            .context("Session refresh")?
        {
            self.state.apply(update);
        }
        Ok(self.targets(now))
    }
}

/// 채널에서 Query를 받아 세션을 조회하고 Update로 결과를 돌려주는 백그라운드 작업입니다.
/// 선택 화면은 Loaded∪선택 ID에 EXEC 목록을 추가하고 모니터 화면은 선택 ID만 읽습니다.
/// 메타데이터 오류 후에는 연결을 버려 다음 요청에서 재접속하고, 세션 자체는 변경하지 않습니다.
fn worker(path: PathBuf, commands: mpsc::Receiver<Query>, results: mpsc::Sender<Update>) {
    let mut client = None;
    let mut exec_index = BTreeMap::<String, Thread>::new();
    let mut cursor = None::<String>;
    let mut scanning = HashSet::new();
    let mut cursors = HashSet::new();
    while let Ok(query) = commands.recv() {
        let started = Instant::now();
        logging::event(
            "refresh_start",
            json!({"candidates":query.candidates,"selected_count":query.selected.len()}),
        );
        let operation = (|| -> Result<Update> {
            if client.is_none() {
                client = Some(Client::connect(&path)?);
            }
            let client = client.as_mut().unwrap();
            let loaded = if query.candidates {
                Some(client.loaded_ids()?)
            } else {
                None
            };
            // HashSet으로 Loaded와 선택 ID의 중복을 없애 같은 세션을 한 번만 조회합니다.
            let ids: HashSet<String> = loaded
                .iter()
                .flatten()
                .cloned()
                .chain(query.selected)
                .collect();
            let mut rows = Vec::new();
            for id in ids {
                let result = client.read_thread(&id).map_err(|e| format!("{e:#}"));
                rows.push((id, result, Utc::now()));
            }
            let mut token_usage: BTreeMap<_, _> = client
                .token_usage()
                .iter()
                .filter(|(id, _)| {
                    rows.iter()
                        .any(|(row_id, result, _)| row_id == *id && result.is_ok())
                })
                .map(|(id, usage)| (id.clone(), usage.clone()))
                .collect();
            for (id, result, _) in &rows {
                let Ok(thread) = result else { continue };
                // API 알림이 있으면 우선 사용하고, 없을 때만 검증된 해당 파일을 읽습니다.
                if token_usage.contains_key(id) {
                    continue;
                }
                match crate::rollout::context(thread) {
                    Ok(Some(usage)) => {
                        token_usage.insert(id.clone(), usage);
                    }
                    Ok(None) => {}
                    Err(error) => logging::event(
                        "context_read_failed",
                        json!({"thread_id":id.chars().take(128).collect::<String>(),"failure":logging::failure(&error)}),
                    ),
                }
            }
            // 부모는 제목·관계만 읽고 선택 대상/컨텍스트 조회 대상에 추가하지 않습니다.
            let mut seen: HashSet<_> = rows.iter().map(|(id, _, _)| id.clone()).collect();
            let mut parents: Vec<_> = rows
                .iter()
                .filter_map(|(_, r, _)| {
                    r.as_ref()
                        .ok()
                        .and_then(Thread::parent_id)
                        .map(str::to_owned)
                })
                .collect();
            let mut reads = 0;
            while let Some(id) = parents.pop() {
                if !seen.insert(id.clone()) {
                    continue;
                }
                if reads >= 32 {
                    break;
                }
                reads += 1;
                let result = client.read_thread(&id).map_err(|e| format!("{e:#}"));
                if let Ok(t) = &result
                    && let Some(parent) = t.parent_id()
                {
                    parents.push(parent.to_owned());
                }
                rows.push((id, result, Utc::now()));
            }
            // Refresh the head every cycle and advance at most one older page.
            let exec = query.candidates.then(|| {
                (|| -> Result<Vec<Thread>> {
                    let (head, next) = client.exec_page(None)?;
                    if cursor.is_none() || next.is_none() {
                        scanning.clear();
                        cursors.clear();
                        cursor = next;
                    }
                    let mut threads = Vec::new();
                    if let Some(c) = cursor.take() {
                        anyhow::ensure!(
                            cursors.len() < 1000 && cursors.insert(c.clone()),
                            "Invalid exec cursor"
                        );
                        let (older, more) = client.exec_page(Some(&c))?;
                        threads = older;
                        cursor = more;
                    }
                    // Only the newest few unselected candidates need an initial context preview.
                    // Selected sessions already have the verified thread/read path above.
                    for t in head.iter().take(5) {
                        if !seen.contains(&t.id)
                            && let Ok(Some(u)) = crate::rollout::context(t)
                        {
                            token_usage.insert(t.id.clone(), u);
                        }
                    }
                    threads.extend(head);
                    for t in threads {
                        scanning.insert(t.id.clone());
                        exec_index.insert(t.id.clone(), t);
                    }
                    if cursor.is_none() {
                        exec_index.retain(|id, _| scanning.contains(id));
                    }
                    Ok(exec_index.values().cloned().collect())
                })()
                .map_err(|e| e.to_string())
            });
            Ok(Update {
                exec,
                loaded,
                token_usage,
                rows,
                error: None,
            })
        })();
        let update = match operation {
            Ok(update) => {
                if matches!(update.exec, Some(Err(_)))
                    || update.rows.iter().any(|(_, r, _)| r.is_err())
                {
                    // 기존 연결과 그 연결의 토큰 캐시를 함께 버려 다음 요청에서 새로 연결합니다.
                    client = None;
                }
                update
            }
            Err(e) => {
                logging::event("refresh_failed", json!({"failure":logging::failure(&e)}));
                client = None;
                Update {
                    exec: None,
                    loaded: None,
                    rows: Vec::new(),
                    token_usage: BTreeMap::new(),
                    error: Some(format!("{e:#}")),
                }
            }
        };
        logging::event(
            "refresh_end",
            json!({"elapsed_ms":started.elapsed().as_millis(),"loaded_count":update.loaded.as_ref().map(Vec::len),"read_count":update.rows.len(),"failed_count":update.rows.iter().filter(|(_,r,_)| r.is_err()).count(),"ok":update.error.is_none()}),
        );
        if results.send(update).is_err() {
            break;
        }
    }
}

/// 계정 한도 전용 연결로 조회 요청을 처리해 느린 계정 서비스가 세션 조회를 막지 않게 합니다.
/// 오류 후에는 다음 요청에서 재접속합니다. 60초 간격 조절은 Monitor가 담당합니다.
fn rate_limit_worker(
    path: PathBuf,
    commands: mpsc::Receiver<()>,
    results: mpsc::Sender<RateLimitUpdate>,
) {
    let mut client = None;
    while commands.recv().is_ok() {
        let result = (|| -> Result<AccountRateLimits> {
            if client.is_none() {
                client = Some(Client::connect(&path)?);
            }
            client.as_mut().unwrap().rate_limits()
        })();
        logging::event(
            "quota_refresh",
            json!({"ok":result.is_ok(),"weekly_windows":result.as_ref().ok().map(|limits| limits.weekly_windows().len()),"failure":result.as_ref().err().map(logging::failure)}),
        );
        if result.is_err() {
            client = None;
        }
        let update = RateLimitUpdate {
            result: result.map_err(|error| format!("{error:#}")),
            checked: Utc::now(),
        };
        if results.send(update).is_err() {
            break;
        }
    }
}
