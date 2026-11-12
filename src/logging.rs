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

pub fn init() {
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
    std::panic::set_hook(Box::new(move |info| {
        // Panic payloads can include server responses or conversation content.
        event(
            "panic",
            json!({"location":info.location().map(|p| format!("{}:{}:{}", p.file(),p.line(),p.column()))}),
        );
        previous(info);
    }));
}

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
pub fn error() -> Option<String> {
    LOGGER
        .get()
        .and_then(|logger| logger.lock().ok()?.error.clone())
}

/// Deliberately excludes Display messages: API errors may contain user content.
pub fn failure(error: &anyhow::Error) -> Value {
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
