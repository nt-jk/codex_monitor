use codex_session_probe::{
    logging,
    selection::{Selection, state_path},
};
use std::{fs, path::PathBuf, process::Command};

// Runs in a copied test executable, so current_exe() exercises the production path.
#[test]
fn portable_child() {
    let Some(root) = std::env::var_os("MONITOR_TEST_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let path = state_path().unwrap();
    assert_eq!(path, root.join("bin/data/selected-threads.json"));
    let mut selection = Selection::load(&path).unwrap();
    assert!(selection.selected_threads.is_empty()); // Old AppData JSON is never loaded.
    selection.list_filter = codex_session_probe::model::Range::Week;
    selection.save(&path).unwrap();
    assert_eq!(
        Selection::load(&path).unwrap().list_filter,
        selection.list_filter
    );
    logging::init();
    assert!(logging::error().is_none());
    logging::event("portable_storage_check", serde_json::json!({"ok":true}));
    assert!(root.join("bin/logs").is_dir());
    // Explicit calls cannot write outside the portable folder into AppData either.
    assert!(
        selection
            .save(&root.join("appdata/forbidden.json"))
            .is_err()
    );
}

#[test]
fn executable_relative_storage_ignores_appdata_and_working_directory() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/portable-tests");
    fs::create_dir_all(&base).unwrap();
    let root = tempfile::tempdir_in(base).unwrap();
    for dir in [
        "bin",
        "cwd",
        "appdata/CodexSessionMonitor",
        "roaming",
        "codex",
    ] {
        fs::create_dir_all(root.path().join(dir)).unwrap();
    }
    let legacy = root
        .path()
        .join("appdata/CodexSessionMonitor/selected-threads.json");
    fs::write(&legacy, "invalid legacy JSON: do not touch").unwrap();
    let exe = root.path().join(if cfg!(windows) {
        "bin/check.exe"
    } else {
        "bin/check"
    });
    fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let output = Command::new(exe)
        .args(["--exact", "portable_child", "--nocapture"])
        .current_dir(root.path().join("cwd"))
        .env("MONITOR_TEST_ROOT", root.path())
        .env("LOCALAPPDATA", root.path().join("appdata"))
        .env("APPDATA", root.path().join("roaming"))
        .env("XDG_STATE_HOME", root.path().join("appdata"))
        .env("CODEX_HOME", root.path().join("codex"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(legacy).unwrap(),
        "invalid legacy JSON: do not touch"
    );
    assert_eq!(
        fs::read_dir(root.path().join("appdata")).unwrap().count(),
        1
    );
    for dir in ["cwd", "roaming", "codex"] {
        assert_eq!(fs::read_dir(root.path().join(dir)).unwrap().count(), 0);
    }
}
