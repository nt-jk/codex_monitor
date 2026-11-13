//! 외부에서 라이브러리를 사용하는 통합 테스트입니다.
//! 시험 EXE를 복사하고 자식 프로세스에만 가짜 환경 변수를 지정해 포터블 저장 정책을 검증합니다.

use codex_session_probe::{
    logging,
    selection::{Selection, state_path},
};
use std::{fs, path::PathBuf, process::Command};

// Runs in a copied test executable, so current_exe() exercises the production path.
#[test]
/// 복사한 테스트 실행 파일에서 실제 current_exe 기반 저장 경로를 검증합니다.
/// 부모가 지정한 가짜 폴더만 사용하며 단독 실행에서는 환경 변수가 없으면 바로 반환합니다.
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
/// 테스트 EXE를 복사해 다른 CWD와 가짜 환경 변수로 실행합니다.
/// EXE 옆에만 저장하고 기존 AppData 예제 파일과 다른 폴더를 건드리지 않는지 검증합니다.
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
    // Command의 env는 자식에게만 적용되어 병렬 테스트나 사용자 프로세스의 환경을 바꾸지 않습니다.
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
