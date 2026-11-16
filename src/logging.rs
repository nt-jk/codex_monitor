//! 뷰어 전용 JSONL 진단 로그를 EXE 옆 logs에 기록하고 크기·보존 개수를 관리합니다.
//! OnceLock은 전역 상태를 한 번 초기화하고 Mutex는 여러 조회 스레드의 쓰기를 조율합니다.

//! Viewer-only JSONL diagnostics, always beside the executable. No OS log service.
use chrono::Utc;
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const MAX_BYTES: u64 = 5 * 1024 * 1024;
const KEEP_FILES: usize = 5;
// Option<Writer>가 None이면 기록 불가 상태이며, 오류 안내를 남기고 앱은 계속 동작합니다.
static LOGGER: OnceLock<Mutex<State>> = OnceLock::new();

#[derive(Default)]
struct State {
    writer: Option<Writer>,
    error: Option<String>,
}
struct Writer {
    dir: PathBuf,
    session: String,
    part: u64,
    file: File,
    bytes: u64,
    limit: u64,
}

impl Writer {
    /// 로그 폴더를 준비하고 실행 시각·PID로 구분되는 첫 파일을 만든 뒤 오래된 로그를 정리합니다.
    fn open(dir: PathBuf, limit: u64) -> io::Result<Self> {
        crate::storage::prepare_directory(&dir).map_err(io::Error::other)?;
        let session = format!(
            "{}-{}",
            Utc::now().format("%Y%m%dT%H%M%S%.9fZ"),
            std::process::id()
        );
        let file = Self::create(&dir, &session, 0)?;
        let writer = Self {
            dir,
            session,
            part: 0,
            file,
            bytes: 0,
            limit,
        };
        writer.prune()?;
        Ok(writer)
    }
    /// 기존 파일을 덮어쓰지 않는 create_new로 로그 한 조각을 엽니다.
    /// Windows에서는 읽기 공유만 허용해 실행 중인 로그가 다른 뷰어에 의해 삭제되는 것을 막습니다.
    fn create(dir: &Path, session: &str, part: u64) -> io::Result<File> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        // Active logs cannot be deleted by another viewer's retention pass.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // FILE_SHARE_READ only
        }
        options.open(dir.join(format!("monitor-{session}-{part:06}.jsonl")))
    }
    /// monitor-*.jsonl 일반 파일을 이름순으로 정리해 최근 5개 보존을 시도합니다.
    /// 잠겨 있거나 이미 사라진 파일은 건너뛰므로 동시 실행 중에는 일시적으로 5개를 넘을 수 있습니다.
    fn prune(&self) -> io::Result<()> {
        let mut files = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("monitor-")
                && name.ends_with(".jsonl")
                && entry.file_type()?.is_file()
            {
                files.push(entry.path());
            }
        }
        files.sort();
        let remove = files.len().saturating_sub(KEEP_FILES);
        for path in files.into_iter().take(remove) {
            // Another running viewer can hold this file open. Retry next rotation/start.
            if let Err(error) = fs::remove_file(path)
                && error.kind() != io::ErrorKind::PermissionDenied
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(error);
            }
        }
        Ok(())
    }
    /// 시각·실행 식별자·이벤트·필드를 JSON 한 줄로 기록합니다.
    /// 파일 크기 제한을 넘기기 전에 회전하고, 한 레코드 자체가 너무 크면 오류를 반환합니다.
    fn write(&mut self, event: &str, fields: Value) -> io::Result<()> {
        let mut bytes = serde_json::to_vec(&json!({
            "time":Utc::now().to_rfc3339(), "session":self.session,
            "event":event, "fields":fields
        }))?;
        bytes.push(b'\n');
        if bytes.len() as u64 > self.limit {
            return Err(io::Error::other("Diagnostic record exceeds log size limit"));
        }
        if self.bytes + bytes.len() as u64 > self.limit {
            self.part += 1;
            self.file = Self::create(&self.dir, &self.session, self.part)?;
            self.bytes = 0;
            self.prune()?;
        }
        self.file.write_all(&bytes)?;
        self.file.flush()?;
        self.bytes += bytes.len() as u64;
        Ok(())
    }
}

/// 개발 로그가 켜진 경우에만 전역 로거와 panic 위치 기록 훅을 초기화합니다.
/// 로그를 열 수 없어도 앱 실행은 계속하며 오류 문자열을 UI/CLI가 확인하도록 보관합니다.
pub fn init(enabled: bool) {
    // Disabled means no path checks, directory creation, retention, or panic hook changes.
    if !enabled {
        return;
    }
    let result = (|| -> anyhow::Result<Writer> {
        let dir = crate::storage::directory("logs")?;
        Ok(Writer::open(dir, MAX_BYTES)?)
    })();
    let state = match result {
        Ok(writer) => State {
            writer: Some(writer),
            error: None,
        },
        Err(error) => State {
            writer: None,
            error: Some(format!("LOGGING DISABLED: {error:#}")),
        },
    };
    let _ = LOGGER.set(Mutex::new(state));
    event(
        "app_start",
        json!({"version":env!("CARGO_PKG_VERSION"), "os":std::env::consts::OS, "pid":std::process::id()}),
    );
    let previous = std::panic::take_hook();
    // move는 기존 훅의 소유권을 새 클로저로 넘겨 init 함수가 끝난 뒤에도 호출할 수 있게 합니다.
    std::panic::set_hook(Box::new(move |info| {
        // Panic payloads can include server responses or conversation content.
        event(
            "panic",
            json!({"location":info.location().map(|p| format!("{}:{}:{}", p.file(),p.line(),p.column()))}),
        );
        previous(info);
    }));
}

/// 초기화된 로거에 이벤트를 기록합니다. 호출자는 민감한 본문을 fields에 넣지 않아야 합니다.
/// Mutex로 동시 쓰기를 직렬화하고 쓰기 오류가 나면 이 실행의 로깅을 비활성화합니다.
pub fn event(kind: &str, fields: Value) {
    if let Some(logger) = LOGGER.get()
        && let Ok(mut state) = logger.lock()
    {
        let result = state
            .writer
            .as_mut()
            .map(|writer| writer.write(kind, fields));
        if let Some(Err(error)) = result {
            state.error = Some(format!("LOGGING DISABLED: {error}"));
            state.writer = None;
        }
    }
}
/// UI/CLI에 표시할 로깅 실패 메시지를 복제해 반환합니다. 실패가 없으면 None입니다.
pub fn error() -> Option<String> {
    LOGGER
        .get()
        .and_then(|logger| logger.lock().ok()?.error.clone())
}

/// Deliberately excludes Display messages: API errors may contain user content.
/// 오류 객체의 종류·코드 등 진단 정보만 JSON으로 추립니다.
/// 서버 오류 문구에는 대화가 섞일 수 있어 Display 원문은 로그용 결과에서 제외합니다.
pub fn failure(error: &anyhow::Error) -> Value {
    // anyhow가 감싼 구체적인 오류 타입을 빌려 확인하며, 분류할 수 없으면 일반 범주만 남깁니다.
    if let Some(error) = error.downcast_ref::<io::Error>() {
        json!({"kind":"io", "io_kind":format!("{:?}",error.kind()), "os_code":error.raw_os_error()})
    } else if let Some(error) = error.downcast_ref::<serde_json::Error>() {
        json!({"kind":"json", "category":format!("{:?}",error.classify()), "line":error.line(), "column":error.column()})
    } else if let Some(error) = error.downcast_ref::<tungstenite::Error>() {
        match error {
            tungstenite::Error::Io(error) => {
                json!({"kind":"websocket_io", "io_kind":format!("{:?}",error.kind()), "os_code":error.raw_os_error()})
            }
            _ => json!({"kind":"websocket"}),
        }
    } else {
        json!({"kind":"validation_or_api"})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    /// 작은 크기 제한으로 로그 회전·5개 보존·JSONL 유효성과 다른 파일 보존을 검증합니다.
    fn beside_executable_rotation_and_retention() {
        let root = crate::storage::test_dir();
        let dir = root.path().join("logs");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("user-notes.txt"), "keep").unwrap();
        let mut writer = Writer::open(dir.clone(), 512).unwrap();
        for n in 0..30 {
            writer.write("sample", json!({"n":n})).unwrap();
        }
        drop(writer);
        let files: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
            .collect();
        assert_eq!(files.len(), KEEP_FILES);
        assert_eq!(
            fs::read_to_string(dir.join("user-notes.txt")).unwrap(),
            "keep"
        );
        for file in files {
            assert!(fs::metadata(&file).unwrap().len() <= 512);
            for line in fs::read_to_string(file).unwrap().lines() {
                let record: Value = serde_json::from_str(line).unwrap();
                assert_eq!(record["event"], "sample");
            }
        }
    }
    #[test]
    /// 로그 경로 충돌 시 우회 저장하지 않고, 오류 요약에 원문 비밀값이 없는지 검증합니다.
    fn unwritable_destination_has_no_fallback_and_errors_exclude_content() {
        let root = crate::storage::test_dir();
        let dir = root.path().join("logs");
        fs::write(&dir, "existing file").unwrap();
        assert!(Writer::open(dir.clone(), MAX_BYTES).is_err());
        assert_eq!(fs::read_to_string(dir).unwrap(), "existing file");
        let error = anyhow::anyhow!("secret conversation and token");
        assert!(!failure(&error).to_string().contains("secret"));
    }
}
