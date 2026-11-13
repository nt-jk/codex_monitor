//! Tests use private UDS endpoints in target/portable-tests, never the Codex socket.
use super::*;
use serde_json::Value;
use std::{io, thread};
use tungstenite::{Message, WebSocket};

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

const WAIT: Duration = Duration::from_secs(12);
type MockSocket = WebSocket<UnixStream>;

struct Harness {
    // Keep the socket's private directory alive until the worker is stopped.
    _dir: tempfile::TempDir,
    path: PathBuf,
    commands: mpsc::Sender<Query>,
    updates: mpsc::Receiver<Update>,
    handle: thread::JoinHandle<()>,
}
impl Harness {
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
    fn finish(self) {
        drop(self.commands);
        self.handle.join().unwrap();
    }
}

fn listener(path: &std::path::Path) -> UnixListener {
    let listener = UnixListener::bind(path).unwrap();
    listener.set_nonblocking(true).unwrap();
    listener
}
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
fn receive(ws: &mut MockSocket, method: &str) -> Value {
    let request: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
    assert_eq!(
        request["method"], method,
        "Unexpected/mutating method in read-only recovery test"
    );
    request
}
fn reply(ws: &mut MockSocket, request: &Value, result: Value) {
    ws.send(Message::Text(
        json!({"id":request["id"],"result":result})
            .to_string()
            .into(),
    ))
    .unwrap();
}
fn list(ws: &mut MockSocket) {
    let request = receive(ws, "thread/loaded/list");
    reply(
        ws,
        &request,
        json!({"data":["mock-selected"],"nextCursor":null}),
    );
}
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
fn mock_monitor_close_then_recovers() {
    monitor_fault_then_recovery(Fault::Close);
}
#[test]
fn mock_monitor_abrupt_disconnect_then_recovers() {
    monitor_fault_then_recovery(Fault::AbruptDrop);
}
#[test]
fn mock_monitor_timeout_then_recovers() {
    monitor_fault_then_recovery(Fault::NoResponse);
}

fn render_sessions(expanded: bool, lang: Language, selected: usize) -> String {
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(80, 12)).unwrap();
    let row = |id, title, expanded| {
        session_row(
            SessionDisplay {
                id,
                title,
                status: "Working",
                checked: "15:13:37",
                detail: r"D:\example\long-project-path\nested-directory\workspace",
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
    // A session remains one selectable row despite its variable display height.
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
            // Wide glyph placeholders are reset by ratatui and are not drawn.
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
                // Wide glyphs occupy a second placeholder buffer cell.
                column += Span::raw(symbol).width().max(1);
            }
            text
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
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

fn quota_fixture(used: i32, resets: i64) -> Value {
    json!({"rateLimits":{"primary":{"usedPercent":used,"windowDurationMins":10080,"resetsAt":resets}}})
}

#[test]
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
                            id: "mock-context",
                            title: "Context test",
                            status: "Ready",
                            checked: "15:13:37",
                            detail: "D:\\example",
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

// Opt-in live check. Unlike the mocks above, this connects to the existing
// daemon and reads only metadata plus its validated session-file paths.
#[test]
#[ignore = "Manual read-only verification against an existing local daemon"]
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
fn context_header_is_between_title_and_updated_in_both_languages() {
    for lang in [Language::Kor, Language::Eng] {
        let header = summary_line(
            Span::raw(format!("{} ", fit(lang.text(Text::Target), 4))),
            lang.text(Text::Status),
            lang.text(Text::Title),
            Line::raw(fit("Context", context_column_width(118))),
            (lang.text(Text::Checked), " "),
            118,
            Style::default(),
        )
        .to_string();
        assert!(header.find(lang.text(Text::Title)).unwrap() < header.find("Context").unwrap());
        assert!(header.find("Context").unwrap() < header.find(lang.text(Text::Checked)).unwrap());
    }
}

#[test]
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
                    id: "hidden-thread-id",
                    title: "Title",
                    status: "Ready",
                    checked: "15:13:37",
                    detail: "hidden-detail",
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
fn weekly_uses_ten_cells_and_requested_label_in_both_languages() {
    let now = DateTime::from_timestamp(1794990000, 0).unwrap();
    let update = RateLimitUpdate {
        result: Ok(serde_json::from_value(quota_fixture(11, 1794997718)).unwrap()),
        checked: now,
    };
    for lang in [Language::Kor, Language::Eng] {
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
fn monitor_checkmarks_look_locked_even_on_the_focused_row() {
    for lang in [Language::Kor, Language::Eng] {
        for editable in [true, false] {
            let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(80, 3)).unwrap();
            let row = session_row(
                SessionDisplay {
                    id: "mock",
                    title: "Title",
                    status: "Working",
                    checked: "12:00:00",
                    detail: "",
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
            assert_eq!(cells[1].symbol(), "✓");
            assert_eq!(
                cells[1].fg,
                if editable { Color::Cyan } else { Color::Gray }
            );
            assert_eq!(cells[1].bg, Color::DarkGray);
            // The session's status stays colored; only the selection control is disabled.
            assert_eq!(cells[5].fg, Color::Green);
        }
        assert!(lang.text(Text::SelectionLocked).contains("Space"));
        assert!(lang.text(Text::SelectionLocked).contains("f"));
        assert!(lang.text(Text::SelectionLocked).contains("Tab"));
        assert!(lang.text(Text::LockedTargets).contains("Tab"));
    }
}

#[test]
fn heading_separates_title_and_keeps_mode_colors_and_tab_hint_when_wrapped() {
    for lang in [Language::Kor, Language::Eng] {
        for monitor in [false, true] {
            for width in [118, 80, 40] {
                let lines = heading_lines(lang, monitor, Range::All, 2, 1, true, width);
                assert_eq!(lines[0].to_string(), "Codex Session Monitor");
                assert!(lines.iter().all(|line| line.width() <= width));
                let text: String = lines[1..].iter().map(Line::to_string).collect();
                assert!(text.contains(lang.text(if monitor {
                    Text::Monitor
                } else {
                    Text::Select
                })));
                assert!(text.contains(&format!(
                    "Tab → {}",
                    lang.text(if monitor {
                        Text::ToSelection
                    } else {
                        Text::ToMonitor
                    })
                )));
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
                assert!(cells.iter().any(|cell| cell.bg
                    == if monitor { Color::Green } else { Color::Cyan }
                    && cell.fg == Color::Black));
                assert!(
                    cells
                        .iter()
                        .any(|cell| cell.symbol() == "T" && cell.fg == Color::Yellow)
                );
                assert_eq!(cells[cells.len() - width].symbol(), "W");
            }
        }
    }
}
