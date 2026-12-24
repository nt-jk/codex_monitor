//! API 토큰 알림이 없을 때 데몬이 반환한 해당 세션 파일에서 토큰 통계만 읽는 보완 경로입니다.
//! 경로·파일명·헤더 ID를 검증하고 헤더/꼬리를 각각 최대 1 MiB만 읽습니다. 파일 검색·수정은 하지 않습니다.

//! Fallback for metadata-only observers: read the daemon-provided session file,
//! never discover files, resume a session, or open a Codex DB/config for writing.
use crate::{
    model::Thread,
    usage::{ThreadTokenUsage, TokenUsageBreakdown, TokenUsageObservation, TokenUsageSource},
};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::{
    fs::OpenOptions,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
};

const MAX_HEADER: u64 = 1024 * 1024;
const MAX_TAIL: u64 = 1024 * 1024;

/// Thread에 데몬이 제공한 path가 있으면 제한된 기록 조회를 수행합니다.
/// `Result<Option<_>>`는 오류, 정상 조회했지만 값 없음, 값 있음의 세 경우를 구분합니다.
pub(crate) fn context(thread: &Thread) -> Result<Option<TokenUsageObservation>> {
    let Some(path) = &thread.rollout_path else {
        return Ok(None);
    };
    read_context(&thread.id, path, &crate::client::codex_home()?)
}

#[derive(Deserialize)]
struct Header {
    #[serde(rename = "type")]
    kind: String,
    payload: Identity,
}
#[derive(Deserialize)]
struct Identity {
    id: String,
}
#[derive(Deserialize)]
struct Record {
    timestamp: DateTime<Utc>,
    #[serde(rename = "type")]
    kind: String,
    payload: TokenEvent,
}
#[derive(Deserialize)]
struct TokenEvent {
    #[serde(rename = "type")]
    kind: String,
    info: Option<TokenInfo>,
}
#[derive(Deserialize)]
struct TokenInfo {
    model_context_window: Option<u64>,
    last_token_usage: LastUsage,
    total_token_usage: Option<serde_json::Value>,
}
#[derive(Deserialize)]
struct LastUsage {
    input_tokens: u64,
    output_tokens: u64,
    total_tokens: Option<u64>,
}

/// ID·로컬 절대 경로·sessions 경계·파일명을 검사한 뒤 파일을 읽기 전용으로 엽니다.
/// 이어서 같은 열린 파일의 session_meta 헤더 ID를 확인해 다른 세션의 기록을 거부합니다.
/// 완결된 꼬리 줄을 역순으로 검사해 최근 token_count의 last_token_usage와 기록 시각을 반환합니다.
/// 경로/파일/헤더 오류는 Err, 유효한 통계가 없으면 Ok(None)이며 원본 파일에는 쓰지 않습니다.
fn read_context(id: &str, path: &Path, home: &Path) -> Result<Option<TokenUsageObservation>> {
    ensure!(
        !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "Invalid thread identifier"
    );
    ensure!(path.is_absolute(), "Session path is not local/absolute");
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        ensure!(
            matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))),
            "Session record must be a local disk path"
        );
    }
    // canonicalize로 링크를 해석한 뒤 실제 파일이 허용된 세션 저장 범위 안인지 검사합니다.
    let home = home
        .canonicalize()
        .context("Cannot validate session storage root")?;
    let path = path
        .canonicalize()
        .context("Cannot resolve session record")?;
    let in_session_root = ["sessions", "archived_sessions"].iter().any(|name| {
        home.join(name)
            .canonicalize()
            .is_ok_and(|root| root.starts_with(&home) && path.starts_with(&root))
    });
    ensure!(in_session_root, "Session record is outside session storage");
    ensure!(
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(
                |name| name.starts_with("rollout-") && name.ends_with(&format!("-{id}.jsonl"))
            ),
        "Session record filename does not match thread"
    );
    let mut options = OpenOptions::new();
    options.read(true); // No write, append, create, truncate, repair or locks.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1 | 2 | 4); // Allow the existing writer and rename/delete.
    }
    let mut file = options.open(path).context("Cannot read session record")?;
    ensure!(
        file.metadata()?.is_file(),
        "Session record is not a regular file"
    );
    // 같은 열린 파일에서 헤더 ID를 확인해 이름만 같은 다른 세션 파일을 거부합니다.
    let mut header = Vec::new();
    // &mut file을 잠깐 빌려 take로 읽을 양만 제한하며, 파일 소유권은 아래 꼬리 조회까지 유지합니다.
    BufReader::new((&mut file).take(MAX_HEADER)).read_until(b'\n', &mut header)?;
    ensure!(
        header.last() == Some(&b'\n'),
        "Incomplete or oversized session header"
    );
    let header: Header = serde_json::from_slice(&header).context("Invalid session header")?;
    ensure!(
        header.kind == "session_meta" && header.payload.id == id,
        "Session header identity mismatch"
    );

    let length = file.metadata()?.len();
    // 파일 전체가 커도 마지막 최대 1 MiB만 읽습니다. 오래된 기록은 못 찾을 수 있습니다.
    let start = length.saturating_sub(MAX_TAIL);
    file.seek(SeekFrom::Start(start))?;
    let mut tail = Vec::new();
    (&mut file).take(length - start).read_to_end(&mut tail)?;
    // 파일 중간부터 읽었다면 첫 조각은 잘린 JSON일 수 있으므로 첫 줄 경계까지 버립니다.
    let tail = if start > 0 {
        tail.splitn(2, |byte| *byte == b'\n')
            .nth(1)
            .unwrap_or_default()
    } else {
        &tail
    };
    let end = tail.iter().rposition(|byte| *byte == b'\n').unwrap_or(0);
    // 쓰는 도중인 마지막 미완성 줄을 제외합니다. 타입에 맞지 않는 줄도 건너뛰며
    // 본문 문자열을 결과나 로그에 넘기지 않습니다. 꼬리에 통계가 없으면 None입니다.
    for line in tail[..end].split(|byte| *byte == b'\n').rev() {
        let Ok(record) = serde_json::from_slice::<Record>(line) else {
            continue;
        };
        if record.kind != "event_msg" || record.payload.kind != "token_count" {
            continue;
        }
        let Some(info) = record.payload.info else {
            continue;
        };
        return Ok(Some(TokenUsageObservation {
            usage: ThreadTokenUsage {
                last: TokenUsageBreakdown {
                    input_tokens: info.last_token_usage.input_tokens,
                    output_tokens: info.last_token_usage.output_tokens,
                    total_tokens: info.last_token_usage.total_tokens,
                },
                total: info
                    .total_token_usage
                    .and_then(|v| v["total_tokens"].as_u64()),
                model_context_window: info.model_context_window,
            },
            received: record.timestamp,
            source: TokenUsageSource::SessionLog,
        }));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{fs, io::Write, path::PathBuf};

    const ID: &str = "mock-context";
    /// 가짜 Thread ID로 session_meta 헤더 한 줄을 만듭니다.
    fn header(id: &str) -> String {
        format!(
            "{}\n",
            json!({"type":"session_meta","payload":{"id":id,"unrelated":"private text"}})
        )
    }
    /// 최근 사용량과 일부러 큰 누적값을 함께 넣은 시험 token_count 레코드를 만듭니다.
    fn count(input: i64, window: Option<u64>) -> String {
        format!(
            "{}\n",
            json!({"timestamp":"2026-11-12T08:56:31.919Z","type":"event_msg","payload":{
                "type":"token_count","info":{"last_token_usage":{"input_tokens":input,"output_tokens":774,"total_tokens":input+774},
                    "total_token_usage":{"input_tokens":9999999,"total_tokens":10000000},"model_context_window":window}
            }})
        )
    }
    /// 전달받은 시험 루트 아래에 가짜 세션 파일을 생성합니다. 실제 Codex 저장소는 사용하지 않습니다.
    fn fixture(root: &Path, section: &str, data: &str) -> PathBuf {
        let dir = root.join(section).join("2026/11/12");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("rollout-example-{ID}.jsonl"));
        fs::write(&path, data).unwrap();
        path
    }
    #[test]
    /// 가장 최근 통계를 읽고 파일 내용은 유지하며 내부 path가 CLI JSON에서 빠지는지 검증합니다.
    fn reads_latest_recorded_snapshot_without_changing_session_file() {
        let root = crate::storage::test_dir();
        let data = header(ID) + &count(123, Some(760000)) + &count(271478, Some(760000));
        let path = fixture(root.path(), "sessions", &data);
        let usage = read_context(ID, &path, root.path()).unwrap().unwrap();
        assert_eq!(usage.source, TokenUsageSource::SessionLog);
        assert_eq!(usage.usage.model_context_window, Some(760000));
        assert_eq!(usage.usage.last.input_tokens, 271478);
        assert_eq!(usage.usage.total, Some(10_000_000));
        assert_eq!(usage.received.to_rfc3339(), "2026-11-12T08:56:31.919+00:00");
        assert_eq!(fs::read_to_string(&path).unwrap(), data);
        let thread: Thread = serde_json::from_value(
            json!({"id":ID,"createdAt":0,"status":{"type":"idle"},"path":path}),
        )
        .unwrap();
        assert!(thread.rollout_path.is_some());
        assert!(serde_json::to_value(thread).unwrap().get("path").is_none());
    }
    #[test]
    /// 가짜 파일을 쓰는 핸들이 열린 상태에서도 읽을 수 있고 미완성 마지막 줄은 무시하는지 검증합니다.
    fn does_not_block_an_existing_writer_and_ignores_partial_appends() {
        let root = crate::storage::test_dir();
        let path = fixture(
            root.path(),
            "sessions",
            &(header(ID) + &count(100, Some(760000))),
        );
        let mut writer = OpenOptions::new().append(true).open(&path).unwrap();
        let new_record = count(200, Some(760000));
        writer.write_all(&new_record.as_bytes()[..20]).unwrap();
        writer.flush().unwrap();
        assert_eq!(
            read_context(ID, &path, root.path())
                .unwrap()
                .unwrap()
                .usage
                .last
                .input_tokens,
            100
        );
        writer.write_all(&new_record.as_bytes()[20..]).unwrap();
        writer.flush().unwrap();
        assert_eq!(
            read_context(ID, &path, root.path())
                .unwrap()
                .unwrap()
                .usage
                .last
                .input_tokens,
            200
        );
    }
    #[test]
    /// 다른 ID·허용 영역 밖·상대/없는 경로를 거부하고 없는 파일을 만들지 않는지 검증합니다.
    fn rejects_wrong_identity_and_paths_outside_session_storage() {
        let root = crate::storage::test_dir();
        let path = fixture(
            root.path(),
            "sessions",
            &(header("another-thread") + &count(123, Some(760000))),
        );
        assert!(read_context(ID, &path, root.path()).is_err());
        let outside = fixture(
            root.path(),
            "other",
            &(header(ID) + &count(123, Some(760000))),
        );
        assert!(read_context(ID, &outside, root.path()).is_err());
        assert!(read_context("../escape", &path, root.path()).is_err());
        assert!(read_context(ID, Path::new("relative.jsonl"), root.path()).is_err());
        let missing = path.with_file_name(format!("rollout-missing-{ID}.jsonl"));
        assert!(read_context(ID, &missing, root.path()).is_err());
        assert!(!missing.exists());
    }
    #[test]
    /// 꼬리 읽기 한도 밖의 오래된 토큰값을 찾아 전체 파일을 스캔하지 않는지 검증합니다.
    fn bounded_tail_never_scans_entire_history_for_an_old_snapshot() {
        let root = crate::storage::test_dir();
        let old = header(ID) + &count(123, Some(760000));
        let path = fixture(root.path(), "sessions", &old);
        let mut writer = OpenOptions::new().append(true).open(&path).unwrap();
        writer
            .write_all(&vec![b'x'; (MAX_TAIL + 100) as usize])
            .unwrap();
        writer.write_all(b"\n").unwrap();
        assert!(read_context(ID, &path, root.path()).unwrap().is_none());
        writer
            .write_all(count(456, Some(760000)).as_bytes())
            .unwrap();
        assert_eq!(
            read_context(ID, &path, root.path())
                .unwrap()
                .unwrap()
                .usage
                .last
                .input_tokens,
            456
        );
    }
    #[test]
    /// 잘못된 줄·음수 토큰을 건너뛰고 한도 누락을 실제 0으로 바꾸지 않는지 검증합니다.
    fn missing_and_malformed_data_do_not_become_zero_context() {
        let root = crate::storage::test_dir();
        let path = fixture(
            root.path(),
            "archived_sessions",
            &(header(ID) + "{partial\n" + &count(-1, Some(760000))),
        );
        assert!(read_context(ID, &path, root.path()).unwrap().is_none());
        fs::write(&path, header(ID) + &count(123, None)).unwrap();
        let usage = read_context(ID, &path, root.path()).unwrap().unwrap();
        assert!(usage.usage.model_context_window.is_none());
        assert_eq!(usage.usage.last.input_tokens, 123);
    }
}
