//! All viewer-owned files stay in subdirectories beside the executable.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn directory(name: &str) -> Result<PathBuf> {
    directory_at(&std::env::current_exe()?, name)
}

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

pub(crate) fn validate_path(path: &Path) -> Result<()> {
    ensure!(path.is_absolute(), "Viewer storage path must be absolute");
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

fn normalized(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}
fn resolve_existing(path: &Path) -> Result<PathBuf> {
    if path.exists() {
        return Ok(path.canonicalize()?);
    }
    let parent = path.parent().context("No existing path ancestor")?;
    Ok(resolve_existing(parent)?.join(path.file_name().context("Path has no filename")?))
}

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
pub(crate) fn test_dir() -> tempfile::TempDir {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/portable-tests");
    fs::create_dir_all(&dir).unwrap();
    tempfile::tempdir_in(dir).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn storage_uses_executable_subdirectories() {
        let dir = test_dir();
        let exe = dir.path().join("viewer.exe");
        assert_eq!(directory_at(&exe, "data").unwrap(), dir.path().join("data"));
        assert_eq!(directory_at(&exe, "logs").unwrap(), dir.path().join("logs"));
        assert!(directory_at(&exe, "../elsewhere").is_err());
    }
}
