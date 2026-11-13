//! 뷰어 저장 경로를 EXE 옆 data/logs로 정하고 금지된 Codex/AppData 경계를 검사합니다.
//! 경로 계산·검증·폴더 생성을 분리하며 운영체제 임시 폴더로 저장을 우회하지 않습니다.

//! All viewer-owned files stay in subdirectories beside the executable.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// 현재 실행 파일을 기준으로 data 또는 logs 하위 경로를 계산·검증합니다. 폴더 생성은 하지 않습니다.
pub fn directory(name: &str) -> Result<PathBuf> {
    directory_at(&std::env::current_exe()?, name)
}

/// 지정한 EXE 옆의 허용된 저장 폴더 이름만 조합합니다.
/// 실제 실행 경로와 테스트용 EXE 경로에 같은 계산을 적용하기 위한 내부 함수입니다.
fn directory_at(exe: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        matches!(name, "data" | "logs"),
        "Unknown viewer storage directory"
    );
    let path = exe
        .parent()
        .context("Executable has no directory")?
        .join(name);
    validate_path(&path)?;
    Ok(path)
}

/// 절대 경로와 기존 상위 경로의 실제 위치를 확인해 Codex/AppData 아래 저장을 거부합니다.
/// 실행 파일 옆이라는 위치 선택은 directory가 담당하며, 이 함수는 금지 영역 검사를 맡습니다.
/// 경로를 인수로 받는 호출자는 EXE 기준 경로를 전달할 책임이 있습니다.
pub(crate) fn validate_path(path: &Path) -> Result<()> {
    ensure!(path.is_absolute(), "Viewer storage path must be absolute");
    // 단순 문자열 경로가 아닌 실제 상위 경로를 기준으로 금지 영역을 비교합니다.
    let resolved = resolve_existing(path)?;
    let mut forbidden = Vec::new();
    if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        let home = PathBuf::from(home);
        forbidden.push(home.join(".codex"));
        #[cfg(windows)]
        forbidden.push(home.join("AppData"));
    }
    for variable in ["CODEX_HOME", "LOCALAPPDATA", "APPDATA"] {
        if let Some(dir) = std::env::var_os(variable) {
            forbidden.push(PathBuf::from(dir));
        }
    }
    for dir in forbidden {
        let dir = resolve_existing(&dir)?;
        let target = normalized(&resolved);
        let root = normalized(&dir);
        ensure!(
            target != root && !target.starts_with(&(root + "/")),
            "Viewer storage cannot be inside Codex storage or AppData; move the executable to a writable portable folder"
        );
    }
    Ok(())
}

/// 경계 비교용으로 구분자를 /로 통일하고 끝 구분자를 제거한 뒤 소문자로 바꿉니다.
fn normalized(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}
/// 존재하는 가장 가까운 상위 경로를 canonicalize하고 아직 없는 하위 이름을 다시 붙입니다.
/// canonicalize는 심볼릭 링크 등을 반영한 실제 경로를 얻으며, 새 폴더를 생성하지 않습니다.
fn resolve_existing(path: &Path) -> Result<PathBuf> {
    if path.exists() {
        return Ok(path.canonicalize()?);
    }
    let parent = path.parent().context("No existing path ancestor")?;
    Ok(resolve_existing(parent)?.join(path.file_name().context("Path has no filename")?))
}

/// 저장 경계를 검사하고 대상 폴더가 심볼릭 링크가 아닌지 확인한 후 폴더를 생성합니다.
/// 기존 권한을 상속하며 ACL 변경·관리자 권한 상승·다른 저장 위치 폴백은 하지 않습니다.
pub(crate) fn prepare_directory(path: &Path) -> Result<()> {
    validate_path(path)?;
    ensure!(
        !path.try_exists()? || !fs::symlink_metadata(path)?.file_type().is_symlink(),
        "Viewer storage directory must not be a symlink"
    );
    fs::create_dir_all(path)?;
    // Inherit permissions. Never rewrite ACLs or request elevation.
    Ok(())
}

#[cfg(test)]
/// 테스트 임시 폴더를 저장소 target/portable-tests 아래에 만듭니다.
/// 반환한 TempDir이 해제되면 시험 폴더도 정리되므로 사용하는 동안 소유자를 유지해야 합니다.
pub(crate) fn test_dir() -> tempfile::TempDir {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/portable-tests");
    fs::create_dir_all(&dir).unwrap();
    tempfile::tempdir_in(dir).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    /// EXE 옆 data/logs 경로를 사용하고 허용되지 않은 폴더 이름을 거부하는지 검증합니다.
    fn storage_uses_executable_subdirectories() {
        let dir = test_dir();
        let exe = dir.path().join("viewer.exe");
        assert_eq!(directory_at(&exe, "data").unwrap(), dir.path().join("data"));
        assert_eq!(directory_at(&exe, "logs").unwrap(), dir.path().join("logs"));
        assert!(directory_at(&exe, "../elsewhere").is_err());
    }
}
