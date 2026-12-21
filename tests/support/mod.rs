//! 합성 응답만 사용하는 UDS/WebSocket 테스트 서버. 연결 대기와 읽기 모두 시간을 제한합니다.
use serde_json::{Value, json};
use std::{
    io, thread,
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket};

#[cfg(unix)]
pub use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(windows)]
pub use uds_windows::{UnixListener, UnixStream};

pub const WAIT: Duration = Duration::from_secs(12);
pub type MockSocket = WebSocket<UnixStream>;

/// 테스트 소켓만 열고 비차단 accept를 설정합니다. 실제 Codex 소켓은 사용하지 않습니다.
pub fn listener(path: &std::path::Path) -> UnixListener {
    let listener = UnixListener::bind(path).unwrap();
    listener.set_nonblocking(true).unwrap();
    listener
}
/// 제한 시간 동안 시험 연결을 기다린 뒤 WebSocket과 initialize/initialized를 처리합니다.
pub fn accept(listener: &UnixListener) -> MockSocket {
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
pub fn receive(ws: &mut MockSocket, method: &str) -> Value {
    let request: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
    assert_eq!(
        request["method"], method,
        "Unexpected/mutating method in read-only recovery test"
    );
    request
}
/// 요청 ID에 대응하는 JSON-RPC 성공 응답을 모의 소켓에 보냅니다.
pub fn reply(ws: &mut MockSocket, request: &Value, result: Value) {
    ws.send(Message::Text(
        json!({"id":request["id"],"result":result})
            .to_string()
            .into(),
    ))
    .unwrap();
}
