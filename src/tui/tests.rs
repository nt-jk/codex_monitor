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
                expanded,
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
                )
                .row_highlight_style(Style::default().bg(Color::DarkGray)),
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
            3
        } else {
            1
        }
    );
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
        let expanded = render_sessions(true, lang, 0);
        assert!(expanded.contains("▼"));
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
                .nth(2)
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
