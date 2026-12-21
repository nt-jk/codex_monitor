//! 실제 web 실행 파일, 루프백 HTTP와 격리된 모의 UDS만 사용합니다.
mod support;

use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use support::*;
use tungstenite::Message;

struct Web {
    child: Child,
    host: String,
    key: String,
}

impl Drop for Web {
    fn drop(&mut self) {
        // 이 테스트가 방금 시작한 격리 프로세스만 수거합니다.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn directory() -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/portable-tests");
    fs::create_dir_all(&base).unwrap();
    tempfile::tempdir_in(base).unwrap()
}

impl Web {
    fn start(dir: &Path, external: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_codex-monitor"));
        command
            .args(["web", "--lang=eng", "--socket"])
            .arg(dir.join("web.sock"))
            .current_dir(dir)
            .env("CODEX_HOME", dir.join("empty"))
            .stderr(Stdio::piped())
            .stdout(Stdio::piped());
        if external {
            command.args(["--ui", "./ui"]);
        }
        let mut child = command.spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let (host, key) = line
            .trim()
            .strip_prefix("http://")
            .unwrap()
            .split_once("/#")
            .unwrap();
        assert!(host.starts_with("127.0.0.1:"));
        assert_eq!(key.len(), 32);
        Self {
            child,
            host: host.to_owned(),
            key: key.to_owned(),
        }
    }

    fn headers(&self) -> String {
        format!(
            "Host: {}\r\nOrigin: http://{}\r\nAuthorization: Bearer {}\r\n",
            self.host, self.host, self.key
        )
    }

    fn open(
        &self,
        method: &str,
        path: &str,
        headers: &str,
        body: &str,
        expected: u16,
    ) -> BufReader<TcpStream> {
        let mut stream = TcpStream::connect(&self.host).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        // HTTP/1.0 덕분에 chunk 경계를 별도로 처리하지 않고 SSE를 줄 단위로 확인할 수 있습니다.
        write!(stream, "{method} {path} HTTP/1.0\r\n{headers}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut input = BufReader::new(stream);
        let mut line = String::new();
        input.read_line(&mut line).unwrap();
        assert_eq!(
            line.split_whitespace().nth(1),
            Some(expected.to_string().as_str()),
            "{method} {path}: {line}"
        );
        let mut no_store = false;
        loop {
            line.clear();
            assert!(input.read_line(&mut line).unwrap() > 0);
            if line.trim().is_empty() {
                break;
            }
            no_store |= line.trim().eq_ignore_ascii_case("cache-control: no-store");
            assert!(
                !line
                    .to_lowercase()
                    .starts_with("access-control-allow-origin:")
            );
        }
        assert!(no_store);
        input
    }

    fn request(&self, method: &str, path: &str, body: &str, status: u16) -> String {
        let mut output = String::new();
        self.open(method, path, &self.headers(), body, status)
            .read_to_string(&mut output)
            .unwrap();
        assert!(!output.contains(&self.key));
        output
    }

    fn snapshot(&self) -> Value {
        serde_json::from_str(&self.request("GET", "/api/snapshot", "", 200)).unwrap()
    }

    fn events(&self) -> BufReader<TcpStream> {
        self.open("GET", "/api/events", &self.headers(), "", 200)
    }
}

fn event(reader: &mut BufReader<TcpStream>, condition: impl Fn(&Value) -> bool) -> Value {
    let start = Instant::now();
    loop {
        let mut line = String::new();
        assert!(start.elapsed() < WAIT && reader.read_line(&mut line).unwrap() > 0);
        if let Some(data) = line.strip_prefix("data:") {
            let frame: Value = serde_json::from_str(data.trim()).unwrap();
            assert!(!data.contains("private"));
            if condition(&frame) {
                return frame;
            }
        }
    }
}

#[test]
fn loopback_requires_run_key_valid_host_and_same_origin() {
    let dir = directory();
    let app = Web::start(dir.path(), false);
    let host = format!("Host: {}\r\n", app.host);
    let auth = format!("Authorization: Bearer {}\r\n", app.key);
    for invalid in [
        host.clone(),
        format!("{host}Authorization: Bearer wrong\r\n"),
        format!("Host: other.local\r\n{auth}"),
        format!("{host}{auth}Origin: https://other.local\r\n"),
        format!("{host}{auth}Origin: null\r\n"),
        format!("{host}{auth}Sec-Fetch-Site: cross-site\r\n"),
        format!("{host}{auth}{auth}"),
        format!("{}Origin: https://other.local\r\n", app.headers()),
    ] {
        app.open("GET", "/api/snapshot", &invalid, "", 403);
    }
    app.open("POST", "/api/refresh", &format!("{host}{auth}"), "", 403);
    app.open("GET", "/api/events", &host, "", 403);
    app.open("GET", "/api/snapshot?key=invalid", &host, "", 403);
    app.request("GET", "/api/snapshot?socket=other", "", 400);
    app.request("GET", "/api/history?threadId=hidden", "", 403);
    app.request("GET", "/api/history?threadId=x&path=other", "", 400);
    app.request("POST", "/api/refresh", "{}", 400);
    app.request("PUT", "/api/selection", r#"{"method":"unexpected"}"#, 422);
    app.request("PUT", "/api/selection", &"x".repeat(65537), 413);
    app.request("GET", "/api/rpc", "", 404);
    let offline = event(&mut app.events(), |s| s["connection"] == "unavailable");
    assert_eq!(offline["language"], "en");
    assert!(!offline.to_string().contains("web.sock"));
    assert!(offline["selectedIds"].as_array().unwrap().is_empty());
    let other = Web::start(dir.path(), false);
    assert_ne!(app.key, other.key);
    other.open(
        "GET",
        "/api/snapshot",
        &format!("Host: {}\r\n{auth}", other.host),
        "",
        403,
    );
}

#[test]
fn embedded_ignores_the_working_directory_and_external_never_falls_back() {
    let dir = directory();
    let ui = dir.path().join("ui");
    fs::create_dir(&ui).unwrap();
    let invalid = Command::new(env!("CARGO_BIN_EXE_codex-monitor"))
        .arg("web")
        .arg("--ui")
        .arg(&ui)
        .arg("--socket")
        .arg(dir.path().join("absent"))
        .output()
        .unwrap();
    assert!(!invalid.status.success());
    assert!(
        String::from_utf8(invalid.stderr)
            .unwrap()
            .contains("index.html")
    );
    fs::write(ui.join("index.html"), "external").unwrap();
    fs::write(ui.join("style.css"), "before").unwrap();
    let embedded = Web::start(dir.path(), false);
    let external = Web::start(dir.path(), true);
    assert!(
        embedded
            .request("GET", "/", "", 200)
            .contains("Codex Monitor")
    );
    assert_eq!(external.request("GET", "/", "", 200), "external");
    assert_eq!(external.request("GET", "/style.css", "", 200), "before");
    fs::write(ui.join("style.css"), "after").unwrap();
    assert_eq!(external.request("GET", "/style.css", "", 200), "after");
    assert_ne!(embedded.request("GET", "/style.css", "", 200), "after");
    for path in [
        "/app.js",
        "/../style.css",
        "/%2e%2e/style.css",
        "/assets/",
        "/assets/../style.css",
        "/.git/config",
        "/logs/file.js",
    ] {
        external.request("GET", path, "", 404);
    }
    fs::remove_file(ui.join("index.html")).unwrap();
    external.request("GET", "/", "", 404);
}

// 세션·한도 연결은 시작 순서가 정해져 있지 않습니다.
fn begin(socket: &UnixListener) -> (MockSocket, MockSocket, Value) {
    let mut first = accept(socket);
    let mut second = accept(socket);
    let a: Value = serde_json::from_str(first.read().unwrap().to_text().unwrap()).unwrap();
    let b: Value = serde_json::from_str(second.read().unwrap().to_text().unwrap()).unwrap();
    let (metadata, list, mut quota, limits) = if a["method"] == "thread/loaded/list" {
        (first, a, second, b)
    } else {
        (second, b, first, a)
    };
    assert_eq!(list["method"], "thread/loaded/list");
    assert_eq!(limits["method"], "account/rateLimits/read");
    assert_eq!(limits["params"]["excludeResetCreditDetails"], true);
    reply(
        &mut quota,
        &limits,
        json!({"rateLimits":{"primary":{"usedPercent":25,"windowDurationMins":10080}}}),
    );
    (metadata, quota, list)
}

fn batch(ws: &mut MockSocket, list: Value) {
    reply(ws, &list, json!({"data":["a","b"]}));
    let mut ids = vec![];
    for _ in 0..2 {
        let req = receive(ws, "thread/read");
        assert_eq!(req["params"]["includeTurns"], false);
        let id = req["params"]["threadId"].as_str().unwrap();
        ids.push(id.to_owned());
        reply(
            ws,
            &req,
            json!({"thread":{"id":id,"name":"demo","createdAt":0,"status":{"type":"idle"},
            "preview":"private preview","cwd":"private path","source":{"other":"private metadata"}}}),
        );
    }
    ids.sort();
    assert_eq!(ids, ["a", "b"]);
}

#[test]
fn sse_tabs_share_periodic_polls_and_reconnect_to_latest_selection() {
    let dir = directory();
    let socket = listener(&dir.path().join("web.sock"));
    let app = Web::start(dir.path(), false);
    let (mut ws, _quota, list) = begin(&socket);
    let mut a = app.events();
    let mut slow = app.events();
    assert_eq!(event(&mut a, |_| true)["connection"], "loading");
    let start = Instant::now();
    batch(&mut ws, list);
    let ready = event(&mut a, |s| {
        s["connection"] == "ready" && s["quota"]["status"] == "ready"
    });
    assert_eq!(ready["sessions"].as_array().unwrap().len(), 2);
    assert_eq!(ready["quota"]["weekly"][0]["remaining"], 75);
    for _ in 0..5 {
        assert_eq!(app.snapshot(), ready);
    }
    let change = |ids: &[&str], version, scope: &str| {
        json!({"threadIds":ids,"selectionVersion":version,"range":"all","scope":scope}).to_string()
    };
    for ids in [vec!["a", "a"], vec!["b", "unknown"]] {
        app.request("PUT", "/api/selection", &change(&ids, 0, "candidates"), 422);
    }
    let payload = change(&["b", "a"], 0, "candidates");
    app.request("PUT", "/api/selection", &payload, 200);
    app.request("PUT", "/api/selection", &payload, 409);
    let first = event(&mut a, |s| s["selectionVersion"] == 1);
    assert_eq!(first["selectedIds"], json!(["b", "a"]));
    assert!(first["revision"].as_u64() > ready["revision"].as_u64());
    // 보통 주기 5초까지 읽지 않은 탭이 있어도 다음 목록을 정확히 한 번만 요청합니다.
    let next = receive(&mut ws, "thread/loaded/list");
    assert!(start.elapsed() >= Duration::from_secs(4));
    batch(&mut ws, next);
    let second = event(&mut a, |s| s["updatedAt"] != first["updatedAt"]);
    assert_eq!(
        event(&mut slow, |s| s["revision"] == second["revision"]),
        second
    );
    drop(slow);
    assert_eq!(event(&mut app.events(), |_| true), second);
    app.request("PUT", "/api/selection", &change(&["b"], 1, "selected"), 200);
    let req = receive(&mut ws, "thread/read");
    assert_eq!(req["params"]["threadId"], "b");
    reply(
        &mut ws,
        &req,
        json!({"thread":{"id":"b","createdAt":0,"status":{"type":"active","activeFlags":[]}}}),
    );
    let monitored = event(&mut a, |s| {
        s["scope"] == "selected" && s["refreshing"] == false
    });
    assert_eq!(monitored["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(monitored["sessions"][0]["status"], "Working");
    app.request("GET", "/api/history?threadId=a", "", 403);
    app.request("PUT", "/api/selection", &change(&["a"], 2, "selected"), 422);
    app.request("POST", "/api/refresh", "", 202);
    let req = receive(&mut ws, "thread/read");
    assert_eq!(req["params"]["threadId"], "b");
    ws.send(Message::Text(
        json!({"id":req["id"],"error":{"code":-1,"message":"private error"}})
            .to_string()
            .into(),
    ))
    .unwrap();
    let failed = event(&mut a, |s| s["sessions"][0]["status"] == "Unavailable");
    assert_eq!(
        failed["sessions"][0]["checkedAt"],
        monitored["sessions"][0]["checkedAt"]
    );
    assert_eq!(failed["sessions"][0]["historyAvailable"], false);
}

#[test]
fn simultaneous_history_pages_are_private_and_isolated() {
    let dir = directory();
    let socket = listener(&dir.path().join("web.sock"));
    let app = Web::start(dir.path(), false);
    let (mut ws, _quota, list) = begin(&socket);
    batch(&mut ws, list);
    let mut events = app.events();
    event(&mut events, |s| s["connection"] == "ready");
    thread::scope(|scope| {
        let first = scope.spawn(|| app.request("GET", "/api/history?threadId=a", "", 200));
        let mut a = accept(&socket);
        let req = receive(&mut a, "thread/turns/list");
        assert_eq!(
            req["params"],
            json!({"threadId":"a","limit":20,"cursor":null,"itemsView":"full","sortDirection":"desc"})
        );
        let second =
            scope.spawn(|| app.request("GET", "/api/history?threadId=b&cursor=older", "", 200));
        let mut b = accept(&socket);
        let page = receive(&mut b, "thread/turns/list");
        assert_eq!(page["params"]["threadId"], "b");
        assert_eq!(page["params"]["cursor"], "older");
        reply(
            &mut b,
            &page,
            json!({"data":[{"items":[{"type":"agentMessage","text":"private b"}]}]}),
        );
        assert!(second.join().unwrap().contains("private b"));
        reply(
            &mut a,
            &req,
            json!({"data":[{"items":[{"type":"agentMessage","text":"private a"},{"type":"commandExecution","text":"tool output"}]}],"nextCursor":"next"}),
        );
        let out = first.join().unwrap();
        assert!(out.contains("private a") && !out.contains("tool output"));
        assert!(!app.snapshot().to_string().contains("private"));
        let repeated =
            scope.spawn(|| app.request("GET", "/api/history?threadId=b&cursor=older", "", 502));
        let mut b = accept(&socket);
        let page = receive(&mut b, "thread/turns/list");
        reply(&mut b, &page, json!({"data":[],"nextCursor":"older"}));
        assert!(repeated.join().unwrap().is_empty());
    });
}
