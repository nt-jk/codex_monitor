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
}
#[derive(Deserialize)]
struct LastUsage {
    input_tokens: u64,
    output_tokens: u64,
    total_tokens: Option<u64>,
}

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
    let mut header = Vec::new();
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
    let start = length.saturating_sub(MAX_TAIL);
    file.seek(SeekFrom::Start(start))?;
    let mut tail = Vec::new();
    (&mut file).take(length - start).read_to_end(&mut tail)?;
    let tail = if start > 0 {
        tail.splitn(2, |byte| *byte == b'\n')
            .nth(1)
            .unwrap_or_default()
    } else {
        &tail
    };
    let end = tail.iter().rposition(|byte| *byte == b'\n').unwrap_or(0);
    // Ignore the writer's unfinished last line. Unknown/message records are
    // ignored by typed deserialization; never return or log conversation text.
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
    fn header(id: &str) -> String {
        format!(
            "{}\n",
            json!({"type":"session_meta","payload":{"id":id,"unrelated":"private text"}})
        )
    }
    fn count(input: i64, window: Option<u64>) -> String {
        format!(
            "{}\n",
            json!({"timestamp":"2026-11-12T08:56:31.919Z","type":"event_msg","payload":{
                "type":"token_count","info":{"last_token_usage":{"input_tokens":input,"output_tokens":774,"total_tokens":input+774},
                    "total_token_usage":{"input_tokens":9999999},"model_context_window":window}
            }})
        )
    }
    fn fixture(root: &Path, section: &str, data: &str) -> PathBuf {
        let dir = root.join(section).join("2026/11/12");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("rollout-example-{ID}.jsonl"));
        fs::write(&path, data).unwrap();
        path
    }
    #[test]
    fn reads_latest_recorded_snapshot_without_changing_session_file() {
        let root = crate::storage::test_dir();
        let data = header(ID) + &count(123, Some(760000)) + &count(271478, Some(760000));
        let path = fixture(root.path(), "sessions", &data);
        let usage = read_context(ID, &path, root.path()).unwrap().unwrap();
        assert_eq!(usage.source, TokenUsageSource::SessionLog);
        assert_eq!(usage.usage.model_context_window, Some(760000));
        assert_eq!(usage.usage.last.input_tokens, 271478);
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
