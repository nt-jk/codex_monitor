//! Run the actual CLI in isolated executable directories to verify opt-in logging.
use std::{fs, path::PathBuf, process::Command};

#[test]
fn diagnostic_files_require_explicit_flag() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/portable-tests");
    fs::create_dir_all(&base).unwrap();
    let root = tempfile::tempdir_in(base).unwrap();
    let exe = root.path().join("probe.exe");
    fs::copy(env!("CARGO_BIN_EXE_codex-session-probe"), &exe).unwrap();
    let missing = root.path().join("missing.sock");
    let run = |enabled: bool| {
        let mut command = Command::new(&exe);
        command.arg("info").arg("--socket").arg(&missing);
        if enabled {
            command.arg("--debug-logs");
        }
        command.output().unwrap()
    };
    assert!(!run(false).status.success());
    assert!(!root.path().join("logs").exists());
    // Off must not prune, append, or rewrite pre-existing logs either.
    let logs = root.path().join("logs");
    fs::create_dir(&logs).unwrap();
    for n in 0..7 {
        fs::write(
            logs.join(format!("monitor-20000101T000000Z-{n}-000000.jsonl")),
            "keep",
        )
        .unwrap();
    }
    assert!(!run(false).status.success());
    assert_eq!(fs::read_dir(&logs).unwrap().count(), 7);
    for n in 0..7 {
        assert_eq!(
            fs::read_to_string(logs.join(format!("monitor-20000101T000000Z-{n}-000000.jsonl")))
                .unwrap(),
            "keep"
        );
    }
    assert!(!run(true).status.success());
    let mut events = Vec::new();
    for entry in fs::read_dir(&logs).unwrap() {
        let bytes = fs::read_to_string(entry.unwrap().path()).unwrap();
        for line in bytes.lines().filter(|line| *line != "keep") {
            let event: serde_json::Value = serde_json::from_str(line).unwrap();
            events.push(event["event"].as_str().unwrap().to_owned());
        }
    }
    for expected in ["app_start", "connect_start", "connect_end", "app_exit"] {
        assert!(events.iter().any(|event| event == expected), "{expected}");
    }
    assert!(!root.path().join("data").exists());
}

#[test]
fn disabled_logging_ignores_a_blocked_log_path() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/portable-tests");
    fs::create_dir_all(&base).unwrap();
    let root = tempfile::tempdir_in(base).unwrap();
    let exe = root.path().join("probe.exe");
    fs::copy(env!("CARGO_BIN_EXE_codex-session-probe"), &exe).unwrap();
    let logs = root.path().join("logs");
    fs::write(&logs, "preserve").unwrap();
    for enabled in [false, true] {
        let mut command = Command::new(&exe);
        command
            .args(["--lang", "eng", "info", "--socket"])
            .arg(root.path().join("missing.sock"));
        if enabled {
            command.arg("--debug-logs");
        }
        let output = command.output().unwrap();
        assert!(!output.status.success());
        assert_eq!(
            String::from_utf8_lossy(&output.stderr).contains("LOGGING DISABLED"),
            enabled
        );
        assert_eq!(fs::read_to_string(&logs).unwrap(), "preserve");
        assert!(!root.path().join("data").exists());
    }
}
