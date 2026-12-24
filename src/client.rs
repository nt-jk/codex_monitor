//! 기존 Codex 데몬과 UDS → WebSocket → JSON-RPC 순서로 통신합니다.
//! 모든 일반 요청은 request_inner의 조회 허용 목록을 통과해야 합니다.
//! `Client<S>`의 S는 읽기/쓰기가 가능한 연결 타입으로, 운영 UDS와 테스트 TCP를 함께 지원합니다.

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

// cfg는 실행 중 분기가 아니라 빌드 대상에 맞는 코드만 컴파일하는 조건입니다.
#[cfg(windows)]
type Socket = uds_windows::UnixStream;
#[cfg(unix)]
type Socket = std::os::unix::net::UnixStream;

/// 환경 변수 CODEX_HOME을 우선하고, 없으면 현재 사용자 홈 아래 .codex 경로를 반환합니다.
/// 경로를 계산할 뿐 폴더나 데몬을 생성하지 않으며, 홈을 찾지 못하면 오류를 반환합니다.
pub(crate) fn codex_home() -> Result<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(|p| PathBuf::from(p).join(".codex"))
        })
        .context("Cannot locate CODEX_HOME or the current user's home")
}

/// 기존 데몬의 기본 제어 소켓 경로를 만듭니다. 실제 연결·존재 검사는 connect가 맡습니다.
pub fn default_socket() -> Result<PathBuf> {
    Ok(codex_home()?
        .join("app-server-control")
        .join("app-server-control.sock"))
}

/// 소켓 연결·요청 번호·초기 응답·수신 토큰값을 한 연결의 상태로 묶습니다.
/// Read + Write는 S가 읽기와 쓰기 인터페이스를 모두 제공해야 한다는 trait 제약입니다.
pub struct Client<S: Read + Write = Socket> {
    ws: WebSocket<S>,
    next_id: u64,
    pub metadata: Value,
    token_usage: BTreeMap<String, TokenUsageObservation>,
    experimental: bool,
    activity_events: Vec<crate::activity::EventNote>,
}

impl Client<Socket> {
    /// 지정한 기존 소켓에 연결하고 연결 시간·성공 여부만 진단 로그에 남깁니다.
    /// 실패는 `Err`로 전달하며 데몬 시작·종료·재시작은 수행하지 않습니다.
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
    /// 절대 경로의 UDS에 연결하고 Windows 상대 검증 후 WebSocket 핸드셰이크를 수행합니다.
    /// 읽기·쓰기 제한은 각각 5초이며, 어느 단계든 실패하면 `?`로 오류를 호출자에게 전달합니다.
    fn connect_inner(path: &std::path::Path) -> Result<Self> {
        Self::connect_options(path, false, false)
    }
    /// 추가 정보 연결만 응답을 8 MiB로 제한하며 큐 연결만 실험 API를 협상합니다.
    pub(crate) fn connect_activity(path: &std::path::Path, queue: bool) -> Result<Self> {
        Self::connect_options(path, true, queue)
    }
    fn connect_options(path: &std::path::Path, bounded: bool, experimental: bool) -> Result<Self> {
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
        let (mut ws, _) = tungstenite::client("ws://localhost/rpc", stream)
            .map_err(|e| anyhow::anyhow!("WebSocket upgrade failed: {e}"))?;
        if bounded {
            limit_activity_response(&mut ws);
        }
        let mut client = Self {
            ws,
            next_id: 0,
            metadata: Value::Null,
            token_usage: BTreeMap::new(),
            experimental,
            activity_events: Vec::new(),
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
    // 제네릭 T 덕분에 ID 목록과 Thread 목록이 같은 페이지 처리 함수를 사용합니다.
    data: Vec<T>,
    #[serde(default)]
    next_cursor: Option<String>,
}

impl<S: Read + Write> Client<S> {
    /// initialize에 clientInfo와 experimentalApi:false를 보내고 result를 metadata에 보관합니다.
    /// 그 뒤 응답을 요구하지 않는 initialized 알림을 보냅니다. 세션 변경은 없는 연결 초기화입니다.
    fn initialize(&mut self) -> Result<()> {
        self.metadata = self.request("initialize", json!({
            "clientInfo":{"name":"codex_session_monitor","title":"Codex Session Monitor","version":env!("CARGO_PKG_VERSION")},
            "capabilities":{"experimentalApi":self.experimental}
        }))?;
        self.ws.send(Message::Text(
            json!({"method":"initialized"}).to_string().into(),
        ))?;
        Ok(())
    }
    /// metadata의 userAgent에서 버전 문자열을 빌려 반환합니다.
    /// 형식이 없거나 맞지 않으면 None이며, 이 값으로 조회 허용 여부를 결정하지 않습니다.
    pub fn version(&self) -> Option<&str> {
        self.metadata
            .get("userAgent")?
            .as_str()?
            .split_once('/')?
            .1
            .split_whitespace()
            .next()
    }
    /// 요청 한 건의 메서드·식별자·소요 시간·오류 분류를 기록하는 공통 진입점입니다.
    /// 요청 인수와 응답 본문은 로그에 넣지 않고 전송·검증은 request_inner에 맡깁니다.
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
    /// 허용된 조회 메서드와 안전한 인수를 검사한 후 JSON-RPC 요청을 전송합니다.
    /// 같은 id의 result를 반환하고 error·잘못된 JSON·연결 종료·시간 초과는 오류로 전달합니다.
    /// 대기 중 토큰 알림은 처리하지만, id와 method가 함께 있는 서버 요청에는 응답하지 않습니다.
    /// 조회도 소켓에는 요청을 씁니다. 여기서 읽기 전용은 Codex 작업을 변경하는 API를 호출하지 않는 뜻입니다.
    fn request_inner(&mut self, method: &str, params: Value) -> Result<Value> {
        ensure!(
            matches!(
                method,
                "initialize"
                    | "thread/loaded/list"
                    | "thread/read"
                    | "thread/turns/list"
                    | "thread/items/list"
                    | "thread/queue/list"
                    | "thread/list"
                    | "account/rateLimits/read"
            ),
            "Read-only method allowlist rejected {method}"
        );
        if matches!(method, "thread/items/list" | "thread/queue/list") {
            ensure!(
                params["threadId"].as_str().is_some_and(|s| !s.is_empty()),
                "Missing thread ID"
            );
            ensure!(
                params["limit"] == 100
                    || (method == "thread/items/list"
                        && params["limit"] == 1
                        && params["cursor"].is_null()),
                "Invalid activity page size"
            );
            ensure!(
                params["cursor"].is_null() || params["cursor"].is_string(),
                "Invalid activity cursor"
            );
            let allowed = if method == "thread/items/list" {
                ensure!(
                    params["turnId"].as_str().is_some_and(|s| !s.is_empty())
                        && params["sortDirection"] == "desc",
                    "Invalid item scope"
                );
                &["threadId", "turnId", "limit", "cursor", "sortDirection"][..]
            } else {
                ensure!(
                    self.experimental,
                    "Queue requires its dedicated experimental connection"
                );
                &["threadId", "limit", "cursor"][..]
            };
            ensure!(
                params
                    .as_object()
                    .is_some_and(|p| p.keys().all(|k| allowed.contains(&k.as_str()))),
                "Unexpected activity parameter"
            );
        }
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
        // 안전 조건을 통과한 뒤에만 번호를 부여하고 네트워크에 씁니다.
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
                    // method와 id가 함께 있으면 서버가 우리에게 응답을 요구한 요청입니다. 승인 등에는 참여하지 않습니다.
                    ensure!(
                        response.get("method").is_none() || response.get("id").is_none(),
                        "Unexpected server request; refusing to participate"
                    );
                    // 알림에는 응답 id가 없으므로 요청 응답과 분리해 처리합니다.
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
                        return Err(ApiError {
                            display: format!("{method} API error: {error}"),
                            code: error["code"].as_i64().unwrap_or(0),
                            message: error["message"].as_str().unwrap_or("API error").to_owned(),
                        }
                        .into());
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
    /// thread/tokenUsage/updated의 threadId·turnId·tokenUsage만 해석해 메모리에 보관합니다.
    /// 잘못된 알림은 무시하고 Thread별 최근 수신값을 최대 1000개 유지합니다. RPC 응답은 보내지 않습니다.
    fn notification(&mut self, message: &Value) {
        if let Some(note) = crate::activity::EventNote::parse(message) {
            if self.activity_events.len() >= 128 {
                self.activity_events.remove(0);
            }
            self.activity_events.push(note);
        }
        if message["method"] != "thread/tokenUsage/updated" {
            return;
        }
        let notification =
            serde_json::from_value::<TokenUsageNotification>(message["params"].clone());
        match notification {
            Ok(notification)
                if !notification.thread_id.is_empty() && !notification.turn_id.is_empty() =>
            {
                // Thread마다 하나만 보관합니다. 한도에 이르면 BTreeMap의 키 순서상 첫 항목을 제거합니다.
                // 시간순 캐시가 아니므로 가장 오래된 수신값을 고르는 동작으로 해석하면 안 됩니다.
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
    /// 이 연결에서 수신한 토큰 스냅샷 맵을 읽기 전용 참조로 반환합니다.
    /// `&`를 반환하므로 맵을 복제하거나 호출자에게 소유권을 넘기지 않습니다.
    pub fn token_usage(&self) -> &BTreeMap<String, TokenUsageObservation> {
        &self.token_usage
    }
    /// 최신 턴 한 건만 읽습니다. 본문은 로그/디스크에 저장하지 않습니다.
    pub(crate) fn activity_turn(&mut self, id: &str, full: bool) -> Result<Value> {
        self.request("thread/turns/list", json!({"threadId":id,"cursor":null,"limit":1,"sortDirection":"desc","itemsView":if full {"full"} else {"notLoaded"}}))
    }
    pub(crate) fn activity_items(
        &mut self,
        id: &str,
        turn: &str,
        cursor: Option<&str>,
    ) -> Result<Value> {
        self.request(
            "thread/items/list",
            json!({"threadId":id,"turnId":turn,"cursor":cursor,"limit":100,"sortDirection":"desc"}),
        )
    }
    pub(crate) fn latest_item(&mut self, id: &str, turn: &str) -> Result<Value> {
        self.request(
            "thread/items/list",
            json!({"threadId":id,"turnId":turn,"cursor":null,"limit":1,"sortDirection":"desc"}),
        )
    }
    pub(crate) fn activity_queue(&mut self, id: &str) -> Result<Value> {
        self.request(
            "thread/queue/list",
            json!({"threadId":id,"cursor":null,"limit":100}),
        )
    }
    pub(crate) fn take_activity_events(&mut self) -> Vec<crate::activity::EventNote> {
        std::mem::take(&mut self.activity_events)
    }
    /// account/rateLimits/read에 excludeResetCreditDetails:true만 보내 한도를 읽습니다.
    /// rateLimits와 선택적 rateLimitsByLimitId를 해석·검증하며 미지원/형식 오류를 0 사용량으로 바꾸지 않습니다.
    /// 데몬이 계정 서비스에 조회할 수 있으나 로그인·한도 초기화·credit 소비는 요청하지 않습니다.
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
    /// Thread ID 하나의 메타데이터를 읽고 실패 시 ID와 오류 분류만 기록합니다.
    /// 실패를 가짜 Inactive 상태로 바꾸지 않고 호출자에게 그대로 전달합니다.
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
    /// thread/read에 threadId와 includeTurns:false를 보내 result.thread를 해석합니다.
    /// 응답 ID가 요청과 다르면 오류입니다. path는 기록 읽기 보완용이며 세션을 로드·재개하는 요청은 없습니다.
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
    /// thread/loaded/list를 limit:100과 후속 cursor로 조회해 data의 ID들을 합칩니다.
    /// Loaded는 데몬 메모리에 올라온 Thread 집합이며 터미널 창이나 PID 목록이 아닙니다.
    pub fn loaded_ids(&mut self) -> Result<Vec<String>> {
        self.pages("thread/loaded/list", json!({"limit":100}))
    }
    /// thread/turns/list에 threadId·cursor·limit:20·sortDirection:desc·itemsView:full을 보내 한 페이지를 읽습니다.
    /// cursor=None은 JSON null이 되어 최신 페이지를 요청하며, 다음 위치는 응답 nextCursor를 그대로 사용합니다.
    /// data와 nextCursor를 담은 JSON을 반환하고 메시지 해석은 history::parse에 맡깁니다.
    /// 연결/API 오류는 Err로 전달합니다. 세션 재개나 턴 시작 요청은 없으며 본문을 로그에 기록하지 않습니다.
    pub(crate) fn conversation(&mut self, id: &str, cursor: Option<&str>) -> Result<Value> {
        self.request("thread/turns/list", json!({"threadId":id,"cursor":cursor,"limit":20,"sortDirection":"desc","itemsView":"full"}))
    }
    /// Exec discovery uses the state index only. Never repair records by scanning logs.
    pub(crate) fn exec_page(
        &mut self,
        cursor: Option<&str>,
    ) -> Result<(Vec<Thread>, Option<String>)> {
        let page: Page<Thread> = serde_json::from_value(self.request(
            "thread/list",
            json!({
                "limit":100,"cursor":cursor,"sortKey":"updated_at","sortDirection":"desc",
                "modelProviders":[],"sourceKinds":["exec"],"useStateDbOnly":true
            }),
        )?)?;
        ensure!(
            page.data.len() <= 100
                && page
                    .next_cursor
                    .as_deref()
                    .is_none_or(|v| !v.is_empty() && Some(v) != cursor),
            "Invalid exec page"
        );
        Ok((
            page.data
                .into_iter()
                .filter(|t| t.is_exec() && !t.id.is_empty())
                .collect(),
            page.next_cursor,
        ))
    }

    /// thread/list를 DB-only·생성일 정렬·빈 modelProviders·페이지 크기 100으로 조회합니다.
    /// data의 Thread들을 반환하며 오류 시 파일 스캔/복구 방식으로 폴백하지 않습니다.
    /// DB-only는 요청 조건이며 서버 내부 파일 무변경을 이 함수만으로 입증하지는 않습니다.
    pub fn stored(&mut self) -> Result<Vec<Thread>> {
        self.pages(
            "thread/list",
            json!({"limit":100,"useStateDbOnly":true,"sortKey":"created_at","modelProviders":[]}),
        )
    }
    /// data와 nextCursor를 가진 페이지를 끝까지 모아 반환하는 공통 조회 함수입니다.
    /// `T: DeserializeOwned`는 JSON을 소유권 있는 T 값으로 변환할 수 있어야 한다는 제약입니다.
    /// 빈/반복 cursor, 잘못된 응답, 1000페이지 초과는 오류이며 부분 결과를 정상 반환하지 않습니다.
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
                    // 서버가 준 cursor를 다음 페이지에 그대로 전달하며 직접 계산하지 않습니다.
                    params["cursor"] = json!(cursor);
                }
            }
        }
        bail!("Pagination exceeded 1000 pages")
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    /// 대화 페이지의 고정 조회 인수와 최초 null/후속 문자열 cursor 전달을 모의 서버로 확인합니다.
    #[test]
    fn conversation_page_uses_safe_request() {
        let (mut client, worker) = mock(|mut ws| {
            for cursor in [Value::Null, json!("older")] {
                let req = receive(&mut ws);
                assert_eq!(req["method"], "thread/turns/list");
                assert_eq!(
                    req["params"],
                    json!({"threadId":"mock","cursor":cursor,"limit":20,"sortDirection":"desc","itemsView":"full"})
                );
                reply(
                    &mut ws,
                    req["id"].clone(),
                    json!({"data":[],"nextCursor":null}),
                );
            }
        });
        client.conversation("mock", None).unwrap();
        client.conversation("mock", Some("older")).unwrap();
        worker.join().unwrap();
    }
    use std::net::{TcpListener, TcpStream};
    /// 실제 데몬 대신 임의의 로컬 TCP 포트에 모의 WebSocket 서버와 테스트 클라이언트를 만듭니다.
    pub(crate) fn mock(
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
                experimental: false,
                activity_events: Vec::new(),
            },
            worker,
        )
    }
    /// 모의 서버가 받은 텍스트 프레임을 JSON 값으로 읽습니다. 잘못된 시험 데이터는 즉시 테스트를 실패시킵니다.
    pub(crate) fn receive(ws: &mut WebSocket<TcpStream>) -> Value {
        serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap()
    }
    /// 요청 id를 복사한 JSON-RPC 성공 응답을 모의 서버에서 전송합니다.
    pub(crate) fn reply(ws: &mut WebSocket<TcpStream>, id: Value, result: Value) {
        ws.send(Message::Text(
            json!({"id":id,"result":result}).to_string().into(),
        ))
        .unwrap();
    }
    #[test]
    /// 핸드셰이크·여러 페이지 조회·메타데이터 읽기가 예상 조회 요청만 보내는지 검증합니다.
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
    /// DB-only 목록 오류가 빈 목록 성공으로 숨겨지지 않는지 검증합니다.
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
    /// 변경 API와 안전 조건이 빠진 조회가 네트워크 전송 단계 전에 거부되는지 검증합니다.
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
    /// 계정 조회 인수·주간 한도 해석과 API/형식 오류의 분리를 검증합니다.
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
    /// 알림을 Thread별로 구분·교체하고 음수 토큰을 거부하며 누적값을 사용하지 않는지 검증합니다.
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
        assert_eq!(client.token_usage()["mock-a"].usage.total, Some(1_000_000));
        assert_eq!(client.token_usage()["mock-a"].usage.last.input_tokens, 300);
        assert_eq!(client.token_usage()["mock-b"].usage.last.input_tokens, 200);
        assert_eq!(
            client.token_usage()["mock-a"].usage.model_context_window,
            Some(256000)
        );
        worker.join().unwrap();
    }

    #[test]
    /// 서버가 승인 요청을 보내면 참여를 거부하고 오류를 반환하는지 검증합니다.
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
    /// JSON 문법이 깨진 응답을 정상 목록으로 취급하지 않는지 검증합니다.
    fn malformed_response_fails() {
        let (mut client, worker) = mock(|mut ws| {
            receive(&mut ws);
            ws.send(Message::Text("{bad json".into())).unwrap();
        });
        assert!(client.loaded_ids().is_err());
        worker.join().unwrap();
    }
    #[test]
    /// 페이지 cursor 반복과 WebSocket 종료가 명시적 오류가 되는지 검증합니다.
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
    /// 버전이 알려지지 않았거나 없어도 안전한 조회는 수행하고 응답을 검증하는지 확인합니다.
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

/// Preserve API error codes so only unsupported-method errors trigger compatibility fallback.
#[derive(Debug)]
pub(crate) struct ApiError {
    display: String,
    pub code: i64,
    pub message: String,
}
impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.display)
    }
}
impl std::error::Error for ApiError {}
pub(crate) fn unsupported(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ApiError>()
        .is_some_and(|e| e.code == -32601)
}

/// Restrict additional-information frames/messages before allocating full JSON responses.
fn limit_activity_response<S: Read + Write>(ws: &mut WebSocket<S>) {
    ws.set_config(|config| {
        config.max_message_size = Some(8 * 1024 * 1024);
        config.max_frame_size = Some(8 * 1024 * 1024);
    });
}

#[cfg(test)]
mod activity_transport_tests {
    use super::tests::{mock, receive, reply};
    use super::*;
    #[test]
    fn queue_connection_only_opts_into_experimental_and_reads() {
        let (mut client, server) = mock(|mut ws| {
            let r = receive(&mut ws);
            assert_eq!(r["params"]["capabilities"], json!({"experimentalApi":true}));
            reply(&mut ws, r["id"].clone(), json!({}));
            assert_eq!(receive(&mut ws)["method"], "initialized");
            let r = receive(&mut ws);
            assert_eq!(r["method"], "thread/queue/list");
            assert_eq!(
                r["params"],
                json!({"threadId":"t","limit":100,"cursor":null})
            );
            reply(&mut ws, r["id"].clone(), json!({"data":[]}));
        });
        assert!(client.activity_queue("t").is_err());
        client.experimental = true;
        client.initialize().unwrap();
        client.activity_queue("t").unwrap();
        server.join().unwrap();
    }
    #[test]
    fn unsafe_new_methods_and_parameters_never_reach_transport() {
        let (mut client, server) = mock(|_| {});
        for method in [
            "thread/goal/get",
            "thread/goal/set",
            "thread/queue/add",
            "thread/queue/start",
            "turn/steer",
        ] {
            assert!(client.request(method, json!({})).is_err());
        }
        assert!(client.request("thread/items/list",json!({"threadId":"t","turnId":"a","limit":100,"cursor":null,"sortDirection":"desc","repair":true})).is_err());
        assert_eq!(client.next_id, 0);
        server.join().unwrap();
    }
    #[test]
    fn oversized_additional_response_is_rejected() {
        let (mut client, server) = mock(|mut ws| {
            let r = receive(&mut ws);
            let _ = ws.send(Message::Text(
                json!({"id":r["id"],"result":{"data":"x".repeat(8*1024*1024)}})
                    .to_string()
                    .into(),
            ));
        });
        limit_activity_response(&mut client.ws);
        let error = client.activity_turn("t", false).unwrap_err();
        assert!(!unsupported(&error));
        assert!(error.to_string().contains("too long") || error.to_string().contains("capacity"));
        // Rejecting the frame header leaves the mock sender blocked until the client disconnects.
        drop(client);
        server.join().unwrap();
    }
}
