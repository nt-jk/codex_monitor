//! 실제 실행 파일을 격리된 소켓에서 실행해 일회성 명령의 출력과 종료 코드를 고정합니다.
mod support;

use chrono::Utc;
use codex_session_probe::model::seoul;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command, thread};
use support::{MockSocket, accept, listener, receive, reply};
use tungstenite::Message;

fn run(
    args: &[&str],
    serve: impl FnOnce(&mut MockSocket) + Send + 'static,
) -> std::process::Output {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/portable-tests");
    fs::create_dir_all(&base).unwrap();
    let dir = tempfile::tempdir_in(base).unwrap();
    let path = dir.path().join("cli.sock");
    let socket = listener(&path);
    let server = thread::spawn(move || serve(&mut accept(&socket)));
    let out = Command::new(env!("CARGO_BIN_EXE_codex-monitor"))
        .args(args)
        .arg("--socket")
        .arg(path)
        .env("CODEX_HOME", dir.path())
        .output()
        .unwrap();
    server.join().unwrap();
    out
}

#[test]
fn info_only_initializes_and_prints_metadata() {
    let out = run(&["--lang", "eng", "info"], |ws| {
        assert!(ws.read().is_err(), "info must not request sessions");
    });
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.starts_with("Endpoint: unix://"));
    assert!(text.contains("codex/0.167.1"));
    assert!(text.contains("Connected. No session list requested."));
    assert!(out.stderr.is_empty());
}

#[test]
fn stored_json_preserves_fields_sorting_and_seoul_boundary() {
    let midnight = (Utc::now() - chrono::Duration::days(6))
        .with_timezone(&seoul())
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_local_timezone(seoul())
        .unwrap()
        .timestamp();
    let out = run(&["list", "--range", "7d", "--json"], move |ws| {
        let req = receive(ws, "thread/list");
        assert_eq!(req["params"]["useStateDbOnly"], true);
        reply(
            ws,
            &req,
            json!({"data":[
                {"id":"before","status":{"type":"idle"},"createdAt":midnight-1},
                {"id":"first","status":{"type":"idle"},"createdAt":midnight,
                 "model":"ignored","reasoningEffort":"high","path":"hidden"},
                {"id":"later","status":{"type":"active","activeFlags":[]},"createdAt":midnight+1}
            ]}),
        );
    });
    assert!(out.status.success(), "{:?}", out.stderr);
    let rows: Vec<Value> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["id"], "later");
    assert_eq!(
        rows[1],
        json!({"id":"first","createdAt":midnight,"status":{"type":"idle"},
        "name":null,"preview":"","cwd":"","parentThreadId":null,"source":null})
    );
}

#[test]
fn loaded_partial_failure_prints_successful_rows_and_exits_with_error() {
    let out = run(
        &["list", "--scope", "loaded", "--json", "--lang", "eng"],
        |ws| {
            let req = receive(ws, "thread/loaded/list");
            reply(ws, &req, json!({"data":["bad","ok"]}));
            let bad = receive(ws, "thread/read");
            assert_eq!(
                bad["params"],
                json!({"threadId":"bad","includeTurns":false})
            );
            ws.send(Message::Text(
                json!({"id":bad["id"],"error":{"code":-1,"message":"offline"}})
                    .to_string()
                    .into(),
            ))
            .unwrap();
            let ok = receive(ws, "thread/read");
            reply(
                ws,
                &ok,
                json!({"thread":{"id":"ok","status":{"type":"idle"},"createdAt":0}}),
            );
        },
    );
    assert!(!out.status.success());
    let rows: Vec<Value> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], "ok");
    let error = String::from_utf8(out.stderr).unwrap();
    assert!(error.contains("Partial metadata read failure") && error.contains("bad"));
}

#[test]
fn default_and_explicit_tui_require_a_terminal_before_connecting() {
    for args in [vec![], vec!["tui"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_codex-monitor"))
            .args(["--lang", "eng", "--socket", "unused-relative-path"])
            .args(args)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(
            String::from_utf8(out.stderr)
                .unwrap()
                .contains("TUI needs an interactive terminal")
        );
    }
}

#[test]
fn desktop_command_is_opt_in_and_validates_ui_before_startup() {
    let executable = env!("CARGO_BIN_EXE_codex-monitor");
    for (language, label) in [("kor", "독립 창"), ("eng", "standalone window")] {
        let out = Command::new(executable)
            .args(["app", "--lang", language, "--help"])
            .output()
            .unwrap();
        assert_eq!(out.status.success(), cfg!(feature = "desktop"));
        if cfg!(feature = "desktop") {
            let text = String::from_utf8(out.stdout).unwrap();
            assert!(text.contains(label) && text.contains("--ui"));
        }
    }
    #[cfg(feature = "desktop")]
    {
        let out = Command::new(executable)
            .args(["app", "--ui="])
            .output()
            .unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains("--ui"));
    }
}
