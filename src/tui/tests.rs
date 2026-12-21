//! TUI 조회 worker와 화면 조합 함수를 모의 서버/TestBackend로 검증합니다.
//! 대부분은 격리된 시험 소켓만 사용하며 실제 데몬 검증은 ignored 함수 한 개로 분리합니다.

//! TestBackend는 메모리의 문자/색상 셀을 검사하므로 실제 키 입력이나 터미널 테마의 육안 시험과 다릅니다.
use super::*;
use serde_json::Value;
use std::{io, thread};
use tungstenite::{Message, WebSocket};

#[test]
fn session_role_badges_remain_visible_in_grouped_and_flat_views() {
    let threads: BTreeMap<String, Thread> = [
        ("main", json!({"source":"cli"})),
        ("child", json!({"parentThreadId":"main"})),
        ("orphan", json!({"source":"subAgent"})),
    ]
    .into_iter()
    .map(|(id, fields)| {
        let mut value = json!({"id":id,"createdAt":0,"status":{"type":"idle"},"name":"Same title"});
        value
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        (id.into(), serde_json::from_value(value).unwrap())
    })
    .collect();
    let ids = vec![
        "child".into(),
        "main".into(),
        "orphan".into(),
        "missing".into(),
    ];
    let collapsed = HashSet::new();
    for lang in [Language::Kor, Language::Eng] {
        for grouped in [false, true] {
            for row in crate::tree::display_rows(&ids, &threads, &collapsed, grouped) {
                let expected = match row.id.as_str() {
                    "main" => Text::MainSession,
                    "child" | "orphan" => Text::SubSession,
                    _ => Text::UnknownSession,
                };
                let title = tree_title(&row, threads.get(&row.id), "Same title", &collapsed, lang);
                assert!(title.contains(&format!("[{}] Same title", lang.text(expected))));
                if !grouped {
                    assert!(title.starts_with('['));
                    assert!(!title.contains('▾'));
                }
            }
        }
    }
    assert_eq!(threads["main"].title(), "Same title");
    assert_eq!(threads["child"].title(), "Same title");
}

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

const WAIT: Duration = Duration::from_secs(12);
type MockSocket = WebSocket<UnixStream>;

#[test]
fn close_keys_unwind_conversation_and_details_before_leaving_list() {
    for code in [KeyCode::Char('q'), KeyCode::Char('ㅂ'), KeyCode::Esc] {
        // 조회 중/정상/오류 상태 모두 네트워크 응답을 기다리지 않고 대화를 닫아야 합니다.
        for state in ["loading", "loaded", "error"] {
            let mut view = crate::history::View::new("thread-under-test".into());
            view.busy = state == "loading";
            if state == "loaded" {
                view.page = Some(crate::history::Page {
                    messages: vec!["stored message".into()],
                    next: None,
                });
            } else if state == "error" {
                view.error = Some("history unavailable".into());
            }
            let mut history = Some(view);
            let mut expanded = Some("thread-under-test".into());
            let key = KeyEvent::new(code, KeyModifiers::NONE);
            assert_eq!(
                handle_close_key(key, &mut history, &mut expanded),
                CloseAction::Handled,
                "{code:?}, {state}"
            );
            assert!(history.is_none());
            assert_eq!(expanded.as_deref(), Some("thread-under-test"));
            assert_eq!(
                handle_close_key(key, &mut history, &mut expanded),
                CloseAction::Handled
            );
            assert!(expanded.is_none());
            assert_eq!(
                handle_close_key(key, &mut history, &mut expanded),
                if code == KeyCode::Esc {
                    CloseAction::Selection
                } else {
                    CloseAction::Quit
                }
            );
        }
    }
}

#[test]
fn ctrl_c_quits_from_lists_details_and_conversation() {
    for conversation in [false, true] {
        for details in [false, true] {
            let mut history =
                conversation.then(|| crate::history::View::new("thread-under-test".into()));
            let mut expanded = details.then(|| "thread-under-test".into());
            assert_eq!(
                handle_close_key(
                    KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
                    &mut history,
                    &mut expanded,
                ),
                CloseAction::Quit
            );
        }
    }
}

#[test]
fn closing_conversation_without_details_returns_to_list_then_quits() {
    for code in [KeyCode::Char('q'), KeyCode::Char('ㅂ')] {
        let mut history = Some(crate::history::View::new("thread-under-test".into()));
        let mut expanded = None;
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        assert_eq!(
            handle_close_key(key, &mut history, &mut expanded),
            CloseAction::Handled
        );
        assert!(history.is_none());
        assert_eq!(
            handle_close_key(key, &mut history, &mut expanded),
            CloseAction::Quit
        );
    }
}

#[test]
fn unrelated_and_nonpress_keys_do_not_close_views() {
    let mut history = Some(crate::history::View::new("thread-under-test".into()));
    let mut expanded = Some("thread-under-test".into());
    for code in [KeyCode::Char('c'), KeyCode::Char('n'), KeyCode::Down] {
        assert_eq!(
            handle_close_key(
                KeyEvent::new(code, KeyModifiers::NONE),
                &mut history,
                &mut expanded,
            ),
            CloseAction::Unhandled
        );
        assert!(history.is_some());
        assert!(expanded.is_some());
    }
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        for (code, modifiers) in [
            (KeyCode::Char('q'), KeyModifiers::NONE),
            (KeyCode::Char('ㅂ'), KeyModifiers::NONE),
            (KeyCode::Esc, KeyModifiers::NONE),
            (KeyCode::Char('c'), KeyModifiers::CONTROL),
        ] {
            let key = KeyEvent::new_with_kind(code, modifiers, kind);
            assert_eq!(
                handle_close_key(key, &mut history, &mut expanded),
                CloseAction::Handled
            );
            assert!(history.is_some());
            assert!(expanded.is_some());
        }
    }
}

#[test]
fn role_badges_and_updated_column_fit_grouped_and_flat_rows() {
    let threads: BTreeMap<String, Thread> = [
        ("main", None),
        ("child", Some("main")),
        ("grandchild", Some("child")),
    ]
    .into_iter()
    .map(|(id, parent)| {
        (
            id.into(),
            serde_json::from_value(json!({
                "id":id,"createdAt":0,"status":{"type":"idle"},
                "parentThreadId":parent,"name":"한글 English title"
            }))
            .unwrap(),
        )
    })
    .collect();
    let ids = vec!["grandchild".into(), "child".into(), "main".into()];
    for lang in [Language::Kor, Language::Eng] {
        for grouped in [false, true] {
            for width in [60, 80, 120] {
                let rows = crate::tree::display_rows(&ids, &threads, &HashSet::new(), grouped);
                let mut terminal =
                    Terminal::new(ratatui::backend::TestBackend::new(width, 5)).unwrap();
                let display = rows
                    .iter()
                    .map(|row| {
                        let t = &threads[&row.id];
                        let title = tree_title(row, Some(t), &t.title(), &HashSet::new(), lang);
                        session_row(
                            SessionDisplay {
                                model_badge: None,
                                detail_scroll: None,
                                height_limit: usize::MAX,
                                activity: None,
                                dimmed: false,
                                id: &row.id,
                                title: &title,
                                status: "Ready",
                                checked: "15:13:37",
                                detail: "",
                                settings: None,
                                selected: true,
                                focused: false,
                                editable: true,
                                expanded: false,
                                token_usage: None,
                            },
                            width as usize,
                            lang,
                            Style::default(),
                        )
                    })
                    .collect::<Vec<_>>();
                terminal
                    .draw(|frame| {
                        frame.render_widget(Table::new(display, [Constraint::Min(0)]), frame.area())
                    })
                    .unwrap();
                for (row, cells) in rows
                    .iter()
                    .zip(terminal.backend().buffer().content.chunks(width as usize))
                {
                    let text: String = cells.iter().map(|cell| cell.symbol()).collect();
                    let role = if row.id == "main" {
                        Text::MainSession
                    } else {
                        Text::SubSession
                    };
                    // 한글 두 칸 셀의 빈 보조 칸을 제거하고 배지와 갱신 열이 함께 보이는지 검사합니다.
                    let compact = text.replace(' ', "");
                    assert!(
                        compact.contains(&format!("[{}]", lang.text(role))),
                        "{width}: {text}"
                    );
                    assert!(text.ends_with("15:13:37 ▶"), "{width}: {text}");
                }
            }
        }
    }
}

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

/// 테스트 소켓만 열고 비차단 accept를 설정합니다. 실제 Codex 소켓은 사용하지 않습니다.
fn listener(path: &std::path::Path) -> UnixListener {
    let listener = UnixListener::bind(path).unwrap();
    listener.set_nonblocking(true).unwrap();
    listener
}
/// 제한 시간 동안 시험 연결을 기다린 뒤 WebSocket과 initialize/initialized를 처리합니다.
fn accept(listener: &UnixListener) -> MockSocket {
    let deadline = Instant::now() + WAIT;
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error)
                if error.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(10))
            }
            result => panic!("Mock accept failed or timed out: {result:?}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    stream.set_write_timeout(Some(WAIT)).unwrap();
    let mut ws = tungstenite::accept(stream).unwrap();
    let request = receive(&mut ws, "initialize");
    reply(&mut ws, &request, json!({"userAgent":"codex/0.167.1"}));
    receive(&mut ws, "initialized");
    ws
}
/// 모의 서버가 받은 메서드를 예상값과 비교해 뜻밖의 요청이 있으면 테스트를 실패시킵니다.
fn receive(ws: &mut MockSocket, method: &str) -> Value {
    let request: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
    assert_eq!(
        request["method"], method,
        "Unexpected/mutating method in read-only recovery test"
    );
    request
}
/// 요청 ID에 대응하는 JSON-RPC 성공 응답을 모의 소켓에 보냅니다.
fn reply(ws: &mut MockSocket, request: &Value, result: Value) {
    ws.send(Message::Text(
        json!({"id":request["id"],"result":result})
            .to_string()
            .into(),
    ))
    .unwrap();
}
/// Loaded 목록 조회를 받고 고정된 가짜 Thread ID 하나를 응답합니다.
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
        receive(&mut ws, "thread/loaded/list");
        ws.close(None).unwrap();
        drop(ws);
        let mut ws = accept(&listener); // Requires a fresh initialize/initialized.
        list(&mut ws);
        read(&mut ws, false);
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

/// 실제 터미널 대신 TestBackend 메모리 화면에 두 세션을 그립니다.
/// 상세 펼침과 포커스 배경을 검사한 뒤 화면 문자를 반환합니다.
fn render_sessions(expanded: bool, lang: Language, selected: usize) -> String {
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(80, 12)).unwrap();
    let row = |id, title, expanded| {
        session_row(
            SessionDisplay {
                model_badge: None,
                detail_scroll: None,
                height_limit: usize::MAX,
                activity: None,
                dimmed: false,
                id,
                title,
                status: "Working",
                checked: "15:13:37",
                detail: r"D:\example\long-project-path\nested-directory\workspace",
                settings: None,
                selected: true,
                focused: id == "mock-other-id" && selected == 1
                    || id == "mock-detail-id" && selected == 0,
                editable: true,
                expanded,
                token_usage: None,
            },
            80,
            lang,
            Style::default().fg(Color::Green),
        )
    };
    let mut state = TableState::default().with_selected(Some(selected));
    terminal
        .draw(|frame| {
            frame.render_stateful_widget(
                Table::new(
                    [
                        row("mock-detail-id", "한글 제목과 English title", expanded),
                        row("mock-other-id", "Second session", false),
                    ],
                    [Constraint::Min(0)],
                ),
                frame.area(),
                &mut state,
            );
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    // 상세가 여러 화면 줄을 차지해도 선택 인덱스는 계속 세션 한 개를 가리켜야 합니다.
    let highlighted_y = buffer
        .content
        .iter()
        .position(|cell| cell.bg == Color::DarkGray)
        .unwrap()
        / 80;
    assert_eq!(
        highlighted_y,
        if selected == 0 {
            0
        } else if expanded {
            4
        } else {
            1
        }
    );
    for (y, line) in buffer.content.chunks(80).enumerate() {
        let mut x = 0;
        while x < line.len() {
            assert_eq!(
                line[x].bg,
                if y == highlighted_y {
                    Color::DarkGray
                } else {
                    Color::Reset
                },
                "Only the focused summary line should be highlighted ({x}, {y})"
            );
            // 한글의 두 번째 칸은 ratatui의 빈 보조 셀이므로 실제 글자의 표시 폭만큼 건너뜁니다.
            x += Span::raw(line[x].symbol()).width().max(1);
        }
    }
    buffer
        .content
        .chunks(80)
        .map(|line| {
            let mut text = String::new();
            let mut column = 0;
            while column < line.len() {
                let symbol = line[column].symbol();
                text.push_str(symbol);
                // 두 칸짜리 글자의 보조 셀을 문자열에 다시 넣지 않도록 표시 폭만큼 이동합니다.
                column += Span::raw(symbol).width().max(1);
            }
            text
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
/// 한·영 화면에서 기본 상세 숨김·펼침·세션 단위 포커스 이동 결과를 검증합니다.
fn details_hidden_by_default_and_expand_beneath_session_in_both_languages() {
    for lang in [Language::Kor, Language::Eng] {
        let collapsed = render_sessions(false, lang, 0);
        assert!(collapsed.contains("▶"));
        assert!(collapsed.contains("한글 제목과 English title"));
        assert!(!collapsed.contains("mock-detail-id"));
        assert!(!collapsed.contains("D:\\example"));
        assert!(!collapsed.contains(lang.text(Text::ContextWindow)));
        let expanded = render_sessions(true, lang, 0);
        assert!(expanded.contains("▼"));
        assert!(expanded.contains(lang.text(Text::TokenNotReceived)));
        assert!(
            expanded
                .lines()
                .nth(1)
                .unwrap()
                .starts_with("      Thread ID: mock-detail-id")
        );
        assert!(
            expanded
                .lines()
                .nth(3)
                .unwrap()
                .starts_with(&format!("      {}: D:\\example", lang.text(Text::Detail)))
        );
        render_sessions(true, lang, 1);
        render_sessions(false, lang, 1);
    }
}

#[test]
/// 긴 한글/경로 상세가 폭 안에서 줄바꿈되고 들여쓰기 외의 내용은 손실되지 않는지 검증합니다.
fn wrapped_details_preserve_text_and_indent() {
    let original = "상세: D:\\긴경로\\example\\very-long-directory\\workspace";
    let lines = detail_lines(original, 32);
    assert!(lines.len() > 1);
    assert!(lines.iter().all(|line| line.width() <= 32));
    let restored: String = lines
        .iter()
        .map(|line| {
            let text = line
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>();
            assert!(text.starts_with("      "));
            text[6..].to_owned()
        })
        .collect();
    assert_eq!(restored, original);
}

/// 주간 한도 조회 테스트용 JSON을 사용률과 초기화 시각으로 만듭니다.
fn quota_fixture(used: i32, resets: i64) -> Value {
    json!({"rateLimits":{"primary":{"usedPercent":used,"windowDurationMins":10080,"resetsAt":resets}}})
}

#[test]
/// 한·영 주간 한도 표시에서 조회 전·실패·미제공·만료·오래된 값을 구분하는지 검증합니다.
fn weekly_display_handles_unavailable_missing_expired_and_stale_values_in_both_languages() {
    let now = DateTime::from_timestamp(1794990000, 0).unwrap();
    let good = RateLimitUpdate {
        result: Ok(serde_json::from_value(quota_fixture(9, 1794997718)).unwrap()),
        checked: now,
    };
    let failed = RateLimitUpdate {
        result: Err("unavailable".into()),
        checked: now,
    };
    let absent = RateLimitUpdate {
        result: Ok(serde_json::from_value(json!({"rateLimits":{}})).unwrap()),
        checked: now,
    };
    let expired = RateLimitUpdate {
        result: Ok(serde_json::from_value(quota_fixture(9, now.timestamp())).unwrap()),
        checked: now,
    };
    for lang in [Language::Kor, Language::Eng] {
        let text = weekly_lines(Some(&good), lang, now).join("\n");
        assert!(text.contains("91%"));
        assert!(text.contains("7:28 PM on 18 Nov"));
        assert!(weekly_lines(None, lang, now)[0].contains(lang.text(Text::Loading)));
        assert!(weekly_lines(Some(&failed), lang, now)[0].contains(lang.text(Text::Unavailable)));
        assert!(weekly_lines(Some(&absent), lang, now)[0].contains(lang.text(Text::NotProvided)));
        for (update, at) in [
            (&expired, now),
            (&good, now + chrono::Duration::seconds(91)),
        ] {
            let text = weekly_lines(Some(update), lang, at).join("\n");
            assert!(text.contains(lang.text(Text::Stale)));
            assert!(!text.contains("91%"));
        }
    }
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

#[test]
/// 한·영 상세에 한도·최근 요청 토큰·출처·시각을 표시하고 요약 막대를 중복하지 않는지 검증합니다.
fn received_context_displays_capacity_and_last_request_separately() {
    use crate::usage::{ThreadTokenUsage, TokenUsageBreakdown};
    let observation = TokenUsageObservation {
        usage: ThreadTokenUsage {
            model_context_window: Some(760000),
            last: TokenUsageBreakdown {
                input_tokens: 148944,
                output_tokens: 56,
                total_tokens: Some(149000),
            },
        },
        received: DateTime::from_timestamp(1794990000, 0).unwrap(),
        source: TokenUsageSource::Notification,
    };
    for source in [TokenUsageSource::Notification, TokenUsageSource::SessionLog] {
        let mut observation = observation.clone();
        observation.source = source;
        for lang in [Language::Kor, Language::Eng] {
            let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(100, 12)).unwrap();
            terminal
                .draw(|frame| {
                    let row = session_row(
                        SessionDisplay {
                            model_badge: None,
                            detail_scroll: None,
                            height_limit: usize::MAX,
                            activity: None,
                            dimmed: false,
                            id: "mock-context",
                            title: "Context test",
                            status: "Ready",
                            checked: "15:13:37",
                            detail: "D:\\example",
                            settings: None,
                            selected: true,
                            focused: false,
                            editable: true,
                            expanded: true,
                            token_usage: Some(&observation),
                        },
                        100,
                        lang,
                        Style::default(),
                    );
                    frame.render_widget(Table::new([row], [Constraint::Min(0)]), frame.area());
                })
                .unwrap();
            let text = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            for expected in [
                "760K",
                "148944",
                "56",
                "149000",
                "82% left (149K used / 760K)",
            ] {
                assert!(text.contains(expected));
            }
            let summary: String = terminal.backend().buffer().content[..100]
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(summary.contains("[██████░] 82%"));
            assert!(!summary.contains("left"));
            assert!(!summary.contains("used"));
            assert!(
                !terminal.backend().buffer().content[100..]
                    .iter()
                    .any(|cell| cell.symbol().contains('█') || cell.symbol().contains('░'))
            );
            assert!(!text.contains(lang.text(Text::TokenNotReceived)));
            if source == TokenUsageSource::SessionLog {
                assert!(
                    text.replace(' ', "")
                        .contains(&lang.text(Text::FromSessionLog).replace(' ', ""))
                );
                assert!(
                    text.replace(' ', "")
                        .contains(&lang.text(Text::Recorded).replace(' ', ""))
                );
            }
        }
    }
}

#[test]
/// 긴 주간 한도 이름과 초기화 시각이 줄바꿈 후에도 보존되는지 검증합니다.
fn quota_wrapping_preserves_long_bucket_labels_and_reset_times() {
    let now = DateTime::from_timestamp(1794990000, 0).unwrap();
    let update = RateLimitUpdate {
        result: Ok(
            serde_json::from_value(json!({"rateLimits":{},"rateLimitsByLimitId":{
                "model":{"limitName":"A model with a long quota label 한글 이름","secondary":{
                    "usedPercent":25,"windowDurationMins":10080,"resetsAt":1794997718
                }}
            }}))
            .unwrap(),
        ),
        checked: now,
    };
    for lang in [Language::Kor, Language::Eng] {
        let text = weekly_lines(Some(&update), lang, now).join("\n");
        let lines = wrapped_lines(&text, 78, 0);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|line| line.width() <= 78));
        let reconstructed: String = lines
            .into_iter()
            .map(|line| {
                line.spans
                    .into_iter()
                    .map(|span| span.content.into_owned())
                    .collect::<String>()
            })
            .collect();
        assert_eq!(reconstructed, text);
        assert!(reconstructed.ends_with("7:28 PM on 18 Nov)"));
    }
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
            assert_eq!(snapshot.source, TokenUsageSource::SessionLog);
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
/// 한·영 헤더의 제목 → Context → 갱신 순서를 검증합니다.
fn context_header_is_between_title_and_updated_in_both_languages() {
    for lang in [Language::Kor, Language::Eng] {
        let header = summary_line(
            Span::raw(format!("{} ", fit(lang.text(Text::Target), 4))),
            lang.text(Text::Status),
            Span::raw(format!(
                " {} ",
                fit(lang.text(Text::Title), 118 - 30 - context_column_width(118))
            )),
            Line::raw(fit("Context", context_column_width(118))),
            (lang.text(Text::Checked), " "),
            Style::default(),
        )
        .to_string();
        assert!(header.find(lang.text(Text::Title)).unwrap() < header.find("Context").unwrap());
        assert!(header.find("Context").unwrap() < header.find(lang.text(Text::Checked)).unwrap());
    }
}

#[test]
/// 여러 창 폭에서 한 줄 요약·7칸 Context·갱신 열 보존과 색/값 누락 처리를 검증합니다.
fn context_in_collapsed_rows_uses_seven_cells_and_keeps_updated_column() {
    use crate::usage::{ThreadTokenUsage, TokenUsageBreakdown};
    let mut observation = TokenUsageObservation {
        usage: ThreadTokenUsage {
            model_context_window: Some(760000),
            last: TokenUsageBreakdown {
                input_tokens: 305790,
                output_tokens: 83,
                total_tokens: Some(305873),
            },
        },
        received: Utc::now(),
        source: TokenUsageSource::SessionLog,
    };
    for lang in [Language::Kor, Language::Eng] {
        for width in [118, 100, 80, 60, 50, 32] {
            let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(width, 2)).unwrap();
            let row = session_row(
                SessionDisplay {
                    model_badge: None,
                    detail_scroll: None,
                    height_limit: usize::MAX,
                    activity: None,
                    dimmed: false,
                    id: "hidden-thread-id",
                    title: "길이가 긴 한글 제목은 세션 선택 목록의 가용 폭에 맞춰 말줄임 표시로 끝나고 컨텍스트와 갱신 시각은 원래 열에 표시됩니다",
                    status: "Ready",
                    checked: "15:13:37",
                    detail: "hidden-detail",
                    settings: None,
                    selected: true,
                    focused: false,
                    editable: true,
                    expanded: false,
                    token_usage: Some(&observation),
                },
                width as usize,
                lang,
                Style::default().fg(Color::Cyan),
            );
            terminal
                .draw(|frame| {
                    frame.render_widget(Table::new([row], [Constraint::Min(0)]), frame.area())
                })
                .unwrap();
            let cells = &terminal.backend().buffer().content[..width as usize];
            assert!(
                terminal.backend().buffer().content[width as usize..]
                    .iter()
                    .all(|cell| cell.symbol() == " ")
            );
            let text: String = cells.iter().map(|cell| cell.symbol()).collect();
            assert!(text.contains("[✓]"));
            assert!(!text.contains("[x]"));
            assert!(text.ends_with("15:13:37 ▶"), "width {width}: {text}");
            assert_eq!(text.contains('…'), width > 37, "width {width}: {text}");
            assert!(!text.contains("hidden-"));
            if width >= 60 {
                assert!(text.contains("[████░░░]"));
            }
            assert!(!text.contains("left"));
            assert!(!text.contains("used"));
            assert!(!text.contains("760K"));
            if width >= 50 {
                assert!(text.contains("61%"));
            }
        }
        assert!(lang.text(Text::SelectionGuide).contains("[✓]"));
        assert!(!lang.text(Text::SelectionGuide).contains("[x]"));
    }
    for (total, color) in [
        (305873, Color::Green),
        (600000, Color::Yellow),
        (700000, Color::Red),
    ] {
        observation.usage.last.total_tokens = Some(total);
        let line = context_summary(Some(&observation), 40);
        assert!(
            line.spans
                .iter()
                .any(|span| span.content.contains('█') && span.style.fg == Some(color))
        );
        assert_eq!(line.width(), 40);
    }
    assert_eq!(context_summary(None, 40).to_string().trim(), "—");
    observation.usage.last.total_tokens = None;
    assert_eq!(
        context_summary(Some(&observation), 40).to_string().trim(),
        "—"
    );
}

#[test]
/// 한·영 주간 문구와 10칸 막대의 0%/100% 경계를 검증합니다.
fn weekly_uses_ten_cells_and_requested_label_in_both_languages() {
    let now = DateTime::from_timestamp(1794990000, 0).unwrap();
    let update = RateLimitUpdate {
        result: Ok(serde_json::from_value(quota_fixture(11, 1794997718)).unwrap()),
        checked: now,
    };
    for lang in [Language::Kor, Language::Eng] {
        assert_eq!(
            compact_weekly_summary(Some(&update), lang, now, None),
            format!("{} 11/18 19:28 [█████████░] 89%", lang.text(Text::Weekly))
        );
        assert_eq!(
            weekly_lines(Some(&update), lang, now)[0],
            format!(
                "{} | codex: [█████████░] 89% left (resets 7:28 PM on 18 Nov)",
                lang.text(Text::Weekly)
            )
        );
    }
    assert_eq!(remaining_bar(0, 10), "[░░░░░░░░░░]");
    assert_eq!(remaining_bar(100, 10), "[██████████]");
}

#[test]
fn vertical_quota_renders_reset_and_remaining_on_separate_rows() {
    let now = DateTime::from_timestamp(1794990000, 0).unwrap();
    let update = RateLimitUpdate {
        result: Ok(serde_json::from_value(quota_fixture(0, 1794997718)).unwrap()),
        checked: now,
    };
    for (lang, width) in [
        (Language::Kor, 24),
        (Language::Kor, 32),
        (Language::Eng, 32),
    ] {
        let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(width, 5)).unwrap();
        let quota = vertical_quota_lines(Some(&update), lang, now, (width - 2) as usize, 2);
        assert_eq!(
            quota[0].to_string().trim_end(),
            format!("{} 11/18 19:28", lang.text(Text::Weekly))
        );
        terminal
            .draw(|frame| {
                frame.render_widget(
                    Table::new([Row::new(["Session"])], [Constraint::Min(0)])
                        .header(row_from_lines(quota))
                        .block(Block::default().borders(Borders::ALL)),
                    frame.area(),
                )
            })
            .unwrap();
        let cells = &terminal.backend().buffer().content;
        let rows: Vec<_> = cells
            .chunks_exact(width as usize)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect();
        assert!(rows[1].contains("11/18 19:28"));
        assert!(!rows[1].contains('%'));
        let indent = if width == 24 { 5 } else { 6 };
        assert!(rows[2].starts_with(&format!("│{}[██████████] 100%", " ".repeat(indent))));
        assert!(rows[3].starts_with("│Session"));
    }
}

#[test]
/// 포커스 배경에서도 모니터 체크는 회색이고 상태 색은 유지되며 잠금 안내가 있는지 검증합니다.
fn monitor_checkmarks_look_locked_even_on_the_focused_row() {
    for lang in [Language::Kor, Language::Eng] {
        for editable in [true, false] {
            let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(80, 3)).unwrap();
            let row = session_row(
                SessionDisplay {
                    model_badge: None,
                    detail_scroll: None,
                    height_limit: usize::MAX,
                    activity: None,
                    dimmed: false,
                    id: "mock",
                    title: "Title",
                    status: "Working",
                    checked: "12:00:00",
                    detail: "",
                    settings: None,
                    selected: true,
                    focused: true,
                    editable,
                    expanded: false,
                    token_usage: None,
                },
                78,
                lang,
                Style::default().fg(Color::Green),
            );
            terminal
                .draw(|frame| {
                    frame.render_stateful_widget(
                        Table::new([row], [Constraint::Min(0)]),
                        frame.area(),
                        &mut TableState::default().with_selected(Some(0)),
                    )
                })
                .unwrap();
            let cells = &terminal.backend().buffer().content;
            if editable {
                assert_eq!(cells[1].symbol(), "✓");
                assert_eq!(cells[1].fg, Color::Cyan);
            } else {
                assert_eq!(cells[0].symbol(), "●");
                assert_eq!(cells[0].fg, Color::Green);
                assert_eq!(cells[0].bg, Color::DarkGray);
            }
            assert_eq!(cells[5].fg, Color::Green);
        }
        assert!(lang.text(Text::SelectionLocked).contains("Space"));
        assert!(lang.text(Text::SelectionLocked).contains("f"));
        assert!(lang.text(Text::SelectionLocked).contains("Tab"));
        assert!(lang.text(Text::LockedTargets).contains("Tab"));
    }
}

#[test]
/// 한·영·화면 모드·창 폭 조합에서 OS 표기와 모드 배지·Tab 안내·줄바꿈을 검증합니다.
fn heading_keeps_os_and_mode_colors_visible_when_wrapped() {
    let os_prefix = format!("[{}] ", std::env::consts::OS);
    for lang in [Language::Kor, Language::Eng] {
        for monitor in [false, true] {
            for width in [118, 80, 40, 24] {
                let lines = heading_lines(lang, monitor, Range::All, 2, 1, true, width);
                assert_eq!(
                    lines[0].to_string().to_ascii_lowercase(),
                    format!("{os_prefix}codex session monitor")
                );
                assert!(lines[1..].iter().all(|line| line.width() <= width));
                let text: String = lines[1..].iter().map(Line::to_string).collect();
                assert!(text.contains(lang.text(if monitor {
                    Text::Monitor
                } else {
                    Text::Select
                })));
                assert!(!text.contains("Tab"));
                assert!(lang.text(Text::SelectionFooter).contains("Tab"));
                assert!(lang.text(Text::MonitorGuide).contains("Tab"));
                assert!(text.contains(lang.text(Text::Refreshing)));
                assert!(text.contains(lang.text(Text::Outside)));
                if width == 118 {
                    assert_eq!(lines.len(), 2);
                }
                let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(
                    width as u16,
                    lines.len() as u16 + 1,
                ))
                .unwrap();
                let mut display = lines;
                display.push(Line::raw("Weekly limit | codex: [█████████░] 89%"));
                terminal
                    .draw(|frame| frame.render_widget(Paragraph::new(display), frame.area()))
                    .unwrap();
                let cells = &terminal.backend().buffer().content;
                let displayed_title: String = cells[..width].iter().map(|c| c.symbol()).collect();
                assert!(displayed_title.to_ascii_lowercase().starts_with(&os_prefix));
                assert!(cells.iter().any(|cell| cell.bg
                    == if monitor { Color::Green } else { Color::Cyan }
                    && cell.fg == Color::Black));
                assert_eq!(cells[cells.len() - width].symbol(), "W");
            }
        }
    }
}

/// 두 창 폭에서 긴 한글 대화의 막대·끝 위치와 짧은 내용으로 바뀐 뒤의 스크롤 제한을 검증합니다.
/// 실제 resize 이벤트나 API의 여러 이력 페이지를 이동하는 시험은 아닙니다.
#[test]
fn conversation_scrollbar_tracks_wrapped_content_and_clamps_end() {
    for width in [32, 80] {
        let body = (0..100)
            .map(|i| format!("{i}: 한글 대화의 긴 문장을 줄바꿈하여 보여 줍니다.\n"))
            .collect::<String>()
            + "END";
        let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(width, 12)).unwrap();
        let mut scroll = 0;
        terminal
            .draw(|f| render_conversation(f, &body, "Conversation", &mut scroll))
            .unwrap();
        let top = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .position(|c| c.symbol() == "█")
            .unwrap();
        // 일부러 지나치게 큰 위치를 전달해 렌더러가 이 본문의 마지막 화면으로 제한하는지 확인합니다.
        scroll = u16::MAX;
        terminal
            .draw(|f| render_conversation(f, &body, "Conversation", &mut scroll))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let bottom = buffer
            .content
            .iter()
            .rposition(|c| c.symbol() == "█")
            .unwrap();
        let text: String = buffer.content.iter().map(|c| c.symbol()).collect();
        assert!(bottom > top);
        assert!(text.contains("END"));
        assert!(text.contains("100%"));
        assert!(scroll < u16::MAX);
        terminal
            .draw(|f| render_conversation(f, "short", "Conversation", &mut scroll))
            .unwrap();
        assert_eq!(scroll, 0);
        assert!(
            !terminal
                .backend()
                .buffer()
                .content
                .iter()
                .any(|c| c.symbol() == "█")
        );
    }
}

/// 설정을 상세 다음 줄에 표시하고 좁은 창에서도 Effort 값에만 지정 색상이 남는지 검증합니다.
/// 모든 색상은 모의 메타데이터로 검사하며 실제 서버가 해당 모델/단계를 지원한다는 뜻은 아닙니다.
#[test]
fn settings_start_on_a_new_line_and_preserve_effort_colors_when_wrapped() {
    for lang in [Language::Kor, Language::Eng] {
        for (effort, color) in [
            ("low", Color::White),
            ("medium", Color::Green),
            ("high", Color::Yellow),
            ("xhigh", Color::Rgb(255, 165, 0)),
            ("max", Color::Rgb(255, 95, 0)),
            ("ultra", Color::LightMagenta),
            ("persistent", Color::Rgb(45, 212, 191)),
        ] {
            let thread: Thread = serde_json::from_value(json!({
                "id": "mock-settings", "createdAt": 0, "status": {"type": "notLoaded"},
                "model": "gpt-6.3-astra", "reasoningEffort": effort,
            }))
            .unwrap();
            for width in [118, 40, 32] {
                let mut terminal =
                    Terminal::new(ratatui::backend::TestBackend::new(width, 30)).unwrap();
                let detail = if lang == Language::Kor {
                    r"D:\work | 세션 설정 (요청별 실행 정보 아님)"
                } else {
                    r"D:\work | Session settings (not per-request telemetry)"
                };
                let row = session_row(
                    SessionDisplay {
                        model_badge: None,
                        detail_scroll: None,
                        height_limit: usize::MAX,
                        activity: None,
                        dimmed: false,
                        id: &thread.id,
                        title: "Settings test",
                        status: "Inactive",
                        checked: "12:00:00",
                        detail,
                        settings: Some(session_settings(Some(&thread), true, lang)),
                        selected: false,
                        focused: true,
                        editable: true,
                        expanded: true,
                        token_usage: None,
                    },
                    width as usize,
                    lang,
                    Style::default(),
                );
                terminal
                    .draw(|frame| {
                        frame.render_widget(Table::new([row], [Constraint::Min(0)]), frame.area());
                    })
                    .unwrap();
                let buffer = terminal.backend().buffer();
                let rendered: Vec<String> = buffer
                    .content
                    .chunks(width as usize)
                    .map(|cells| {
                        let mut text = String::new();
                        let mut x = 0;
                        while x < cells.len() {
                            // 한글의 보조 셀을 건너뛰어 실제로 보이는 문자열 순서로 복원합니다.
                            text.push_str(cells[x].symbol());
                            x += Span::raw(cells[x].symbol()).width().max(1);
                        }
                        text
                    })
                    .collect();
                let model_y = rendered
                    .iter()
                    .position(|line| line.contains("Model:"))
                    .unwrap();
                assert!(model_y > 0);
                assert!(
                    rendered[..model_y]
                        .iter()
                        .any(|line| line.contains("D:\\work"))
                );
                assert!(rendered[model_y - 1].trim_end().ends_with(')'));
                assert!(rendered[model_y].starts_with("      Model: gpt-6.3-astra"));
                let settings_text: String = rendered[model_y..]
                    .iter()
                    .flat_map(|line| line.split_whitespace())
                    .collect();
                let suffix = if lang == Language::Kor {
                    "(최근 저장 설정)"
                } else {
                    "(persisted settings)"
                };
                let expected = format!("Model: gpt-6.3-astra / Effort: {effort} {suffix}");
                assert_eq!(
                    settings_text,
                    expected.split_whitespace().collect::<String>(),
                    "{lang:?} width={width}: wrapped settings text"
                );
                let colored: String = buffer.content[model_y * width as usize..]
                    .iter()
                    .filter(|cell| cell.fg == color)
                    .map(|cell| cell.symbol())
                    .collect();
                // 색이 있는 셀을 합친 값이 정확히 effort이면 Model/설명 문구로 색이 번지지 않은 것입니다.
                assert_eq!(
                    colored, effort,
                    "{lang:?} width={width}: only the effort value is colored"
                );
            }
        }
    }
}

/// 실패·지연은 이전 설정을 숨기고, 누락·새로운 effort 값은 색상을 추정하지 않습니다.
#[test]
fn settings_hide_unavailable_values_and_keep_unknown_effort_neutral() {
    let mut thread: Thread = serde_json::from_value(json!({
        "id": "mock-settings", "createdAt": 0, "status": {"type": "idle"},
        "model": "gpt-6.1-sol", "reasoningEffort": "future-level",
    }))
    .unwrap();
    for lang in [Language::Kor, Language::Eng] {
        let unavailable = session_settings(Some(&thread), false, lang);
        assert!(!unavailable.to_string().contains("gpt-6.1-sol"));
        assert!(!unavailable.to_string().contains("future-level"));
        assert_eq!(
            session_settings(None, true, lang).to_string(),
            lang.text(Text::NotProvided)
        );
        let settings = session_settings(Some(&thread), true, lang);
        assert!(settings.to_string().contains("future-level"));
        assert!(settings.spans.iter().all(|span| span.style.fg.is_none()));
    }
    thread.reasoning_effort = None;
    assert!(
        session_settings(Some(&thread), true, Language::Kor)
            .to_string()
            .ends_with("Effort: 미제공")
    );
}

#[test]
fn missing_parent_title_is_subdued_without_hiding_status_or_selection() {
    for focused in [false, true] {
        let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(100, 1)).unwrap();
        let row = session_row(
            SessionDisplay {
                model_badge: None,
                detail_scroll: None,
                height_limit: usize::MAX,
                activity: None,
                id: "child",
                title: "[Sub] Child",
                dimmed: true,
                status: "Ready",
                checked: "15:21:52",
                detail: "",
                settings: None,
                selected: true,
                focused,
                editable: true,
                expanded: false,
                token_usage: None,
            },
            100,
            Language::Eng,
            Style::default().fg(Color::Cyan),
        );
        terminal
            .draw(|frame| {
                frame.render_widget(Table::new([row], [Constraint::Min(0)]), frame.area());
            })
            .unwrap();
        let cells = &terminal.backend().buffer().content;
        let title = cells.iter().find(|c| c.symbol() == "S").unwrap();
        assert_eq!(
            title.fg,
            if focused {
                Color::Gray
            } else {
                Color::DarkGray
            }
        );
        assert_eq!(
            cells.iter().find(|c| c.symbol() == "R").unwrap().fg,
            Color::Cyan
        );
        assert_eq!(
            cells.iter().find(|c| c.symbol() == "✓").unwrap().fg,
            Color::Cyan
        );
    }
}

#[test]
fn activity_rows_keep_summary_columns_and_expand_all_details() {
    for lang in [Language::Kor, Language::Eng] {
        for width in [60, 80, 120] {
            for expanded in [false, true] {
                let info =
                    crate::activity::View {
                        confirmed: true,
                        summaries: vec![
                        (
                            "승인 대기: 요청 내용은 CLI에서 확인 / Approval requested".into(),
                            true,
                        ),
                        (
                            "질문 대기 중 (2개): 어느 방향으로 진행할까요? / Waiting for answer"
                                .into(),
                            true,
                        ),
                        ("도구 실행 1: functions/exec / Tool running".into(), false),
                        ("목표 상태: 진행 중 · goal-objective-unique / Goal status".into(), false),
                    ],
                        details: vec!["question-body-unique".into(), "source-unique".into()],
                    };
                let mut terminal =
                    Terminal::new(ratatui::backend::TestBackend::new(width, 24)).unwrap();
                let row = session_row(
                    SessionDisplay {
                        model_badge: None,
                        detail_scroll: None,
                        height_limit: usize::MAX,
                        id: "test-id",
                        title: "Title",
                        dimmed: false,
                        activity: Some(&info),
                        status: "Needs input",
                        checked: "15:21:52",
                        detail: "detail",
                        settings: None,
                        selected: true,
                        focused: true,
                        editable: true,
                        expanded,
                        token_usage: None,
                    },
                    width as usize,
                    lang,
                    Style::default().fg(Color::Yellow),
                );
                terminal
                    .draw(|frame| {
                        frame.render_widget(Table::new([row], [Constraint::Min(0)]), frame.area())
                    })
                    .unwrap();
                let buf = terminal.backend().buffer();
                let first: String = buf.content[..width as usize]
                    .iter()
                    .map(|c| c.symbol())
                    .collect();
                assert!(first.contains("Needs input"));
                assert!(first.contains("15:21:52"));
                let all: String = buf.content.iter().map(|c| c.symbol()).collect();
                assert!(all.contains("승"));
                assert_eq!(all.contains("question-body-unique"), expanded);
                assert_eq!(all.contains("source-unique"), expanded);
                assert_eq!(all.contains("goal-objective-unique"), expanded);
                assert_eq!(buf[(3, 1)].fg, Color::Yellow);
            }
        }
    }
}

#[test]
fn oversized_details_scroll_in_small_table_without_hiding_summary() {
    let scroll = std::cell::Cell::new(0usize);
    let info = crate::activity::View {
        confirmed: false,
        summaries: vec![],
        details: (0..40).map(|i| format!("detail-{i:02}")).collect(),
    };
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(60, 8)).unwrap();
    for offset in [0, 20, 1000] {
        scroll.set(offset);
        let row = session_row(
            SessionDisplay {
                model_badge: None,
                id: "t",
                title: "Visible",
                dimmed: false,
                activity: Some(&info),
                detail_scroll: Some(&scroll),
                height_limit: 8,
                status: "Working",
                checked: "12:34:56",
                detail: "",
                settings: None,
                selected: false,
                focused: true,
                editable: true,
                expanded: true,
                token_usage: None,
            },
            60,
            Language::Eng,
            Style::default(),
        );
        terminal
            .draw(|f| f.render_widget(Table::new([row], [Constraint::Min(0)]), f.area()))
            .unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.starts_with("[ ]"));
        assert!(text.contains("Visible"));
        assert!(text.contains("PgUp/PgDn"));
        if offset == 20 {
            assert!(text.contains("detail-20"));
        }
        assert!(scroll.get() < 1000);
    }
}

/// Use the production row renderer in a bordered table with a header and another session.
/// This catches rail placement errors caused by table scrolling, not just scrollbar math.
fn draw_detail_table(
    terminal: &mut Terminal<ratatui::backend::TestBackend>,
    lang: Language,
    info: &crate::activity::View,
    scroll: &std::cell::Cell<usize>,
) {
    let mut state = TableState::default().with_selected(Some(1));
    terminal
        .draw(|frame| {
            let area = frame.area();
            let row = session_row(
                SessionDisplay {
                    id: "detail-scroll-test",
                    title: "Details",
                    model_badge: None,
                    activity: Some(info),
                    detail_scroll: Some(scroll),
                    height_limit: area.height.saturating_sub(3) as usize,
                    dimmed: false,
                    status: "Ready",
                    checked: "12:34:56",
                    detail: "tail-marker",
                    settings: Some(Line::from(Span::styled(
                        "Effort: xhigh",
                        Style::default().fg(Color::Rgb(255, 165, 0)),
                    ))),
                    selected: true,
                    focused: true,
                    editable: true,
                    expanded: true,
                    token_usage: None,
                },
                area.width.saturating_sub(2) as usize,
                lang,
                Style::default(),
            );
            frame.render_stateful_widget(
                Table::new([Row::new(["other-session"]), row], [Constraint::Min(0)])
                    .header(Row::new(["Header"]))
                    .block(Block::default().borders(Borders::ALL)),
                area,
                &mut state,
            );
        })
        .unwrap();
}

#[test]
fn detail_scrollbar_tracks_wrapped_lines_and_shows_all_after_resize() {
    for lang in [Language::Kor, Language::Eng] {
        for width in [32, 60, 80, 118] {
            let info = crate::activity::View {
                confirmed: false,
                summaries: vec![],
                details: (0..40)
                    .map(|i| format!("detail-{i:02} 한글 줄바꿈 확인"))
                    .collect(),
            };
            let scroll = std::cell::Cell::new(0);
            let mut terminal =
                Terminal::new(ratatui::backend::TestBackend::new(width, 12)).unwrap();
            let mut thumb_positions = Vec::new();
            for offset in [0, 20, 10000] {
                scroll.set(offset);
                draw_detail_table(&mut terminal, lang, &info, &scroll);
                let buf = terminal.backend().buffer();
                let text: String = buf.content.iter().map(|cell| cell.symbol()).collect();
                assert!(text.contains("12:34:56"));
                assert!(text.contains("PgUp/PgDn"));
                assert!(text.contains(if offset == 10000 {
                    "100%"
                } else if offset == 0 {
                    "0%"
                } else {
                    "%"
                }));
                assert!(scroll.get() < 10000);
                let rail_x = width - 2;
                let thumb = (0..12).find(|y| buf[(rail_x, *y)].symbol() == "█").unwrap();
                thumb_positions.push(thumb);
                assert_eq!(buf[(rail_x, thumb)].fg, Color::Cyan);
                // Timestamp/summary width is unaffected; the rail never extends into the frame.
                assert_ne!(buf[(rail_x + 1, thumb)].symbol(), "█");
                assert_eq!(buf[(rail_x, thumb)].bg, Color::Reset);
                if offset == 10000 {
                    assert!(text.contains("tail-marker"));
                }
            }
            assert!(thumb_positions[0] < thumb_positions[1]);
            assert!(thumb_positions[1] <= thumb_positions[2]);

            terminal.backend_mut().resize(118, 100);
            terminal.autoresize().unwrap();
            draw_detail_table(&mut terminal, lang, &info, &scroll);
            assert_eq!(scroll.get(), 0);
            let buf = terminal.backend().buffer();
            let text: String = buf.content.iter().map(|cell| cell.symbol()).collect();
            let compact: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
            assert!(compact.contains(&lang.text(Text::AllDetails).replace(' ', "")));
            assert!(text.contains("detail-00"));
            assert!(text.contains("detail-39"));
            assert!(!text.contains("PgUp/PgDn"));
            assert!(
                buf.content
                    .iter()
                    .any(|cell| cell.symbol() == "x" && cell.fg == Color::Rgb(255, 165, 0))
            );
            let rail: Vec<_> = (2..99)
                .map(|y| &buf[(116, y)])
                .filter(|cell| cell.fg == Color::Cyan && cell.symbol() == "█")
                .collect();
            assert!(rail.len() > 40);
        }
    }
}

#[test]
fn detail_scrollbar_handles_short_and_tiny_viewports_without_hiding_summary() {
    for height in [1, 2, 3, 4, 10] {
        let scroll = std::cell::Cell::new(1000);
        let lines = vec![Line::raw("Summary"), Line::raw("One"), Line::raw("Two")];
        let visible = detail_viewport(lines, 60, height, Some(&scroll), Language::Eng);
        assert!(visible.len() <= height);
        assert_eq!(visible[0].to_string(), "Summary");
        if height >= 4 {
            assert_eq!(scroll.get(), 0);
            assert!(
                visible
                    .last()
                    .unwrap()
                    .to_string()
                    .contains("All shown · 2/2 · 100%")
            );
            assert_eq!(visible[1].spans.last().unwrap().content, "█");
            assert_eq!(visible[2].spans.last().unwrap().content, "█");
        } else if height == 2 {
            assert!(visible[1].to_string().contains("increase terminal height"));
        }
    }
}

#[test]
fn model_family_badge_uses_aligned_names_and_effort_colors() {
    for (model, effort, name, color) in [
        ("gpt-6.1-sol", "medium", "Sol", Color::Green),
        ("gpt-6-astra", "ultra", "Astra", Color::LightMagenta),
        ("gpt-6.2-sol", "medium", "Sol", Color::Green),
        ("gpt-6.2-astra", "ultra", "Astra", Color::LightMagenta),
        (
            "gpt-6.3-astra",
            "persistent",
            "Astra",
            Color::Rgb(45, 212, 191),
        ),
    ] {
        let thread:Thread=serde_json::from_value(json!({"id":"t","createdAt":0,"status":{"type":"idle"},"model":model,"reasoningEffort":effort})).unwrap();
        let badge = model_badge(Some(&thread), true);
        assert_eq!(badge.width(), 8);
        assert!(badge.to_string().starts_with(name));
        assert_eq!(badge.spans[1].style.fg, Some(color));
        for (width, editable) in [
            (60, true),
            (80, true),
            (120, true),
            (59, false),
            (80, false),
        ] {
            let mut terminal =
                Terminal::new(ratatui::backend::TestBackend::new(width as u16, 1)).unwrap();
            let row = session_row(
                SessionDisplay {
                    id: "t",
                    title: "Title 모델 표시 공간을 남긴 뒤 제목이 길면 말줄임 문자를 붙이고 Context와 갱신 시각은 제자리에 보존합니다",
                    model_badge: Some(badge.clone()),
                    activity: None,
                    detail_scroll: None,
                    height_limit: 1,
                    dimmed: false,
                    status: "Ready",
                    checked: "16:57:17",
                    detail: "",
                    settings: None,
                    selected: false,
                    focused: true,
                    editable,
                    expanded: false,
                    token_usage: None,
                },
                width,
                Language::Kor,
                Style::default(),
            );
            terminal
                .draw(|f| f.render_widget(Table::new([row], [Constraint::Min(0)]), f.area()))
                .unwrap();
            let cells = &terminal.backend().buffer().content;
            let text: String = cells.iter().map(|c| c.symbol()).collect();
            assert!(text.contains("Title"));
            assert!(text.contains('…'));
            assert!(text.contains("16:57:17"));
            if !editable || width >= 80 {
                assert!(text.contains(name));
                assert_eq!(cells.iter().find(|c| c.symbol() == "●").unwrap().fg, color);
            }
            if !editable {
                assert!(text.find(name).unwrap() < text.find("Title").unwrap());
                assert!(text.ends_with("16:57:17▶"));
            }
        }

        let detail = session_settings(Some(&thread), true, Language::Kor).to_string();
        assert!(detail.contains(model));
        assert!(detail.contains(effort));
    }
    assert_eq!(model_badge(None, false).spans[1].content, "?");
    assert_eq!(model_badge(None, true).spans[1].content, "—");
}

#[test]
fn help_consumes_keys_and_closes_before_underlying_view() {
    let mut help = None;
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    assert!(!handle_help_key(key(KeyCode::Down), &mut help, 10));
    assert!(handle_help_key(key(KeyCode::Char('?')), &mut help, 10));
    assert_eq!(help, Some(0));
    assert!(handle_help_key(key(KeyCode::PageDown), &mut help, 10));
    assert_eq!(help, Some(10));
    for code in [KeyCode::Char(' '), KeyCode::Tab, KeyCode::Char('r')] {
        assert!(handle_help_key(key(code), &mut help, 10));
        assert_eq!(help, Some(10));
    }
    assert!(!handle_help_key(
        KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
        &mut help,
        10
    ));
    for close in [
        KeyCode::Esc,
        KeyCode::Char('q'),
        KeyCode::Char('ㅂ'),
        KeyCode::Char('?'),
    ] {
        help = Some(10);
        assert!(handle_help_key(key(close), &mut help, 10));
        assert_eq!(help, None);
    }
}

#[test]
fn refreshed_rows_keep_enter_target_by_id_instead_of_row_number() {
    let threads = BTreeMap::new();
    let collapsed = HashSet::new();
    let rows = |ids: &[&str]| {
        crate::tree::display_rows(
            &ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>(),
            &threads,
            &collapsed,
            false,
        )
    };
    let mut state = TableState::default().with_selected(Some(0));
    let mut anchor = None;
    restore_session_focus(&mut state, &mut anchor, &rows(&["existing"]), &threads);
    let expanded = anchor.clone();
    let refreshed = rows(&["new", "existing"]);
    restore_session_focus(&mut state, &mut anchor, &refreshed, &threads);
    assert_eq!(state.selected(), Some(1));
    assert_eq!(
        Some(&refreshed[state.selected().unwrap()].id),
        expanded.as_ref()
    );
    // Enter still closes the same session; a subsequent refresh cannot redirect a reopen.
    restore_session_focus(
        &mut state,
        &mut anchor,
        &rows(&["existing", "new"]),
        &threads,
    );
    assert_eq!(state.selected(), Some(0));
    assert_eq!(anchor.as_deref(), Some("existing"));
    restore_session_focus(&mut state, &mut anchor, &[], &threads);
    assert_eq!(state.selected(), None);
    assert_eq!(anchor, None);
    restore_session_focus(&mut state, &mut anchor, &rows(&["new"]), &threads);
    assert_eq!(state.selected(), Some(0));
}

#[test]
fn long_details_open_for_first_and_last_session_with_persistent_table_offset() {
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(80, 12)).unwrap();
    let scroll = std::cell::Cell::new(0);
    let info = crate::activity::View {
        confirmed: false,
        summaries: vec![],
        details: (0..30).map(|i| format!("detail-{i}")).collect(),
    };
    let mut state = TableState::default().with_selected(Some(0));
    for expanded in [Some(0), Some(1), None, Some(0), None] {
        let selected = expanded.unwrap_or(1);
        state.select(Some(selected));
        terminal
            .draw(|frame| {
                let mut heights = Vec::new();
                let rows: Vec<_> = ["first-session", "last-session"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, id)| {
                        let lines = session_row_lines(
                            SessionDisplay {
                                id,
                                title: id,
                                model_badge: None,
                                activity: Some(&info),
                                detail_scroll: (Some(i) == expanded).then_some(&scroll),
                                height_limit: detail_height_budget(9, 2),
                                dimmed: false,
                                status: "Ready",
                                checked: "12:34:56",
                                detail: "",
                                settings: None,
                                selected: false,
                                focused: i == selected,
                                editable: true,
                                expanded: Some(i) == expanded,
                                token_usage: None,
                            },
                            78,
                            Language::Eng,
                            Style::default(),
                        );
                        heights.push(lines.len());
                        row_from_lines(lines)
                    })
                    .collect();
                backfill_table_offset(&mut state, &heights, 9);
                frame.render_stateful_widget(
                    Table::new(rows, [Constraint::Min(0)])
                        .header(Row::new(["Header"]))
                        .block(Block::default().borders(Borders::ALL)),
                    frame.area(),
                    &mut state,
                );
            })
            .unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains(if selected == 0 {
            "first-session"
        } else {
            "last-session"
        }));
        assert!(text.contains("first-session"));
        assert!(text.contains("last-session"));
        assert_eq!(text.contains("detail-0"), expanded.is_some());
        assert_eq!(text.contains("PgUp/PgDn"), expanded.is_some());
        assert_eq!(text.contains("▼"), expanded.is_some());
    }
}

#[test]
fn collapsed_rows_backfill_the_list_instead_of_looking_missing() {
    let mut state = TableState::default().with_selected(Some(1));
    *state.offset_mut() = 1;
    backfill_table_offset(&mut state, &[2, 2], 12);
    assert_eq!(state.offset(), 0);
    assert_eq!(state.selected(), Some(1));
    // Many rows: fill only spare space, keeping the focused row visible.
    *state.offset_mut() = 18;
    state.select(Some(19));
    backfill_table_offset(&mut state, &[2; 20], 12);
    assert_eq!(state.offset(), 14);
    assert_eq!(visible_session_count(&[2; 20], state.offset(), 12), 6);
    // A taller row or a smaller terminal may need Ratatui to move forward instead.
    *state.offset_mut() = 0;
    state.select(Some(1));
    backfill_table_offset(&mut state, &[9, 2], 6);
    assert_eq!(state.offset(), 0);
}

#[test]
fn help_pages_use_viewport_size_and_home_end_stay_in_help() {
    for page in [1, 7, 20, 60] {
        let mut help = Some(0);
        assert!(handle_help_key(
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
            &mut help,
            page
        ));
        assert_eq!(help, Some(page as u16));
        assert!(handle_help_key(
            KeyEvent::new(KeyCode::End, KeyModifiers::NONE),
            &mut help,
            page
        ));
        assert_eq!(help, Some(u16::MAX));
        assert!(handle_help_key(
            KeyEvent::new(KeyCode::Home, KeyModifiers::NONE),
            &mut help,
            page
        ));
        assert_eq!(help, Some(0));
    }
}

#[test]
fn detail_context_budget_keeps_neighbors_visible_across_widths_and_heights() {
    let info = crate::activity::View {
        confirmed: false,
        summaries: vec![("activity".into(), false)],
        details: (0..50)
            .map(|i| format!("line-{i} 한글과 English의 긴 상세 내용"))
            .collect(),
    };
    for lang in [Language::Kor, Language::Eng] {
        for width in [32, 60, 80, 132] {
            for height in [10, 12, 20, 24, 40] {
                let mut terminal =
                    Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
                let mut state = TableState::default();
                let scroll = std::cell::Cell::new(0);
                for expanded in [Some(0), Some(1), None] {
                    state.select(Some(expanded.unwrap_or(1)));
                    let available = height.saturating_sub(3) as usize;
                    terminal
                        .draw(|frame| {
                            let mut heights = Vec::new();
                            let rows: Vec<_> = ["FIRST", "LAST"]
                                .into_iter()
                                .enumerate()
                                .map(|(index, id)| {
                                    let lines = session_row_lines(
                                        SessionDisplay {
                                            id,
                                            title: id,
                                            model_badge: None,
                                            activity: Some(&info),
                                            detail_scroll: (expanded == Some(index))
                                                .then_some(&scroll),
                                            height_limit: detail_height_budget(available, 2),
                                            dimmed: false,
                                            status: "Ready",
                                            checked: "12:34:56",
                                            detail: "tail",
                                            settings: None,
                                            selected: false,
                                            focused: state.selected() == Some(index),
                                            editable: true,
                                            expanded: expanded == Some(index),
                                            token_usage: None,
                                        },
                                        width.saturating_sub(2) as usize,
                                        lang,
                                        Style::default(),
                                    );
                                    heights.push(lines.len());
                                    row_from_lines(lines)
                                })
                                .collect();
                            backfill_table_offset(&mut state, &heights, available);
                            frame.render_stateful_widget(
                                Table::new(rows, [Constraint::Min(0)])
                                    .header(Row::new(["Header"]))
                                    .block(Block::default().borders(Borders::ALL)),
                                frame.area(),
                                &mut state,
                            );
                        })
                        .unwrap();
                    let text: String = terminal
                        .backend()
                        .buffer()
                        .content
                        .iter()
                        .map(|cell| cell.symbol())
                        .collect();
                    // Very narrow screens reserve the title width for status/context/time.
                    assert_eq!(
                        text.matches("12:34:56").count(),
                        2,
                        "{width}x{height}, {expanded:?}"
                    );
                    if width >= 60 {
                        assert!(text.contains("FIRST"), "{width}x{height}, {expanded:?}");
                        assert!(text.contains("LAST"), "{width}x{height}, {expanded:?}");
                    }
                    assert_eq!(state.offset(), 0);
                }
            }
        }
    }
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

#[test]
fn mini_summary_preserves_status_and_adapts_columns() {
    for width in [32, 41, 42, 49, 50, 58, 59, 60, 80, 118] {
        for lang in [Language::Kor, Language::Eng] {
            let header = mini_summary_header(lang, width).to_string();
            assert_eq!(Span::raw(&header).width(), width);
            assert!(header.contains("Context"));
            assert_eq!(header.contains(lang.text(Text::Model)), width >= 59);
            assert_eq!(header.contains(lang.text(Text::Title)), width >= 50);
            assert_eq!(
                header
                    .split_once(lang.text(Text::Checked))
                    .map(|(before, _)| Span::raw(before).width()),
                (width >= 42).then_some(width - 9)
            );
        }
        for (status, icon) in [
            ("Working", "●"),
            ("Ready", "✓"),
            ("Needs input", "?"),
            ("Error", "×"),
            ("Inactive", "○"),
            ("Unavailable", "!"),
            ("Stale", "~"),
        ] {
            let line = mini_summary_line(
                status,
                Line::raw(fit("[█████░░] 72%", mini_context_width(width))),
                Some(Line::raw("Astra ● ")),
                Span::raw("한글 제목이 길어지는 미니 모니터링 검증용 세션입니다"),
                ("12:34:56", "▶"),
                width,
                Style::default(),
            );
            assert_eq!(line.width(), width);
            let text = line.to_string();
            assert!(text.starts_with(icon));
            assert!(text.contains(status));
            assert!(text.contains("[█████░░]"));
            assert_eq!(text.ends_with("12:34:56▶"), width >= 42);
            assert!(text.ends_with('▶'));
            assert!(text.contains("72%"));
            assert_eq!(text.contains("Astra ●"), width >= 59);
            assert_eq!(
                text.split_once("한글")
                    .map(|(before, _)| Span::raw(before).width()),
                if width >= 59 {
                    Some(41)
                } else if width >= 50 {
                    Some(32)
                } else {
                    None
                }
            );
            if (50..=60).contains(&width) {
                assert!(text.contains('…'));
            }
        }
    }
}

#[test]
fn vertical_rows_fit_narrow_terminals() {
    let thread: Thread = serde_json::from_value(json!({
        "id": "vertical-settings", "createdAt": 0, "status": {"type": "idle"},
        "model": "gpt-6.3-astra", "reasoningEffort": "persistent",
    }))
    .unwrap();
    let usage = TokenUsageObservation {
        usage: crate::usage::ThreadTokenUsage {
            model_context_window: Some(112_000),
            last: crate::usage::TokenUsageBreakdown {
                input_tokens: 32_000,
                output_tokens: 1_000,
                total_tokens: Some(33_000),
            },
        },
        received: Utc::now(),
        source: TokenUsageSource::Notification,
    };
    let emoji = "👩‍💻";
    let title = format!("한{emoji} 길게 표시되는 세션 제목 모니터링 검증용");
    assert_eq!(
        vertical_title(&title, 6, false, Style::default()).to_string(),
        "한…  ▶"
    );
    for width in [0, 1, 2, 8, 20, 29, 30, 42] {
        let heading = vertical_title(&title, width, true, Style::default());
        let status = vertical_status("Needs input", "12:34:56", width, Style::default());
        let settings = vertical_settings(Some(&thread), width);
        let context = vertical_context(Some(&usage), width);
        assert_eq!(heading.width(), width);
        assert_eq!(status.width(), width);
        assert!(settings.width() <= width);
        assert_eq!(context.width(), width);
        let context = context.to_string();
        assert_eq!(context.contains("79%"), width >= 3);
        assert_eq!(context.contains("[██████░]"), width >= 13);
        let status = status.to_string();
        assert_eq!(status.contains("12:34:56"), width >= 24);
        if width >= 20 {
            assert!(status.starts_with("? Needs input"));
            assert!(heading.to_string().contains(emoji));
            assert!(heading.to_string().ends_with(" ▼"));
            let effort = settings.spans.last().unwrap();
            assert_eq!(
                effort.content,
                if width == 20 {
                    "persist…"
                } else {
                    "persistent"
                }
            );
            assert_eq!(effort.style.fg, Some(Color::Rgb(45, 212, 191)));
        }
        if width >= 42 {
            assert_eq!(
                settings.to_string(),
                "Model: gpt-6.3-astra  Effort: persistent"
            );
        }
    }
}

#[test]
fn mini_rows_hide_activity_until_expanded() {
    for lang in [Language::Kor, Language::Eng] {
        for expanded in [false, true] {
            let activity = crate::activity::View {
                summaries: vec![("activity preview".into(), true)],
                details: vec!["activity detail".into()],
                ..Default::default()
            };
            let checked = if expanded {
                "12:34:56▼"
            } else {
                "12:34:56▶"
            };
            let lines = session_row_lines(
                SessionDisplay {
                    id: "mini-id",
                    title: "Title",
                    status: "Working",
                    checked: "12:34:56",
                    detail: "detail body",
                    settings: None,
                    model_badge: Some(model_badge(None, !expanded)),
                    activity: Some(&activity),
                    detail_scroll: None,
                    height_limit: usize::MAX,
                    dimmed: false,
                    selected: true,
                    focused: true,
                    editable: false,
                    expanded,
                    token_usage: None,
                },
                78,
                lang,
                Style::default().fg(Color::Green),
            );
            let summary = lines[0].to_string();
            assert!(summary.contains("Title"));
            assert!(summary.ends_with(checked));
            assert!(summary.contains(if expanded { "?     ?" } else { "—     —" }));
            assert!(!summary.contains("activity preview"));
            if expanded {
                assert!(
                    lines
                        .iter()
                        .any(|line| line.to_string().contains("mini-id"))
                );
            } else {
                assert_eq!(lines.len(), 1);
            }
        }
    }
}

#[test]
fn monitor_border_titles_keep_os_visible_in_narrow_terminals() {
    let os_prefix = format!("[{}] ", std::env::consts::OS);
    for lang in [Language::Kor, Language::Eng] {
        let mini_title = mini_list_title(lang, "Weekly [██████░░░░] 60% · resets 18 Nov");
        assert!(mini_title.contains(lang.text(Text::Monitor)));
        assert!(mini_title.contains("[██████░░░░] 60%"));
        assert!(mini_title.contains("18 Nov"));
        assert!(!mini_title.contains("Tab"));

        let vertical_title = title_with_os(lang.text(Text::Vertical));
        let width = 24;
        let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(width, 3)).unwrap();
        for title in [mini_title, vertical_title] {
            terminal
                .draw(|frame| {
                    frame.render_widget(
                        Block::default().borders(Borders::ALL).title(title),
                        frame.area(),
                    )
                })
                .unwrap();
            let cells = &terminal.backend().buffer().content;
            let displayed_title: String = cells[1..width as usize]
                .iter()
                .map(|c| c.symbol())
                .collect();
            assert!(displayed_title.to_ascii_lowercase().starts_with(&os_prefix));
        }
    }
}
