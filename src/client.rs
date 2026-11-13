use crate::{
    logging,
    model::Thread,
    usage::{AccountRateLimits, TokenUsageNotification, TokenUsageObservation},
};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    io::{Read, Write},
    path::PathBuf,
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket};

#[cfg(windows)]
type Socket = uds_windows::UnixStream;
#[cfg(unix)]
type Socket = std::os::unix::net::UnixStream;

pub(crate) fn codex_home() -> Result<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(|p| PathBuf::from(p).join(".codex"))
        })
        .context("Cannot locate CODEX_HOME or the current user's home")
}

pub fn default_socket() -> Result<PathBuf> {
    Ok(codex_home()?
        .join("app-server-control")
        .join("app-server-control.sock"))
}

pub struct Client<S: Read + Write = Socket> {
    ws: WebSocket<S>,
    next_id: u64,
    pub metadata: Value,
    token_usage: BTreeMap<String, TokenUsageObservation>,
}

impl Client<Socket> {
    pub fn connect(path: &std::path::Path) -> Result<Self> {
        let start = Instant::now();
        logging::event("connect_start", json!({}));
        let result = Self::connect_inner(path);
        logging::event(
            "connect_end",
            json!({"ok":result.is_ok(), "elapsed_ms":start.elapsed().as_millis(), "failure":result.as_ref().err().map(logging::failure)}),
        );
        result
    }
    fn connect_inner(path: &std::path::Path) -> Result<Self> {
        ensure!(path.is_absolute(), "Socket path must be absolute");
        let stream = Socket::connect(path)
            .with_context(|| format!("Cannot connect to existing daemon: {}", path.display()))?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawSocket;
            crate::windows::verify_peer(stream.as_raw_socket())
                .context("Daemon peer verification failed")?;
        }
        let (ws, _) = tungstenite::client("ws://localhost/rpc", stream)
            .map_err(|e| anyhow::anyhow!("WebSocket upgrade failed: {e}"))?;
        let mut client = Self {
            ws,
            next_id: 0,
            metadata: Value::Null,
            token_usage: BTreeMap::new(),
        };
        client.initialize()?;
        logging::event(
            "daemon_version",
            json!({"version":client.version().map(|s| s.chars().take(32).collect::<String>())}),
        );
        Ok(client)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page<T> {
    data: Vec<T>,
    #[serde(default)]
    next_cursor: Option<String>,
}

impl<S: Read + Write> Client<S> {
    fn initialize(&mut self) -> Result<()> {
        self.metadata = self.request("initialize", json!({
            "clientInfo":{"name":"codex_session_monitor","title":"Codex Session Monitor","version":env!("CARGO_PKG_VERSION")},
            "capabilities":{"experimentalApi":false}
        }))?;
        self.ws.send(Message::Text(
            json!({"method":"initialized"}).to_string().into(),
        ))?;
        Ok(())
    }
    pub fn version(&self) -> Option<&str> {
        self.metadata
            .get("userAgent")?
            .as_str()?
            .split_once('/')?
            .1
            .split_whitespace()
            .next()
    }
    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        let start = Instant::now();
        let id = self.next_id + 1;
        logging::event("request_start", json!({"method":method,"id":id}));
        let result = self.request_inner(method, params);
        logging::event(
            "request_end",
            json!({"method":method,"id":id,"elapsed_ms":start.elapsed().as_millis(),"ok":result.is_ok(),"failure":result.as_ref().err().map(logging::failure)}),
        );
        result
    }
    fn request_inner(&mut self, method: &str, params: Value) -> Result<Value> {
        ensure!(
            matches!(
                method,
                "initialize"
                    | "thread/loaded/list"
                    | "thread/read"
                    | "thread/list"
                    | "account/rateLimits/read"
            ),
            "Read-only method allowlist rejected {method}"
        );
        if method == "thread/list" {
            ensure!(
                params.get("useStateDbOnly") == Some(&Value::Bool(true)),
                "Stored listing requires useStateDbOnly:true"
            );
        }
        if method == "thread/read" {
            ensure!(
                params.get("includeTurns") == Some(&Value::Bool(false)),
                "Thread reads require includeTurns:false"
            );
        }
        if method == "account/rateLimits/read" {
            ensure!(
                params == json!({"excludeResetCreditDetails":true}),
                "Quota reads must skip reset-credit details and experiment capabilities"
            );
        }
        self.next_id += 1;
        let id = self.next_id;
        self.ws.send(Message::Text(
            json!({"id":id,"method":method,"params":params})
                .to_string()
                .into(),
        ))?;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            ensure!(
                Instant::now() < deadline,
                "{method} response deadline exceeded"
            );
            match self.ws.read()? {
                Message::Text(text) => {
                    let response: Value =
                        serde_json::from_str(&text).context("Malformed JSON-RPC response")?;
                    // Never answer approvals, tool calls, or any server-initiated request.
                    ensure!(
                        response.get("method").is_none() || response.get("id").is_none(),
                        "Unexpected server request; refusing to participate"
                    );
                    if response.get("method").is_some() {
                        self.notification(&response);
                        continue;
                    }
                    if response.get("id") != Some(&json!(id)) {
                        if response.get("id").is_some() {
                            logging::event(
                                "response_id_mismatch",
                                json!({"method":method,"expected_id":id}),
                            );
                        }
                        continue;
                    }
                    if let Some(error) = response.get("error") {
                        logging::event(
                            "api_error",
                            json!({"method":method,"id":id,"code":error.get("code").and_then(Value::as_i64)}),
                        );
                        bail!("{method} API error: {error}");
                    }
                    return response
                        .get("result")
                        .cloned()
                        .context("Response is missing result/error");
                }
                Message::Ping(_) => self.ws.flush()?,
                Message::Close(_) => bail!("Daemon closed the connection"),
                Message::Binary(_) => {
                    bail!("Unexpected binary/compressed frame; compression was not requested")
                }
                _ => {}
            }
        }
    }
    fn notification(&mut self, message: &Value) {
        if message["method"] != "thread/tokenUsage/updated" {
            return;
        }
        let notification =
            serde_json::from_value::<TokenUsageNotification>(message["params"].clone());
        match notification {
            Ok(notification)
                if !notification.thread_id.is_empty() && !notification.turn_id.is_empty() =>
            {
                // One snapshot per thread, bounded even if unrelated events arrive.
                if self.token_usage.len() >= 1000
                    && !self.token_usage.contains_key(&notification.thread_id)
                {
                    self.token_usage.pop_first();
                }
                self.token_usage.insert(
                    notification.thread_id.clone(),
                    TokenUsageObservation {
                        usage: notification.token_usage,
                        received: chrono::Utc::now(),
                        source: crate::usage::TokenUsageSource::Notification,
                    },
                );
                logging::event(
                    "token_usage_received",
                    json!({"thread_id":notification.thread_id.chars().take(128).collect::<String>()}),
                );
            }
            _ => logging::event("token_usage_invalid", json!({})),
        }
    }
    pub fn token_usage(&self) -> &BTreeMap<String, TokenUsageObservation> {
        &self.token_usage
    }
    pub fn rate_limits(&mut self) -> Result<AccountRateLimits> {
        let response = self.request(
            "account/rateLimits/read",
            json!({"excludeResetCreditDetails":true}),
        )?;
        let limits: AccountRateLimits =
            serde_json::from_value(response).context("Invalid account rate-limit response")?;
        limits.validate()?;
        Ok(limits)
    }
    pub fn read_thread(&mut self, id: &str) -> Result<Thread> {
        let result = self.read_thread_inner(id);
        if let Err(error) = &result {
            logging::event(
                "thread_read_failed",
                json!({"thread_id":id.chars().take(128).collect::<String>(),"failure":logging::failure(error)}),
            );
        }
        result
    }
    fn read_thread_inner(&mut self, id: &str) -> Result<Thread> {
        let result = self.request("thread/read", json!({"threadId":id,"includeTurns":false}))?;
        let thread: Thread = serde_json::from_value(
            result
                .get("thread")
                .cloned()
                .context("thread/read missing thread")?,
        )?;
        ensure!(
            thread.id == id,
            "thread/read returned a different Thread ID"
        );
        Ok(thread)
    }
    pub fn loaded_ids(&mut self) -> Result<Vec<String>> {
        self.pages("thread/loaded/list", json!({"limit":100}))
    }
    pub fn stored(&mut self) -> Result<Vec<Thread>> {
        self.pages(
            "thread/list",
            json!({"limit":100,"useStateDbOnly":true,"sortKey":"created_at","modelProviders":[]}),
        )
    }
    fn pages<T: serde::de::DeserializeOwned>(
        &mut self,
        method: &str,
        mut params: Value,
    ) -> Result<Vec<T>> {
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        for _ in 0..1000 {
            let page: Page<T> = serde_json::from_value(self.request(method, params.clone())?)
                .context("Invalid paginated response")?;
            items.extend(page.data);
            match page.next_cursor {
                None => return Ok(items),
                Some(cursor) => {
                    ensure!(
                        !cursor.is_empty() && seen.insert(cursor.clone()),
                        "Invalid or repeated pagination cursor"
                    );
                    params["cursor"] = json!(cursor);
                }
            }
        }
        bail!("Pagination exceeded 1000 pages")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    fn mock(
        handler: impl FnOnce(WebSocket<TcpStream>) + Send + 'static,
    ) -> (Client<TcpStream>, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            handler(tungstenite::accept(listener.accept().unwrap().0).unwrap())
        });
        let stream = TcpStream::connect(addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let (ws, _) = tungstenite::client("ws://localhost/rpc", stream).unwrap();
        (
            Client {
                ws,
                next_id: 0,
                metadata: json!({"userAgent":"codex/0.167.0"}),
                token_usage: BTreeMap::new(),
            },
            worker,
        )
    }
    fn receive(ws: &mut WebSocket<TcpStream>) -> Value {
        serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap()
    }
    fn reply(ws: &mut WebSocket<TcpStream>, id: Value, result: Value) {
        ws.send(Message::Text(
            json!({"id":id,"result":result}).to_string().into(),
        ))
        .unwrap();
    }
    #[test]
    fn handshake_pagination_and_metadata_read_are_read_only() {
        let (mut client, worker) = mock(|mut ws| {
            let request = receive(&mut ws);
            assert_eq!(request["method"], "initialize");
            reply(
                &mut ws,
                request["id"].clone(),
                json!({"userAgent":"codex/0.167.0"}),
            );
            assert_eq!(receive(&mut ws)["method"], "initialized");
            let first = receive(&mut ws);
            assert_eq!(first["method"], "thread/loaded/list");
            reply(
                &mut ws,
                first["id"].clone(),
                json!({"data":["mock-a"],"nextCursor":"page2"}),
            );
            let second = receive(&mut ws);
            assert_eq!(second["params"]["cursor"], "page2");
            reply(
                &mut ws,
                second["id"].clone(),
                json!({"data":["mock-b"],"nextCursor":null}),
            );
            let read = receive(&mut ws);
            assert_eq!(read["method"], "thread/read");
            assert_eq!(
                read["params"],
                json!({"threadId":"mock-a","includeTurns":false})
            );
            reply(
                &mut ws,
                read["id"].clone(),
                json!({"thread":{"id":"mock-a","createdAt":0,"status":{"type":"idle"}}}),
            );
        });
        client.initialize().unwrap();
        assert_eq!(client.loaded_ids().unwrap(), ["mock-a", "mock-b"]);
        assert_eq!(client.read_thread("mock-a").unwrap().label(), "Ready");
        worker.join().unwrap();
    }
    #[test]
    fn stored_errors_are_not_empty_results() {
        let (mut client, worker) = mock(|mut ws| {
            let req = receive(&mut ws);
            assert_eq!(req["params"]["useStateDbOnly"], true);
            ws.send(Message::Text(
                json!({"id":req["id"],"error":{"code":-1,"message":"DB unavailable"}})
                    .to_string()
                    .into(),
            ))
            .unwrap();
        });
        assert!(
            client
                .stored()
                .unwrap_err()
                .to_string()
                .contains("DB unavailable")
        );
        worker.join().unwrap();
    }
    #[test]
    fn rejects_mutations_and_unsafe_stored_before_network_write() {
        let (mut client, worker) = mock(|_| {});
        for method in [
            "thread/start",
            "thread/resume",
            "thread/fork",
            "turn/start",
            "turn/interrupt",
            "thread/delete",
            "thread/archive",
            "thread/readState/update",
            "account/rateLimitResetCredit/consume",
            "account/login/start",
            "account/logout",
        ] {
            assert!(
                client.request(method, json!({})).is_err(),
                "Must reject {method}"
            );
        }
        assert!(client.request("thread/list", json!({})).is_err());
        assert!(
            client
                .request(
                    "thread/read",
                    json!({"threadId":"mock","includeTurns":true})
                )
                .is_err()
        );
        assert!(
            client
                .request(
                    "account/rateLimits/read",
                    json!({"supportsLunaReserve":true})
                )
                .is_err()
        );
        worker.join().unwrap();
    }

    #[test]
    fn quota_reads_use_safe_params_and_errors_are_not_zero_usage() {
        let (mut client, worker) = mock(|mut ws| {
            let req = receive(&mut ws);
            assert_eq!(req["method"], "account/rateLimits/read");
            assert_eq!(req["params"], json!({"excludeResetCreditDetails":true}));
            reply(
                &mut ws,
                req["id"].clone(),
                json!({
                    "rateLimits":{"primary":{"usedPercent":9,"windowDurationMins":10080,"resetsAt":1794997718}},
                    "accountId":"not-stored", "rateLimitUpsell":{"private":"ignored"}
                }),
            );
            let req = receive(&mut ws);
            ws.send(Message::Text(
                json!({"id":req["id"],"error":{"code":-32601,"message":"unsupported"}})
                    .to_string()
                    .into(),
            ))
            .unwrap();
            let req = receive(&mut ws);
            reply(&mut ws, req["id"].clone(), json!({}));
        });
        let limits = client.rate_limits().unwrap();
        assert_eq!(limits.weekly_windows()[0].1.remaining_percent(), 91);
        assert!(client.rate_limits().is_err());
        assert!(client.rate_limits().is_err());
        worker.join().unwrap();
    }

    #[test]
    fn token_notifications_use_thread_id_and_last_request_not_cumulative_usage() {
        let (mut client, worker) = mock(|mut ws| {
            let req = receive(&mut ws);
            assert_eq!(req["method"], "thread/loaded/list");
            for (thread_id, input) in [("mock-a", 100), ("mock-b", 200), ("mock-a", 300)] {
                ws.send(Message::Text(
                    json!({"method":"thread/tokenUsage/updated","params":{
                        "threadId":thread_id,"turnId":"mock-turn","tokenUsage":{
                            "last":{"inputTokens":input,"outputTokens":12},
                            "total":{"inputTokens":999999,"totalTokens":1000000},
                            "modelContextWindow":256000
                        }
                    }})
                    .to_string()
                    .into(),
                ))
                .unwrap();
            }
            ws.send(Message::Text(json!({"method":"thread/tokenUsage/updated","params":{
                "threadId":"mock-bad","turnId":"mock-turn","tokenUsage":{"last":{"inputTokens":-1,"outputTokens":0}}
            }}).to_string().into())).unwrap();
            reply(
                &mut ws,
                req["id"].clone(),
                json!({"data":["mock-a"],"nextCursor":null}),
            );
        });
        assert_eq!(client.loaded_ids().unwrap(), ["mock-a"]);
        assert_eq!(client.token_usage().len(), 2);
        assert_eq!(client.token_usage()["mock-a"].usage.last.input_tokens, 300);
        assert_eq!(client.token_usage()["mock-b"].usage.last.input_tokens, 200);
        assert_eq!(
            client.token_usage()["mock-a"].usage.model_context_window,
            Some(256000)
        );
        worker.join().unwrap();
    }

    #[test]
    fn usage_notifications_never_answer_server_initiated_requests() {
        let (mut client, worker) = mock(|mut ws| {
            receive(&mut ws);
            ws.send(Message::Text(
                json!({"id":42,"method":"item/commandExecution/requestApproval","params":{}})
                    .to_string()
                    .into(),
            ))
            .unwrap();
        });
        assert!(
            client
                .loaded_ids()
                .unwrap_err()
                .to_string()
                .contains("refusing to participate")
        );
        worker.join().unwrap();
    }
    #[test]
    fn malformed_response_fails() {
        let (mut client, worker) = mock(|mut ws| {
            receive(&mut ws);
            ws.send(Message::Text("{bad json".into())).unwrap();
        });
        assert!(client.loaded_ids().is_err());
        worker.join().unwrap();
    }
    #[test]
    fn repeated_cursor_and_disconnect_are_errors() {
        let (mut client, worker) = mock(|mut ws| {
            for _ in 0..2 {
                let req = receive(&mut ws);
                reply(
                    &mut ws,
                    req["id"].clone(),
                    json!({"data":[],"nextCursor":"repeated"}),
                );
            }
        });
        assert!(
            client
                .loaded_ids()
                .unwrap_err()
                .to_string()
                .contains("cursor")
        );
        worker.join().unwrap();
        let (mut client, worker) = mock(|mut ws| {
            receive(&mut ws);
            ws.close(None).unwrap();
        });
        assert!(client.loaded_ids().is_err());
        worker.join().unwrap();
    }
    #[test]
    fn reads_do_not_require_a_known_or_present_daemon_version() {
        for metadata in [json!({"userAgent":"codex-tui/99.0.0"}), json!({})] {
            let (mut client, worker) = mock(|mut ws| {
                for method in [
                    "thread/loaded/list",
                    "thread/list",
                    "thread/read",
                    "account/rateLimits/read",
                ] {
                    let req = receive(&mut ws);
                    assert_eq!(req["method"], method);
                    let result = match method {
                        "thread/read" => {
                            assert_eq!(req["params"]["includeTurns"], false);
                            json!({"thread":{"id":"mock-a","createdAt":0,"status":{"type":"idle"}}})
                        }
                        "account/rateLimits/read" => {
                            assert_eq!(req["params"], json!({"excludeResetCreditDetails":true}));
                            json!({"rateLimits":{}})
                        }
                        _ => {
                            if method == "thread/list" {
                                assert_eq!(req["params"]["useStateDbOnly"], true);
                            }
                            json!({"data":[],"nextCursor":null})
                        }
                    };
                    reply(&mut ws, req["id"].clone(), result);
                }
            });
            client.metadata = metadata;
            assert!(client.loaded_ids().unwrap().is_empty());
            assert!(client.stored().unwrap().is_empty());
            assert_eq!(client.read_thread("mock-a").unwrap().label(), "Ready");
            client.rate_limits().unwrap();
            worker.join().unwrap();
        }
    }
}
