//! 실제 worker에 모의 UDS/WebSocket 응답을 전달합니다.
use super::*;
use crate::model::Range;
use serde_json::Value;
use std::thread;
use tungstenite::Message;
#[path = "../../tests/support/mod.rs"]
mod support;
use support::*;

struct Harness {
    // TempDir가 여기 남아 있어야 worker 종료 전 시험 소켓의 폴더가 자동 삭제되지 않습니다.
    _dir: tempfile::TempDir,
    path: PathBuf,
    commands: mpsc::Sender<Query>,
    updates: mpsc::Receiver<Update>,
    handle: thread::JoinHandle<()>,
}
impl Harness {
    /// 테스트 전용 소켓 경로와 채널을 만들고 실제 세션 worker를 별도 스레드에서 시작합니다.
    fn new() -> Self {
        let dir = crate::storage::test_dir();
        let path = dir.path().join("mock.sock");
        let (commands, receiver) = mpsc::channel();
        let (sender, updates) = mpsc::channel();
        let socket = path.clone();
        let handle = thread::spawn(move || worker(socket, receiver, sender));
        Self {
            _dir: dir,
            path,
            commands,
            updates,
            handle,
        }
    }
    /// 가짜 선택 ID로 조회 한 번을 요청하고 제한 시간 안에 Update를 받습니다.
    /// 자동 5초 주기를 기다리는 대신 채널로 다음 조회를 직접 주입합니다.
    fn query(&self, candidates: bool) -> Update {
        self.commands
            .send(Query {
                candidates,
                selected: vec!["mock-selected".into()],
            })
            .unwrap();
        self.updates
            .recv_timeout(WAIT)
            .expect("Worker did not finish query within test deadline")
    }
    /// 조회 송신 채널을 닫아 worker의 recv 루프를 끝내고 join으로 종료를 기다립니다.
    /// self를 값으로 받아 테스트 자원 소유권도 함께 정리합니다.
    fn finish(self) {
        drop(self.commands);
        self.handle.join().unwrap();
    }
}

/// 별도 DB-only EXEC 후보 조회에 빈 페이지를 응답합니다.
fn exec_list(ws: &mut MockSocket) {
    let req = receive(ws, "thread/list");
    assert_eq!(req["params"]["sourceKinds"], json!(["exec"]));
    assert_eq!(req["params"]["useStateDbOnly"], true);
    reply(ws, &req, json!({"data":[]}));
}

fn list(ws: &mut MockSocket) {
    let request = receive(ws, "thread/loaded/list");
    reply(
        ws,
        &request,
        json!({"data":["mock-selected"],"nextCursor":null}),
    );
}
/// includeTurns:false와 가짜 ID를 확인한 뒤 Working 또는 Ready 메타데이터를 응답합니다.
fn read(ws: &mut MockSocket, active: bool) {
    let request = receive(ws, "thread/read");
    assert_eq!(
        request["params"],
        json!({"threadId":"mock-selected","includeTurns":false})
    );
    let status = if active {
        json!({"type":"active","activeFlags":[]})
    } else {
        json!({"type":"idle"})
    };
    reply(
        ws,
        &request,
        json!({"thread":{"id":"mock-selected","createdAt":0,"status":status}}),
    );
}
/// worker 결과에 전체 오류가 없고 기대한 단일 세션 상태가 있는지 공통 검사합니다.
fn success(update: &Update, expected: &str) {
    assert!(
        update.error.is_none(),
        "Unexpected query failure: {:?}",
        update.error
    );
    assert_eq!(update.rows.len(), 1);
    assert_eq!(update.rows[0].0, "mock-selected");
    assert_eq!(update.rows[0].1.as_ref().unwrap().label(), expected);
}

#[test]
fn mock_tree_reads_parent_metadata_without_adding_loaded_or_selected_targets() {
    let harness = Harness::new();
    let listener = listener(&harness.path);
    let server = thread::spawn(move || {
        let mut ws = accept(&listener);
        list(&mut ws);
        let child = receive(&mut ws, "thread/read");
        assert_eq!(
            child["params"],
            json!({"threadId":"mock-selected","includeTurns":false})
        );
        reply(
            &mut ws,
            &child,
            json!({"thread":{"id":"mock-selected","createdAt":0,"status":{"type":"idle"},"source":{"subAgent":{"thread_spawn":{"parent_thread_id":"mock-parent"}}}}}),
        );
        let parent = receive(&mut ws, "thread/read");
        assert_eq!(
            parent["params"],
            json!({"threadId":"mock-parent","includeTurns":false})
        );
        reply(
            &mut ws,
            &parent,
            json!({"thread":{"id":"mock-parent","name":"부모 제목","createdAt":0,"status":{"type":"notLoaded"}}}),
        );
        exec_list(&mut ws);
    });
    let update = harness.query(true);
    assert!(update.error.is_none());
    assert_eq!(update.loaded.unwrap(), ["mock-selected"]);
    assert_eq!(update.rows.len(), 2);
    assert_eq!(update.rows[1].1.as_ref().unwrap().title(), "부모 제목");
    assert!(update.token_usage.is_empty());
    harness.finish();
    server.join().unwrap();
}

#[test]
/// 처음에는 소켓이 없다가 모의 서버가 생기면 다음 조회에서 복구되는지 검증합니다.
fn mock_unavailable_endpoint_then_recovers() {
    let harness = Harness::new();
    let failed = harness.query(false);
    assert!(failed.error.is_some());
    assert!(failed.rows.is_empty()); // An error must not masquerade as an empty success.
    let listener = listener(&harness.path);
    let server = thread::spawn(move || read(&mut accept(&listener), false));
    success(&harness.query(false), "Ready");
    harness.finish();
    server.join().unwrap();
}

#[test]
/// Loaded 목록 조회 중 연결이 닫히면 새 핸드셰이크 후 목록·상태를 다시 읽는지 검증합니다.
fn mock_loaded_list_disconnect_then_reinitializes_and_recovers() {
    let harness = Harness::new();
    let listener = listener(&harness.path);
    let server = thread::spawn(move || {
        let mut ws = accept(&listener);
        list(&mut ws);
        read(&mut ws, true);
        exec_list(&mut ws);
        receive(&mut ws, "thread/loaded/list");
        ws.close(None).unwrap();
        drop(ws);
        let mut ws = accept(&listener); // Requires a fresh initialize/initialized.
        list(&mut ws);
        read(&mut ws, false);
        exec_list(&mut ws);
    });
    success(&harness.query(true), "Working");
    let failed = harness.query(true);
    assert!(failed.error.is_some());
    assert!(failed.rows.is_empty());
    let recovered = harness.query(true);
    success(&recovered, "Ready");
    assert_eq!(recovered.loaded.unwrap(), ["mock-selected"]);
    harness.finish();
    server.join().unwrap();
}

#[derive(Clone, Copy)]
enum Fault {
    Close,
    AbruptDrop,
    NoResponse,
}

/// 연결 종료·갑작스러운 단절·무응답을 주입해 행 오류와 다음 조회 복구를 공통 검증합니다.
/// 모니터 복구 중에는 후보 목록 조회가 없어야 하며 실제 데몬은 건드리지 않습니다.
fn monitor_fault_then_recovery(fault: Fault) {
    let harness = Harness::new();
    let listener = listener(&harness.path);
    let (release, held) = mpsc::channel();
    let server = thread::spawn(move || {
        let mut ws = accept(&listener);
        read(&mut ws, true);
        receive(&mut ws, "thread/read");
        match fault {
            Fault::Close => ws.close(None).unwrap(),
            Fault::AbruptDrop => {} // Drop without a WebSocket close frame.
            Fault::NoResponse => held.recv_timeout(WAIT).unwrap(),
        }
        drop(ws);
        let mut ws = accept(&listener);
        read(&mut ws, false);
    });
    success(&harness.query(false), "Working");
    let start = Instant::now();
    let failed = harness.query(false);
    assert!(failed.error.is_none()); // Per-thread error; the worker itself stays alive.
    assert_eq!(failed.rows.len(), 1);
    assert!(failed.rows[0].1.is_err()); // No stale Working value returned as a success.
    if matches!(fault, Fault::NoResponse) {
        assert!(
            start.elapsed() >= Duration::from_secs(4),
            "Expected production 5s read timeout"
        );
        release.send(()).unwrap();
    }
    let recovered = harness.query(false);
    success(&recovered, "Ready");
    assert!(recovered.loaded.is_none()); // Monitor reconnect never requests a candidate list.
    harness.finish();
    server.join().unwrap();
}

#[test]
/// WebSocket Close 응답 후 모니터 조회가 새 연결에서 복구되는지 검증합니다.
fn mock_monitor_close_then_recovers() {
    monitor_fault_then_recovery(Fault::Close);
}
#[test]
/// Close 프레임 없이 소켓이 끊겨도 모니터 조회가 복구되는지 검증합니다.
fn mock_monitor_abrupt_disconnect_then_recovers() {
    monitor_fault_then_recovery(Fault::AbruptDrop);
}
#[test]
/// 운영 코드의 읽기 타임아웃을 거친 뒤 모니터 조회가 복구되는지 검증합니다.
fn mock_monitor_timeout_then_recovers() {
    monitor_fault_then_recovery(Fault::NoResponse);
}

fn quota_fixture(used: i32, resets: i64) -> Value {
    json!({"rateLimits":{"primary":{"usedPercent":used,"windowDurationMins":10080,"resetsAt":resets}}})
}

#[test]
/// 계정 응답을 보류한 동안 별도 연결의 세션 조회가 먼저 완료되는지 검증합니다.
fn slow_quota_read_does_not_block_thread_monitoring() {
    let harness = Harness::new();
    let listener = listener(&harness.path);
    let (pending, waiting) = mpsc::channel();
    let (release, continue_quota) = mpsc::channel();
    let server = thread::spawn(move || {
        let mut quota_socket = accept(&listener);
        let request = receive(&mut quota_socket, "account/rateLimits/read");
        assert_eq!(request["params"], json!({"excludeResetCreditDetails":true}));
        pending.send(()).unwrap();
        let mut metadata_socket = accept(&listener);
        read(&mut metadata_socket, false);
        continue_quota.recv_timeout(WAIT).unwrap();
        reply(&mut quota_socket, &request, quota_fixture(9, 1794997718));
    });
    let (commands, receiver) = mpsc::channel();
    let (sender, results) = mpsc::channel();
    let path = harness.path.clone();
    let worker = thread::spawn(move || rate_limit_worker(path, receiver, sender));
    commands.send(()).unwrap();
    waiting.recv_timeout(WAIT).unwrap();
    success(&harness.query(false), "Ready");
    assert!(matches!(results.try_recv(), Err(mpsc::TryRecvError::Empty)));
    release.send(()).unwrap();
    let quota = results.recv_timeout(WAIT).unwrap();
    assert_eq!(
        quota.result.unwrap().weekly_windows()[0]
            .1
            .remaining_percent(),
        91
    );
    drop(commands);
    worker.join().unwrap();
    harness.finish();
    server.join().unwrap();
}

#[test]
/// 계정 조회 오류 후 연결을 다시 만들고 안전한 메서드로 정상 한도를 받는지 검증합니다.
fn quota_worker_reports_error_and_reconnects_without_mutating_methods() {
    let dir = crate::storage::test_dir();
    let path = dir.path().join("quota.sock");
    let listener = listener(&path);
    let server = thread::spawn(move || {
        let mut ws = accept(&listener);
        let request = receive(&mut ws, "account/rateLimits/read");
        ws.send(Message::Text(
            json!({"id":request["id"],"error":{"code":-1,"message":"temporarily unavailable"}})
                .to_string()
                .into(),
        ))
        .unwrap();
        let mut recovered = accept(&listener);
        let request = receive(&mut recovered, "account/rateLimits/read");
        reply(&mut recovered, &request, quota_fixture(25, 1794997718));
    });
    let (commands, receiver) = mpsc::channel();
    let (sender, results) = mpsc::channel();
    let worker = thread::spawn(move || rate_limit_worker(path, receiver, sender));
    commands.send(()).unwrap();
    assert!(results.recv_timeout(WAIT).unwrap().result.is_err());
    commands.send(()).unwrap();
    assert_eq!(
        results
            .recv_timeout(WAIT)
            .unwrap()
            .result
            .unwrap()
            .weekly_windows()[0]
            .1
            .remaining_percent(),
        75
    );
    drop(commands);
    worker.join().unwrap();
    server.join().unwrap();
}

#[test]
/// 조회 대상의 토큰값만 전달하고 읽기 실패·재연결 후 예전 스냅샷을 제거하는지 검증합니다.
fn context_snapshots_are_scoped_to_rows_and_cleared_on_reconnect() {
    let harness = Harness::new();
    let listener = listener(&harness.path);
    let server =
        thread::spawn(move || {
            let mut ws = accept(&listener);
            let request = receive(&mut ws, "thread/read");
            for id in ["mock-selected", "mock-unselected"] {
                ws.send(Message::Text(json!({"method":"thread/tokenUsage/updated","params":{
                "threadId":id,"turnId":"mock-turn","tokenUsage":{
                    "last":{"inputTokens":1234,"outputTokens":56},"modelContextWindow":256000
                }
            }}).to_string().into())).unwrap();
            }
            reply(
                &mut ws,
                &request,
                json!({"thread":{"id":"mock-selected","createdAt":0,"status":{"type":"idle"}}}),
            );
            receive(&mut ws, "thread/read");
            ws.close(None).unwrap();
            read(&mut accept(&listener), false);
        });
    let first = harness.query(false);
    assert_eq!(first.token_usage.len(), 1);
    assert_eq!(
        first.token_usage["mock-selected"]
            .usage
            .model_context_window,
        Some(256000)
    );
    let failed = harness.query(false);
    assert!(failed.rows[0].1.is_err());
    assert!(failed.token_usage.is_empty());
    let recovered = harness.query(false);
    success(&recovered, "Ready");
    assert!(recovered.token_usage.is_empty());
    harness.finish();
    server.join().unwrap();
}

// 이 파일의 유일한 실데몬 시험입니다. --ignored로 명시적으로 선택해야 실행됩니다.
#[test]
#[ignore = "Manual read-only verification against an existing local daemon"]
/// 명시적으로 ignored 테스트를 선택했을 때만 기존 데몬과 실제 기록의 컨텍스트를 읽습니다.
/// 기본 모의 테스트와 달리 실데이터를 출력하므로 자동 기본 실행에서는 제외합니다.
fn real_readonly_context_snapshots() {
    let socket = crate::client::default_socket().unwrap();
    let mut client = Client::connect(&socket).unwrap();
    let ids = client.loaded_ids().unwrap();
    let (commands, receiver) = mpsc::channel();
    let (sender, results) = mpsc::channel();
    let worker = thread::spawn(move || worker(socket, receiver, sender));
    commands
        .send(Query {
            candidates: false,
            selected: ids.clone(),
        })
        .unwrap();
    let update = results.recv_timeout(WAIT).unwrap();
    assert!(update.error.is_none());
    assert_eq!(update.rows.len(), ids.len());
    let mut count = 0;
    for id in ids {
        if let Some(snapshot) = update.token_usage.get(&id) {
            assert_eq!(snapshot.source, crate::usage::TokenUsageSource::SessionLog);
            println!(
                "thread={} context={:?} last_input={} last_output={} recorded={}",
                id,
                snapshot.usage.model_context_window,
                snapshot.usage.last.input_tokens,
                snapshot.usage.last.output_tokens,
                snapshot.received
            );
            count += 1;
        }
    }
    drop(commands);
    worker.join().unwrap();
    assert!(count > 0, "No readable token snapshots found");
}

#[test]
fn missing_selected_candidates_can_be_removed_without_metadata() {
    let mut selection = Selection::default();
    let t: Thread =
        serde_json::from_value(json!({"id":"gone","createdAt":0,"status":{"type":"idle"}}))
            .unwrap();
    selection.toggle(&t);
    selection.list_filter = Range::Today;
    let loaded = HashSet::from(["new".to_owned()]);
    let threads = BTreeMap::new();
    let candidates = candidate_ids(&loaded, &threads, &selection, Utc::now());
    assert_eq!(
        candidates.iter().filter(|id| id.as_str() == "gone").count(),
        1
    );
    let rows = crate::tree::display_rows(
        &candidates
            .iter()
            .map(|id| (*id).clone())
            .collect::<Vec<_>>(),
        &threads,
        &HashSet::new(),
        true,
    );
    assert!(rows.iter().any(|row| row.id == "gone" && !row.reference));
    assert!(!selection.has("new"));
    selection.remove("gone");
    assert!(
        candidate_ids(&loaded, &threads, &selection, Utc::now())
            .iter()
            .all(|id| id.as_str() != "gone")
    );
}

/// 세션 목록과 한도는 독립 연결이므로 어느 요청이 먼저 와도 처리합니다.
fn initial_requests(listener: &UnixListener) -> MockSocket {
    let mut first = accept(listener);
    let mut second = accept(listener);
    let a: Value = serde_json::from_str(first.read().unwrap().to_text().unwrap()).unwrap();
    let b: Value = serde_json::from_str(second.read().unwrap().to_text().unwrap()).unwrap();
    let (mut metadata, list, mut quota, read) = if a["method"] == "thread/loaded/list" {
        (first, a, second, b)
    } else {
        (second, b, first, a)
    };
    assert_eq!(list["method"], "thread/loaded/list");
    assert_eq!(read["method"], "account/rateLimits/read");
    reply(&mut quota, &read, quota_fixture(11, 1794997718));
    reply(&mut metadata, &list, json!({"data":["a","b","c"]}));
    metadata
}

fn metadata_batch(ws: &mut MockSocket, expected: &[&str], fail: Option<&str>) {
    let mut wanted: HashSet<_> = expected.iter().copied().collect();
    for _ in expected {
        let request = receive(ws, "thread/read");
        let id = request["params"]["threadId"].as_str().unwrap();
        assert!(wanted.remove(id), "unexpected or duplicate read: {id}");
        assert_eq!(request["params"]["includeTurns"], false);
        if Some(id) == fail {
            ws.send(Message::Text(
                json!({"id":request["id"],"error":{"code":-1,"message":"failed"}})
                    .to_string()
                    .into(),
            ))
            .unwrap();
        } else {
            reply(
                ws,
                &request,
                json!({"thread":{"id":id,"createdAt":0,"status":{"type":"idle"}}}),
            );
        }
    }
}

/// TUI 없이 실제 모니터를 구동합니다. 호출 횟수와 무관하게 예약한 조회만 끝나야 합니다.
fn wait_for_refresh(monitor: &mut Monitor) -> Targets {
    let deadline = Instant::now() + WAIT;
    loop {
        let targets = monitor.tick(Utc::now()).unwrap();
        if !monitor.refreshing() && monitor.state().quota.is_some() {
            return targets;
        }
        assert!(Instant::now() < deadline, "refresh timed out");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn monitor_preserves_explicit_order_through_filter_new_candidate_partial_failure_and_reconnect() {
    let dir = crate::storage::test_dir();
    let path = dir.path().join("monitor.sock");
    let listener = listener(&path);
    let server = thread::spawn(move || {
        let mut metadata = initial_requests(&listener);
        metadata_batch(&mut metadata, &["a", "b", "c"], None);

        exec_list(&mut metadata);
        // 활동·큐 연결은 세션 재접속과 구분합니다. 각 연결의 실제 요청만 응답합니다.
        let extras = [accept(&listener), accept(&listener)].map(|mut ws| {
            thread::spawn(move || {
                while let Ok(Message::Text(text)) = ws.read() {
                    let req: Value = serde_json::from_str(&text).unwrap();
                    assert!(matches!(
                        req["method"].as_str(),
                        Some("thread/turns/list" | "thread/queue/list")
                    ));
                    reply(&mut ws, &req, json!({"data":[]}));
                }
            })
        });
        let list = receive(&mut metadata, "thread/loaded/list");
        reply(&mut metadata, &list, json!({"data":["a","b","c","new"]}));
        metadata_batch(&mut metadata, &["a", "b", "c", "new"], Some("c"));
        exec_list(&mut metadata);
        let mut recovered = accept(&listener);
        metadata_batch(&mut recovered, &["c", "a"], None);
        assert!(recovered.read().is_err(), "unexpected extra session query");
        for worker in extras {
            worker.join().unwrap();
        }
    });

    let mut monitor = Monitor::new(path);
    assert_eq!(wait_for_refresh(&mut monitor).ids, ["a", "b", "c"]);
    assert!(monitor.selection().monitor_ids().is_empty());
    assert_eq!(
        monitor
            .state()
            .quota
            .as_ref()
            .unwrap()
            .result
            .as_ref()
            .unwrap()
            .weekly_windows()[0]
            .1
            .remaining_percent(),
        89
    );
    assert!(monitor.toggle("c"));
    assert!(monitor.toggle("a"));
    assert!(!monitor.toggle("unknown"));
    let last_success = monitor.state().session("c", Utc::now()).checked.unwrap();
    monitor.cycle_filter();
    let filtered = monitor.targets(Utc::now());
    assert!(filtered.ids.is_empty());
    assert_eq!(filtered.outside_filter, 2);
    for _ in 0..3 {
        monitor.cycle_filter();
    }

    monitor.set_scope(Scope::Candidates);
    assert_eq!(wait_for_refresh(&mut monitor).ids, ["a", "b", "c", "new"]);
    let failed = monitor.state().session("c", Utc::now());
    assert_eq!(failed.status, "Unavailable");
    assert_eq!(failed.checked, Some(last_success));
    assert!(!failed.available);
    assert_eq!(monitor.state().session("a", Utc::now()).status, "Ready");
    assert_eq!(monitor.selection().monitor_ids(), ["c", "a"]);
    monitor.set_scope(Scope::Selected);
    assert!(!monitor.toggle("a"));
    monitor.cycle_filter();
    assert_eq!(monitor.selection().list_filter, Range::All);
    assert_eq!(wait_for_refresh(&mut monitor).ids, ["c", "a"]);
    let state = monitor.state();
    let recovered = state.session("c", Utc::now());
    assert_eq!(recovered.status, "Ready");
    assert!(recovered.available);
    let checked = recovered.checked.unwrap();
    assert_eq!(
        state
            .session("c", checked + chrono::Duration::seconds(15))
            .status,
        "Ready"
    );
    assert_eq!(
        state
            .session("c", checked + chrono::Duration::seconds(16))
            .status,
        "Stale"
    );
    drop(monitor);
    server.join().unwrap();
}

#[test]
fn poller_coalesces_pending_refresh_and_uses_latest_scope_and_completion_time() {
    let (commands, requests) = mpsc::channel();
    let (replies, results) = mpsc::channel();
    let mut poller = Poller {
        commands,
        results,
        schedule: Schedule::default(),
        interval: Duration::from_secs(5),
    };
    let start = Instant::now();
    assert_eq!(poller.poll(start, || "candidates").unwrap(), None);
    assert_eq!(requests.try_recv().unwrap(), "candidates");
    for _ in 0..20 {
        poller.schedule.request();
        assert_eq!(poller.poll(start, || "should not send").unwrap(), None);
    }
    assert!(requests.try_recv().is_err());
    replies.send(1).unwrap();
    let late = start + Duration::from_secs(20);
    assert_eq!(poller.poll(late, || "selected").unwrap(), Some(1));
    assert_eq!(requests.try_recv().unwrap(), "selected");
    replies.send(2).unwrap();
    assert_eq!(poller.poll(late, || "extra").unwrap(), Some(2));
    poller
        .poll(late + Duration::from_secs(4), || "early")
        .unwrap();
    assert!(requests.try_recv().is_err());
    poller
        .poll(late + Duration::from_secs(5), || "periodic")
        .unwrap();
    assert_eq!(requests.try_recv().unwrap(), "periodic");
}

#[test]
fn web_selection_is_atomic_and_missing_selections_remain_removable() {
    let dir = crate::storage::test_dir();
    let mut monitor = Monitor::new(dir.path().join("unused.sock"));
    let state = &mut monitor.state;
    for id in ["a", "b"] {
        let thread =
            serde_json::from_value(json!({"id":id,"createdAt":0,"status":{"type":"idle"}}))
                .unwrap();
        state.loaded.insert(id.into());
        state.threads.insert(id.into(), thread);
        state.observations.insert(
            id.into(),
            Observation {
                checked: Some(Utc::now()),
                error: None,
            },
        );
    }
    let ids = || vec!["b".to_owned(), "a".to_owned()];
    assert!(monitor.replace_selection(ids(), Range::Today, Scope::Candidates));
    assert_eq!(monitor.targets(Utc::now()).outside_filter, 2);
    monitor.state.loaded.remove("a");
    monitor.state.threads.remove("a");
    assert!(monitor.replace_selection(ids(), Range::Today, Scope::Selected));
    assert_eq!(monitor.targets(Utc::now()).ids, ids());
    assert!(!monitor.replace_selection(vec![], Range::All, Scope::Candidates));
    assert!(monitor.replace_selection(ids(), Range::Today, Scope::Candidates));
    assert_eq!(monitor.targets(Utc::now()).ids, ["a"]);
    assert!(monitor.replace_selection(vec![], Range::Today, Scope::Candidates));
    assert!(!monitor.replace_selection(vec!["b".into()], Range::All, Scope::Candidates));
    assert!(monitor.selection().selected_threads.is_empty());
    assert_eq!(monitor.selection().list_filter, Range::Today);
    assert!(!monitor.replace_selection(vec![], Range::All, Scope::Selected));
}

#[test]
fn exec_candidates_are_distinct_from_loaded_and_selection_survives_source_filter() {
    let dir = crate::storage::test_dir();
    let mut m = Monitor::new(dir.path().join("unused.sock"));
    let make = |id: &str, source: &str| {
        serde_json::from_value::<Thread>(
            json!({"id":id,"createdAt":0,"source":source,"status":{"type":"notLoaded"}}),
        )
        .unwrap()
    };
    let now = Utc::now();
    m.state.apply(Update {
        loaded: Some(vec!["a".into(), "b".into()]),
        exec: Some(Ok(vec![make("b", "exec"), make("c", "exec")])),
        rows: vec![
            ("a".into(), Ok(make("a", "cli")), now),
            ("b".into(), Ok(make("b", "exec")), now),
        ],
        error: None,
        token_usage: BTreeMap::new(),
    });
    assert_eq!(m.targets(now).ids, ["a", "b", "c"]);
    assert!(m.selection().monitor_ids().is_empty());
    assert!(!m.state.loaded.contains("c"));
    assert_eq!(m.state.session("c", now).status, "Inactive");
    assert_eq!(m.observed_status("c", now), "Unknown");
    assert!(m.toggle("c"));
    m.set_source(Source::Cli);
    assert_eq!(m.targets(now).ids, ["a"]);
    assert_eq!(m.targets(now).outside_filter, 1);
    assert!(!m.toggle("b"));
    m.set_source(Source::Exec);
    assert_eq!(m.targets(now).ids, ["b", "c"]);
    assert!(m.replace_selection(vec!["c".into(), "b".into()], Range::All, Scope::Selected));
    assert_eq!(m.targets(now).ids, ["c", "b"]);
}

#[test]
fn exec_pages_are_deduplicated_and_listing_failure_preserves_cli() {
    let harness = Harness::new();
    let socket = listener(&harness.path);
    let server = thread::spawn(move || {
        let mut ws = accept(&socket);
        list(&mut ws);
        read(&mut ws, false);
        let req = receive(&mut ws, "thread/list");
        assert_eq!(
            req["params"],
            json!({"sourceKinds":["exec"],"modelProviders":[],"cursor":null,
            "sortDirection":"desc","sortKey":"updated_at","limit":100,"useStateDbOnly":true})
        );
        let row =
            |id: &str| json!({"id":id,"source":"exec","createdAt":1,"status":{"type":"notLoaded"}});
        reply(
            &mut ws,
            &req,
            json!({"data":[row("x")],"nextCursor":"next"}),
        );
        let next = receive(&mut ws, "thread/list");
        assert_eq!(next["params"]["cursor"], "next");
        reply(&mut ws, &next, json!({"data":[row("x"),row("y")]}));
        list(&mut ws);
        read(&mut ws, true);
        let req = receive(&mut ws, "thread/list");
        ws.send(Message::Text(
            json!({"id":req["id"],"error":{"code":-32602,"message":"unsupported"}})
                .to_string()
                .into(),
        ))
        .unwrap();
    });
    let mut state = State::default();
    state.apply(harness.query(true));
    assert_eq!(state.exec.len(), 2);
    assert_eq!(state.loaded.len(), 1);
    assert!(!state.exec_error);
    state.apply(harness.query(true));
    assert!(state.exec_error);
    assert!(state.connection_error.is_none());
    assert_eq!(state.session("mock-selected", Utc::now()).status, "Working");
    harness.finish();
    server.join().unwrap();
}
